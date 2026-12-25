//! OS-native Semantic UI tree builder and direct `OP_SEMANTIC_ACT` router for SpritePad.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use app_semantic::{
    Role, SemanticAction, SemanticOutcome, SemanticTree, ST_ENABLED, ST_INTERACTIVE, ST_SELECTED,
    ST_VISIBLE,
};

use crate::engine::{SpriteEngine, Tool};
use crate::layout::{self, MAX_FRAMES};
use crate::presets::{PaletteKind, PresetKind};

// Stable, readable semantic node IDs (<= 96 nodes total)
// 10..29: Presets, canvas size tabs, palette tabs
pub const NODE_PRESET_KNIGHT: u32 = 10;
pub const NODE_PRESET_SLIME: u32 = 11;
pub const NODE_PRESET_SHIP: u32 = 12;
pub const NODE_SIZE_16: u32 = 13;
pub const NODE_SIZE_24: u32 = 14;
pub const NODE_PALETTE_STUDIO: u32 = 15;
pub const NODE_PALETTE_PICO: u32 = 16;
pub const NODE_PALETTE_PASTEL: u32 = 17;

// 30..39: Toolbar action buttons
pub const NODE_UNDO: u32 = 30;
pub const NODE_REDO: u32 = 31;
pub const NODE_FLIP: u32 = 32;
pub const NODE_CLEAR: u32 = 33;
pub const NODE_SAVE: u32 = 34;
pub const NODE_LOAD: u32 = 35;
pub const NODE_EXP_BMP: u32 = 36;
pub const NODE_EXP_PPM: u32 = 37;

// 40..61: Tools, options checkboxes, zoom, playback, color swap, timeline actions
pub const NODE_TOOL_BASE: u32 = 40; // 40..=45 (6 tools)
pub const NODE_OPT_MIRROR: u32 = 46;
pub const NODE_OPT_ONION: u32 = 47;
pub const NODE_OPT_GRID: u32 = 48;
pub const NODE_ZOOM_OUT: u32 = 49;
pub const NODE_ZOOM_IN: u32 = 50;
pub const NODE_PLAY_TOGGLE: u32 = 51;
pub const NODE_FPS_DOWN: u32 = 52;
pub const NODE_FPS_UP: u32 = 53;
pub const NODE_PREV_FRAME: u32 = 54;
pub const NODE_NEXT_FRAME: u32 = 55;
pub const NODE_SWAP_COLORS: u32 = 56;
pub const NODE_FRAME_ADD: u32 = 57;
pub const NODE_FRAME_DUP: u32 = 58;
pub const NODE_FRAME_DEL: u32 = 59;
pub const NODE_FRAME_LEFT: u32 = 60;
pub const NODE_FRAME_RIGHT: u32 = 61;

// 65..69: Textbox & interactive canvas document
pub const NODE_HEX_INPUT: u32 = 65;
pub const NODE_CANVAS: u32 = 66;

// 80..103: 24 palette swatches
pub const NODE_SWATCH_BASE: u32 = 80; // 80..=103

// 110..118: Timeline frame cards (up to 8) + next empty add slot
pub const NODE_FRAME_BASE: u32 = 110; // 110..=117
pub const NODE_FRAME_ADD_SLOT: u32 = 118;

// 120..129: Status & readable studio diagnostics
pub const NODE_STATUS: u32 = 120;
pub const NODE_PROJECT_INFO: u32 = 121;
pub const NODE_ZOOM_READOUT: u32 = 122;
pub const NODE_FPS_READOUT: u32 = 123;
pub const NODE_LIVE_PREVIEW: u32 = 124;
pub const NODE_ACTIVE_COLORS: u32 = 125;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusZone {
    Canvas,
    Tools,
    HexInput,
    Palette,
    Timeline,
}

