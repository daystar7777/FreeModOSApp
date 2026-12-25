//! Core domain models for CraftStudio Pro:
//! 1. Multi-stage Creative Prompt Pipelines + 6 curated offline recipes
//! 2. Software Blueprint Crafter (modules, formats, UI regions, semantic controls)
//! 3. BYOK Provider Profiles with strict zero-leak masking helpers

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

pub const MASK_LITERAL: &str = "••••";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreativeMedium {
    Photo,
    Vector,
    Video,
    ThreeD,
    Audio,
    Office,
}

impl CreativeMedium {
    pub const ALL: [CreativeMedium; 6] = [
        Self::Photo,
        Self::Vector,
        Self::Video,
        Self::ThreeD,
        Self::Audio,
        Self::Office,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Photo => "Photo",
            Self::Vector => "Vector",
            Self::Video => "Video",
            Self::ThreeD => "3D",
            Self::Audio => "Audio",
            Self::Office => "Office",
        }
    }

    pub const fn id_str(self) -> &'static str {
        match self {
            Self::Photo => "photo",
            Self::Vector => "vector",
            Self::Video => "video",
            Self::ThreeD => "3d",
            Self::Audio => "audio",
            Self::Office => "office",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s {
            "vector" => Self::Vector,
            "video" => Self::Video,
            "3d" => Self::ThreeD,
            "audio" => Self::Audio,
            "office" => Self::Office,
            _ => Self::Photo,
        }
    }

    pub const fn default_output(self) -> &'static str {
        match self {
            Self::Photo => "PNG 4K Studio Render",
            Self::Vector => "SVG Clean Layered Paths",
            Self::Video => "MP4 24fps Storyboard Reel",
            Self::ThreeD => "GLB + 4K PBR Texture Kit",
            Self::Audio => "WAV 48kHz Seamless Stem",
            Self::Office => "PPTX + PDF 1.4 Deck Brief",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipelineStage {
    PromptSpec,
    StyleNegative,
    TargetMedium,
    Parameters,
    OutputAsset,
}

impl PipelineStage {
    pub const ALL: [PipelineStage; 5] = [
        Self::PromptSpec,
        Self::StyleNegative,
        Self::TargetMedium,
        Self::Parameters,
        Self::OutputAsset,
    ];

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::PromptSpec => "1. Spec",
            Self::StyleNegative => "2. Style/Neg",
            Self::TargetMedium => "3. Medium",
            Self::Parameters => "4. Params",
            Self::OutputAsset => "5. Output",
        }
    }

    pub const fn full_label(self) -> &'static str {
        match self {
            Self::PromptSpec => "Stage 1: Prompt Spec",
            Self::StyleNegative => "Stage 2: Style / Negative",
            Self::TargetMedium => "Stage 3: Target Medium",
            Self::Parameters => "Stage 4: Parameters",
            Self::OutputAsset => "Stage 5: Output Asset",
        }
    }

    pub const fn hint(self) -> &'static str {
        match self {
            Self::PromptSpec => "Define core subject, framing & narrative intent",
            Self::StyleNegative => "Refine visual aesthetic, lighting & exclusions",
            Self::TargetMedium => "Select destination pipeline medium & renderer",
            Self::Parameters => "Tune aspect, seed, steps & CFG scale (tenths)",
            Self::OutputAsset => "Verify compiled prompt, tokens & export pack",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AspectRatio {
    Square1x1,
    Wide16x9,
    Classic4x3,
    Portrait9x16,
    Cinema21x9,
    PrintA4,
}

impl AspectRatio {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Square1x1 => "1:1",
            Self::Wide16x9 => "16:9",
            Self::Classic4x3 => "4:3",
            Self::Portrait9x16 => "9:16",
            Self::Cinema21x9 => "21:9",
            Self::PrintA4 => "A4",
        }
    }

    pub const fn dimensions_hint(self) -> &'static str {
        match self {
            Self::Square1x1 => "1024x1024",
            Self::Wide16x9 => "1920x1080",
            Self::Classic4x3 => "1600x1200",
            Self::Portrait9x16 => "1080x1920",
            Self::Cinema21x9 => "2560x1080",
            Self::PrintA4 => "2480x3508",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Square1x1 => Self::Wide16x9,
            Self::Wide16x9 => Self::Classic4x3,
            Self::Classic4x3 => Self::Portrait9x16,
            Self::Portrait9x16 => Self::Cinema21x9,
            Self::Cinema21x9 => Self::PrintA4,
            Self::PrintA4 => Self::Square1x1,
        }
    }

    pub fn from_label(s: &str) -> Self {
        match s {
            "16:9" => Self::Wide16x9,
            "4:3" => Self::Classic4x3,
            "9:16" => Self::Portrait9x16,
            "21:9" => Self::Cinema21x9,
            "A4" => Self::PrintA4,
            _ => Self::Square1x1,
        }
    }
}

