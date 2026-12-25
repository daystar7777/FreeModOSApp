//! Pure `no_std + alloc` 3-level notebook hierarchy & freeform canvas data model
//! for NoteStudio Pro (100% original MIT-licensed implementation).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

pub const MAX_NOTEBOOKS: usize = 24;
pub const MAX_SECTIONS: usize = 32;
pub const MAX_PAGES: usize = 64;
pub const MAX_BLOCKS_PER_PAGE: usize = 48;
pub const MAX_CHECKLIST_ITEMS: usize = 48;
pub const MAX_TABLE_ROWS: usize = 20;
pub const MAX_TABLE_COLS: usize = 8;
pub const MAX_SKETCH_STROKES: usize = 64;
pub const MAX_SKETCH_POINTS: usize = 128;

pub const BUILTIN_TAGS: [&str; 4] = ["#todo", "#idea", "#spec", "#meeting"];

/// Accent colors for notebooks and section tabs (`0x00RRGGBB`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotebookColor {
    Cobalt,
    Emerald,
    Violet,
    Amber,
    Rose,
    Teal,
}

impl NotebookColor {
    pub const ALL: [Self; 6] = [
        Self::Cobalt,
        Self::Emerald,
        Self::Violet,
        Self::Amber,
        Self::Rose,
        Self::Teal,
    ];

    pub const fn xrgb(self) -> u32 {
        match self {
            Self::Cobalt => 0x0025_63EB,
            Self::Emerald => 0x0005_9669,
            Self::Violet => 0x007C_3AED,
            Self::Amber => 0x00D9_7706,
            Self::Rose => 0x00E1_1D48,
            Self::Teal => 0x000D_9488,
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Cobalt => "cobalt",
            Self::Emerald => "emerald",
            Self::Violet => "violet",
            Self::Amber => "amber",
            Self::Rose => "rose",
            Self::Teal => "teal",
        }
    }

    pub fn from_key(s: &str) -> Self {
        match s.trim() {
            "emerald" => Self::Emerald,
            "violet" => Self::Violet,
            "amber" => Self::Amber,
            "rose" => Self::Rose,
            "teal" => Self::Teal,
            _ => Self::Cobalt,
        }
    }

    pub const fn by_index(i: usize) -> Self {
        Self::ALL[i % Self::ALL.len()]
    }
}

/// Sticky callout pastel tint variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StickyColor {
    Yellow,
    Mint,
    Sky,
    Rose,
}

impl StickyColor {
    pub const fn next(self) -> Self {
        match self {
            Self::Yellow => Self::Mint,
            Self::Mint => Self::Sky,
            Self::Sky => Self::Rose,
            Self::Rose => Self::Yellow,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Yellow => "Yellow",
            Self::Mint => "Mint",
            Self::Sky => "Sky",
            Self::Rose => "Rose",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Yellow => "yellow",
            Self::Mint => "mint",
            Self::Sky => "sky",
            Self::Rose => "rose",
        }
    }

    pub fn from_key(s: &str) -> Self {
        match s.trim() {
            "mint" | "Mint" => Self::Mint,
            "sky" | "Sky" => Self::Sky,
            "rose" | "Rose" => Self::Rose,
            _ => Self::Yellow,
        }
    }

    /// `(light_bg, light_accent, dark_bg, dark_accent)` as `0x00RRGGBB`.
    pub const fn palette_xrgb(self) -> (u32, u32, u32, u32) {
        match self {
            Self::Yellow => (0x00FE_F9C3, 0x00CA_8A04, 0x003D_3414, 0x00FA_CC15),
            Self::Mint => (0x00D1_FAE5, 0x0005_9669, 0x0012_382A, 0x0034_D399),
            Self::Sky => (0x00E0_F2FE, 0x0002_84C7, 0x0013_324A, 0x0038_BDF8),
            Self::Rose => (0x00FF_E4E6, 0x00E1_1D48, 0x0043_1A26, 0x00FB_7185),
        }
    }
}

/// Sketch ink colors cycled in Sketch cards (`0x00RRGGBB`).
pub const SKETCH_INKS: &[(&str, u32)] = &[
    ("Cobalt", 0x0025_63EB),
    ("Emerald", 0x0005_9669),
    ("Rose", 0x00E1_1D48),
    ("Amber", 0x00D9_7706),
    ("Violet", 0x007C_3AED),
    ("Ink", 0x001E_293B),
];

