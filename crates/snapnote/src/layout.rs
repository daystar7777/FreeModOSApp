//! Deterministic UI layout and hit-testing geometry for SnapNote (820x560).
//! Shared by both the FreeModOS `uitk` renderer and host `cargo test` suites.

use gui_core::Rect;

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIN_W: u32 = 820;
pub const WIN_H: u32 = 560;

pub const TOOLBAR_Y: i32 = 32;
pub const TOOLBAR_H: i32 = 42;
pub const SUBBAR_Y: i32 = 74;
pub const SUBBAR_H: i32 = 34;
pub const STATUS_Y: i32 = 532;
pub const STATUS_H: i32 = 28;

pub const SIDEBAR_VISIBLE_ROWS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    Arrow,
    Rect,
    Highlight,
    Pen,
    Redact,
    Step,
    Line,
}

impl ToolKind {
    pub const ALL: [Self; 7] = [
        Self::Arrow,
        Self::Rect,
        Self::Highlight,
        Self::Pen,
        Self::Redact,
        Self::Step,
        Self::Line,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Arrow => "Arrow",
            Self::Rect => "Rect",
            Self::Highlight => "HiLite",
            Self::Pen => "Pen",
            Self::Redact => "Redact",
            Self::Step => "Step",
            Self::Line => "Line",
        }
    }

    pub const fn hint(self) -> &'static str {
        match self {
            Self::Arrow => "Drag to draw callout arrow",
            Self::Rect => "Drag to frame region",
            Self::Highlight => "Drag to highlight band",
            Self::Pen => "Drag for freehand ink",
            Self::Redact => "Drag to redact sensitive area",
            Self::Step => "Click/drag to place step badge",
            Self::Line => "Drag to measure / draw line",
        }
    }

    pub const fn id_str(self) -> &'static str {
        match self {
            Self::Arrow => "arrow",
            Self::Rect => "rect",
            Self::Highlight => "highlight",
            Self::Pen => "pen",
            Self::Redact => "redact",
            Self::Step => "step",
            Self::Line => "line",
        }
    }

    pub fn from_id_str(s: &str) -> Option<Self> {
        match s {
            "arrow" => Some(Self::Arrow),
            "rect" => Some(Self::Rect),
            "highlight" => Some(Self::Highlight),
            "pen" => Some(Self::Pen),
            "redact" => Some(Self::Redact),
            "step" => Some(Self::Step),
            "line" => Some(Self::Line),
            _ => None,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Arrow => Self::Rect,
            Self::Rect => Self::Highlight,
            Self::Highlight => Self::Pen,
            Self::Pen => Self::Redact,
            Self::Redact => Self::Step,
            Self::Step => Self::Line,
            Self::Line => Self::Arrow,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::Arrow => Self::Line,
            Self::Rect => Self::Arrow,
            Self::Highlight => Self::Rect,
            Self::Pen => Self::Highlight,
            Self::Redact => Self::Pen,
            Self::Step => Self::Redact,
            Self::Line => Self::Step,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrokeWidth {
    Thin,
    Medium,
    Thick,
}

impl StrokeWidth {
    pub const ALL: [Self; 3] = [Self::Thin, Self::Medium, Self::Thick];

    pub const fn px(self) -> i32 {
        match self {
            Self::Thin => 2,
            Self::Medium => 4,
            Self::Thick => 7,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Thin => "S",
            Self::Medium => "M",
            Self::Thick => "L",
        }
    }

    pub const fn id_str(self) -> &'static str {
        match self {
            Self::Thin => "s",
            Self::Medium => "m",
            Self::Thick => "l",
        }
    }

    pub fn from_id_str(s: &str) -> Option<Self> {
        match s {
            "s" => Some(Self::Thin),
            "m" => Some(Self::Medium),
            "l" => Some(Self::Thick),
            _ => None,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Thin => Self::Medium,
            Self::Medium => Self::Thick,
            Self::Thick => Self::Thin,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::Thin => Self::Thick,
            Self::Medium => Self::Thin,
            Self::Thick => Self::Medium,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemplateKind {
    DemoShot,
    DarkBoard,
    LightPaper,
    DotGrid,
}

impl TemplateKind {
    pub const ALL: [Self; 4] = [
        Self::DemoShot,
        Self::DarkBoard,
        Self::LightPaper,
        Self::DotGrid,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::DemoShot => "Demo",
            Self::DarkBoard => "Dark",
            Self::LightPaper => "Light",
            Self::DotGrid => "Grid",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::DemoShot => "Demo Screenshot",
            Self::DarkBoard => "Dark Canvas",
            Self::LightPaper => "Light Paper",
            Self::DotGrid => "Blueprint Grid",
        }
    }

    pub const fn id_str(self) -> &'static str {
        match self {
            Self::DemoShot => "demo",
            Self::DarkBoard => "dark",
            Self::LightPaper => "light",
            Self::DotGrid => "grid",
        }
    }

    pub fn from_id_str(s: &str) -> Option<Self> {
        match s {
            "demo" => Some(Self::DemoShot),
            "dark" => Some(Self::DarkBoard),
            "light" => Some(Self::LightPaper),
            "grid" => Some(Self::DotGrid),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTab {
    Layers,
    Files,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowseDir {
    Home,
    AppData,
}

impl BrowseDir {
    pub const fn path(self) -> &'static str {
        match self {
            Self::Home => "/home",
            Self::AppData => "/home/.appdata/snapnote",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    Tool(ToolKind),
    Undo,
    Redo,
    Clear,
    SaveBmp,
    SavePpm,
    Color(usize),
    Stroke(StrokeWidth),
    ToggleMode,
    Template(TemplateKind),
    ZoomOut,
    ZoomReset,
    ZoomIn,
    SidebarTab(SidebarTab),
    LayerRow(usize),
    LayerDelete(usize),
    BrowseDir(BrowseDir),
    RefreshFiles,
    FileRow(usize),
    FilenameInput,
    SidebarSaveBmp,
    SidebarSavePpm,
    Canvas,
}

pub const COLOR_COUNT: usize = 8;

pub const fn title_heading_rect() -> Rect {
    Rect::from_xywh(10, 4, 360, 24)
}

pub const fn toolbar_rect() -> Rect {
    Rect::from_xywh(1, TOOLBAR_Y, WIN_W as i32 - 2, TOOLBAR_H)
}

pub const fn subbar_rect() -> Rect {
    Rect::from_xywh(1, SUBBAR_Y, WIN_W as i32 - 2, SUBBAR_H)
}

pub const fn sidebar_rect() -> Rect {
    Rect::new(8, 114, 196, 526)
}

pub const fn viewport_rect() -> Rect {
    Rect::new(204, 114, 812, 526)
}

pub const fn status_rect() -> Rect {
    Rect::from_xywh(1, STATUS_Y, WIN_W as i32 - 2, STATUS_H - 1)
}

pub const fn status_msg_rect() -> Rect {
    Rect::new(24, STATUS_Y + 2, 396, STATUS_Y + STATUS_H - 2)
}

pub const fn status_metrics_rect() -> Rect {
    Rect::new(402, STATUS_Y + 2, 672, STATUS_Y + STATUS_H - 2)
}

pub const fn status_tool_rect() -> Rect {
    Rect::new(676, STATUS_Y + 2, WIN_W as i32 - 8, STATUS_Y + STATUS_H - 2)
}

pub const fn tool_rect(tool: ToolKind) -> Rect {
    let (x, w) = match tool {
        ToolKind::Arrow => (10, 64),
        ToolKind::Rect => (78, 58),
        ToolKind::Highlight => (140, 66),
        ToolKind::Pen => (210, 54),
        ToolKind::Redact => (268, 68),
        ToolKind::Step => (340, 58),
        ToolKind::Line => (402, 56),
    };
    Rect::from_xywh(x, 39, w, 28)
}

pub const fn undo_rect() -> Rect {
    Rect::from_xywh(470, 39, 54, 28)
}

pub const fn redo_rect() -> Rect {
    Rect::from_xywh(528, 39, 54, 28)
}

pub const fn clear_rect() -> Rect {
    Rect::from_xywh(586, 39, 54, 28)
}

pub const fn save_bmp_rect() -> Rect {
    Rect::from_xywh(652, 39, 80, 28)
}

pub const fn save_ppm_rect() -> Rect {
    Rect::from_xywh(736, 39, 74, 28)
}

pub const fn color_swatch_rect(idx: usize) -> Rect {
    Rect::from_xywh(50 + (idx as i32) * 25, 81, 20, 20)
}

pub const fn stroke_rect(sw: StrokeWidth) -> Rect {
    let x = match sw {
        StrokeWidth::Thin => 298,
        StrokeWidth::Medium => 328,
        StrokeWidth::Thick => 358,
    };
    Rect::from_xywh(x, 80, 26, 22)
}

pub const fn toggle_mode_rect() -> Rect {
    Rect::from_xywh(394, 80, 114, 22)
}

pub const fn template_rect(t: TemplateKind) -> Rect {
    let (x, w) = match t {
        TemplateKind::DemoShot => (518, 48),
        TemplateKind::DarkBoard => (570, 44),
        TemplateKind::LightPaper => (618, 48),
        TemplateKind::DotGrid => (670, 42),
    };
    Rect::from_xywh(x, 80, w, 22)
}

pub const fn zoom_out_rect() -> Rect {
    Rect::from_xywh(722, 80, 22, 22)
}

pub const fn zoom_reset_rect() -> Rect {
    Rect::from_xywh(746, 80, 40, 22)
}

pub const fn zoom_in_rect() -> Rect {
    Rect::from_xywh(788, 80, 22, 22)
}

pub const fn sidebar_tab_rect(tab: SidebarTab) -> Rect {
    match tab {
        SidebarTab::Layers => Rect::from_xywh(14, 121, 86, 26),
        SidebarTab::Files => Rect::from_xywh(104, 121, 86, 26),
    }
}

pub const fn sidebar_layers_list_rect() -> Rect {
    Rect::new(14, 152, 190, 406)
}

pub const fn sidebar_files_list_rect() -> Rect {
    Rect::new(14, 182, 190, 420)
}

pub const fn studio_info_rect() -> Rect {
    Rect::new(14, 412, 190, 520)
}

pub const fn layer_row_rect(row: usize) -> Rect {
    Rect::from_xywh(14, 174 + (row as i32) * 29, 176, 25)
}

pub const fn layer_row_label_rect(row: usize) -> Rect {
    let r = layer_row_rect(row);
    Rect::new(r.left, r.top, 167, r.bottom)
}

pub const fn layer_delete_rect(row: usize) -> Rect {
    Rect::from_xywh(168, 176 + (row as i32) * 29, 20, 21)
}

pub const fn browse_dir_rect(dir: BrowseDir) -> Rect {
    match dir {
        BrowseDir::Home => Rect::from_xywh(14, 154, 54, 24),
        BrowseDir::AppData => Rect::from_xywh(72, 154, 62, 24),
    }
}

pub const fn refresh_files_rect() -> Rect {
    Rect::from_xywh(138, 154, 52, 24)
}

pub const fn file_row_rect(row: usize) -> Rect {
    Rect::from_xywh(14, 184 + (row as i32) * 29, 176, 25)
}

pub const fn filename_input_rect() -> Rect {
    Rect::from_xywh(14, 452, 176, 26)
}

pub const fn sidebar_save_bmp_rect() -> Rect {
    Rect::from_xywh(14, 486, 86, 28)
}

pub const fn sidebar_save_ppm_rect() -> Rect {
    Rect::from_xywh(104, 486, 86, 28)
}

pub fn hit_test(
    x: i32,
    y: i32,
    tab: SidebarTab,
    visible_layers: usize,
    visible_files: usize,
) -> Option<HitTarget> {
    for tool in ToolKind::ALL {
        if tool_rect(tool).contains_point(x, y) {
            return Some(HitTarget::Tool(tool));
        }
    }
    if undo_rect().contains_point(x, y) {
        return Some(HitTarget::Undo);
    }
    if redo_rect().contains_point(x, y) {
        return Some(HitTarget::Redo);
    }
    if clear_rect().contains_point(x, y) {
        return Some(HitTarget::Clear);
    }
    if save_bmp_rect().contains_point(x, y) {
        return Some(HitTarget::SaveBmp);
    }
    if save_ppm_rect().contains_point(x, y) {
        return Some(HitTarget::SavePpm);
    }
    for i in 0..COLOR_COUNT {
        if color_swatch_rect(i).contains_point(x, y) {
            return Some(HitTarget::Color(i));
        }
    }
    for sw in StrokeWidth::ALL {
        if stroke_rect(sw).contains_point(x, y) {
            return Some(HitTarget::Stroke(sw));
        }
    }
    if toggle_mode_rect().contains_point(x, y) {
        return Some(HitTarget::ToggleMode);
    }
    for t in TemplateKind::ALL {
        if template_rect(t).contains_point(x, y) {
            return Some(HitTarget::Template(t));
        }
    }
    if zoom_out_rect().contains_point(x, y) {
        return Some(HitTarget::ZoomOut);
    }
    if zoom_reset_rect().contains_point(x, y) {
        return Some(HitTarget::ZoomReset);
    }
    if zoom_in_rect().contains_point(x, y) {
        return Some(HitTarget::ZoomIn);
    }
    if sidebar_tab_rect(SidebarTab::Layers).contains_point(x, y) {
        return Some(HitTarget::SidebarTab(SidebarTab::Layers));
    }
    if sidebar_tab_rect(SidebarTab::Files).contains_point(x, y) {
        return Some(HitTarget::SidebarTab(SidebarTab::Files));
    }
    match tab {
        SidebarTab::Layers => {
            let n = visible_layers.min(SIDEBAR_VISIBLE_ROWS);
            for i in 0..n {
                if layer_delete_rect(i).contains_point(x, y) {
                    return Some(HitTarget::LayerDelete(i));
                }
                if layer_row_rect(i).contains_point(x, y) {
                    return Some(HitTarget::LayerRow(i));
                }
            }
        }
        SidebarTab::Files => {
            if browse_dir_rect(BrowseDir::Home).contains_point(x, y) {
                return Some(HitTarget::BrowseDir(BrowseDir::Home));
            }
            if browse_dir_rect(BrowseDir::AppData).contains_point(x, y) {
                return Some(HitTarget::BrowseDir(BrowseDir::AppData));
            }
            if refresh_files_rect().contains_point(x, y) {
                return Some(HitTarget::RefreshFiles);
            }
            let n = visible_files.min(SIDEBAR_VISIBLE_ROWS);
            for i in 0..n {
                if file_row_rect(i).contains_point(x, y) {
                    return Some(HitTarget::FileRow(i));
                }
            }
            if filename_input_rect().contains_point(x, y) {
                return Some(HitTarget::FilenameInput);
            }
            if sidebar_save_bmp_rect().contains_point(x, y) {
                return Some(HitTarget::SidebarSaveBmp);
            }
            if sidebar_save_ppm_rect().contains_point(x, y) {
                return Some(HitTarget::SidebarSavePpm);
            }
        }
    }
    if viewport_rect().contains_point(x, y) {
        return Some(HitTarget::Canvas);
    }
    None
}