pub const OUTPUT_PRESETS: [&str; 6] = [
    "PNG 4K Studio Render",
    "SVG Clean Layered Paths",
    "MP4 24fps Storyboard Reel",
    "GLB + 4K PBR Texture Kit",
    "WAV 48kHz Seamless Stem",
    "PPTX + PDF 1.4 Deck Brief",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreativePipeline {
    pub title: String,
    pub recipe_tag: String,
    pub prompt_spec: String,
    pub style_modifiers: String,
    pub negative_prompt: String,
    pub medium: CreativeMedium,
    pub aspect: AspectRatio,
    pub seed: u64,
    pub steps: u16,
    /// Classifier-Free Guidance scale in integer tenths (e.g. `75` = `7.5`). Zero floats!
    pub cfg_tenths: u16,
    pub output_asset: String,
}

impl CreativePipeline {
    pub fn cfg_display(&self) -> String {
        format!("{}.{}", self.cfg_tenths / 10, self.cfg_tenths % 10)
    }

    pub fn blank() -> Self {
        Self {
            title: String::from("Untitled Creative Pipeline"),
            recipe_tag: String::from("Custom"),
            prompt_spec: String::from(
                "Describe your subject, focal composition, materials, and narrative action",
            ),
            style_modifiers: String::from("clean studio lighting, crisp detail, balanced contrast"),
            negative_prompt: String::from("blurry, low resolution, watermark, text artifacts"),
            medium: CreativeMedium::Photo,
            aspect: AspectRatio::Wide16x9,
            seed: 420_108,
            steps: 28,
            cfg_tenths: 70,
            output_asset: String::from(CreativeMedium::Photo.default_output()),
        }
    }
}

pub struct CuratedRecipe {
    pub name: &'static str,
    pub badge: &'static str,
    pub medium: CreativeMedium,
    pub aspect: AspectRatio,
    pub seed: u64,
    pub steps: u16,
    pub cfg_tenths: u16,
    pub prompt_spec: &'static str,
    pub style_modifiers: &'static str,
    pub negative_prompt: &'static str,
    pub output_asset: &'static str,
}

pub const CURATED_RECIPES: [CuratedRecipe; 6] = [
    CuratedRecipe {
        name: "Product Render",
        badge: "Photo",
        medium: CreativeMedium::Photo,
        aspect: AspectRatio::Wide16x9,
        seed: 804_219,
        steps: 36,
        cfg_tenths: 75,
        prompt_spec: "Anodized brushed aluminum modular desktop synth perched on dark basalt slab, subtle amber OLED readout, 85mm macro hero shot",
        style_modifiers: "softbox rim lighting, physically accurate micro-scratches, shallow depth of field, studio editorial grade",
        negative_prompt: "plastic glare, harsh clipped highlights, watermark, cluttered background, crooked geometry",
        output_asset: "PNG 4K Studio Render",
    },
    CuratedRecipe {
        name: "Isometric Icon",
        badge: "Vector",
        medium: CreativeMedium::Vector,
        aspect: AspectRatio::Square1x1,
        seed: 129_440,
        steps: 24,
        cfg_tenths: 80,
        prompt_spec: "Isometric glassmorphic desktop workstation cube with glowing blueprint layers and crystalline nodes on dark slate",
        style_modifiers: "precision geometric vector curves, crisp 2px highlights, teal and cobalt gradients, balanced negative space",
        negative_prompt: "photographic noise, messy strokes, raster jagged edges, typography, drop-shadow mud",
        output_asset: "SVG Clean Layered Paths",
    },
    CuratedRecipe {
        name: "Cinematic Storyboard",
        badge: "Video",
        medium: CreativeMedium::Video,
        aspect: AspectRatio::Cinema21x9,
        seed: 551_902,
        steps: 32,
        cfg_tenths: 65,
        prompt_spec: "Six-beat anamorphic opening sequence: rain-slicked harbor workshop at dawn, slow dolly-in toward glowing schematic table",
        style_modifiers: "anamorphic 35mm film grain, cool cyan shadows with tungsten key light, clear camera motion arrows and shot notes",
        negative_prompt: "jump cuts, inconsistent character wardrobe, flat overhead lighting, warped horizon",
        output_asset: "MP4 24fps Storyboard Reel",
    },
    CuratedRecipe {
        name: "Seamless PBR Texture",
        badge: "3D",
        medium: CreativeMedium::ThreeD,
        aspect: AspectRatio::Square1x1,
        seed: 334_778,
        steps: 40,
        cfg_tenths: 85,
        prompt_spec: "Orthographic tileable weathered terracotta acoustic wall tiles with fine mineral grain and recessed mortar seams",
        style_modifiers: "neutral flat albedo lighting, matched roughness and normal height detail, seamless wrap across all 4 borders",
        negative_prompt: "perspective tilt, directional cast shadows, specular bake-in, visible seam lines",
        output_asset: "GLB + 4K PBR Texture Kit",
    },
    CuratedRecipe {
        name: "Synth Loop Brief",
        badge: "Audio",
        medium: CreativeMedium::Audio,
        aspect: AspectRatio::Wide16x9,
        seed: 912_048,
        steps: 20,
        cfg_tenths: 60,
        prompt_spec: "8-bar 118 BPM warm analog arpeggio loop in D Dorian: pulsing Juno bass, crisp rimshot groove, airy tape-delay pad",
        style_modifiers: "clean headroom -6dBFS, phase-aligned bar boundaries, dry/wet stem separation, zero click loop point",
        negative_prompt: "clipping distortion, harsh sibilance, tempo drift, muddy sub-bass below 35Hz",
        output_asset: "WAV 48kHz Seamless Stem",
    },
    CuratedRecipe {
        name: "Executive Deck Outline",
        badge: "Office",
        medium: CreativeMedium::Office,
        aspect: AspectRatio::PrintA4,
        seed: 670_315,
        steps: 16,
        cfg_tenths: 55,
        prompt_spec: "10-slide Q3 Product Architecture & Local-First AI Strategy deck: problem framing, security architecture, milestones, KPI table",
        style_modifiers: "concise McKinsey-style action titles, scannable 3-bullet grids, high-contrast navy/cyan visual hierarchy",
        negative_prompt: "dense wall-of-text paragraphs, clip-art clutter, vague buzzwords, unverified metrics",
        output_asset: "PPTX + PDF 1.4 Deck Brief",
    },
];

impl CreativePipeline {
    pub fn from_recipe(idx: usize) -> Self {
        let r = &CURATED_RECIPES[idx.min(CURATED_RECIPES.len() - 1)];
        Self {
            title: String::from(r.name),
            recipe_tag: String::from(r.badge),
            prompt_spec: String::from(r.prompt_spec),
            style_modifiers: String::from(r.style_modifiers),
            negative_prompt: String::from(r.negative_prompt),
            medium: r.medium,
            aspect: r.aspect,
            seed: r.seed,
            steps: r.steps,
            cfg_tenths: r.cfg_tenths,
            output_asset: String::from(r.output_asset),
        }
    }
}

// ---------------------------------------------------------------------------
// Tab 2: Software Blueprint Crafter ("Craft Anything" style)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlueprintSubView {
    Overview,
    Markdown,
    CargoToml,
    SemanticRs,
}