pub const CODE_LANGUAGES: &[&str] = &["rust", "bash", "python", "json", "sql", "markdown"];

pub fn next_code_language(cur: &str) -> &'static str {
    for (i, &lang) in CODE_LANGUAGES.iter().enumerate() {
        if lang.eq_ignore_ascii_case(cur) {
            return CODE_LANGUAGES[(i + 1) % CODE_LANGUAGES.len()];
        }
    }
    CODE_LANGUAGES[0]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Canvas,
    CleanPage,
}

impl ViewMode {
    pub const fn toggle(self) -> Self {
        match self {
            Self::Canvas => Self::CleanPage,
            Self::CleanPage => Self::Canvas,
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Canvas => "Canvas",
            Self::CleanPage => "Page",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasGrid {
    Dots,
    Ruled,
    Blank,
}

impl CanvasGrid {
    pub const fn next(self) -> Self {
        match self {
            Self::Dots => Self::Ruled,
            Self::Ruled => Self::Blank,
            Self::Blank => Self::Dots,
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Dots => "Dots",
            Self::Ruled => "Ruled",
            Self::Blank => "Plain",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    LightPaper,
    DarkStudio,
}

impl ThemeMode {
    pub const fn toggle(self) -> Self {
        match self {
            Self::LightPaper => Self::DarkStudio,
            Self::DarkStudio => Self::LightPaper,
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::LightPaper => "Light",
            Self::DarkStudio => "Dark",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChecklistItem {
    pub text: String,
    pub checked: bool,
}

impl ChecklistItem {
    pub fn new(text: &str, checked: bool) -> Self {
        Self {
            text: String::from(text),
            checked,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SketchStroke {
    pub color_xrgb: u32,
    pub points: Vec<(i16, i16)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockKind {
    Note { body: String },
    Checklist { items: Vec<ChecklistItem> },
    Code { language: String, code: String },
    Sticky { color: StickyColor, body: String },
    Table { rows: Vec<Vec<String>> },
    Sketch { strokes: Vec<SketchStroke> },
}

impl BlockKind {
    pub const fn kind_name(&self) -> &'static str {
        match self {
            Self::Note { .. } => "Note",
            Self::Checklist { .. } => "Checklist",
            Self::Code { .. } => "Code",
            Self::Sticky { .. } => "Sticky",
            Self::Table { .. } => "Table",
            Self::Sketch { .. } => "Sketch",
        }
    }

    pub const fn kind_key(&self) -> &'static str {
        match self {
            Self::Note { .. } => "note",
            Self::Checklist { .. } => "checklist",
            Self::Code { .. } => "code",
            Self::Sticky { .. } => "sticky",
            Self::Table { .. } => "table",
            Self::Sketch { .. } => "sketch",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteBlock {
    pub id: u32,
    pub title: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub kind: BlockKind,
}

impl NoteBlock {
    pub fn checklist_progress(&self) -> Option<(usize, usize)> {
        if let BlockKind::Checklist { items } = &self.kind {
            let done = items.iter().filter(|it| it.checked).count();
            Some((done, items.len()))
        } else {
            None
        }
    }

    pub fn summary_snippet(&self) -> String {
        match &self.kind {
            BlockKind::Note { body } | BlockKind::Sticky { body, .. } => {
                body.lines().next().unwrap_or("").trim().into()
            }
            BlockKind::Checklist { items } => {
                let done = items.iter().filter(|it| it.checked).count();
                format!("{done}/{} done", items.len())
            }
            BlockKind::Code { language, code } => {
                let first = code.lines().next().unwrap_or("").trim();
                format!("[{language}] {first}")
            }
            BlockKind::Table { rows } => {
                let r = rows.len();
                let c = rows.first().map(|row| row.len()).unwrap_or(0);
                format!("{r}x{c} table")
            }
            BlockKind::Sketch { strokes } => format!("{} stroke(s)", strokes.len()),
        }
    }

    pub fn matches_query(&self, q_lower: &str) -> bool {
        if contains_ascii_ci(&self.title, q_lower) {
            return true;
        }
        match &self.kind {
            BlockKind::Note { body } | BlockKind::Sticky { body, .. } => {
                contains_ascii_ci(body, q_lower)
            }
            BlockKind::Checklist { items } => {
                items.iter().any(|it| contains_ascii_ci(&it.text, q_lower))
            }
            BlockKind::Code { language, code } => {
                contains_ascii_ci(language, q_lower) || contains_ascii_ci(code, q_lower)
            }
            BlockKind::Table { rows } => rows
                .iter()
                .any(|row| row.iter().any(|cell| contains_ascii_ci(cell, q_lower))),
            BlockKind::Sketch { .. } => contains_ascii_ci("sketch diagram ink", q_lower),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotePage {
    pub id: u32,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub tags: Vec<String>,
    pub blocks: Vec<NoteBlock>,
}

impl NotePage {
    pub fn checklist_totals(&self) -> (usize, usize) {
        let mut done = 0usize;
        let mut total = 0usize;
        for b in &self.blocks {
            if let Some((d, t)) = b.checklist_progress() {
                done += d;
                total += t;
            }
        }
        (done, total)
    }

    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
    }

    pub fn toggle_tag(&mut self, tag: &str) -> bool {
        if let Some(pos) = self.tags.iter().position(|t| t.eq_ignore_ascii_case(tag)) {
            self.tags.remove(pos);
            false
        } else {
            self.tags.push(String::from(tag));
            true
        }
    }

    pub fn matches_query(&self, q_lower: &str) -> bool {
        if q_lower.is_empty() {
            return true;
        }
        if contains_ascii_ci(&self.title, q_lower) {
            return true;
        }
        if self.tags.iter().any(|t| contains_ascii_ci(t, q_lower)) {
            return true;
        }
        self.blocks.iter().any(|b| b.matches_query(q_lower))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteSection {
    pub id: u32,
    pub name: String,
    pub color: NotebookColor,
    pub pages: Vec<NotePage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notebook {
    pub id: u32,
    pub name: String,
    pub color: NotebookColor,
    pub sections: Vec<NoteSection>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    pub version: u32,
    pub next_id: u32,
    pub notebooks: Vec<Notebook>,
}

impl Workspace {
    pub fn alloc_id(&mut self) -> u32 {
        let id = self.next_id.max(1);
        self.next_id = id.saturating_add(1);
        id
    }

    pub fn total_pages(&self) -> usize {
        self.notebooks
            .iter()
            .map(|nb| nb.sections.iter().map(|s| s.pages.len()).sum::<usize>())
            .sum()
    }

    /// Preloaded multi-notebook showcase featuring all 6 interactive block types.
    pub fn showcase() -> Self {
        let mut ws = Self {
            version: 1,
            next_id: 1,
            notebooks: Vec::new(),
        };

        // Pre-drawn clean architecture diagram for the Sketch card (pad coordinates 0..276 x 0..118)
        let arch_strokes = vec![
            // Left box: "UI"
            SketchStroke {
                color_xrgb: 0x0025_63EB,
                points: vec![(16, 22), (82, 22), (82, 62), (16, 62), (16, 22)],
            },
            // Arrow UI -> Engine
            SketchStroke {
                color_xrgb: 0x0005_9669,
                points: vec![(82, 42), (112, 42), (105, 36), (112, 42), (105, 48)],
            },
            // Center box: "Engine"
            SketchStroke {
                color_xrgb: 0x0005_9669,
                points: vec![(114, 18), (186, 18), (186, 66), (114, 66), (114, 18)],
            },
            // Arrow Engine -> Disk
            SketchStroke {
                color_xrgb: 0x00E1_1D48,
                points: vec![(186, 42), (214, 42), (207, 36), (214, 42), (207, 48)],
            },
            // Right cylinder/box: "JSON/PDF"
            SketchStroke {
                color_xrgb: 0x00E1_1D48,
                points: vec![(216, 22), (266, 22), (266, 62), (216, 62), (216, 22)],
            },
            // Bottom feedback loop wave
            SketchStroke {
                color_xrgb: 0x007C_3AED,
                points: vec![
                    (240, 64),
                    (240, 92),
                    (150, 96),
                    (50, 92),
                    (50, 64),
                    (44, 71),
                    (50, 64),
                    (56, 71),
                ],
            },
        ];

        // --- Notebook 1: Work & Projects ---
        let p_launch = NotePage {
            id: ws.alloc_id(),
            title: String::from("FreeModOS Q4 Launch Canvas"),
            created_at: String::from("2026-12-25 09:00"),
            updated_at: String::from("2026-12-25 14:30"),
            tags: vec![String::from("#spec"), String::from("#todo")],
            blocks: vec![
                NoteBlock {
                    id: ws.alloc_id(),
                    title: String::from("Executive Brief"),
                    x: 16,
                    y: 14,
                    w: 300,
                    h: 132,
                    kind: BlockKind::Note {
                        body: String::from(
                            "NoteStudio Pro combines 3-level notebooks with a freeform 2D canvas.\nDrag cards by their header bar, toggle live checklists, or switch to Clean Page view for focused reading.",
                        ),
                    },
                },
                NoteBlock {
                    id: ws.alloc_id(),
                    title: String::from("Launch Readiness"),
                    x: 332,
                    y: 14,
                    w: 306,
                    h: 158,
                    kind: BlockKind::Checklist {
                        items: vec![
                            ChecklistItem::new("3-level Notebooks > Sections > Pages", true),
                            ChecklistItem::new("Freeform Canvas + Clean Page view", true),
                            ChecklistItem::new("Export GFM Markdown, HTML & PDF 1.4", true),
                            ChecklistItem::new("Verify 64 KiB bare-metal stack budget", false),
                            ChecklistItem::new("Package signed .fmp for App Store", false),
                        ],
                    },
                },
                NoteBlock {
                    id: ws.alloc_id(),
                    title: String::from("Build & Package"),
                    x: 16,
                    y: 162,
                    w: 300,
                    h: 130,
                    kind: BlockKind::Code {
                        language: String::from("bash"),
                        code: String::from(
                            "cargo test\ncargo build --release --target x86_64-unknown-none\npython3 tools/build_fmp.py --id notestudio",
                        ),
                    },
                },
                NoteBlock {
                    id: ws.alloc_id(),
                    title: String::from("Design Principle"),
                    x: 332,
                    y: 186,
                    w: 306,
                    h: 106,
                    kind: BlockKind::Sticky {
                        color: StickyColor::Yellow,
                        body: String::from(
                            "Local-first persistence in /home/.appdata/notestudio.\nZero telemetry, pure open JSON/MD/HTML/PDF formats!",
                        ),
                    },
                },
                NoteBlock {
                    id: ws.alloc_id(),
                    title: String::from("Milestone Matrix"),
                    x: 16,
                    y: 308,
                    w: 300,
                    h: 144,
                    kind: BlockKind::Table {
                        rows: vec![
                            vec![String::from("Module"), String::from("Format"), String::from("State")],
                            vec![String::from("Workspace"), String::from(".json"), String::from("Ready")],
                            vec![String::from("Export"), String::from(".md/.html"), String::from("Ready")],
                            vec![String::from("Publish"), String::from(".pdf"), String::from("Ready")],
                        ],
                    },
                },
                NoteBlock {
                    id: ws.alloc_id(),
                    title: String::from("Architecture Flow (Draw Here!)"),
                    x: 332,
                    y: 308,
                    w: 306,
                    h: 144,
                    kind: BlockKind::Sketch {
                        strokes: arch_strokes,
                    },
                },
            ],
        };

        let p_sync = NotePage {
            id: ws.alloc_id(),
            title: String::from("Weekly Sync — Dec 25"),
            created_at: String::from("2026-12-25 10:15"),
            updated_at: String::from("2026-12-25 11:00"),
            tags: vec![String::from("#meeting"), String::from("#todo")],
            blocks: vec![
                NoteBlock {
                    id: ws.alloc_id(),
                    title: String::from("Meeting Agenda"),
                    x: 16,
                    y: 16,
                    w: 310,
                    h: 136,
                    kind: BlockKind::Note {
                        body: String::from(
                            "1. Review wave v0.5 Studio apps polish\n2. Confirm cross-format interop checks (MD, HTML, PDF)\n3. Align bilingual Korean & English store catalog copy",
                        ),
                    },
                },
                NoteBlock {
                    id: ws.alloc_id(),
                    title: String::from("Action Items"),
                    x: 342,
                    y: 16,
                    w: 296,
                    h: 136,
                    kind: BlockKind::Checklist {
                        items: vec![
                            ChecklistItem::new("Export sample notebook.pdf", true),
                            ChecklistItem::new("Test Alt+F4 clean shutdown", true),
                            ChecklistItem::new("Ship catalog_rich/wave_v05 metadata", false),
                        ],
                    },
                },
                NoteBlock {
                    id: ws.alloc_id(),
                    title: String::from("Key Takeaway"),
                    x: 16,
                    y: 168,
                    w: 310,
                    h: 102,
                    kind: BlockKind::Sticky {
                        color: StickyColor::Mint,
                        body: String::from(
                            "Semantic UI nodes allow zero-coordinate AI automation across all notebooks and checklists.",
                        ),
                    },
                },
            ],
        };

        let p_sem = NotePage {
            id: ws.alloc_id(),
            title: String::from("Semantic UI Protocol"),
            created_at: String::from("2026-12-24 16:40"),
            updated_at: String::from("2026-12-25 08:20"),
            tags: vec![String::from("#spec"), String::from("#idea")],
            blocks: vec![
                NoteBlock {
                    id: ws.alloc_id(),
                    title: String::from("Zero-Coordinate Actions"),
                    x: 16,
                    y: 16,
                    w: 310,
                    h: 128,
                    kind: BlockKind::Note {
                        body: String::from(
                            "Every button, tab, notebook row, section tab, page item, and checklist checkbox publishes a deterministic node ID and rectangle via SemanticTree.",
                        ),
                    },
                },
                NoteBlock {
                    id: ws.alloc_id(),
                    title: String::from("Dispatch Snippet"),
                    x: 342,
                    y: 16,
                    w: 296,
                    h: 128,
                    kind: BlockKind::Code {
                        language: String::from("rust"),
                        code: String::from(
                            "let tree = semantic::build_semantic_tree(&state);\ntree.commit_if_changed(&mut client, &win, &mut hash);",
                        ),
                    },
                },
            ],
        };

        let sec_roadmap = NoteSection {
            id: ws.alloc_id(),
            name: String::from("Product Roadmap"),
            color: NotebookColor::Cobalt,
            pages: vec![p_launch, p_sync],
        };
        let sec_arch = NoteSection {
            id: ws.alloc_id(),
            name: String::from("Architecture Specs"),
            color: NotebookColor::Teal,
            pages: vec![p_sem],
        };
        let nb_work = Notebook {
            id: ws.alloc_id(),
            name: String::from("Work & Projects"),
            color: NotebookColor::Cobalt,
            sections: vec![sec_roadmap, sec_arch],
        };

        // --- Notebook 2: Study & Research ---
        let p_stack = NotePage {
            id: ws.alloc_id(),
            title: String::from("Bare-Metal Stack Safety"),
            created_at: String::from("2026-12-23 19:10"),
            updated_at: String::from("2026-12-24 21:05"),
            tags: vec![String::from("#spec"), String::from("#idea")],
            blocks: vec![
                NoteBlock {
                    id: ws.alloc_id(),
                    title: String::from("64 KiB User Stack Rules"),
                    x: 16,
                    y: 16,
                    w: 310,
                    h: 132,
                    kind: BlockKind::Note {
                        body: String::from(
                            "Always heap-allocate top-level app state with Box::new().\nAvoid large stack arrays and floating-point registers in freestanding x86_64-unknown-none binaries.",
                        ),
                    },
                },
                NoteBlock {
                    id: ws.alloc_id(),
                    title: String::from("Safe Allocation"),
                    x: 342,
                    y: 16,
                    w: 296,
                    h: 132,
                    kind: BlockKind::Code {
                        language: String::from("rust"),
                        code: String::from(
                            "let mut state = Box::new(NoteStudioState::new());\n// Keeps stack frame under 4 KiB!",
                        ),
                    },
                },
            ],
        };

        let p_local = NotePage {
            id: ws.alloc_id(),
            title: String::from("Local-First Software Notes"),
            created_at: String::from("2026-12-22 14:00"),
            updated_at: String::from("2026-12-22 15:45"),
            tags: vec![String::from("#idea")],
            blocks: vec![
                NoteBlock {
                    id: ws.alloc_id(),
                    title: String::from("Seven Ideals Summary"),
                    x: 16,
                    y: 16,
                    w: 310,
                    h: 120,
                    kind: BlockKind::Sticky {
                        color: StickyColor::Sky,
                        body: String::from(
                            "Fast local reads, offline durability, seamless human-readable export, and full user ownership of data files.",
                        ),
                    },
                },
                NoteBlock {
                    id: ws.alloc_id(),
                    title: String::from("Reading Checklist"),
                    x: 342,
                    y: 16,
                    w: 296,
                    h: 120,
                    kind: BlockKind::Checklist {
                        items: vec![
                            ChecklistItem::new("Ink & Switch Local-First paper", true),
                            ChecklistItem::new("CRDT vs snapshot undo tradeoffs", true),
                            ChecklistItem::new("Open file longevity review", false),
                        ],
                    },
                },
            ],
        };

        let sec_systems = NoteSection {
            id: ws.alloc_id(),
            name: String::from("Systems & OS"),
            color: NotebookColor::Violet,
            pages: vec![p_stack],
        };
        let sec_reading = NoteSection {
            id: ws.alloc_id(),
            name: String::from("Reading Notes"),
            color: NotebookColor::Emerald,
            pages: vec![p_local],
        };
        let nb_study = Notebook {
            id: ws.alloc_id(),
            name: String::from("Study & Research"),
            color: NotebookColor::Violet,
            sections: vec![sec_systems, sec_reading],
        };

        // --- Notebook 3: Personal ---
        let p_ideas = NotePage {
            id: ws.alloc_id(),
            title: String::from("Winter Makerspace Ideas"),
            created_at: String::from("2026-12-21 18:30"),
            updated_at: String::from("2026-12-24 20:10"),
            tags: vec![String::from("#idea"), String::from("#todo")],
            blocks: vec![
                NoteBlock {
                    id: ws.alloc_id(),
                    title: String::from("Weekend Inspiration"),
                    x: 16,
                    y: 16,
                    w: 300,
                    h: 112,
                    kind: BlockKind::Sticky {
                        color: StickyColor::Rose,
                        body: String::from(
                            "Build a minimalist e-ink desk clock and organize woodworking templates in NoteStudio Pro.",
                        ),
                    },
                },
                NoteBlock {
                    id: ws.alloc_id(),
                    title: String::from("Shopping List"),
                    x: 332,
                    y: 16,
                    w: 300,
                    h: 128,
                    kind: BlockKind::Checklist {
                        items: vec![
                            ChecklistItem::new("Walnut plywood sheets", true),
                            ChecklistItem::new("USB-C breakout boards", false),
                            ChecklistItem::new("Matte clear coat finish", false),
                        ],
                    },
                },
            ],
        };

        let p_packing = NotePage {
            id: ws.alloc_id(),
            title: String::from("Seoul Workshop Packing"),
            created_at: String::from("2026-12-20 08:45"),
            updated_at: String::from("2026-12-20 09:00"),
            tags: vec![String::from("#todo")],
            blocks: vec![
                NoteBlock {
                    id: ws.alloc_id(),
                    title: String::from("Essentials"),
                    x: 16,
                    y: 16,
                    w: 300,
                    h: 128,
                    kind: BlockKind::Checklist {
                        items: vec![
                            ChecklistItem::new("Laptop + USB-C PD charger", true),
                            ChecklistItem::new("USB flash drive with FreeModOS ISO", true),
                            ChecklistItem::new("Notebook & fine-tip pens", false),
                        ],
                    },
                },
                NoteBlock {
                    id: ws.alloc_id(),
                    title: String::from("Schedule"),
                    x: 332,
                    y: 16,
                    w: 300,
                    h: 128,
                    kind: BlockKind::Table {
                        rows: vec![
                            vec![String::from("Day"), String::from("Session")],
                            vec![String::from("Fri"), String::from("Kernel & UI Demo")],
                            vec![String::from("Sat"), String::from("App Store Sprint")],
                        ],
                    },
                },
            ],
        };

        let sec_journal = NoteSection {
            id: ws.alloc_id(),
            name: String::from("Daily Journal"),
            color: NotebookColor::Amber,
            pages: vec![p_ideas],
        };
        let sec_travel = NoteSection {
            id: ws.alloc_id(),
            name: String::from("Travel & Lists"),
            color: NotebookColor::Rose,
            pages: vec![p_packing],
        };
        let nb_personal = Notebook {
            id: ws.alloc_id(),
            name: String::from("Personal"),
            color: NotebookColor::Amber,
            sections: vec![sec_journal, sec_travel],
        };

        ws.notebooks = vec![nb_work, nb_study, nb_personal];
        ws
    }
}

/// ASCII case-insensitive substring check (`no_std` friendly, UTF-8 safe).
pub fn contains_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    let hb = haystack.as_bytes();
    let nb = needle_lower.as_bytes();
    if nb.len() > hb.len() {
        return false;
    }
    for i in 0..=(hb.len() - nb.len()) {
        let mut matched = true;
        for j in 0..nb.len() {
            if hb[i + j].to_ascii_lowercase() != nb[j].to_ascii_lowercase() {
                matched = false;
                break;
            }
        }
        if matched {
            return true;
        }
    }
    false
}

pub fn to_ascii_lower(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        out.push(ch.to_ascii_lowercase());
    }
    out
}

pub fn pop_utf8_char(s: &mut String) -> bool {
    s.pop().is_some()
}
