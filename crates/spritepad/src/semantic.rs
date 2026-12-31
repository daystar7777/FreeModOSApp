//! OS-native Semantic Control v3 tree builder, command schema, and `OP_SEMANTIC_ACT` router for SpritePad.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, LogActor, Role,
    SemanticAction, SemanticOutcome, SemanticTree, CAP_COMMAND, CAP_INVOKE, CAP_SCROLL,
    CAP_SELECT, CAP_SET_VALUE, CAP_TOGGLE, ST_CHECKED, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE,
    ST_SELECTED, ST_VISIBLE,
};

pub use app_semantic::NID_APP_CTL;

use crate::engine::{max_cell_px, min_cell_px, SpriteEngine, Tool, MAX_FPS, MIN_FPS};
use crate::layout::{self, MAX_FRAMES};
use crate::presets::{PaletteKind, PresetKind};

// Stable, readable semantic node IDs (NID_APP_CTL = 1 is reserved; <= 120 nodes total)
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

// 65..69: Textbox, interactive canvas, & timeline scroll container
pub const NODE_HEX_INPUT: u32 = 65;
pub const NODE_CANVAS: u32 = 66;
pub const NODE_TIMELINE_LIST: u32 = 67;

// 80..103: 24 palette swatches
pub const NODE_SWATCH_BASE: u32 = 80; // 80..=103

// 110..118: Timeline frame cards (up to 8, child of NODE_TIMELINE_LIST) + next empty add slot
pub const NODE_FRAME_BASE: u32 = 110; // 110..=117
pub const NODE_FRAME_ADD_SLOT: u32 = 118;

// 120..129: Status, sliders & readable studio diagnostics
pub const NODE_STATUS: u32 = 120;
pub const NODE_PROJECT_INFO: u32 = 121;
pub const NODE_ZOOM_READOUT: u32 = 122;
pub const NODE_FPS_READOUT: u32 = 123;
pub const NODE_LIVE_PREVIEW: u32 = 124;
pub const NODE_ACTIVE_COLORS: u32 = 125;

