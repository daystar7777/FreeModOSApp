//! OS-Native Semantic Control v3 tree builder, declarative command catalog, `schema_json`
//! generator, and `OP_SEMANTIC_ACT` router for IconStudio Pro.
//!
//! Exposes `NID_APP_CTL` (`id=1`), `Role::Canvas` (`NID_CANVAS`), `Role::Slider` (`NID_BRUSH_SLIDER`),
//! `Role::ScrollArea` (`NID_PREVIEW_STRIP`), `Role::List` palette & emblem containers with `parent_id`
//! links, and all 34 zero-coordinate commands, validated against `assert_valid_v3(900, 600)`.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec,
    LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree, CAP_ADJUST,
    CAP_COMMAND, CAP_INVOKE, CAP_SCROLL, CAP_SELECT, CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED,
    ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use studio_io::FsBackend;

use crate::engine::IconDocument;
use crate::layout::{
    self, APP_CTL_RECT, BRUSH_SLIDER_RECT, CANVAS_RECT, EMBLEM_LIST_RECT, PALETTE_LIST_RECT,
    PREVIEW_STRIP_RECT, STATUS_RECT,
};
use crate::model::{
    palette_name, BgPreset, EmblemKind, FocusField, MaskShape, Tool, BACKDROP_THEMES, PALETTE,
    PALETTE_COUNT,
};

// Stable unique non-zero semantic node IDs (`NID_APP_CTL = 1` reserved by app_semantic)
pub const NID_NEW: u32 = 10;
pub const NID_DEMO: u32 = 11;
pub const NID_SAVE: u32 = 12;
pub const NID_LOAD: u32 = 13;
pub const NID_EXPORT_ICO: u32 = 14;
pub const NID_EXPORT_ICNS: u32 = 15;
pub const NID_EXPORT_SVG: u32 = 16;
pub const NID_EXPORT_PNG256: u32 = 17;
pub const NID_EXPORT_PACK: u32 = 18;
pub const NID_UNDO: u32 = 19;
pub const NID_REDO: u32 = 20;
pub const NID_CLEAR: u32 = 21;
pub const NID_GRID: u32 = 22;
pub const NID_SYM_X: u32 = 23;
pub const NID_SYM_Y: u32 = 24;
pub const NID_FILL_SHAPES: u32 = 25;
pub const NID_BADGE: u32 = 26;

pub const NID_TOOL_BASE: u32 = 30; // 30..=35 (6 tools)
pub const NID_BRUSH_SIZE_BASE: u32 = 37; // 37..=39 (1px, 2px, 4px)
pub const NID_SWATCH_BASE: u32 = 40; // 40..=55 (16 palette swatches)
pub const NID_EMBLEM_BASE: u32 = 60; // 60..=69 (10 emblem stamps)

pub const NID_FLIP_H: u32 = 70;
pub const NID_FLIP_V: u32 = 71;
pub const NID_ROT_90: u32 = 72;
pub const NID_SWAP_BG: u32 = 73;

pub const NID_MASK_BASE: u32 = 75; // 75..=79 (5 platform masks)
pub const NID_BG_PRESET_BASE: u32 = 80; // 80..=83 (4 backdrop presets)
pub const NID_BORDER: u32 = 84;
pub const NID_SHADOW: u32 = 85;
pub const NID_THEME_CYCLE: u32 = 86;
pub const NID_SET_BG_PRIMARY: u32 = 87;
pub const NID_SET_BG_SECONDARY: u32 = 88;

pub const NID_PATH_INPUT: u32 = 90;
pub const NID_CANVAS: u32 = 91;
pub const NID_PREVIEW_STRIP: u32 = 92;
pub const NID_STATUS: u32 = 93;
pub const NID_PALETTE_LIST: u32 = 94;
pub const NID_EMBLEM_LIST: u32 = 95;
pub const NID_BRUSH_SLIDER: u32 = 96;

const BRUSH_SIZES: [u32; 3] = [1, 2, 4];