impl FocusZone {
    pub const fn next(self) -> Self {
        match self {
            Self::Canvas => Self::Tools,
            Self::Tools => Self::HexInput,
            Self::HexInput => Self::Palette,
            Self::Palette => Self::Timeline,
            Self::Timeline => Self::Canvas,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::Canvas => Self::Timeline,
            Self::Tools => Self::Canvas,
            Self::HexInput => Self::Tools,
            Self::Palette => Self::HexInput,
            Self::Timeline => Self::Palette,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Canvas => "Canvas",
            Self::Tools => "Tools",
            Self::HexInput => "FG Color Hex",
            Self::Palette => "Palette",
            Self::Timeline => "Timeline",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingIo {
    SaveProject,
    LoadProject,
    ExportBmp,
    ExportPpm,
}

#[derive(Debug, Clone)]
pub struct UiState {
    pub focus: FocusZone,
    pub hex_draft: String,
    pub palette_cursor: usize,
    pub pending_io: Option<PendingIo>,
    pub anim_clock_dirty: bool,
}

impl UiState {
    pub fn new(engine: &SpriteEngine) -> Self {
        let mut st = Self {
            focus: FocusZone::Canvas,
            hex_draft: engine.fg_hex_string(),
            palette_cursor: 0,
            pending_io: None,
            anim_clock_dirty: false,
        };
        st.sync_palette_cursor(engine);
        st
    }

    pub fn sync_hex_from_engine(&mut self, engine: &SpriteEngine) {
        self.hex_draft = engine.fg_hex_string();
    }

    pub fn sync_palette_cursor(&mut self, engine: &SpriteEngine) {
        let colors = engine.palette_colors();
        if let Some(idx) = colors.iter().position(|&c| c == engine.fg_color) {
            self.palette_cursor = idx;
        }
    }

    pub fn begin_hex_edit(&mut self, engine: &mut SpriteEngine) {
        self.focus = FocusZone::HexInput;
        self.hex_draft = engine.fg_hex_string();
        engine.status = String::from("Editing FG Hex color (type #RRGGBB, Enter to apply, Esc to cancel)");
    }

    pub fn cancel_hex_edit(&mut self, engine: &mut SpriteEngine) {
        self.hex_draft = engine.fg_hex_string();
        self.focus = FocusZone::Canvas;
        engine.status = format!("Cancelled hex edit (kept {})", self.hex_draft);
    }

    pub fn commit_hex_edit(&mut self, engine: &mut SpriteEngine, return_to_canvas: bool) -> bool {
        let draft = self.hex_draft.clone();
        let ok = engine.set_fg_hex(&draft);
        if ok {
            self.sync_hex_from_engine(engine);
            self.sync_palette_cursor(engine);
            if return_to_canvas {
                self.focus = FocusZone::Canvas;
            }
        }
        ok
    }

    pub fn leave_hex_if_focused(&mut self, engine: &mut SpriteEngine) {
        if self.focus == FocusZone::HexInput {
            let draft = self.hex_draft.clone();
            if engine.set_fg_hex(&draft) {
                self.sync_palette_cursor(engine);
            }
            self.sync_hex_from_engine(engine);
        }
    }
}

/// Builds the complete OS-native semantic tree directly from exact painted layout rects.
pub fn build_semantic_tree(engine: &SpriteEngine, ui: &UiState) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Presets, Canvas Sizes & Palette Tabs (10..17)
    tree.tab(
        NODE_PRESET_KNIGHT,
        layout::BTN_PRESET_KNIGHT,
        "Preset: Knight",
        engine.active_preset == Some(PresetKind::Knight),
        false,
    );
    tree.tab(
        NODE_PRESET_SLIME,
        layout::BTN_PRESET_SLIME,
        "Preset: Slime",
        engine.active_preset == Some(PresetKind::Slime),
        false,
    );
    tree.tab(
        NODE_PRESET_SHIP,
        layout::BTN_PRESET_SHIP,
        "Preset: Ship",
        engine.active_preset == Some(PresetKind::Ship),
        false,
    );
    tree.tab(
        NODE_SIZE_16,
        layout::BTN_SIZE_16,
        "Canvas 16x16",
        engine.width == 16,
        false,
    );
    tree.tab(
        NODE_SIZE_24,
        layout::BTN_SIZE_24,
        "Canvas 24x24",
        engine.width == 24,
        false,
    );
    for (i, &kind) in PaletteKind::ALL.iter().enumerate() {
        let label = match kind {
            PaletteKind::Studio => "Palette: Studio",
            PaletteKind::Pico => "Palette: PICO",
            PaletteKind::Pastel => "Palette: Pastel",
        };
        tree.tab(
            NODE_PALETTE_STUDIO + i as u32,
            layout::palette_tab_rect(i),
            label,
            engine.palette_kind == kind,
            false,
        );
    }

    // 2. Toolbar Action Buttons (30..37)
    tree.button(NODE_UNDO, layout::BTN_UNDO, "Undo", engine.can_undo(), false);
    tree.button(NODE_REDO, layout::BTN_REDO, "Redo", engine.can_redo(), false);
    tree.button(NODE_FLIP, layout::BTN_FLIP, "Flip Horizontal", true, false);
    tree.button(NODE_CLEAR, layout::BTN_CLEAR, "Clear Frame", true, false);
    tree.button(NODE_SAVE, layout::BTN_SAVE, "Save Project", true, false);
    tree.button(NODE_LOAD, layout::BTN_LOAD, "Load Project", true, false);
    tree.button(NODE_EXP_BMP, layout::BTN_EXP_BMP, "Export BMP", true, false);
    tree.button(NODE_EXP_PPM, layout::BTN_EXP_PPM, "Export PPM", true, false);

    // 3. Tools & Options (40..50)
    for (i, &tool) in Tool::ALL.iter().enumerate() {
        let label = match tool {
            Tool::Pencil => "Tool: Pencil",
            Tool::Eraser => "Tool: Eraser",
            Tool::Bucket => "Tool: Bucket",
            Tool::Eyedropper => "Tool: Eyedropper",
            Tool::Line => "Tool: Line",
            Tool::Rect => "Tool: Rect",
        };
        tree.button(
            NODE_TOOL_BASE + i as u32,
            layout::tool_btn_rect(i),
            label,
            true,
            engine.tool == tool,
        );
    }
    tree.checkbox(NODE_OPT_MIRROR, layout::BTN_OPT_MIRROR, "Mirror X", engine.mirror_x, true);
    tree.checkbox(NODE_OPT_ONION, layout::BTN_OPT_ONION, "Onion Skin", engine.onion_skin, true);
    tree.checkbox(NODE_OPT_GRID, layout::BTN_OPT_GRID, "Pixel Grid", engine.show_grid, true);
    tree.button(NODE_ZOOM_OUT, layout::BTN_ZOOM_OUT, "Zoom Out", engine.can_zoom_out(), false);
    tree.button(NODE_ZOOM_IN, layout::BTN_ZOOM_IN, "Zoom In", engine.can_zoom_in(), false);

    // 4. Live Preview & Playback Controls (51..55)
    let play_label = if engine.playing {
        "Stop Animation"
    } else {
        "Play Animation"
    };
    tree.button(NODE_PLAY_TOGGLE, layout::BTN_PLAY, play_label, true, engine.playing);
    tree.button(NODE_FPS_DOWN, layout::BTN_FPS_DOWN, "FPS Down", engine.can_fps_down(), false);
    tree.button(NODE_FPS_UP, layout::BTN_FPS_UP, "FPS Up", engine.can_fps_up(), false);
    let multi_frame = engine.frames.len() > 1;
    tree.button(NODE_PREV_FRAME, layout::BTN_PREV_FRAME, "Previous Frame", multi_frame, false);
    tree.button(NODE_NEXT_FRAME, layout::BTN_NEXT_FRAME, "Next Frame", multi_frame, false);

    // 5. Color Swap & Timeline Controls (56..61)
    tree.button(NODE_SWAP_COLORS, layout::BTN_SWAP_COLORS, "Swap FG/BG Colors", true, false);
    let can_add = engine.frames.len() < MAX_FRAMES;
    let can_del = engine.frames.len() > 1;
    let can_left = engine.active_frame > 0;
    let can_right = engine.active_frame + 1 < engine.frames.len();
    tree.button(NODE_FRAME_ADD, layout::BTN_FRAME_ADD, "New Frame", can_add, false);
    tree.button(NODE_FRAME_DUP, layout::BTN_FRAME_DUP, "Duplicate Frame", can_add, false);
    tree.button(NODE_FRAME_DEL, layout::BTN_FRAME_DEL, "Delete Frame", can_del, false);
    tree.button(NODE_FRAME_LEFT, layout::BTN_FRAME_LEFT, "Move Frame Left", can_left, false);
    tree.button(NODE_FRAME_RIGHT, layout::BTN_FRAME_RIGHT, "Move Frame Right", can_right, false);

    // 6. Editable FG Color Hex Textbox & Interactive Sprite Canvas Document (65..66)
    let hex_val = if ui.focus == FocusZone::HexInput {
        ui.hex_draft.clone()
    } else {
        engine.fg_hex_string()
    };
    tree.textbox(
        NODE_HEX_INPUT,
        layout::HEX_INPUT_RECT,
        "FG Color Hex",
        &hex_val,
        ui.focus == FocusZone::HexInput,
    );

    let canvas_r = layout::canvas_rect(engine.width, engine.height, engine.cell_px);
    let total_px = engine.width * engine.height;
    let filled_px = engine.current_frame().non_empty_count();
    let canvas_summary = format!(
        "{} {}x{} F{}/{} {}/{}px {} FG:#{:06X}",
        engine.project_name,
        engine.width,
        engine.height,
        engine.active_frame + 1,
        engine.frames.len(),
        filled_px,
        total_px,
        engine.tool.name(),
        engine.fg_color & 0x00FF_FFFF
    );
    tree.document(
        NODE_CANVAS,
        canvas_r,
        "Sprite Canvas",
        &canvas_summary,
        ui.focus == FocusZone::Canvas,
    );

    // 7. 24 Palette Swatches (80..103)
    // Published as Role::Button (with FG/BG value & ST_SELECTED) so they are never
    // truncated by ui-tree's 20-item Role::ListItem window cap and never hide Timeline frames.
    let colors = engine.palette_colors();
    for (i, &c) in colors.iter().enumerate() {
        let is_fg = c == engine.fg_color;
        let is_bg = c == engine.bg_color;
        let lbl = format!("Color {} #{:06X}", i + 1, c & 0x00FF_FFFF);
        let val = if is_fg && is_bg {
            "FG+BG"
        } else if is_fg {
            "FG"
        } else if is_bg {
            "BG"
        } else {
            ""
        };
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
        if is_fg {
            st |= ST_SELECTED;
        }
        tree.push(
            NODE_SWATCH_BASE + i as u32,
            Role::Button,
            st,
            layout::swatch_rect(i),
            &lbl,
            val,
        );
    }

    // 8. Timeline Frame Cards (110..117) + Next Add Slot (118)
    let visible_frames = engine.frames.len().min(MAX_FRAMES);
    for (i, frame) in engine.frames.iter().take(visible_frames).enumerate() {
        let is_active = i == engine.active_frame;
        let lbl = format!("Frame {}", i + 1);
        let val = if is_active {
            format!("{}px active", frame.non_empty_count())
        } else {
            format!("{}px", frame.non_empty_count())
        };
        tree.list_item(
            NODE_FRAME_BASE + i as u32,
            layout::frame_card_rect(i),
            &lbl,
            &val,
            is_active,
        );
    }
    if visible_frames < MAX_FRAMES {
        tree.button(
            NODE_FRAME_ADD_SLOT,
            layout::frame_card_rect(visible_frames),
            "Add Frame Slot",
            true,
            false,
        );
    }

    // 9. Readable Output / Diagnostics / Status Nodes (120..125)
    tree.label_val(NODE_STATUS, layout::STATUS_BAR_RECT, "Status", &engine.status);

    let mod_tag = if engine.modified { " *" } else { "" };
    let proj_val = format!(
        "{}{} | {}x{} | Frame {}/{} | {}",
        engine.project_name,
        mod_tag,
        engine.width,
        engine.height,
        engine.active_frame + 1,
        engine.frames.len(),
        engine.palette_kind.name()
    );
    tree.label_val(NODE_PROJECT_INFO, layout::CANVAS_HEADER_RECT, "Project Info", &proj_val);

    let zoom_val = format!("{}px", engine.cell_px);
    tree.label_val(NODE_ZOOM_READOUT, layout::ZOOM_READOUT_RECT, "Zoom Level", &zoom_val);

    let fps_val = format!(
        "{} FPS ({})",
        engine.fps,
        if engine.playing { "Playing" } else { "Paused" }
    );
    tree.label_val(NODE_FPS_READOUT, layout::FPS_READOUT_RECT, "Animation FPS", &fps_val);

    let preview_val = format!(
        "Frame {}/{} | {} FPS | {}",
        engine.active_frame + 1,
        engine.frames.len(),
        engine.fps,
        if engine.playing { "Playing" } else { "Paused" }
    );
    tree.panel(NODE_LIVE_PREVIEW, layout::PREVIEW_BOX, "Live Preview", &preview_val);

    let colors_val = format!(
        "FG #{:06X} | BG #{:06X} | {}",
        engine.fg_color & 0x00FF_FFFF,
        engine.bg_color & 0x00FF_FFFF,
        engine.palette_kind.name()
    );
    tree.label_val(NODE_ACTIVE_COLORS, layout::SWATCH_FG_RECT, "Active Colors", &colors_val);

    tree
}

fn parse_bool_arg(s: &str) -> Option<bool> {
    let t = s.trim();
    if t.eq_ignore_ascii_case("on")
        || t.eq_ignore_ascii_case("true")
        || t == "1"
        || t.eq_ignore_ascii_case("yes")
    {
        Some(true)
    } else if t.eq_ignore_ascii_case("off")
        || t.eq_ignore_ascii_case("false")
        || t == "0"
        || t.eq_ignore_ascii_case("no")
    {
        Some(false)
    } else {
        None
    }
}

/// Pure host-testable direct semantic action dispatcher (`OP_SEMANTIC_ACT`).
pub fn handle_semantic_act(
    engine: &mut SpriteEngine,
    ui: &mut UiState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        // Presets (Tabs)
        NODE_PRESET_KNIGHT | NODE_PRESET_SLIME | NODE_PRESET_SHIP => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let kind = match node_id {
                    NODE_PRESET_SLIME => PresetKind::Slime,
                    NODE_PRESET_SHIP => PresetKind::Ship,
                    _ => PresetKind::Knight,
                };
                engine.load_preset(kind);
                ui.focus = FocusZone::Canvas;
                ui.sync_hex_from_engine(engine);
                ui.sync_palette_cursor(engine);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Canvas;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Canvas Size Tabs
        NODE_SIZE_16 | NODE_SIZE_24 => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let dim = if node_id == NODE_SIZE_24 { 24 } else { 16 };
                engine.resize_canvas(dim);
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Canvas;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Canvas;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Palette Tabs
        NODE_PALETTE_STUDIO | NODE_PALETTE_PICO | NODE_PALETTE_PASTEL => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (node_id - NODE_PALETTE_STUDIO) as usize;
                engine.set_palette(PaletteKind::from_index(idx));
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Palette;
                ui.sync_palette_cursor(engine);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Palette;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Toolbar Actions
        NODE_UNDO => match action {
            SemanticAction::Invoke => {
                let _ = engine.undo();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_REDO => match action {
            SemanticAction::Invoke => {
                let _ = engine.redo();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_FLIP => match action {
            SemanticAction::Invoke => {
                engine.flip_current_frame();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_CLEAR => match action {
            SemanticAction::Invoke => {
                engine.clear_current_frame();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_SAVE => match action {
            SemanticAction::Invoke => {
                ui.leave_hex_if_focused(engine);
                ui.pending_io = Some(PendingIo::SaveProject);
                engine.status = String::from("Saving project...");
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_LOAD => match action {
            SemanticAction::Invoke => {
                ui.leave_hex_if_focused(engine);
                ui.pending_io = Some(PendingIo::LoadProject);
                engine.status = String::from("Loading project...");
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_EXP_BMP => match action {
            SemanticAction::Invoke => {
                ui.leave_hex_if_focused(engine);
                ui.pending_io = Some(PendingIo::ExportBmp);
                engine.status = String::from("Exporting BMP sprite sheet...");
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_EXP_PPM => match action {
            SemanticAction::Invoke => {
                ui.leave_hex_if_focused(engine);
                ui.pending_io = Some(PendingIo::ExportPpm);
                engine.status = String::from("Exporting PPM sprite sheet...");
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        // Tool Buttons (40..=45)
        id if (NODE_TOOL_BASE..NODE_TOOL_BASE + 6).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NODE_TOOL_BASE) as usize;
                ui.leave_hex_if_focused(engine);
                engine.set_tool(Tool::from_index(idx));
                ui.focus = FocusZone::Tools;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Tools;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Option Checkboxes
        NODE_OPT_MIRROR => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                engine.toggle_mirror();
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => match parse_bool_arg(v) {
                Some(want) => {
                    if engine.mirror_x != want {
                        engine.toggle_mirror();
                    }
                    SemanticOutcome::Ok
                }
                None => SemanticOutcome::Unsupported,
            },
            SemanticAction::Focus => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Tools;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_OPT_ONION => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                engine.toggle_onion();
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => match parse_bool_arg(v) {
                Some(want) => {
                    if engine.onion_skin != want {
                        engine.toggle_onion();
                    }
                    SemanticOutcome::Ok
                }
                None => SemanticOutcome::Unsupported,
            },
            SemanticAction::Focus => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Tools;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_OPT_GRID => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                engine.toggle_grid();
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => match parse_bool_arg(v) {
                Some(want) => {
                    if engine.show_grid != want {
                        engine.toggle_grid();
                    }
                    SemanticOutcome::Ok
                }
                None => SemanticOutcome::Unsupported,
            },
            SemanticAction::Focus => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Tools;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Zoom Controls
        NODE_ZOOM_OUT => match action {
            SemanticAction::Invoke => {
                engine.zoom_out();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Tools;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_ZOOM_IN => match action {
            SemanticAction::Invoke => {
                engine.zoom_in();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Tools;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Preview / Playback Controls
        NODE_PLAY_TOGGLE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                engine.toggle_play();
                if engine.playing {
                    ui.anim_clock_dirty = true;
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_FPS_DOWN => match action {
            SemanticAction::Invoke => {
                engine.set_fps_delta(-1);
                if engine.playing {
                    ui.anim_clock_dirty = true;
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_FPS_UP => match action {
            SemanticAction::Invoke => {
                engine.set_fps_delta(1);
                if engine.playing {
                    ui.anim_clock_dirty = true;
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_PREV_FRAME => match action {
            SemanticAction::Invoke => {
                engine.step_frame(-1);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Timeline;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_NEXT_FRAME => match action {
            SemanticAction::Invoke => {
                engine.step_frame(1);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Timeline;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Color Swap
        NODE_SWAP_COLORS => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                engine.swap_colors();
                ui.sync_hex_from_engine(engine);
                ui.sync_palette_cursor(engine);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Palette;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Timeline Action Buttons
        NODE_FRAME_ADD => match action {
            SemanticAction::Invoke => {
                let _ = engine.add_blank_frame();
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Timeline;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Timeline;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_FRAME_DUP => match action {
            SemanticAction::Invoke => {
                let _ = engine.duplicate_frame();
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Timeline;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Timeline;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_FRAME_DEL => match action {
            SemanticAction::Invoke => {
                let _ = engine.delete_frame();
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Timeline;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Timeline;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_FRAME_LEFT => match action {
            SemanticAction::Invoke => {
                let _ = engine.move_frame(-1);
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Timeline;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Timeline;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_FRAME_RIGHT => match action {
            SemanticAction::Invoke => {
                let _ = engine.move_frame(1);
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Timeline;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Timeline;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Editable FG Color Hex Textbox
        NODE_HEX_INPUT => match action {
            SemanticAction::Focus => {
                ui.begin_hex_edit(engine);
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke => {
                if ui.focus == FocusZone::HexInput {
                    let _ = ui.commit_hex_edit(engine, true);
                } else {
                    ui.begin_hex_edit(engine);
                }
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(text) => {
                if engine.set_fg_hex(text) {
                    ui.sync_hex_from_engine(engine);
                    ui.sync_palette_cursor(engine);
                    ui.focus = FocusZone::Canvas;
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Interactive Sprite Canvas Document
        NODE_CANVAS => match action {
            SemanticAction::Focus => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Canvas;
                engine.status = format!(
                    "Focused canvas ({}x{}, tool: {})",
                    engine.width,
                    engine.height,
                    engine.tool.name()
                );
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Canvas;
                let (cx, cy) = engine
                    .hover_cell
                    .unwrap_or((engine.width / 2, engine.height / 2));
                let _ = engine.canvas_down(cx, cy, false);
                let _ = engine.canvas_up();
                engine.status = format!("Applied {} at ({},{})", engine.tool.name(), cx, cy);
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(cmd) => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Canvas;
                if engine.apply_canvas_command(cmd) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },

        // 24 Palette Swatches (80..=103)
        id if (NODE_SWATCH_BASE..NODE_SWATCH_BASE + 24).contains(&id) => {
            let idx = (id - NODE_SWATCH_BASE) as usize;
            let colors = engine.palette_colors();
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    engine.pick_fg(colors[idx]);
                    ui.palette_cursor = idx;
                    ui.focus = FocusZone::Palette;
                    ui.sync_hex_from_engine(engine);
                    SemanticOutcome::Ok
                }
                SemanticAction::Toggle => {
                    engine.pick_bg(colors[idx]);
                    ui.palette_cursor = idx;
                    ui.focus = FocusZone::Palette;
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => {
                    ui.leave_hex_if_focused(engine);
                    ui.palette_cursor = idx;
                    ui.focus = FocusZone::Palette;
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        // Timeline Frame Cards (110..=117)
        id if (NODE_FRAME_BASE..NODE_FRAME_BASE + MAX_FRAMES as u32).contains(&id) => {
            let idx = (id - NODE_FRAME_BASE) as usize;
            if idx >= engine.frames.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    ui.leave_hex_if_focused(engine);
                    engine.select_frame(idx);
                    ui.focus = FocusZone::Timeline;
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => {
                    ui.leave_hex_if_focused(engine);
                    engine.select_frame(idx);
                    ui.focus = FocusZone::Timeline;
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        // Next Empty Add Frame Slot (118)
        NODE_FRAME_ADD_SLOT => {
            if engine.frames.len() >= MAX_FRAMES {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    ui.leave_hex_if_focused(engine);
                    let _ = engine.add_blank_frame();
                    ui.focus = FocusZone::Timeline;
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => {
                    ui.leave_hex_if_focused(engine);
                    ui.focus = FocusZone::Timeline;
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        // Read-only Status & Info Nodes (present in tree, not actionable)
        NODE_STATUS
        | NODE_PROJECT_INFO
        | NODE_ZOOM_READOUT
        | NODE_FPS_READOUT
        | NODE_LIVE_PREVIEW
        | NODE_ACTIVE_COLORS => SemanticOutcome::Unsupported,

        _ => SemanticOutcome::NotFound,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{WIN_H, WIN_W};
    use crate::presets::{opaque, TRANSPARENT};
    use app_semantic::{Role, ST_CHECKED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED};

    #[test]
    fn semantic_tree_valid_on_default_and_alternate_states() {
        let mut engine = SpriteEngine::new();
        let mut ui = UiState::new(&engine);

        // 1. Default Knight Walk 16x16 (4 frames)
        let t1 = build_semantic_tree(&engine, &ui);
        t1.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(t1.find(NODE_PRESET_KNIGHT).unwrap().states & ST_SELECTED != 0);
        assert!(t1.find(NODE_CANVAS).unwrap().states & ST_FOCUSED != 0);
        assert_eq!(t1.find(NODE_HEX_INPUT).unwrap().value, "#F472B6");
        assert!(t1.find(NODE_STATUS).unwrap().value.contains("Knight Walk"));

        // Verify all interactive labels are unique and list_item count stays <= 20
        // (matching ui-tree's per-window list_item visibility window so zero frames are truncated).
        let mut labels = alloc::vec::Vec::new();
        let mut list_items = 0usize;
        for n in t1.nodes() {
            if n.role == Role::ListItem {
                list_items += 1;
            }
            if (n.states & ST_INTERACTIVE) != 0 {
                assert!(
                    !labels.contains(&n.label),
                    "duplicate interactive label: {}",
                    n.label
                );
                labels.push(n.label.clone());
            }
        }
        assert_eq!(list_items, 4);
        assert!(list_items <= 20);
        assert_eq!(t1.find(NODE_SWATCH_BASE + 23).unwrap().role, Role::Button);
        assert_eq!(t1.find(NODE_FRAME_BASE).unwrap().role, Role::ListItem);

        // 2. Alternate state: Ship 24x24, 8 frames (full timeline), playing, mirror + onion ON, HexInput focused
        engine.load_preset(PresetKind::Ship);
        engine.toggle_mirror();
        engine.toggle_onion();
        engine.toggle_play();
        while engine.frames.len() < MAX_FRAMES {
            assert!(engine.add_blank_frame());
        }
        ui.begin_hex_edit(&mut engine);

        let t2 = build_semantic_tree(&engine, &ui);
        t2.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_ne!(t1.fingerprint(), t2.fingerprint());
        assert!(t2.find(NODE_SIZE_24).unwrap().states & ST_SELECTED != 0);
        assert!(t2.find(NODE_OPT_MIRROR).unwrap().states & ST_CHECKED != 0);
        assert!(t2.find(NODE_OPT_ONION).unwrap().states & ST_CHECKED != 0);
        assert!(t2.find(NODE_HEX_INPUT).unwrap().states & ST_FOCUSED != 0);
        assert_eq!(t2.find(NODE_PLAY_TOGGLE).unwrap().label, "Stop Animation");
        // When at MAX_FRAMES, Add Frame Slot is not present
        assert!(t2.find(NODE_FRAME_ADD_SLOT).is_none());
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_FRAME_ADD_SLOT, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
    }

    #[test]
    fn semantic_act_invoke_select_toggle_set_value_focus_and_not_found() {
        let mut engine = SpriteEngine::new();
        let mut ui = UiState::new(&engine);

        // Select preset Slime
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_PRESET_SLIME, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.active_preset, Some(PresetKind::Slime));

        // Toggle checkboxes (Mirror X, Onion Skin, Pixel Grid)
        assert!(!engine.mirror_x);
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_OPT_MIRROR, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(engine.mirror_x);
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_OPT_ONION, SemanticAction::SetValue("on")),
            SemanticOutcome::Ok
        );
        assert!(engine.onion_skin);
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_OPT_GRID, SemanticAction::SetValue("off")),
            SemanticOutcome::Ok
        );
        assert!(!engine.show_grid);

        // Invoke tool & frame actions
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_TOOL_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.tool, Tool::Bucket);
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_FRAME_DUP, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.frames.len(), 5);

        // Select frame card #3 (index 2)
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_FRAME_BASE + 2, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.active_frame, 2);

        // Focus + SetValue on FG Color Hex textbox
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_HEX_INPUT, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.focus, FocusZone::HexInput);
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_HEX_INPUT, SemanticAction::SetValue("#12AB34")),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.fg_color, opaque(0x12AB34));
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_HEX_INPUT, SemanticAction::SetValue("#F0A")),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.fg_color, opaque(0xFF00AA));
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_HEX_INPUT, SemanticAction::SetValue("not-hex")),
            SemanticOutcome::Unsupported
        );

        // SetValue drawing commands on Sprite Canvas
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_CANVAS, SemanticAction::SetValue("clear")),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.current_frame().non_empty_count(), 0);
        engine.mirror_x = false;
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_CANVAS, SemanticAction::SetValue("plot 2,3")),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.current_frame().get(2, 3), opaque(0xFF00AA));
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_CANVAS, SemanticAction::SetValue("line 0,0 3,0")),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.current_frame().get(3, 0), opaque(0xFF00AA));
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_CANVAS, SemanticAction::SetValue("erase 2,3")),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.current_frame().get(2, 3), TRANSPARENT);
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_CANVAS, SemanticAction::SetValue("plot 99,99")),
            SemanticOutcome::Unsupported
        );

        // Palette swatch Select (FG) & Toggle (BG)
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_SWATCH_BASE + 5, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.fg_color, engine.palette_colors()[5]);
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_SWATCH_BASE + 1, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.bg_color, engine.palette_colors()[1]);

        // Save / Export queue pending IO cleanly
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_EXP_BMP, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.pending_io, Some(PendingIo::ExportBmp));

        // Read-only node returns Unsupported; unknown ID returns NotFound
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_STATUS, SemanticAction::Invoke),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, 999999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        // Frame index beyond active frame count returns NotFound
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_FRAME_BASE + 7, SemanticAction::Select),
            SemanticOutcome::NotFound
        );

        // Confirm tree remains valid after all mutations
        let final_tree = build_semantic_tree(&engine, &ui);
        final_tree.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(final_tree.find(NODE_HEX_INPUT).unwrap().role, Role::Textbox);
        assert_eq!(final_tree.find(NODE_CANVAS).unwrap().role, Role::Document);
    }

    #[test]
    fn semantic_nodes_have_zero_pairwise_rect_overlaps() {
        let engine = SpriteEngine::new();
        let ui = UiState::new(&engine);
        let tree = build_semantic_tree(&engine, &ui);
        tree.assert_valid(WIN_W as i32, WIN_H as i32);
        let nodes = tree.nodes();
        for (i, a) in nodes.iter().enumerate() {
            for b in nodes.iter().skip(i + 1) {
                assert!(
                    a.rect.intersect(b.rect).is_empty(),
                    "semantic rect overlap between {} ('{}', {:?}) and {} ('{}', {:?})",
                    a.id,
                    a.label,
                    a.rect,
                    b.id,
                    b.label,
                    b.rect
                );
            }
        }
    }

    #[test]
    fn canvas_commands_and_focus_zone_cycle_work_cleanly() {
        let mut engine = SpriteEngine::new();
        let mut ui = UiState::new(&engine);
        engine.clear_current_frame();
        engine.fg_color = opaque(0x22D3EE);

        // Rect + fill + bare x,y + flip
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_CANVAS, SemanticAction::SetValue("rect 2,2 6,6")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_CANVAS, SemanticAction::SetValue("fill 4,4")),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.current_frame().get(4, 4), opaque(0x22D3EE));
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_CANVAS, SemanticAction::SetValue("0,15")),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.current_frame().get(0, 15), opaque(0x22D3EE));
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_CANVAS, SemanticAction::SetValue("flip")),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.current_frame().get(15, 15), opaque(0x22D3EE));

        // FocusZone cycles full ring forward & backward
        let mut z = FocusZone::Canvas;
        for _ in 0..5 {
            z = z.next();
        }
        assert_eq!(z, FocusZone::Canvas);
        for _ in 0..5 {
            z = z.prev();
        }
        assert_eq!(z, FocusZone::Canvas);
    }
}