impl BlueprintSubView {
    pub const ALL: [BlueprintSubView; 4] = [
        Self::Overview,
        Self::Markdown,
        Self::CargoToml,
        Self::SemanticRs,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Markdown => "Blueprint.md",
            Self::CargoToml => "Cargo.toml",
            Self::SemanticRs => "semantic.rs",
        }
    }
}

pub const BLUEPRINT_FORMATS: [&str; 5] = [
    "JSON + Markdown + PDF 1.4",
    "PNG + SVG + PDF 1.4",
    "OOXML (.docx/.xlsx) + PDF",
    "WAV + MIDI + Project JSON",
    "CSV + SQLite + Diff Patch",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppCapabilities {
    pub home_files: bool,
    pub network: bool,
    pub audio: bool,
    pub clipboard: bool,
}

impl AppCapabilities {
    pub fn caps_list(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.home_files {
            out.push("home-files");
        }
        if self.network {
            out.push("network");
        }
        if self.audio {
            out.push("audio");
        }
        if self.clipboard {
            out.push("clipboard");
        }
        if out.is_empty() {
            out.push("home-files");
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlueprintModule {
    pub file: String,
    pub responsibility: String,
    pub stack_budget: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticControlSpec {
    pub node_id: u32,
    pub role: String,
    pub label: String,
    pub actions: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoftwareBlueprint {
    pub preset_idx: usize,
    pub app_name: String,
    pub crate_id: String,
    pub summary: String,
    pub inspect_path: String,
    pub primary_format_idx: usize,
    pub caps: AppCapabilities,
    pub discovered_entries: Vec<String>,
    pub modules: Vec<BlueprintModule>,
    pub data_formats: Vec<String>,
    pub ui_regions: Vec<String>,
    pub semantic_controls: Vec<SemanticControlSpec>,
}

impl SoftwareBlueprint {
    pub fn primary_format(&self) -> &'static str {
        BLUEPRINT_FORMATS[self.primary_format_idx % BLUEPRINT_FORMATS.len()]
    }

    pub fn from_preset(idx: usize) -> Self {
        match idx {
            0 => Self {
                preset_idx: 0,
                app_name: String::from("CanvasForge Studio"),
                crate_id: String::from("canvasforge"),
                summary: String::from(
                    "Native uitk raster/vector creative studio with studio-io PNG, SVG, and PDF 1.4 export",
                ),
                inspect_path: String::from("/home"),
                primary_format_idx: 1,
                caps: AppCapabilities {
                    home_files: true,
                    network: false,
                    audio: false,
                    clipboard: true,
                },
                discovered_entries: Vec::new(),
                modules: vec![
                    BlueprintModule {
                        file: String::from("src/main.rs"),
                        responsibility: String::from("no_std entry, Box<AppState> 64 KiB stack guard, GuiClient loop, Alt+F4"),
                        stack_budget: String::from("< 3 KiB"),
                    },
                    BlueprintModule {
                        file: String::from("src/model.rs"),
                        responsibility: String::from("Layer stack, vector paths, integer RGB buffers, undo ring"),
                        stack_budget: String::from("Heap Vec"),
                    },
                    BlueprintModule {
                        file: String::from("src/engine.rs"),
                        responsibility: String::from("Pure hit-testing, tool state machine, zero-float canvas ops"),
                        stack_budget: String::from("< 2 KiB"),
                    },
                    BlueprintModule {
                        file: String::from("src/export.rs"),
                        responsibility: String::from("studio-io PNG/SVG/PDF 1.4 serialization & NativeFs I/O"),
                        stack_budget: String::from("Heap Buf"),
                    },
                    BlueprintModule {
                        file: String::from("src/semantic.rs"),
                        responsibility: String::from("app-semantic tree (40+ nodes) & fmos-bus OP_SEMANTIC_ACT router"),
                        stack_budget: String::from("< 2 KiB"),
                    },
                    BlueprintModule {
                        file: String::from("src/ui.rs"),
                        responsibility: String::from("860x580 dark-glass uitk renderer (toolbar, layers, canvas, status)"),
                        stack_budget: String::from("< 3 KiB"),
                    },
                ],
                data_formats: vec![
                    String::from("PNG (RGBA8 via studio-io deflate)"),
                    String::from("SVG 1.1 clean vector XML"),
                    String::from("PDF 1.4 print-ready vector + raster sheet"),
                ],
                ui_regions: vec![
                    String::from("Top Ribbon (y=30..68): File, Export, Undo/Redo, Zoom"),
                    String::from("Left Tool Rail (x=1..220): Brushes, Shapes, Layer List"),
                    String::from("Central Canvas Viewport (x=221..859): Live Compositor"),
                    String::from("Bottom Status Bar (y=552..579): Coordinates, Color, File Path"),
                ],
                semantic_controls: default_semantic_controls("CanvasForge", false),
            },
            1 => Self {
                preset_idx: 1,
                app_name: String::from("PromptPilot AI"),
                crate_id: String::from("promptpilot"),
                summary: String::from(
                    "Local-first AI prompt workflow orchestrator with zero-leak BYOK masking & JSON packs",
                ),
                inspect_path: String::from("/home"),
                primary_format_idx: 0,
                caps: AppCapabilities {
                    home_files: true,
                    network: false,
                    audio: false,
                    clipboard: true,
                },
                discovered_entries: Vec::new(),
                modules: vec![
                    BlueprintModule {
                        file: String::from("src/main.rs"),
                        responsibility: String::from("Bare-metal uitk event loop, boxed state, clean Alt+F4 shutdown"),
                        stack_budget: String::from("< 3 KiB"),
                    },
                    BlueprintModule {
                        file: String::from("src/model.rs"),
                        responsibility: String::from("Pipeline stages, curated recipes, BYOK profiles with mask policy"),
                        stack_budget: String::from("Heap Vec"),
                    },
                    BlueprintModule {
                        file: String::from("src/json.rs"),
                        responsibility: String::from("no_std zero-float JSON parser & pretty serializer"),
                        stack_budget: String::from("< 2 KiB"),
                    },
                    BlueprintModule {
                        file: String::from("src/formats.rs"),
                        responsibility: String::from("Prompt compiler, token estimator, .craft.json & PDF 1.4 export"),
                        stack_budget: String::from("Heap Buf"),
                    },
                    BlueprintModule {
                        file: String::from("src/semantic.rs"),
                        responsibility: String::from("Zero-leak Role::Password + ST_SECRET tree & fmos-bus act handler"),
                        stack_budget: String::from("< 2 KiB"),
                    },
                    BlueprintModule {
                        file: String::from("src/ui.rs"),
                        responsibility: String::from("3-tab dark-glass studio with masked vector bullet API key box"),
                        stack_budget: String::from("< 3 KiB"),
                    },
                ],
                data_formats: vec![
                    String::from("Pipeline Pack JSON (.craft.json, redacted secrets)"),
                    String::from("Markdown Architecture Spec (.md)"),
                    String::from("Spec Sheet PDF 1.4 (.pdf via studio-io)"),
                ],
                ui_regions: vec![
                    String::from("Top Navigation Bar (y=30..68): 3 Studio Tabs + Export Actions"),
                    String::from("Left Catalog Sidebar (x=1..224): Recipes, Blueprints & Profiles"),
                    String::from("Workspace Stage Panel (x=225..859): Pipeline Form & Preview"),
                    String::from("Bottom Status Strip (y=552..579): Status & Zero-Leak Indicator"),
                ],
                semantic_controls: default_semantic_controls("PromptPilot", true),
            },
            2 => Self {
                preset_idx: 2,
                app_name: String::from("DataLens Utility"),
                crate_id: String::from("datalens"),
                summary: String::from(
                    "Dual-pane filesystem, CSV/tabular inspector, and structured diff workbench",
                ),
                inspect_path: String::from("/home"),
                primary_format_idx: 4,
                caps: AppCapabilities {
                    home_files: true,
                    network: false,
                    audio: false,
                    clipboard: true,
                },
                discovered_entries: Vec::new(),
                modules: vec![
                    BlueprintModule {
                        file: String::from("src/main.rs"),
                        responsibility: String::from("Entry loop, NativeFs mount, keyboard navigation, Alt+F4 exit"),
                        stack_budget: String::from("< 3 KiB"),
                    },
                    BlueprintModule {
                        file: String::from("src/engine.rs"),
                        responsibility: String::from("Directory scanner, filter/sort index, CSV & diff parser"),
                        stack_budget: String::from("Heap Vec"),
                    },
                    BlueprintModule {
                        file: String::from("src/export.rs"),
                        responsibility: String::from("CSV/JSON report writer & PDF 1.4 summary sheet"),
                        stack_budget: String::from("Heap Buf"),
                    },
                    BlueprintModule {
                        file: String::from("src/semantic.rs"),
                        responsibility: String::from("Dual-pane list items, filter textbox, action buttons"),
                        stack_budget: String::from("< 2 KiB"),
                    },
                    BlueprintModule {
                        file: String::from("src/ui.rs"),
                        responsibility: String::from("High-contrast table & split pane uitk renderer"),
                        stack_budget: String::from("< 3 KiB"),
                    },
                ],
                data_formats: vec![
                    String::from("RFC 4180 CSV & TSV tables"),
                    String::from("Unified Diff (.patch) & JSON summary"),
                    String::from("PDF 1.4 audit table export"),
                ],
                ui_regions: vec![
                    String::from("Top Command Strip: Path, Refresh, Compare, Export"),
                    String::from("Left Directory Tree: /home folders & metadata"),
                    String::from("Right Inspector Table: Rows, Columns, Filter Bar"),
                    String::from("Bottom Status Bar: Entry count, selection bytes"),
                ],
                semantic_controls: default_semantic_controls("DataLens", false),
            },
            _ => Self {
                preset_idx: 3,
                app_name: String::from("VaultNotes Studio"),
                crate_id: String::from("vaultnotes"),
                summary: String::from(
                    "Offline Markdown knowledge graph, outline navigator, and A4 PDF publisher",
                ),
                inspect_path: String::from("/home"),
                primary_format_idx: 2,
                caps: AppCapabilities {
                    home_files: true,
                    network: false,
                    audio: false,
                    clipboard: true,
                },
                discovered_entries: Vec::new(),
                modules: vec![
                    BlueprintModule {
                        file: String::from("src/main.rs"),
                        responsibility: String::from("uitk event loop, clipboard integration, /home/.appdata sync"),
                        stack_budget: String::from("< 3 KiB"),
                    },
                    BlueprintModule {
                        file: String::from("src/model.rs"),
                        responsibility: String::from("Markdown AST, wiki links, backlinks index, tag filter"),
                        stack_budget: String::from("Heap Vec"),
                    },
                    BlueprintModule {
                        file: String::from("src/engine.rs"),
                        responsibility: String::from("Full-text search, cursor editing, undo history"),
                        stack_budget: String::from("< 2 KiB"),
                    },
                    BlueprintModule {
                        file: String::from("src/export.rs"),
                        responsibility: String::from("Clean .md persistence & A4 PDF 1.4 typesetter"),
                        stack_budget: String::from("Heap Buf"),
                    },
                    BlueprintModule {
                        file: String::from("src/semantic.rs"),
                        responsibility: String::from("Outline tabs, editor document node, search & export actions"),
                        stack_budget: String::from("< 2 KiB"),
                    },
                    BlueprintModule {
                        file: String::from("src/ui.rs"),
                        responsibility: String::from("Split Markdown editor & live preview uitk canvas"),
                        stack_budget: String::from("< 3 KiB"),
                    },
                ],
                data_formats: vec![
                    String::from("CommonMark Markdown (.md)"),
                    String::from("Knowledge Index JSON (.json)"),
                    String::from("A4 Typeset PDF 1.4 (.pdf)"),
                ],
                ui_regions: vec![
                    String::from("Top Formatting Bar: New, Save, Search, Export PDF"),
                    String::from("Left Note Index: Folder tree, Tags, Backlinks"),
                    String::from("Main Editor & Preview: Markdown input + Heading outline"),
                    String::from("Bottom Status Bar: Word count, Link count, Save state"),
                ],
                semantic_controls: default_semantic_controls("VaultNotes", false),
            },
        }
    }
}

pub const BLUEPRINT_PRESET_NAMES: [(&str, &str); 4] = [
    ("Studio Media App", "Canvas + studio-io"),
    ("AI Workflow Tool", "BYOK + Zero-Leak"),
    ("Data & File Utility", "Dual-Pane + CSV"),
    ("Offline Knowledge Base", "Markdown + PDF"),
];

pub fn default_semantic_controls(prefix: &str, with_secret: bool) -> Vec<SemanticControlSpec> {
    let mut list = vec![
        SemanticControlSpec {
            node_id: 10,
            role: String::from("Tab"),
            label: format!("{prefix} Workspace Tab"),
            actions: String::from("Invoke | Select | Focus"),
        },
        SemanticControlSpec {
            node_id: 11,
            role: String::from("Tab"),
            label: format!("{prefix} Inspector Tab"),
            actions: String::from("Invoke | Select | Focus"),
        },
        SemanticControlSpec {
            node_id: 20,
            role: String::from("Button"),
            label: String::from("Save Project"),
            actions: String::from("Invoke"),
        },
        SemanticControlSpec {
            node_id: 21,
            role: String::from("Button"),
            label: String::from("Export PDF 1.4"),
            actions: String::from("Invoke"),
        },
        SemanticControlSpec {
            node_id: 30,
            role: String::from("Textbox"),
            label: String::from("Project Title"),
            actions: String::from("Focus | SetValue"),
        },
        SemanticControlSpec {
            node_id: 40,
            role: String::from("Document"),
            label: String::from("Primary Output Preview"),
            actions: String::from("Focus"),
        },
    ];
    if with_secret {
        list.push(SemanticControlSpec {
            node_id: 50,
            role: String::from("Password (ST_SECRET)"),
            label: String::from("API Key (Always Masked)"),
            actions: String::from("Focus | SetValue (value ALWAYS empty)"),
        });
    }
    list.push(SemanticControlSpec {
        node_id: 90,
        role: String::from("Label"),
        label: String::from("Status Readout"),
        actions: String::from("ReadOnly"),
    });
    list
}

// ---------------------------------------------------------------------------
// Tab 3: BYOK Provider Profiles (Zero-Leak Security)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ByokKind {
    OpenAi,
    Gemini,
    Anthropic,
    LocalOllama,
}

impl ByokKind {
    pub const ALL: [ByokKind; 4] = [
        Self::OpenAi,
        Self::Gemini,
        Self::Anthropic,
        Self::LocalOllama,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::OpenAi => 0,
            Self::Gemini => 1,
            Self::Anthropic => 2,
            Self::LocalOllama => 3,
        }
    }

    pub const fn id_str(self) -> &'static str {
        match self {
            Self::OpenAi => "openai",
            Self::Gemini => "gemini",
            Self::Anthropic => "anthropic",
            Self::LocalOllama => "local_ollama",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::OpenAi => "OpenAI-Compatible",
            Self::Gemini => "Google Gemini",
            Self::Anthropic => "Anthropic Claude",
            Self::LocalOllama => "Local Ollama / vLLM",
        }
    }

    pub const fn short_name(self) -> &'static str {
        match self {
            Self::OpenAi => "OpenAI",
            Self::Gemini => "Gemini",
            Self::Anthropic => "Anthropic",
            Self::LocalOllama => "Ollama/vLLM",
        }
    }

    pub const fn auth_header_name(self) -> &'static str {
        match self {
            Self::OpenAi => "Authorization",
            Self::Gemini => "x-goog-api-key",
            Self::Anthropic => "x-api-key",
            Self::LocalOllama => "Authorization",
        }
    }

    pub const fn auth_scheme_prefix(self) -> &'static str {
        match self {
            Self::OpenAi | Self::LocalOllama => "Bearer ",
            Self::Gemini | Self::Anthropic => "",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ByokProfile {
    pub kind: ByokKind,
    pub endpoint_url: String,
    pub model: String,
    /// Sensitive user API key held in local memory.
    /// SECURITY INVARIANT: NEVER printed in plaintext in UI, semantic tree, status bar, or exports!
    pub api_key: String,
    pub timeout_secs: u16,
    pub max_tokens: u16,
    pub verify_tls: bool,
    pub include_meta_in_pack: bool,
}

impl ByokProfile {
    pub fn default_for(kind: ByokKind) -> Self {
        match kind {
            ByokKind::OpenAi => Self {
                kind,
                endpoint_url: String::from("https://api.openai.com/v1/chat/completions"),
                model: String::from("gpt-4.1-mini"),
                api_key: String::new(),
                timeout_secs: 30,
                max_tokens: 2048,
                verify_tls: true,
                include_meta_in_pack: true,
            },
            ByokKind::Gemini => Self {
                kind,
                endpoint_url: String::from(
                    "https://generativelanguage.googleapis.com/v1beta/models",
                ),
                model: String::from("gemini-2.5-flash"),
                api_key: String::new(),
                timeout_secs: 30,
                max_tokens: 4096,
                verify_tls: true,
                include_meta_in_pack: true,
            },
            ByokKind::Anthropic => Self {
                kind,
                endpoint_url: String::from("https://api.anthropic.com/v1/messages"),
                model: String::from("claude-sonnet-4"),
                api_key: String::new(),
                timeout_secs: 45,
                max_tokens: 4096,
                verify_tls: true,
                include_meta_in_pack: true,
            },
            ByokKind::LocalOllama => Self {
                kind,
                endpoint_url: String::from("http://127.0.0.1:11434/v1/chat/completions"),
                model: String::from("qwen2.5-coder:7b"),
                api_key: String::new(),
                timeout_secs: 60,
                max_tokens: 2048,
                verify_tls: false,
                include_meta_in_pack: true,
            },
        }
    }

    pub fn has_api_key(&self) -> bool {
        !self.api_key.trim().is_empty()
    }

    /// Strict zero-leak status string — NEVER reveals any character of `api_key`!
    pub fn key_status_label(&self) -> &'static str {
        if self.has_api_key() {
            "Key Configured (••••)"
        } else {
            "No Key Set (Offline)"
        }
    }

    /// Redacted Authorization header preview — ALWAYS masked with `••••`.
    pub fn redacted_auth_header(&self) -> String {
        let name = self.kind.auth_header_name();
        let prefix = self.kind.auth_scheme_prefix();
        if self.has_api_key() {
            format!("{name}: {prefix}{MASK_LITERAL}")
        } else {
            format!("{name}: (none — offline/local)")
        }
    }

    pub fn clear_key_secure(&mut self) {
        // Overwrite buffer before clearing so secret bytes do not linger on heap.
        unsafe {
            let bytes = self.api_key.as_bytes_mut();
            for b in bytes.iter_mut() {
                core::ptr::write_volatile(b, 0);
            }
        }
        self.api_key.clear();
    }
}