/// Complete declarative Semantic Control v3 command surface exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "pixel",
        args: "x=<0..63> y=<0..63> [color=<0..15|erase>]",
        summary: "Plot or erase pixel on 64x64 canvas",
    },
    CommandSpec {
        verb: "draw",
        args: "<line|rect|ellipse> x1=<N> y1=<N> x2=<N> y2=<N>",
        summary: "Draw geometric shape on canvas",
    },
    CommandSpec {
        verb: "fill.flood",
        args: "x=<0..63> y=<0..63>",
        summary: "Flood-fill region at pixel coordinates",
    },
    CommandSpec {
        verb: "tool",
        args: "<brush|eraser|fill|line|rect|ellipse>",
        summary: "Select active drawing tool",
    },
    CommandSpec {
        verb: "brush",
        args: "<1|2|4|inc|dec|+1|-1>",
        summary: "Set or adjust brush size",
    },
    CommandSpec {
        verb: "color",
        args: "<0..15|name>",
        summary: "Select active palette color swatch",
    },
    CommandSpec {
        verb: "emblem",
        args: "<0..9|rocket|code|gear|folder|star|music|bolt|shield|heart|chat>",
        summary: "Stamp emblem onto artwork layer",
    },
    CommandSpec {
        verb: "mask",
        args: "<freemodos|macos|windows|circle|square|0..4>",
        summary: "Select platform icon mask shape",
    },
    CommandSpec {
        verb: "backdrop",
        args: "<solid|gradient|radial|transparent|0..3>",
        summary: "Set backdrop fill preset",
    },
    CommandSpec {
        verb: "theme",
        args: "<next|0..5>",
        summary: "Cycle or select backdrop gradient theme",
    },
    CommandSpec {
        verb: "bg.primary",
        args: "[0..15]",
        summary: "Apply swatch to backdrop primary color",
    },
    CommandSpec {
        verb: "bg.secondary",
        args: "[0..15]",
        summary: "Apply swatch to backdrop accent color",
    },
    CommandSpec {
        verb: "bg.swap",
        args: "",
        summary: "Swap backdrop primary and accent colors",
    },
    CommandSpec {
        verb: "transform",
        args: "<flip_h|flip_v|rot90>",
        summary: "Flip or rotate artwork layer",
    },
    CommandSpec {
        verb: "nudge",
        args: "dx=<N> dy=<N>",
        summary: "Shift artwork layer by pixel delta",
    },
    CommandSpec {
        verb: "grid",
        args: "<on|off|toggle>",
        summary: "Toggle pixel grid overlay",
    },
    CommandSpec {
        verb: "sym_x",
        args: "<on|off|toggle>",
        summary: "Toggle horizontal symmetry X",
    },
    CommandSpec {
        verb: "sym_y",
        args: "<on|off|toggle>",
        summary: "Toggle vertical symmetry Y",
    },
    CommandSpec {
        verb: "fill_shapes",
        args: "<on|off|toggle>",
        summary: "Toggle filled vs outline shapes",
    },
    CommandSpec {
        verb: "border",
        args: "<on|off|toggle>",
        summary: "Toggle icon border rim",
    },
    CommandSpec {
        verb: "shadow",
        args: "<on|off|toggle>",
        summary: "Toggle icon drop shadow",
    },
    CommandSpec {
        verb: "badge",
        args: "<on|off|toggle>",
        summary: "Toggle accent badge overlay",
    },
    CommandSpec {
        verb: "clear",
        args: "",
        summary: "Clear 64x64 artwork layer",
    },
    CommandSpec {
        verb: "new",
        args: "",
        summary: "Create new blank 64x64 icon",
    },
    CommandSpec {
        verb: "demo",
        args: "",
        summary: "Restore showcase Rocket demo icon",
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
        args: "<PATH>",
        summary: "Set project and export base path",
    },
    CommandSpec {
        verb: "save",
        args: "[PATH]",
        summary: "Save project as .icon.json",
    },
    CommandSpec {
        verb: "load",
        args: "[PATH]",
        summary: "Load project from .icon.json",
    },
    CommandSpec {
        verb: "export",
        args: "<ico|icns|svg|png256|pack>",
        summary: "Export ICO, ICNS, SVG, PNG256, or 7-size PNG pack",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available IconStudio commands",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh canvas, style, and export status",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for IconStudio Pro.
pub fn schema_json(doc: &IconDocument) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("iconstudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge entries emitted into a temporary `SemanticLogger` back into `dst`.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger, fallback_act_id: u32) {
    for e in src.entries() {
        let aid = if e.act_id != 0 { e.act_id } else { fallback_act_id };
        for _ in 0..e.repeat_count.max(1) {
            dst.record(
                e.ts_ms,
                e.node_id,
                aid,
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

fn push_select_button_in(
    tree: &mut SemanticTree,
    id: u32,
    parent_id: u32,
    rect: gui_core::Rect,
    label: &str,
    selected: bool,
) {
    let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT;
    if selected {
        st |= ST_SELECTED;
    }
    tree.push_child(id, parent_id, Role::Button, st, rect, label, "");
}

/// Build the complete bounded Semantic Control v3 tree for IconStudio Pro.
pub fn build_semantic_tree(doc: &IconDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`, Role::Command)
    let ctl_summary = format!(
        "64x64 {}px | {} {}px | {} | {}",
        doc.canvas.non_transparent_count(),
        doc.tool.name(),
        doc.brush_size,
        doc.mask.short_label(),
        doc.bg_preset.label()
    );
    tree.app_control(APP_CTL_RECT, "IconStudio Control", &ctl_summary);

    // 1. Top Toolbar (17 interactive controls)
    tree.button(NID_NEW, layout::new_btn_rect(), "New Blank Icon", true, false);
    tree.button(NID_DEMO, layout::demo_btn_rect(), "Reset Showcase Demo", true, false);
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Project (.icon.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Project (.icon.json)", true, false);
    tree.button(
        NID_EXPORT_ICO,
        layout::export_ico_rect(),
        "Export Windows ICO (5 sizes)",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_ICNS,
        layout::export_icns_rect(),
        "Export macOS ICNS (5 chunks)",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_SVG,
        layout::export_svg_rect(),
        "Export Scalable SVG",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_PNG256,
        layout::export_png256_rect(),
        "Export High-Res PNG 256x256",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_PACK,
        layout::export_pack_rect(),
        "Export 7-Size PNG Pack",
        true,
        false,
    );
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.button(NID_CLEAR, layout::clear_rect(), "Clear Artwork Layer", true, false);
    tree.checkbox(NID_GRID, layout::grid_rect(), "Pixel Grid Overlay", doc.grid_enabled, true);
    tree.checkbox(NID_SYM_X, layout::sym_x_rect(), "Horizontal Symmetry X", doc.sym_x, true);
    tree.checkbox(NID_SYM_Y, layout::sym_y_rect(), "Vertical Symmetry Y", doc.sym_y, true);
    tree.checkbox(
        NID_FILL_SHAPES,
        layout::fill_rect(),
        "Fill Geometric Shapes",
        doc.fill_shapes,
        true,
    );
    tree.checkbox(NID_BADGE, layout::badge_rect(), "Accent Badge Overlay", doc.badge_enabled, true);

    // 2. Left Rail: Brush Size Slider + Tools (6) + Brush Buttons (3) + Palette Container & 16 Swatches + Emblem Container & 10 Stamps + 4 Transforms
    tree.slider(
        NID_BRUSH_SLIDER,
        BRUSH_SLIDER_RECT,
        "Brush Size Slider",
        &format!("{}px", doc.brush_size),
        true,
        false,
    );

    for (i, tool) in Tool::ALL.iter().copied().enumerate() {
        let lbl = format!("Tool: {} ({})", tool.name(), tool.shortcut());
        push_select_button_in(
            &mut tree,
            NID_TOOL_BASE + i as u32,
            0,
            layout::tool_rect(i),
            &lbl,
            doc.tool == tool,
        );
    }

    for (i, &sz) in BRUSH_SIZES.iter().enumerate() {
        let lbl = format!("Brush Size: {sz}px");
        push_select_button_in(
            &mut tree,
            NID_BRUSH_SIZE_BASE + i as u32,
            NID_BRUSH_SLIDER,
            layout::brush_size_rect(i),
            &lbl,
            doc.brush_size == sz,
        );
    }

    tree.list(
        NID_PALETTE_LIST,
        PALETTE_LIST_RECT,
        "Color Palette",
        palette_name(doc.swatch_idx),
    );
    for i in 0..PALETTE_COUNT {
        let lbl = format!("Color Swatch: {}", palette_name(i));
        push_select_button_in(
            &mut tree,
            NID_SWATCH_BASE + i as u32,
            NID_PALETTE_LIST,
            layout::swatch_rect(i),
            &lbl,
            doc.swatch_idx == i,
        );
    }

    let emblem_val = doc
        .last_emblem
        .map(|e| e.full_name())
        .unwrap_or("Custom");
    tree.list(NID_EMBLEM_LIST, EMBLEM_LIST_RECT, "Emblem Stamps", emblem_val);
    for (i, kind) in EmblemKind::ALL.iter().copied().enumerate() {
        let lbl = format!("Emblem Stamp: {}", kind.full_name());
        push_select_button_in(
            &mut tree,
            NID_EMBLEM_BASE + i as u32,
            NID_EMBLEM_LIST,
            layout::emblem_rect(i),
            &lbl,
            doc.last_emblem == Some(kind),
        );
    }

    tree.button(NID_FLIP_H, layout::flip_h_rect(), "Flip Artwork Horizontal", true, false);
    tree.button(NID_FLIP_V, layout::flip_v_rect(), "Flip Artwork Vertical", true, false);
    tree.button(NID_ROT_90, layout::rot90_rect(), "Rotate Artwork 90 CW", true, false);
    tree.button(NID_SWAP_BG, layout::swap_bg_rect(), "Swap Backdrop Colors", true, false);

    // 3. Right Panel: Live Multi-Size Preview ScrollArea + 5 Platform Masks + 4 Backdrops + 5 Effects/Colors
    let preview_val = format!(
        "16,24,32,48,64,128,256px | {} | {} | {}",
        doc.mask.short_label(),
        doc.bg_preset.label(),
        BACKDROP_THEMES[doc.theme_idx].0
    );
    tree.push(
        NID_PREVIEW_STRIP,
        Role::ScrollArea,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST,
        PREVIEW_STRIP_RECT,
        "Live Multi-Size Preview Strip",
        &preview_val,
    );

    for (i, mask) in MaskShape::ALL.iter().copied().enumerate() {
        let lbl = format!("Platform Mask: {}", mask.full_name());
        push_select_button_in(
            &mut tree,
            NID_MASK_BASE + i as u32,
            0,
            layout::mask_rect(i),
            &lbl,
            doc.mask == mask,
        );
    }

    for (i, preset) in BgPreset::ALL.iter().copied().enumerate() {
        let lbl = format!("Backdrop Preset: {}", preset.label());
        push_select_button_in(
            &mut tree,
            NID_BG_PRESET_BASE + i as u32,
            0,
            layout::bg_preset_rect(i),
            &lbl,
            doc.bg_preset == preset,
        );
    }

    tree.checkbox(NID_BORDER, layout::border_toggle_rect(), "Icon Border Rim", doc.border_enabled, true);
    tree.checkbox(NID_SHADOW, layout::shadow_toggle_rect(), "Icon Drop Shadow", doc.shadow_enabled, true);
    let theme_lbl = format!("Backdrop Theme: {}", BACKDROP_THEMES[doc.theme_idx].0);
    tree.button(NID_THEME_CYCLE, layout::theme_cycle_rect(), &theme_lbl, true, false);
    tree.button(
        NID_SET_BG_PRIMARY,
        layout::set_bg_primary_rect(),
        "Set Backdrop Primary Color",
        true,
        false,
    );
    tree.button(
        NID_SET_BG_SECONDARY,
        layout::set_bg_secondary_rect(),
        "Set Backdrop Accent Color",
        true,
        false,
    );

    // 4. Center Panel: Path Textbox + Master 64x64 Canvas (`Role::Canvas`) + Status Label
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Project & Export File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );

    let canvas_val = format!(
        "64x64 | {}px art | Tool:{} {}px | Sym:{}/{} | Undo:{}/{}",
        doc.canvas.non_transparent_count(),
        doc.tool.name(),
        doc.brush_size,
        if doc.sym_x { "X" } else { "-" },
        if doc.sym_y { "Y" } else { "-" },
        doc.undo_stack.len(),
        doc.redo_stack.len()
    );
    let mut canvas_st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SCROLL
        | CAP_ADJUST
        | CAP_INVOKE
        | CAP_SET_VALUE;
    if doc.focus == FocusField::Canvas {
        canvas_st |= ST_FOCUSED;
    }
    tree.push(
        NID_CANVAS,
        Role::Canvas,
        canvas_st,
        CANVAS_RECT,
        "64x64 Master Icon Canvas",
        &canvas_val,
    );

    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn unquote_if_wrapped(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn parse_swatch_idx(arg: &str) -> Option<usize> {
    let s = unquote_if_wrapped(arg);
    if s.is_empty() {
        return None;
    }
    if let Ok(n) = s.parse::<usize>() {
        return (n < PALETTE_COUNT).then_some(n);
    }
    let low = s.to_ascii_lowercase();
    PALETTE
        .iter()
        .position(|(name, _)| name.to_ascii_lowercase().contains(&low))
}

fn parse_emblem(arg: &str) -> Option<EmblemKind> {
    let s = arg.trim();
    if let Ok(n) = s.parse::<usize>() {
        return (n < EmblemKind::ALL.len()).then(|| EmblemKind::from_index(n));
    }
    if verb_eq(s, "rocket") {
        Some(EmblemKind::Rocket)
    } else if verb_eq(s, "code") {
        Some(EmblemKind::Code)
    } else if verb_eq(s, "gear") {
        Some(EmblemKind::Gear)
    } else if verb_eq(s, "folder") {
        Some(EmblemKind::Folder)
    } else if verb_eq(s, "star") {
        Some(EmblemKind::Star)
    } else if verb_eq(s, "music") || verb_eq(s, "music_note") {
        Some(EmblemKind::MusicNote)
    } else if verb_eq(s, "bolt") {
        Some(EmblemKind::Bolt)
    } else if verb_eq(s, "shield") {
        Some(EmblemKind::Shield)
    } else if verb_eq(s, "heart") {
        Some(EmblemKind::Heart)
    } else if verb_eq(s, "chat") || verb_eq(s, "chat_bubble") {
        Some(EmblemKind::ChatBubble)
    } else {
        None
    }
}

fn parse_mask(arg: &str) -> Option<MaskShape> {
    let s = arg.trim();
    if let Ok(n) = s.parse::<usize>() {
        return (n < MaskShape::ALL.len()).then(|| MaskShape::from_index(n));
    }
    if verb_eq(s, "freemodos") || verb_eq(s, "freemodos_squircle") || verb_eq(s, "squircle") {
        Some(MaskShape::FreeModOsSquircle)
    } else if verb_eq(s, "macos") || verb_eq(s, "macos_squircle") {
        Some(MaskShape::MacOsSquircle)
    } else if verb_eq(s, "windows") || verb_eq(s, "windows_rounded") || verb_eq(s, "rounded") {
        Some(MaskShape::WindowsRounded)
    } else if verb_eq(s, "circle") {
        Some(MaskShape::Circle)
    } else if verb_eq(s, "square") || verb_eq(s, "raw_square") || verb_eq(s, "raw") {
        Some(MaskShape::RawSquare)
    } else {
        None
    }
}

fn parse_backdrop(arg: &str) -> Option<BgPreset> {
    let s = arg.trim();
    if let Ok(n) = s.parse::<usize>() {
        return (n < BgPreset::ALL.len()).then(|| BgPreset::from_index(n));
    }
    if verb_eq(s, "solid") {
        Some(BgPreset::Solid)
    } else if verb_eq(s, "gradient") || verb_eq(s, "diagonal") || verb_eq(s, "diagonal_gradient") {
        Some(BgPreset::DiagonalGradient)
    } else if verb_eq(s, "radial") || verb_eq(s, "radial_glow") || verb_eq(s, "glow") {
        Some(BgPreset::RadialGlow)
    } else if verb_eq(s, "transparent") || verb_eq(s, "none") {
        Some(BgPreset::Transparent)
    } else {
        None
    }
}

fn adjust_brush_size(doc: &mut IconDocument, arg: &str) -> SemanticOutcome {
    let s = arg.trim().trim_end_matches("px").trim_end_matches("PX").trim();
    let cur_slot: i32 = match doc.brush_size {
        1 => 0,
        2 => 1,
        _ => 2,
    };
    if s == "1" || s == "=1" {
        doc.set_brush_size(1);
        return SemanticOutcome::Ok;
    }
    if s == "2" || s == "=2" {
        doc.set_brush_size(2);
        return SemanticOutcome::Ok;
    }
    if s == "4" || s == "=4" {
        doc.set_brush_size(4);
        return SemanticOutcome::Ok;
    }
    let Some(next_slot) = parse_adjust_delta(s, cur_slot, 1, 0, 2) else {
        return SemanticOutcome::Unsupported;
    };
    doc.set_brush_size(BRUSH_SIZES[next_slot.clamp(0, 2) as usize]);
    SemanticOutcome::Ok
}

fn scroll_canvas_nudge(doc: &mut IconDocument, arg: &str) -> SemanticOutcome {
    let s = arg.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "up") {
        doc.nudge_artwork(0, -2);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") {
        doc.nudge_artwork(0, 2);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "left") {
        doc.nudge_artwork(-2, 0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") {
        doc.nudge_artwork(2, 0);
        return SemanticOutcome::Ok;
    }
    let dx = parse_kv_arg(s, "dx").and_then(|v| v.parse::<i32>().ok());
    let dy = parse_kv_arg(s, "dy").and_then(|v| v.parse::<i32>().ok());
    if dx.is_some() || dy.is_some() {
        doc.nudge_artwork(dx.unwrap_or(0), dy.unwrap_or(0));
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn apply_bool_toggle(cur: bool, arg: &str) -> Option<bool> {
    let s = arg.trim();
    if s.is_empty() || verb_eq(s, "toggle") {
        Some(!cur)
    } else if verb_eq(s, "on") || verb_eq(s, "true") || s == "1" {
        Some(true)
    } else if verb_eq(s, "off") || verb_eq(s, "false") || s == "0" {
        Some(false)
    } else {
        None
    }
}

/// Execute a Semantic Control v3 command string against `IconDocument` & `FsBackend`.
pub fn execute_command<F: FsBackend>(
    doc: &mut IconDocument,
    fs: &mut F,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let ts = doc.log_ts_ms;
    doc.set_io_actor(LogActor::Agent);

    if verb_eq(verb, "pixel") || verb_eq(verb, "plot") {
        let Some(x) = parse_kv_arg(args, "x").and_then(|v| v.parse::<i32>().ok()) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(y) = parse_kv_arg(args, "y").and_then(|v| v.parse::<i32>().ok()) else {
            return SemanticOutcome::Unsupported;
        };
        if !(0..64).contains(&x) || !(0..64).contains(&y) {
            return SemanticOutcome::Unsupported;
        }
        let mut erase = false;
        if let Some(col_arg) = parse_kv_arg(args, "color") {
            if verb_eq(col_arg, "erase") || verb_eq(col_arg, "clear") || verb_eq(col_arg, "none") {
                erase = true;
            } else if let Some(idx) = parse_swatch_idx(col_arg) {
                doc.set_swatch(idx);
            } else {
                return SemanticOutcome::Unsupported;
            }
        }
        doc.plot_pixel_at(x, y, erase);
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "pixel",
            &format!("({x},{y})"),
            if erase { "erase" } else { palette_name(doc.swatch_idx) },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "draw") {
        let (shape, rest) = parse_command_line(args);
        let tool = if verb_eq(shape, "line") {
            Tool::Line
        } else if verb_eq(shape, "rect") || verb_eq(shape, "box") {
            Tool::Rect
        } else if verb_eq(shape, "ellipse") || verb_eq(shape, "circle") {
            Tool::Ellipse
        } else {
            return SemanticOutcome::Unsupported;
        };
        let (Some(x1), Some(y1), Some(x2), Some(y2)) = (
            parse_kv_arg(rest, "x1").and_then(|v| v.parse::<i32>().ok()),
            parse_kv_arg(rest, "y1").and_then(|v| v.parse::<i32>().ok()),
            parse_kv_arg(rest, "x2").and_then(|v| v.parse::<i32>().ok()),
            parse_kv_arg(rest, "y2").and_then(|v| v.parse::<i32>().ok()),
        ) else {
            return SemanticOutcome::Unsupported;
        };
        if let Some(col_arg) = parse_kv_arg(rest, "color") {
            let Some(idx) = parse_swatch_idx(col_arg) else {
                return SemanticOutcome::Unsupported;
            };
            doc.set_swatch(idx);
        }
        doc.draw_shape_direct(tool, x1, y1, x2, y2);
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "draw",
            tool.name(),
            &format!("({x1},{y1})->({x2},{y2})"),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "fill.flood") || verb_eq(verb, "flood") {
        let Some(x) = parse_kv_arg(args, "x").and_then(|v| v.parse::<i32>().ok()) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(y) = parse_kv_arg(args, "y").and_then(|v| v.parse::<i32>().ok()) else {
            return SemanticOutcome::Unsupported;
        };
        if !(0..64).contains(&x) || !(0..64).contains(&y) {
            return SemanticOutcome::Unsupported;
        }
        let _ = doc.flood_fill_at(x, y);
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "fill.flood", &format!("({x},{y})"), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tool") {
        let a = args.trim();
        let tool = if verb_eq(a, "brush") || verb_eq(a, "b") {
            Tool::Brush
        } else if verb_eq(a, "eraser") || verb_eq(a, "erase") || verb_eq(a, "e") {
            Tool::Eraser
        } else if verb_eq(a, "fill") || verb_eq(a, "flood") || verb_eq(a, "flood_fill") {
            Tool::FloodFill
        } else if verb_eq(a, "line") {
            Tool::Line
        } else if verb_eq(a, "rect") {
            Tool::Rect
        } else if verb_eq(a, "ellipse") || verb_eq(a, "circle") {
            Tool::Ellipse
        } else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_tool(tool);
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "tool", tool.name(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "brush") {
        let out = adjust_brush_size(doc, args);
        if out == SemanticOutcome::Ok {
            doc.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "brush",
                "size",
                &format!("{}px", doc.brush_size),
            );
        }
        return out;
    }

    if verb_eq(verb, "color") || verb_eq(verb, "swatch") {
        let Some(idx) = parse_swatch_idx(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_swatch(idx);
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "color", palette_name(idx), &format!("idx={idx}"));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "emblem") || verb_eq(verb, "stamp") {
        let Some(kind) = parse_emblem(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.stamp_emblem_kind(kind);
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "emblem", kind.full_name(), "stamped");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "mask") {
        let Some(mask) = parse_mask(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_mask(mask);
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "mask", mask.short_label(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "backdrop") || verb_eq(verb, "bg") {
        let Some(preset) = parse_backdrop(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_bg_preset(preset);
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "backdrop", preset.label(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "theme") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") || verb_eq(a, "cycle") {
            doc.cycle_backdrop_theme();
        } else if let Ok(idx) = a.parse::<usize>() {
            if idx >= BACKDROP_THEMES.len() {
                return SemanticOutcome::Unsupported;
            }
            doc.set_backdrop_theme(idx);
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "theme",
            BACKDROP_THEMES[doc.theme_idx].0,
            "ok",
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "bg.primary") {
        if !args.trim().is_empty() {
            let Some(idx) = parse_swatch_idx(args) else {
                return SemanticOutcome::Unsupported;
            };
            doc.set_swatch(idx);
        }
        doc.apply_swatch_to_bg_primary();
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "bg.primary",
            palette_name(doc.swatch_idx),
            "ok",
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "bg.secondary") {
        if !args.trim().is_empty() {
            let Some(idx) = parse_swatch_idx(args) else {
                return SemanticOutcome::Unsupported;
            };
            doc.set_swatch(idx);
        }
        doc.apply_swatch_to_bg_secondary();
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "bg.secondary",
            palette_name(doc.swatch_idx),
            "ok",
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "bg.swap") {
        doc.swap_backdrop_colors();
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "bg.swap", "backdrop", "swapped");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "transform") {
        let a = args.trim();
        if verb_eq(a, "flip_h") || verb_eq(a, "fliph") || verb_eq(a, "h") {
            doc.flip_horizontal();
        } else if verb_eq(a, "flip_v") || verb_eq(a, "flipv") || verb_eq(a, "v") {
            doc.flip_vertical();
        } else if verb_eq(a, "rot90") || verb_eq(a, "rotate") || verb_eq(a, "cw") {
            doc.rotate_90_cw();
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "transform", a, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "nudge") {
        let out = scroll_canvas_nudge(doc, args);
        if out == SemanticOutcome::Ok {
            doc.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "nudge", "canvas", args);
        }
        return out;
    }

    if verb_eq(verb, "grid") {
        let Some(next) = apply_bool_toggle(doc.grid_enabled, args) else {
            return SemanticOutcome::Unsupported;
        };
        if next != doc.grid_enabled {
            doc.toggle_grid();
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "grid",
            "overlay",
            if doc.grid_enabled { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "sym_x") {
        let Some(next) = apply_bool_toggle(doc.sym_x, args) else {
            return SemanticOutcome::Unsupported;
        };
        if next != doc.sym_x {
            doc.toggle_sym_x();
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "sym_x",
            "symmetry",
            if doc.sym_x { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "sym_y") {
        let Some(next) = apply_bool_toggle(doc.sym_y, args) else {
            return SemanticOutcome::Unsupported;
        };
        if next != doc.sym_y {
            doc.toggle_sym_y();
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "sym_y",
            "symmetry",
            if doc.sym_y { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "fill_shapes") {
        let Some(next) = apply_bool_toggle(doc.fill_shapes, args) else {
            return SemanticOutcome::Unsupported;
        };
        if next != doc.fill_shapes {
            doc.toggle_fill_shapes();
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "fill_shapes",
            "shapes",
            if doc.fill_shapes { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "border") {
        let Some(next) = apply_bool_toggle(doc.border_enabled, args) else {
            return SemanticOutcome::Unsupported;
        };
        if next != doc.border_enabled {
            doc.toggle_border();
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "border",
            "effect",
            if doc.border_enabled { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "shadow") {
        let Some(next) = apply_bool_toggle(doc.shadow_enabled, args) else {
            return SemanticOutcome::Unsupported;
        };
        if next != doc.shadow_enabled {
            doc.toggle_shadow();
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "shadow",
            "effect",
            if doc.shadow_enabled { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "badge") {
        let Some(next) = apply_bool_toggle(doc.badge_enabled, args) else {
            return SemanticOutcome::Unsupported;
        };
        if next != doc.badge_enabled {
            doc.toggle_badge();
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "badge",
            "effect",
            if doc.badge_enabled { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "clear") {
        doc.clear_canvas_layer();
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "clear", "canvas", "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "new") {
        doc.new_blank_icon();
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "new", "canvas", "blank");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "demo") {
        doc.reset_showcase_demo();
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "demo", "canvas", "showcase");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "undo") {
        if !doc.undo() {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "undo", "canvas", "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        if !doc.redo() {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "redo", "canvas", "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "path") {
        let p = unquote_if_wrapped(parse_kv_arg(args, "path").unwrap_or(args));
        let clean: String = p.chars().filter(|c| !c.is_control()).take(96).collect();
        if clean.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.file_path = clean.clone();
        doc.status = format!("Path set: {}", doc.file_path);
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "path", &clean, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        let p = unquote_if_wrapped(parse_kv_arg(args, "path").unwrap_or(args));
        if !p.is_empty() {
            doc.file_path = p.chars().filter(|c| !c.is_control()).take(96).collect();
        }
        if let Err(e) = doc.save_project_to_fs(fs) {
            doc.status = format!("Save failed: {e}");
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "save", &doc.file_path.clone(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "load") {
        let p = unquote_if_wrapped(parse_kv_arg(args, "path").unwrap_or(args));
        if !p.is_empty() {
            doc.file_path = p.chars().filter(|c| !c.is_control()).take(96).collect();
        }
        if let Err(e) = doc.load_project_from_fs(fs) {
            doc.status = format!("Load failed: {e}");
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "load", &doc.file_path.clone(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export") {
        let fmt = args.trim();
        let res = if verb_eq(fmt, "ico") {
            doc.export_ico_to_fs(fs).map(|_| ())
        } else if verb_eq(fmt, "icns") {
            doc.export_icns_to_fs(fs).map(|_| ())
        } else if verb_eq(fmt, "svg") {
            doc.export_svg_to_fs(fs).map(|_| ())
        } else if verb_eq(fmt, "png256") || verb_eq(fmt, "png") {
            doc.export_png256_to_fs(fs).map(|_| ())
        } else if verb_eq(fmt, "pack") || verb_eq(fmt, "png_pack") {
            doc.export_png_pack_to_fs(fs).map(|_| ())
        } else {
            return SemanticOutcome::Unsupported;
        };
        if let Err(e) = res {
            doc.status = format!("Export failed: {e}");
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "export", fmt, &doc.last_export.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        let verbs: Vec<&str> = COMMANDS.iter().map(|c| c.verb).collect();
        doc.status = format!("Commands ({}): {}", COMMANDS.len(), verbs.join(", "));
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "help",
            "commands",
            &format!("{} verbs", COMMANDS.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let json = schema_json(doc);
        doc.status = format!(
            "Schema v3: {} cmds, {} bytes (iconstudio v{})",
            COMMANDS.len(),
            json.len(),
            env!("CARGO_PKG_VERSION")
        );
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "schema",
            "iconstudio",
            &format!("{}B {} cmds", json.len(), COMMANDS.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let msg = format!(
            "64x64 {}px art | Tool:{} {}px | Mask:{} | BG:{} | Theme:{} | log={}",
            doc.canvas.non_transparent_count(),
            doc.tool.name(),
            doc.brush_size,
            doc.mask.short_label(),
            doc.bg_preset.label(),
            BACKDROP_THEMES[doc.theme_idx].0,
            doc.sem_log.len()
        );
        doc.status = msg.clone();
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "status", "iconstudio", &msg);
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch a zero-coordinate `OP_SEMANTIC_ACT` request onto `IconDocument` & `FsBackend`.
pub fn handle_semantic_act<F: FsBackend>(
    doc: &mut IconDocument,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    doc.set_io_actor(LogActor::Agent);
    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Scroll(dir) => scroll_canvas_nudge(doc, dir),
            SemanticAction::Adjust(arg) => adjust_brush_size(doc, arg),
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                execute_command(doc, fs, "status")
            }
            _ => SemanticOutcome::Unsupported,
        },

        NID_NEW => match action {
            SemanticAction::Invoke => {
                doc.new_blank_icon();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_DEMO => match action {
            SemanticAction::Invoke => {
                doc.reset_showcase_demo();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.save_project_to_fs(fs) {
                    doc.status = format!("Save failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOAD => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.load_project_from_fs(fs) {
                    doc.status = format!("Load failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_ICO => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_ico_to_fs(fs) {
                    doc.status = format!("ICO export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_ICNS => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_icns_to_fs(fs) {
                    doc.status = format!("ICNS export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_SVG => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_svg_to_fs(fs) {
                    doc.status = format!("SVG export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_PNG256 => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_png256_to_fs(fs) {
                    doc.status = format!("PNG export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_PACK => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_png_pack_to_fs(fs) {
                    doc.status = format!("PNG pack failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_UNDO => match action {
            SemanticAction::Invoke => {
                doc.undo();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_REDO => match action {
            SemanticAction::Invoke => {
                doc.redo();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_CLEAR => match action {
            SemanticAction::Invoke => {
                doc.clear_canvas_layer();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_GRID => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_grid();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_SYM_X => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_sym_x();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_SYM_Y => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_sym_y();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILL_SHAPES => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_fill_shapes();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_BADGE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_badge();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_BRUSH_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                adjust_brush_size(doc, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_TOOL_BASE..NID_TOOL_BASE + 6).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.set_tool(Tool::from_index((id - NID_TOOL_BASE) as usize));
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_BRUSH_SIZE_BASE..NID_BRUSH_SIZE_BASE + 3).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let sz = BRUSH_SIZES[(id - NID_BRUSH_SIZE_BASE) as usize];
                doc.set_brush_size(sz);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_SWATCH_BASE..NID_SWATCH_BASE + PALETTE_COUNT as u32).contains(&id) => {
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    doc.set_swatch((id - NID_SWATCH_BASE) as usize);
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_EMBLEM_BASE..NID_EMBLEM_BASE + 10).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let kind = EmblemKind::from_index((id - NID_EMBLEM_BASE) as usize);
                doc.stamp_emblem_kind(kind);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_FLIP_H => match action {
            SemanticAction::Invoke => {
                doc.flip_horizontal();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_FLIP_V => match action {
            SemanticAction::Invoke => {
                doc.flip_vertical();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_ROT_90 => match action {
            SemanticAction::Invoke => {
                doc.rotate_90_cw();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_SWAP_BG => match action {
            SemanticAction::Invoke => {
                doc.swap_backdrop_colors();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_MASK_BASE..NID_MASK_BASE + 5).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.set_mask(MaskShape::from_index((id - NID_MASK_BASE) as usize));
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_BG_PRESET_BASE..NID_BG_PRESET_BASE + 4).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.set_bg_preset(BgPreset::from_index((id - NID_BG_PRESET_BASE) as usize));
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_BORDER => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_border();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_SHADOW => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_shadow();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_THEME_CYCLE => match action {
            SemanticAction::Invoke => {
                doc.cycle_backdrop_theme();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_SET_BG_PRIMARY => match action {
            SemanticAction::Invoke => {
                doc.apply_swatch_to_bg_primary();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_SET_BG_SECONDARY => match action {
            SemanticAction::Invoke => {
                doc.apply_swatch_to_bg_secondary();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_PATH_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::FilePath;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                let mut clean = String::new();
                for ch in val.chars().take(96) {
                    if !ch.is_control() {
                        clean.push(ch);
                    }
                }
                if !clean.is_empty() {
                    doc.file_path = clean;
                    doc.status = format!("Path set: {}", doc.file_path);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CANVAS => match action {
            SemanticAction::Focus | SemanticAction::Select => {
                doc.focus = FocusField::Canvas;
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke => {
                doc.apply_semantic_canvas_action();
                SemanticOutcome::Ok
            }
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Scroll(dir) => scroll_canvas_nudge(doc, dir),
            SemanticAction::Adjust(arg) => adjust_brush_size(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_PREVIEW_STRIP => match action {
            SemanticAction::Scroll(dir) => {
                let cur = MaskShape::ALL
                    .iter()
                    .position(|&m| m == doc.mask)
                    .unwrap_or(0);
                let s = dir.trim();
                let next = if verb_eq(s, "down") || verb_eq(s, "right") || verb_eq(s, "next") {
                    (cur + 1) % MaskShape::ALL.len()
                } else if verb_eq(s, "up") || verb_eq(s, "left") || verb_eq(s, "prev") {
                    (cur + MaskShape::ALL.len() - 1) % MaskShape::ALL.len()
                } else if verb_eq(s, "top") || verb_eq(s, "home") {
                    0
                } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
                    MaskShape::ALL.len() - 1
                } else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_mask(MaskShape::from_index(next));
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => {
                let max_i = (BACKDROP_THEMES.len() - 1) as i32;
                let Some(next) = parse_adjust_delta(arg, doc.theme_idx as i32, 1, 0, max_i) else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_backdrop_theme(next.max(0) as usize);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_PALETTE_LIST | NID_EMBLEM_LIST | NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