/// Complete declarative Semantic Control v3 command surface for SpritePad.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "preset",
        args: "<knight|slime|ship>",
        summary: "Load animated starter preset",
    },
    CommandSpec {
        verb: "size",
        args: "<16|24>",
        summary: "Resize canvas to 16x16 or 24x24",
    },
    CommandSpec {
        verb: "tool",
        args: "<pencil|eraser|bucket|picker|line|rect>",
        summary: "Select active pixel tool",
    },
    CommandSpec {
        verb: "color",
        args: "<#RRGGBB|bg=#RRGGBB|swap|swatch=0..23>",
        summary: "Set FG/BG color, pick swatch, or swap",
    },
    CommandSpec {
        verb: "palette",
        args: "<studio|pico|pastel|next|prev>",
        summary: "Switch 24-color palette",
    },
    CommandSpec {
        verb: "plot",
        args: "x=<N> y=<N> [color=#RRGGBB]",
        summary: "Plot a pixel on active frame",
    },
    CommandSpec {
        verb: "erase",
        args: "x=<N> y=<N>",
        summary: "Erase pixel to transparent",
    },
    CommandSpec {
        verb: "fill",
        args: "x=<N> y=<N>",
        summary: "Flood-fill region with FG color",
    },
    CommandSpec {
        verb: "line",
        args: "x0=<N> y0=<N> x1=<N> y1=<N>",
        summary: "Draw pixel line",
    },
    CommandSpec {
        verb: "rect",
        args: "x0=<N> y0=<N> x1=<N> y1=<N>",
        summary: "Draw pixel rectangle outline",
    },
    CommandSpec {
        verb: "flip",
        args: "",
        summary: "Flip current frame horizontally",
    },
    CommandSpec {
        verb: "clear",
        args: "",
        summary: "Clear active frame pixels",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last pixel edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone edit",
    },
    CommandSpec {
        verb: "mirror",
        args: "<on|off|toggle>",
        summary: "Toggle Mirror X symmetry",
    },
    CommandSpec {
        verb: "onion",
        args: "<on|off|toggle>",
        summary: "Toggle onion skinning",
    },
    CommandSpec {
        verb: "grid",
        args: "<on|off|toggle>",
        summary: "Toggle pixel grid overlay",
    },
    CommandSpec {
        verb: "zoom",
        args: "<+N|-N|=N|in|out|min|max>",
        summary: "Adjust canvas cell zoom",
    },
    CommandSpec {
        verb: "play",
        args: "<on|off|toggle>",
        summary: "Start or stop animation playback",
    },
    CommandSpec {
        verb: "fps",
        args: "<+N|-N|=N|min|max>",
        summary: "Adjust playback speed (2..16 FPS)",
    },
    CommandSpec {
        verb: "frame",
        args: "<select|next|prev|add|dup|del|left|right> [idx]",
        summary: "Manage animation frames",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save project.spr to appdata",
    },
    CommandSpec {
        verb: "load",
        args: "",
        summary: "Load project.spr from appdata",
    },
    CommandSpec {
        verb: "export",
        args: "<png|bmp|ppm>",
        summary: "Export horizontal sprite sheet",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh sprite studio status",
    },
];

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
    ExportPng,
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
        engine.status =
            String::from("Editing FG Hex color (type #RRGGBB, Enter to apply, Esc to cancel)");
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

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for SpritePad.
pub fn schema_json(engine: &SpriteEngine, ui: &UiState) -> String {
    let tree = build_semantic_tree(engine, ui);
    app_semantic::format_schema_json("spritepad", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Builds the complete OS-native Semantic Control v3 tree directly from exact painted layout rects.
pub fn build_semantic_tree(engine: &SpriteEngine, ui: &UiState) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Root Command/Action Controller (NID_APP_CTL = 1)
    let ctl_summary = format!(
        "{} {}x{} F{}/{} {} {}FPS | {}",
        engine.project_name,
        engine.width,
        engine.height,
        engine.active_frame + 1,
        engine.frames.len(),
        engine.tool.name(),
        engine.fps,
        engine.status
    );
    tree.app_control(layout::APP_CONTROL_RECT, "SpritePad Control", &ctl_summary);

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
    let push_opt = |tree: &mut SemanticTree, id: u32, rect, label: &str, checked: bool| {
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_TOGGLE | CAP_SET_VALUE;
        if checked {
            st |= ST_CHECKED;
        }
        tree.push(id, Role::Checkbox, st, rect, label, "");
    };
    push_opt(
        &mut tree,
        NODE_OPT_MIRROR,
        layout::BTN_OPT_MIRROR,
        "Mirror X",
        engine.mirror_x,
    );
    push_opt(
        &mut tree,
        NODE_OPT_ONION,
        layout::BTN_OPT_ONION,
        "Onion Skin",
        engine.onion_skin,
    );
    push_opt(
        &mut tree,
        NODE_OPT_GRID,
        layout::BTN_OPT_GRID,
        "Pixel Grid",
        engine.show_grid,
    );
    tree.button(
        NODE_ZOOM_OUT,
        layout::BTN_ZOOM_OUT,
        "Zoom Out",
        engine.can_zoom_out(),
        false,
    );
    tree.button(
        NODE_ZOOM_IN,
        layout::BTN_ZOOM_IN,
        "Zoom In",
        engine.can_zoom_in(),
        false,
    );

    // 4. Live Preview & Playback Controls (51..55)
    let play_label = if engine.playing {
        "Stop Animation"
    } else {
        "Play Animation"
    };
    let mut play_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
    if engine.playing {
        play_st |= ST_SELECTED;
    }
    tree.push(NODE_PLAY_TOGGLE, Role::Button, play_st, layout::BTN_PLAY, play_label, "");
    tree.button(
        NODE_FPS_DOWN,
        layout::BTN_FPS_DOWN,
        "FPS Down",
        engine.can_fps_down(),
        false,
    );
    tree.button(
        NODE_FPS_UP,
        layout::BTN_FPS_UP,
        "FPS Up",
        engine.can_fps_up(),
        false,
    );
    let multi_frame = engine.frames.len() > 1;
    tree.button(
        NODE_PREV_FRAME,
        layout::BTN_PREV_FRAME,
        "Previous Frame",
        multi_frame,
        false,
    );
    tree.button(
        NODE_NEXT_FRAME,
        layout::BTN_NEXT_FRAME,
        "Next Frame",
        multi_frame,
        false,
    );

    // 5. Color Swap & Timeline Controls (56..61)
    tree.push(
        NODE_SWAP_COLORS,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE,
        layout::BTN_SWAP_COLORS,
        "Swap FG/BG Colors",
        "",
    );
    let can_add = engine.frames.len() < MAX_FRAMES;
    let can_del = engine.frames.len() > 1;
    let can_left = engine.active_frame > 0;
    let can_right = engine.active_frame + 1 < engine.frames.len();
    tree.button(NODE_FRAME_ADD, layout::BTN_FRAME_ADD, "New Frame", can_add, false);
    tree.button(
        NODE_FRAME_DUP,
        layout::BTN_FRAME_DUP,
        "Duplicate Frame",
        can_add,
        false,
    );
    tree.button(
        NODE_FRAME_DEL,
        layout::BTN_FRAME_DEL,
        "Delete Frame",
        can_del,
        false,
    );
    tree.button(
        NODE_FRAME_LEFT,
        layout::BTN_FRAME_LEFT,
        "Move Frame Left",
        can_left,
        false,
    );
    tree.button(
        NODE_FRAME_RIGHT,
        layout::BTN_FRAME_RIGHT,
        "Move Frame Right",
        can_right,
        false,
    );

    // 6. Editable FG Color Hex Textbox & Interactive Sprite Canvas (65..66)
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
    let mut canvas_st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SCROLL
        | CAP_SET_VALUE
        | CAP_INVOKE;
    if ui.focus == FocusZone::Canvas {
        canvas_st |= ST_FOCUSED;
    }
    tree.push(
        NODE_CANVAS,
        Role::Canvas,
        canvas_st,
        canvas_r,
        "Sprite Canvas",
        &canvas_summary,
    );

    // 7. 24 Palette Swatches (80..103)
    // Published as Role::Button with CAP_INVOKE | CAP_SELECT | CAP_TOGGLE so they are never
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
        let mut st = ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_INVOKE
            | CAP_SELECT
            | CAP_TOGGLE;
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

    // 8. Timeline ScrollArea container (67) + Frame Cards (110..117) + Next Add Slot (118)
    let visible_frames = engine.frames.len().min(MAX_FRAMES);
    let timeline_val = format!(
        "Frame {}/{} ({} FPS)",
        engine.active_frame + 1,
        engine.frames.len(),
        engine.fps
    );
    tree.scrollarea(
        NODE_TIMELINE_LIST,
        layout::TIMELINE_FRAMES_RECT,
        "Animation Timeline",
        &timeline_val,
    );
    for (i, frame) in engine.frames.iter().take(visible_frames).enumerate() {
        let is_active = i == engine.active_frame;
        let lbl = format!("Frame {}", i + 1);
        let val = if is_active {
            format!("{}px active", frame.non_empty_count())
        } else {
            format!("{}px", frame.non_empty_count())
        };
        tree.list_item_in(
            NODE_FRAME_BASE + i as u32,
            NODE_TIMELINE_LIST,
            layout::frame_card_rect(i),
            &lbl,
            &val,
            is_active,
        );
    }
    if visible_frames < MAX_FRAMES {
        tree.push_child(
            NODE_FRAME_ADD_SLOT,
            NODE_TIMELINE_LIST,
            Role::Button,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
            layout::frame_card_rect(visible_frames),
            "Add Frame Slot",
            "",
        );
    }

    // 9. Interactive Sliders (Zoom & FPS) + Readable Studio Diagnostics (120..125)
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
    tree.label_val(
        NODE_PROJECT_INFO,
        layout::CANVAS_HEADER_RECT,
        "Project Info",
        &proj_val,
    );

    let zoom_val = format!("{}px", engine.cell_px);
    tree.slider(
        NODE_ZOOM_READOUT,
        layout::ZOOM_READOUT_RECT,
        "Zoom Level",
        &zoom_val,
        true,
        false,
    );

    let fps_val = format!(
        "{} FPS ({})",
        engine.fps,
        if engine.playing { "Playing" } else { "Paused" }
    );
    tree.slider(
        NODE_FPS_READOUT,
        layout::FPS_READOUT_RECT,
        "Animation FPS",
        &fps_val,
        true,
        false,
    );

    let preview_val = format!(
        "Frame {}/{} | {} FPS | {}",
        engine.active_frame + 1,
        engine.frames.len(),
        engine.fps,
        if engine.playing { "Playing" } else { "Paused" }
    );
    tree.panel(
        NODE_LIVE_PREVIEW,
        layout::PREVIEW_BOX,
        "Live Preview",
        &preview_val,
    );

    let colors_val = format!(
        "FG #{:06X} | BG #{:06X} | {}",
        engine.fg_color & 0x00FF_FFFF,
        engine.bg_color & 0x00FF_FFFF,
        engine.palette_kind.name()
    );
    tree.label_val(
        NODE_ACTIVE_COLORS,
        layout::SWATCH_FG_RECT,
        "Active Colors",
        &colors_val,
    );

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

fn handle_zoom_adjust(engine: &mut SpriteEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "in") {
        engine.zoom_in();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "out") {
        engine.zoom_out();
        return SemanticOutcome::Ok;
    }
    let clean = s
        .strip_suffix("px")
        .or_else(|| s.strip_suffix("PX"))
        .unwrap_or(s)
        .trim();
    let step = if engine.width <= 16 { 2 } else { 1 };
    let Some(next) = parse_adjust_delta(
        clean,
        engine.cell_px,
        step,
        min_cell_px(engine.width),
        max_cell_px(engine.width),
    ) else {
        return SemanticOutcome::Unsupported;
    };
    engine.set_zoom(next);
    SemanticOutcome::Ok
}

fn handle_fps_adjust(engine: &mut SpriteEngine, ui: &mut UiState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let clean = s
        .strip_suffix("fps")
        .or_else(|| s.strip_suffix("FPS"))
        .unwrap_or(s)
        .trim();
    let Some(next) =
        parse_adjust_delta(clean, engine.fps as i32, 1, MIN_FPS as i32, MAX_FPS as i32)
    else {
        return SemanticOutcome::Unsupported;
    };
    engine.set_fps(next as u8);
    if engine.playing {
        ui.anim_clock_dirty = true;
    }
    SemanticOutcome::Ok
}

fn handle_timeline_scroll(engine: &mut SpriteEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "left") || verb_eq(s, "up") || verb_eq(s, "prev") || verb_eq(s, "page_up") {
        engine.step_frame(-1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") || verb_eq(s, "down") || verb_eq(s, "next") || verb_eq(s, "page_down") {
        engine.step_frame(1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "home") || verb_eq(s, "top") || verb_eq(s, "first") {
        engine.select_frame(0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "end") || verb_eq(s, "bottom") || verb_eq(s, "last") {
        let last = engine.frames.len().saturating_sub(1);
        engine.select_frame(last);
        return SemanticOutcome::Ok;
    }
    let max_idx = engine.frames.len().saturating_sub(1) as i32;
    if let Some(v) = parse_adjust_delta(s, engine.active_frame as i32, 1, 0, max_idx) {
        engine.select_frame(v.max(0) as usize);
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn handle_canvas_scroll(engine: &mut SpriteEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "up") || verb_eq(s, "in") || verb_eq(s, "zoom_in") {
        engine.zoom_in();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") || verb_eq(s, "out") || verb_eq(s, "zoom_out") {
        engine.zoom_out();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "left") || verb_eq(s, "prev") {
        engine.step_frame(-1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") || verb_eq(s, "next") {
        engine.step_frame(1);
        return SemanticOutcome::Ok;
    }
    handle_zoom_adjust(engine, s)
}

fn parse_xy_from_args(args: &str) -> Option<(usize, usize)> {
    if let (Some(xs), Some(ys)) = (parse_kv_arg(args, "x"), parse_kv_arg(args, "y")) {
        let x = xs.parse::<usize>().ok()?;
        let y = ys.parse::<usize>().ok()?;
        return Some((x, y));
    }
    let mut nums = alloc::vec::Vec::new();
    for tok in args.split_whitespace() {
        if tok.contains('=') {
            continue;
        }
        for sub in tok.split(',') {
            let s = sub.trim();
            if s.is_empty() {
                continue;
            }
            nums.push(s.parse::<usize>().ok()?);
        }
    }
    if nums.len() == 2 {
        Some((nums[0], nums[1]))
    } else {
        None
    }
}

fn parse_x0y0x1y1_from_args(args: &str) -> Option<(usize, usize, usize, usize)> {
    if let (Some(x0), Some(y0), Some(x1), Some(y1)) = (
        parse_kv_arg(args, "x0"),
        parse_kv_arg(args, "y0"),
        parse_kv_arg(args, "x1"),
        parse_kv_arg(args, "y1"),
    ) {
        return Some((
            x0.parse().ok()?,
            y0.parse().ok()?,
            x1.parse().ok()?,
            y1.parse().ok()?,
        ));
    }
    let mut nums = alloc::vec::Vec::new();
    for tok in args.split_whitespace() {
        if tok.contains('=') {
            continue;
        }
        for sub in tok.split(',') {
            let s = sub.trim();
            if s.is_empty() {
                continue;
            }
            nums.push(s.parse::<usize>().ok()?);
        }
    }
    if nums.len() == 4 {
        Some((nums[0], nums[1], nums[2], nums[3]))
    } else {
        None
    }
}

/// Execute a Semantic Control v3 command string against SpritePad state.
pub fn execute_command(engine: &mut SpriteEngine, ui: &mut UiState, raw: &str) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "preset") {
        let Some(kind) = PresetKind::from_name(args) else {
            engine.sem_log.log_error(0, NID_APP_CTL, "cmd.preset", args, "unknown preset");
            return SemanticOutcome::Unsupported;
        };
        engine.load_preset(kind);
        ui.focus = FocusZone::Canvas;
        ui.sync_hex_from_engine(engine);
        ui.sync_palette_cursor(engine);
        engine.sem_log.log_cmd(0, LogActor::Agent, 0, "preset", kind.label(), &engine.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "size") {
        let clean = args
            .trim()
            .strip_suffix("x16")
            .or_else(|| args.trim().strip_suffix("x24"))
            .unwrap_or(args.trim());
        let dim = match clean.parse::<usize>() {
            Ok(16) => 16,
            Ok(24) => 24,
            _ => {
                engine.sem_log.log_error(0, NID_APP_CTL, "cmd.size", args, "expected 16 or 24");
                return SemanticOutcome::Unsupported;
            }
        };
        engine.resize_canvas(dim);
        ui.leave_hex_if_focused(engine);
        engine.sem_log.log_cmd(0, LogActor::Agent, 0, "size", "canvas", &format!("{}x{}", dim, dim));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tool") {
        let (tok, _) = parse_command_line(args);
        let Some(tool) = Tool::from_name(tok) else {
            engine.sem_log.log_error(0, NID_APP_CTL, "cmd.tool", tok, "unknown tool");
            return SemanticOutcome::Unsupported;
        };
        ui.leave_hex_if_focused(engine);
        engine.set_tool(tool);
        ui.focus = FocusZone::Tools;
        engine.sem_log.log_cmd(0, LogActor::Agent, 0, "tool", tool.name(), "selected");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "color") {
        let a = args.trim();
        if a.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if verb_eq(a, "swap") {
            engine.swap_colors();
            ui.sync_hex_from_engine(engine);
            ui.sync_palette_cursor(engine);
            engine.sem_log.log_cmd(0, LogActor::Agent, 0, "color", "swap", &engine.fg_hex_string());
            return SemanticOutcome::Ok;
        }
        if let Some(sw) = parse_kv_arg(a, "swatch") {
            let Ok(idx) = sw.parse::<usize>() else {
                return SemanticOutcome::Unsupported;
            };
            let colors = engine.palette_colors();
            if idx >= colors.len() {
                return SemanticOutcome::Unsupported;
            }
            engine.pick_fg(colors[idx]);
            ui.palette_cursor = idx;
            ui.sync_hex_from_engine(engine);
            engine.sem_log.log_cmd(0, LogActor::Agent, 0, "color", "swatch", &engine.fg_hex_string());
            return SemanticOutcome::Ok;
        }
        let mut applied = false;
        if let Some(fg) = parse_kv_arg(a, "fg") {
            if !engine.set_fg_hex(fg) {
                return SemanticOutcome::Unsupported;
            }
            ui.sync_hex_from_engine(engine);
            ui.sync_palette_cursor(engine);
            applied = true;
        }
        if let Some(bg) = parse_kv_arg(a, "bg") {
            if !engine.set_bg_hex(bg) {
                return SemanticOutcome::Unsupported;
            }
            applied = true;
        }
        if applied {
            engine.sem_log.log_cmd(0, LogActor::Agent, 0, "color", "fg/bg", &engine.fg_hex_string());
            return SemanticOutcome::Ok;
        }
        if engine.set_fg_hex(a) {
            ui.sync_hex_from_engine(engine);
            ui.sync_palette_cursor(engine);
            engine.sem_log.log_cmd(0, LogActor::Agent, 0, "color", "fg", &engine.fg_hex_string());
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "palette") {
        let a = args.trim();
        if verb_eq(a, "next") {
            engine.cycle_palette(1);
        } else if verb_eq(a, "prev") {
            engine.cycle_palette(-1);
        } else if let Some(kind) = PaletteKind::from_name(a) {
            engine.set_palette(kind);
        } else {
            return SemanticOutcome::Unsupported;
        }
        ui.leave_hex_if_focused(engine);
        ui.sync_palette_cursor(engine);
        engine.sem_log.log_cmd(0, LogActor::Agent, 0, "palette", engine.palette_kind.name(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "plot") || verb_eq(verb, "pixel") {
        let Some((x, y)) = parse_xy_from_args(args) else {
            return SemanticOutcome::Unsupported;
        };
        if let Some(hex) = parse_kv_arg(args, "color") {
            if !engine.set_fg_hex(hex) {
                return SemanticOutcome::Unsupported;
            }
            ui.sync_hex_from_engine(engine);
            ui.sync_palette_cursor(engine);
        }
        let cmd = format!("plot {},{}", x, y);
        return if engine.apply_canvas_command(&cmd) {
            ui.focus = FocusZone::Canvas;
            engine.sem_log.log_cmd(0, LogActor::Agent, 0, "plot", "canvas", &cmd);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "erase") {
        let Some((x, y)) = parse_xy_from_args(args) else {
            return SemanticOutcome::Unsupported;
        };
        let cmd = format!("erase {},{}", x, y);
        return if engine.apply_canvas_command(&cmd) {
            ui.focus = FocusZone::Canvas;
            engine.sem_log.log_cmd(0, LogActor::Agent, 0, "erase", "canvas", &cmd);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "fill") || verb_eq(verb, "bucket") {
        let Some((x, y)) = parse_xy_from_args(args) else {
            return SemanticOutcome::Unsupported;
        };
        let cmd = format!("fill {},{}", x, y);
        return if engine.apply_canvas_command(&cmd) {
            ui.focus = FocusZone::Canvas;
            engine.sem_log.log_cmd(0, LogActor::Agent, 0, "fill", "canvas", &cmd);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "line") {
        let Some((x0, y0, x1, y1)) = parse_x0y0x1y1_from_args(args) else {
            return SemanticOutcome::Unsupported;
        };
        let cmd = format!("line {},{} {},{}", x0, y0, x1, y1);
        return if engine.apply_canvas_command(&cmd) {
            ui.focus = FocusZone::Canvas;
            engine.sem_log.log_cmd(0, LogActor::Agent, 0, "line", "canvas", &cmd);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "rect") {
        let Some((x0, y0, x1, y1)) = parse_x0y0x1y1_from_args(args) else {
            return SemanticOutcome::Unsupported;
        };
        let cmd = format!("rect {},{} {},{}", x0, y0, x1, y1);
        return if engine.apply_canvas_command(&cmd) {
            ui.focus = FocusZone::Canvas;
            engine.sem_log.log_cmd(0, LogActor::Agent, 0, "rect", "canvas", &cmd);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "flip") {
        engine.flip_current_frame();
        engine.sem_log.log_cmd(0, LogActor::Agent, 0, "flip", "frame", &engine.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "clear") {
        engine.clear_current_frame();
        engine.sem_log.log_cmd(0, LogActor::Agent, 0, "clear", "frame", &engine.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "undo") {
        let _ = engine.undo();
        engine.sem_log.log_cmd(0, LogActor::Agent, 0, "undo", "canvas", &engine.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        let _ = engine.redo();
        engine.sem_log.log_cmd(0, LogActor::Agent, 0, "redo", "canvas", &engine.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "mirror") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            engine.toggle_mirror();
        } else if let Some(want) = parse_bool_arg(a) {
            if engine.mirror_x != want {
                engine.toggle_mirror();
            }
        } else {
            return SemanticOutcome::Unsupported;
        }
        engine.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "mirror",
            "options",
            if engine.mirror_x { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "onion") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            engine.toggle_onion();
        } else if let Some(want) = parse_bool_arg(a) {
            if engine.onion_skin != want {
                engine.toggle_onion();
            }
        } else {
            return SemanticOutcome::Unsupported;
        }
        engine.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "onion",
            "options",
            if engine.onion_skin { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "grid") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            engine.toggle_grid();
        } else if let Some(want) = parse_bool_arg(a) {
            if engine.show_grid != want {
                engine.toggle_grid();
            }
        } else {
            return SemanticOutcome::Unsupported;
        }
        engine.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "grid",
            "options",
            if engine.show_grid { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "zoom") {
        let out = handle_zoom_adjust(engine, args);
        if out == SemanticOutcome::Ok {
            engine.sem_log.log_cmd(0, LogActor::Agent, 0, "zoom", "canvas", &format!("{}px", engine.cell_px));
        }
        return out;
    }

    if verb_eq(verb, "play") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            engine.toggle_play();
        } else if let Some(want) = parse_bool_arg(a) {
            if engine.playing != want {
                engine.toggle_play();
            }
        } else {
            return SemanticOutcome::Unsupported;
        }
        if engine.playing {
            ui.anim_clock_dirty = true;
        }
        engine.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "play",
            "animation",
            if engine.playing { "playing" } else { "paused" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "fps") {
        let out = handle_fps_adjust(engine, ui, args);
        if out == SemanticOutcome::Ok {
            engine.sem_log.log_cmd(0, LogActor::Agent, 0, "fps", "animation", &format!("{} FPS", engine.fps));
        }
        return out;
    }

    if verb_eq(verb, "frame") {
        let (sub, rest) = parse_command_line(args);
        if sub.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        ui.leave_hex_if_focused(engine);
        ui.focus = FocusZone::Timeline;
        if verb_eq(sub, "add") || verb_eq(sub, "new") {
            let _ = engine.add_blank_frame();
        } else if verb_eq(sub, "dup") || verb_eq(sub, "duplicate") {
            let _ = engine.duplicate_frame();
        } else if verb_eq(sub, "del") || verb_eq(sub, "delete") {
            let _ = engine.delete_frame();
        } else if verb_eq(sub, "next") {
            engine.step_frame(1);
        } else if verb_eq(sub, "prev") {
            engine.step_frame(-1);
        } else if verb_eq(sub, "left") {
            let _ = engine.move_frame(-1);
        } else if verb_eq(sub, "right") {
            let _ = engine.move_frame(1);
        } else if verb_eq(sub, "select") {
            let Ok(idx) = rest.trim().parse::<usize>() else {
                return SemanticOutcome::Unsupported;
            };
            if idx >= engine.frames.len() {
                return SemanticOutcome::Unsupported;
            }
            engine.select_frame(idx);
        } else if let Ok(idx) = sub.parse::<usize>() {
            if idx >= engine.frames.len() {
                return SemanticOutcome::Unsupported;
            }
            engine.select_frame(idx);
        } else {
            return SemanticOutcome::Unsupported;
        }
        engine.sem_log.log_cmd(0, LogActor::Agent, 0, "frame", sub, &engine.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        ui.leave_hex_if_focused(engine);
        ui.pending_io = Some(PendingIo::SaveProject);
        let blob = engine.encode_project();
        engine.status = format!("Queued save project.spr ({} B)", blob.len());
        engine.sem_log.log_cmd(0, LogActor::Agent, 0, "save", "project.spr", &engine.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "load") {
        ui.leave_hex_if_focused(engine);
        ui.pending_io = Some(PendingIo::LoadProject);
        engine.status = String::from("Queued load project.spr");
        engine.sem_log.log_cmd(0, LogActor::Agent, 0, "load", "project.spr", &engine.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export") || verb_eq(verb, "export_png") || verb_eq(verb, "export_bmp") || verb_eq(verb, "export_ppm") {
        let fmt = if verb_eq(verb, "export_png") {
            "png"
        } else if verb_eq(verb, "export_bmp") {
            "bmp"
        } else if verb_eq(verb, "export_ppm") {
            "ppm"
        } else {
            let (tok, _) = parse_command_line(args);
            if tok.is_empty() { "png" } else { tok }
        };
        ui.leave_hex_if_focused(engine);
        if verb_eq(fmt, "png") {
            let (w, h, bytes) = engine.export_spritesheet_png();
            ui.pending_io = Some(PendingIo::ExportPng);
            engine.status = format!("Queued PNG sprite sheet {}x{} ({} B)", w, h, bytes.len());
        } else if verb_eq(fmt, "bmp") {
            let sz = engine.export_spritesheet_bmp().map(|(_, _, b)| b.len()).unwrap_or(0);
            ui.pending_io = Some(PendingIo::ExportBmp);
            engine.status = format!("Queued BMP sprite sheet ({} B)", sz);
        } else if verb_eq(fmt, "ppm") {
            let (w, h, bytes) = engine.export_spritesheet_ppm();
            ui.pending_io = Some(PendingIo::ExportPpm);
            engine.status = format!("Queued PPM sprite sheet {}x{} ({} B)", w, h, bytes.len());
        } else {
            return SemanticOutcome::Unsupported;
        }
        engine.sem_log.log_cmd(0, LogActor::Agent, 0, "export", fmt, &engine.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        engine.status = String::from(
            "Cmds: preset size tool color palette plot erase fill line rect flip clear undo redo mirror onion grid zoom play fps frame save load export",
        );
        engine.sem_log.log_cmd(0, LogActor::Agent, 0, "help", "spritepad", "listed");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(engine, ui);
        engine.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        engine.sem_log.log_cmd(0, LogActor::Agent, 0, "schema", "spritepad", &engine.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        engine.status = format!(
            "{} | {}x{} | F{}/{} | {} | {} | {}px | {}FPS",
            engine.project_name,
            engine.width,
            engine.height,
            engine.active_frame + 1,
            engine.frames.len(),
            engine.tool.name(),
            engine.palette_kind.name(),
            engine.cell_px,
            engine.fps
        );
        engine.sem_log.log_cmd(0, LogActor::Agent, 0, "status", "spritepad", &engine.status);
        return SemanticOutcome::Ok;
    }

    engine.sem_log.log_error(0, NID_APP_CTL, "cmd.unknown", verb, args);
    SemanticOutcome::Unsupported
}

/// Pure host-testable direct semantic action dispatcher (`OP_SEMANTIC_ACT`).
pub fn handle_semantic_act(
    engine: &mut SpriteEngine,
    ui: &mut UiState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        // Root Command/Action Controller (NID_APP_CTL = 1)
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(engine, ui, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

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

        // Zoom Controls & Zoom Slider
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
        NODE_ZOOM_READOUT => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_zoom_adjust(engine, arg)
            }
            SemanticAction::Invoke => {
                engine.set_zoom(crate::engine::default_cell_px(engine.width));
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        // Preview / Playback Controls & FPS Slider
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
        NODE_FPS_READOUT => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_fps_adjust(engine, ui, arg)
            }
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

        // Interactive Sprite Canvas (Role::Canvas)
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
            SemanticAction::SetValue(cmd) | SemanticAction::Command(cmd) => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Canvas;
                if engine.apply_canvas_command(cmd) {
                    SemanticOutcome::Ok
                } else {
                    execute_command(engine, ui, cmd)
                }
            }
            SemanticAction::Scroll(dir) => {
                ui.leave_hex_if_focused(engine);
                handle_canvas_scroll(engine, dir)
            }
            SemanticAction::Adjust(delta) => handle_zoom_adjust(engine, delta),
            _ => SemanticOutcome::Unsupported,
        },

        // Timeline ScrollArea Container
        NODE_TIMELINE_LIST => match action {
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Timeline;
                handle_timeline_scroll(engine, dir)
            }
            SemanticAction::Focus => {
                ui.leave_hex_if_focused(engine);
                ui.focus = FocusZone::Timeline;
                SemanticOutcome::Ok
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
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    ui.leave_hex_if_focused(engine);
                    engine.select_frame(idx);
                    ui.focus = FocusZone::Timeline;
                    SemanticOutcome::Ok
                }
                SemanticAction::Scroll(dir) => {
                    ui.leave_hex_if_focused(engine);
                    ui.focus = FocusZone::Timeline;
                    handle_timeline_scroll(engine, dir)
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
        NODE_STATUS | NODE_PROJECT_INFO | NODE_LIVE_PREVIEW | NODE_ACTIVE_COLORS => {
            SemanticOutcome::Unsupported
        }

        _ => SemanticOutcome::NotFound,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{WIN_H, WIN_W};
    use crate::presets::{opaque, TRANSPARENT};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role,
        SemanticLogger, SCHEMA_JSON_MAX, ST_CHECKED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED,
    };

    fn validate_json(s: &str) -> Result<(), String> {
        struct P<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> P<'a> {
            fn ws(&mut self) {
                while self.i < self.b.len()
                    && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
            fn peek(&self) -> Option<u8> {
                self.b.get(self.i).copied()
            }
            fn value(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.obj(),
                    Some(b'[') => self.arr(),
                    Some(b'"') => self.str(),
                    Some(b'0'..=b'9' | b'-') => self.num(),
                    Some(b't') if self.b[self.i..].starts_with(b"true") => {
                        self.i += 4;
                        Ok(())
                    }
                    Some(b'f') if self.b[self.i..].starts_with(b"false") => {
                        self.i += 5;
                        Ok(())
                    }
                    Some(b'n') if self.b[self.i..].starts_with(b"null") => {
                        self.i += 4;
                        Ok(())
                    }
                    o => Err(format!("unexpected {:?} at {}", o, self.i)),
                }
            }
            fn obj(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.str()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        o => return Err(format!("bad obj sep {:?} at {}", o, self.i)),
                    }
                }
            }
            fn arr(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        o => return Err(format!("bad arr sep {:?} at {}", o, self.i)),
                    }
                }
            }
            fn str(&mut self) -> Result<(), String> {
                if self.peek() != Some(b'"') {
                    return Err(format!("expected '\"' at {}", self.i));
                }
                self.i += 1;
                while self.i < self.b.len() {
                    match self.b[self.i] {
                        b'"' => {
                            self.i += 1;
                            return Ok(());
                        }
                        b'\\' => {
                            self.i += 2;
                        }
                        c if c < 0x20 => return Err(format!("ctrl byte {} at {}", c, self.i)),
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn num(&mut self) -> Result<(), String> {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("bad number at {}", self.i));
                }
                Ok(())
            }
        }
        let mut p = P {
            b: s.as_bytes(),
            i: 0,
        };
        p.value()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

    #[test]
    fn semantic_tree_valid_on_default_and_alternate_states() {
        let mut engine = SpriteEngine::new();
        let mut ui = UiState::new(&engine);

        // 1. Default Knight Walk 16x16 (4 frames)
        let t1 = build_semantic_tree(&engine, &ui);
        t1.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t1.find(NID_APP_CTL).unwrap().label, "SpritePad Control");
        assert!(t1.find(NODE_PRESET_KNIGHT).unwrap().states & ST_SELECTED != 0);
        assert!(t1.find(NODE_CANVAS).unwrap().states & ST_FOCUSED != 0);
        assert_eq!(t1.find(NODE_CANVAS).unwrap().role, Role::Canvas);
        assert_eq!(t1.find(NODE_ZOOM_READOUT).unwrap().role, Role::Slider);
        assert_eq!(t1.find(NODE_FPS_READOUT).unwrap().role, Role::Slider);
        assert_eq!(t1.find(NODE_TIMELINE_LIST).unwrap().role, Role::ScrollArea);
        assert_eq!(t1.find(NODE_FRAME_BASE).unwrap().parent_id, NODE_TIMELINE_LIST);
        assert_eq!(t1.find(NODE_HEX_INPUT).unwrap().value, "#F472B6");
        assert!(t1.find(NODE_STATUS).unwrap().value.contains("Knight Walk"));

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

        // 2. Alternate state: Ship 24x24, 8 frames, playing, mirror + onion ON, HexInput focused
        engine.load_preset(PresetKind::Ship);
        engine.toggle_mirror();
        engine.toggle_onion();
        engine.toggle_play();
        while engine.frames.len() < MAX_FRAMES {
            assert!(engine.add_blank_frame());
        }
        ui.begin_hex_edit(&mut engine);

        let t2 = build_semantic_tree(&engine, &ui);
        t2.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_ne!(t1.fingerprint(), t2.fingerprint());
        assert!(t2.find(NODE_SIZE_24).unwrap().states & ST_SELECTED != 0);
        assert!(t2.find(NODE_OPT_MIRROR).unwrap().states & ST_CHECKED != 0);
        assert!(t2.find(NODE_OPT_ONION).unwrap().states & ST_CHECKED != 0);
        assert!(t2.find(NODE_HEX_INPUT).unwrap().states & ST_FOCUSED != 0);
        assert_eq!(t2.find(NODE_PLAY_TOGGLE).unwrap().label, "Stop Animation");
        assert!(t2.find(NODE_FRAME_ADD_SLOT).is_none());
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_FRAME_ADD_SLOT,
                SemanticAction::Invoke
            ),
            SemanticOutcome::NotFound
        );
    }

    #[test]
    fn semantic_act_invoke_select_toggle_set_value_focus_scroll_adjust_and_not_found() {
        let mut engine = SpriteEngine::new();
        let mut ui = UiState::new(&engine);

        // Select preset Slime
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_PRESET_SLIME,
                SemanticAction::Select
            ),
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
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_OPT_ONION,
                SemanticAction::SetValue("on")
            ),
            SemanticOutcome::Ok
        );
        assert!(engine.onion_skin);
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_OPT_GRID,
                SemanticAction::SetValue("off")
            ),
            SemanticOutcome::Ok
        );
        assert!(!engine.show_grid);

        // Sliders: Zoom & FPS Adjust + SetValue
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_ZOOM_READOUT,
                SemanticAction::Adjust("min")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.cell_px, min_cell_px(16));
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_ZOOM_READOUT,
                SemanticAction::Adjust("+4")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.cell_px, min_cell_px(16) + 4);
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_FPS_READOUT,
                SemanticAction::Adjust("=12")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.fps, 12);
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_FPS_READOUT,
                SemanticAction::Adjust("inc")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.fps, 13);

        // Scroll on Canvas and Timeline ScrollArea
        let z0 = engine.cell_px;
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NODE_CANVAS, SemanticAction::Scroll("up")),
            SemanticOutcome::Ok
        );
        assert!(engine.cell_px >= z0);
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_TIMELINE_LIST,
                SemanticAction::Scroll("right")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.active_frame, 1);
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_TIMELINE_LIST,
                SemanticAction::Scroll("end")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.active_frame, engine.frames.len() - 1);

        // Invoke tool & frame actions
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_TOOL_BASE + 2,
                SemanticAction::Invoke
            ),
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
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_FRAME_BASE + 2,
                SemanticAction::Select
            ),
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
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_HEX_INPUT,
                SemanticAction::SetValue("#12AB34")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.fg_color, opaque(0x12AB34));
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_HEX_INPUT,
                SemanticAction::SetValue("#F0A")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.fg_color, opaque(0xFF00AA));
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_HEX_INPUT,
                SemanticAction::SetValue("not-hex")
            ),
            SemanticOutcome::Unsupported
        );

        // SetValue & Command drawing actions on Sprite Canvas
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_CANVAS,
                SemanticAction::SetValue("clear")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.current_frame().non_empty_count(), 0);
        engine.mirror_x = false;
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_CANVAS,
                SemanticAction::Command("plot 2,3")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.current_frame().get(2, 3), opaque(0xFF00AA));
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_CANVAS,
                SemanticAction::SetValue("line 0,0 3,0")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.current_frame().get(3, 0), opaque(0xFF00AA));
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_CANVAS,
                SemanticAction::SetValue("erase 2,3")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.current_frame().get(2, 3), TRANSPARENT);
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_CANVAS,
                SemanticAction::SetValue("plot 99,99")
            ),
            SemanticOutcome::Unsupported
        );

        // Palette swatch Select (FG) & Toggle (BG)
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_SWATCH_BASE + 5,
                SemanticAction::Select
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.fg_color, engine.palette_colors()[5]);
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_SWATCH_BASE + 1,
                SemanticAction::Toggle
            ),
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
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_FRAME_BASE + 7,
                SemanticAction::Select
            ),
            SemanticOutcome::NotFound
        );

        let final_tree = build_semantic_tree(&engine, &ui);
        final_tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(final_tree.find(NODE_HEX_INPUT).unwrap().role, Role::Textbox);
        assert_eq!(final_tree.find(NODE_CANVAS).unwrap().role, Role::Canvas);
    }

    #[test]
    fn app_control_commands_and_set_value_fallback_cover_all_features() {
        let mut engine = SpriteEngine::new();
        let mut ui = UiState::new(&engine);

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NID_APP_CTL,
                SemanticAction::SetValue("preset ship")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.active_preset, Some(PresetKind::Ship));
        assert_eq!(engine.width, 24);

        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NID_APP_CTL, SemanticAction::Command("size 16")),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.width, 16);

        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NID_APP_CTL, SemanticAction::Command("tool line")),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.tool, Tool::Line);

        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NID_APP_CTL, SemanticAction::Command("palette pastel")),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.palette_kind, PaletteKind::Pastel);

        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NID_APP_CTL, SemanticAction::Command("color #33CCFF")),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.fg_color, opaque(0x33CCFF));
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NID_APP_CTL, SemanticAction::Command("color bg=#FF5500")),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.bg_color, opaque(0xFF5500));
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NID_APP_CTL, SemanticAction::Command("color swap")),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.fg_color, opaque(0xFF5500));

        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NID_APP_CTL, SemanticAction::Command("clear")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NID_APP_CTL, SemanticAction::Command("plot x=3 y=4 color=#22D3EE")),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.current_frame().get(3, 4), opaque(0x22D3EE));
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NID_APP_CTL, SemanticAction::Command("line x0=0 y0=0 x1=5 y1=0")),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.current_frame().get(5, 0), opaque(0x22D3EE));
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NID_APP_CTL, SemanticAction::Command("rect x0=8 y0=8 x1=12 y1=12")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NID_APP_CTL, SemanticAction::Command("fill x=10 y=10")),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.current_frame().get(10, 10), opaque(0x22D3EE));
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NID_APP_CTL, SemanticAction::Command("erase x=3 y=4")),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.current_frame().get(3, 4), TRANSPARENT);
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NID_APP_CTL, SemanticAction::Command("undo")),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.current_frame().get(3, 4), opaque(0x22D3EE));
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NID_APP_CTL, SemanticAction::Command("redo")),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.current_frame().get(3, 4), TRANSPARENT);
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NID_APP_CTL, SemanticAction::Command("flip")),
            SemanticOutcome::Ok
        );

        // Toggles, zoom, playback, fps, frames
        for cmd in [
            "mirror on",
            "onion on",
            "grid off",
            "zoom =14",
            "play on",
            "fps =10",
            "frame add",
            "frame dup",
            "frame left",
            "frame right",
            "frame select 0",
            "frame del",
            "save",
            "load",
            "export png",
            "export bmp",
            "export ppm",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(&mut engine, &mut ui, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "command failed: {}",
                cmd
            );
        }
        assert_eq!(ui.pending_io, Some(PendingIo::ExportPpm));
        assert_eq!(
            handle_semantic_act(&mut engine, &mut ui, NID_APP_CTL, SemanticAction::Command("export png")),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.pending_io, Some(PendingIo::ExportPng));

        // Malformed commands return Unsupported cleanly
        for bad in ["", "bogus", "preset dragon", "size 64", "tool laser", "export gif"] {
            assert_eq!(
                handle_semantic_act(&mut engine, &mut ui, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut engine = SpriteEngine::new();
        let mut ui = UiState::new(&engine);
        let mut logger = SemanticLogger::new("spritepad");
        let tree = build_semantic_tree(&engine, &ui);

        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("onion on")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut engine, &mut ui, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(engine.onion_skin);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "SpritePad Control");

        assert_logger_bounded_and_redacted(&mut logger);
        assert_logger_bounded_and_redacted(&mut engine.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let engine = SpriteEngine::new();
        let ui = UiState::new(&engine);
        let json = schema_json(&engine, &ui);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("schema_json must produce valid JSON");
        assert!(json.contains("\"app_id\":\"spritepad\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing verb {}",
                cmd.verb
            );
        }
        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(disk, json, "checked-in semantic.schema.json out of sync");
    }

    #[test]
    fn semantic_nodes_have_zero_pairwise_rect_overlaps() {
        let engine = SpriteEngine::new();
        let ui = UiState::new(&engine);
        let tree = build_semantic_tree(&engine, &ui);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        let nodes = tree.nodes();
        for (i, a) in nodes.iter().enumerate() {
            for b in nodes.iter().skip(i + 1) {
                if a.parent_id == b.id || b.parent_id == a.id {
                    continue;
                }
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

        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_CANVAS,
                SemanticAction::SetValue("rect 2,2 6,6")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_CANVAS,
                SemanticAction::SetValue("fill 4,4")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.current_frame().get(4, 4), opaque(0x22D3EE));
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_CANVAS,
                SemanticAction::SetValue("0,15")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.current_frame().get(0, 15), opaque(0x22D3EE));
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut ui,
                NODE_CANVAS,
                SemanticAction::SetValue("flip")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.current_frame().get(15, 15), opaque(0x22D3EE));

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
