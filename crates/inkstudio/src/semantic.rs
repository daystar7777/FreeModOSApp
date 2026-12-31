//! InkStudio Pro — OS-Native Semantic Control v3 tree builder, declarative command
//! catalog (`COMMANDS` + `schema_json`), and zero-coordinate `OP_SEMANTIC_ACT` router.
//! Exposes 76 total nodes (75 labeled interactive controls, `<= 96` max) with reserved
//! `NID_APP_CTL` (`id=1`), `Role::Canvas`, `Role::Slider`, `Role::ScrollArea` + `parent_id`,
//! explicit `CAP_*` bits, and strictly non-overlapping in-bounds `Rect`s.

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, verb_eq, CommandSpec, LogActor,
    Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_INVOKE,
    ST_ENABLED, ST_INTERACTIVE, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use studio_io::FsBackend;

use crate::engine::{now_ms, InkDocument};
use crate::layout::{self, CANVAS_RECT, STATUS_RECT};
use crate::model::{
    BlendMode, BrushKind, FocusField, PanelPreset, ScreentonePattern, SymmetryMode, CANVAS_H,
    CANVAS_W, LAYER_COLOR, LAYER_COUNT, LAYER_INK, LAYER_PAPER, LAYER_SKETCH, MAX_BRUSH_OPACITY,
    MAX_BRUSH_SIZE, MAX_STABILIZER, MIN_BRUSH_OPACITY, MIN_BRUSH_SIZE, PALETTE_SLOTS,
};

// Stable unique non-zero semantic node IDs (`NID_APP_CTL = 1` reserved)
pub const NID_NEW: u32 = 10;
pub const NID_SAVE: u32 = 11;
pub const NID_LOAD: u32 = 12;
pub const NID_IMPORT_PNG: u32 = 13;
pub const NID_EXPORT_PNG: u32 = 14;
pub const NID_EXPORT_BMP: u32 = 15;
pub const NID_EXPORT_PDF: u32 = 16;
pub const NID_UNDO: u32 = 17;
pub const NID_REDO: u32 = 18;
pub const NID_FLIP_H: u32 = 19;
pub const NID_CLEAR_LAYER: u32 = 20;
pub const NID_RELOAD_DEMO: u32 = 21;
pub const NID_SYM_OFF: u32 = 22;
pub const NID_SYM_MIRROR: u32 = 23;
pub const NID_SYM_RADIAL: u32 = 24;
pub const NID_TONE_PATTERN: u32 = 25;

pub const NID_BRUSH_BASE: u32 = 30; // 30..=35 (6 brushes)
pub const NID_SIZE_DEC: u32 = 36;
pub const NID_SIZE_INC: u32 = 37;
pub const NID_OPACITY_DEC: u32 = 38;
pub const NID_OPACITY_INC: u32 = 39;
pub const NID_STAB_BASE: u32 = 40; // 40..=45 (stabilizer 0..=5)
pub const NID_SWAP_COLOR: u32 = 46;
pub const NID_SIZE_SLIDER: u32 = 47;
pub const NID_OPACITY_SLIDER: u32 = 48;
pub const NID_SWATCH_BASE: u32 = 50; // 50..=65 (16 swatches)

pub const NID_PANEL_BASE: u32 = 70; // 70..=73 (4 manga panel presets)
pub const NID_LAYERS_LIST: u32 = 75;
pub const NID_LAYER_VIS_BASE: u32 = 76; // 76..=79
pub const NID_LAYER_SEL_BASE: u32 = 80; // 80..=83 (parent_id = NID_LAYERS_LIST)
pub const NID_LAYER_BLEND_BASE: u32 = 84; // 84..=87
pub const NID_LAYER_OPACITY_BASE: u32 = 88; // 88..=91
pub const NID_PATH_INPUT: u32 = 95;

pub const NID_CANVAS: u32 = 100;
pub const NID_STATUS: u32 = 101;

/// Complete declarative Semantic Control v3 command catalog on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "brush",
        args: "<gpen|airbrush|marker|watercolor|screentone|eraser>",
        summary: "Select active illustration brush",
    },
    CommandSpec {
        verb: "size",
        args: "<+N|-N|=N|inc|dec|min|max>",
        summary: "Adjust brush nib size (1..24px)",
    },
    CommandSpec {
        verb: "opacity",
        args: "<+N|-N|=N|inc|dec|min|max>",
        summary: "Adjust brush opacity (15..100%)",
    },
    CommandSpec {
        verb: "stabilizer",
        args: "<0..5|inc|dec>",
        summary: "Set stroke stabilizer level",
    },
    CommandSpec {
        verb: "symmetry",
        args: "<off|mirror|radial>",
        summary: "Set symmetry ruler mode",
    },
    CommandSpec {
        verb: "tone",
        args: "<dot40|dot65|lines|next>",
        summary: "Select screentone pattern",
    },
    CommandSpec {
        verb: "swatch",
        args: "<0..15>",
        summary: "Select primary color swatch",
    },
    CommandSpec {
        verb: "color",
        args: "<#RRGGBB>",
        summary: "Set hex foreground color",
    },
    CommandSpec {
        verb: "swap",
        args: "",
        summary: "Swap FG and BG colors",
    },
    CommandSpec {
        verb: "stroke",
        args: "<x0> <y0> <x1> <y1>",
        summary: "Paint tapered brush stroke",
    },
    CommandSpec {
        verb: "dot",
        args: "<x> <y>",
        summary: "Stamp brush dab at point",
    },
    CommandSpec {
        verb: "panel",
        args: "<single|2panel|3panel|4koma>",
        summary: "Set manga panel layout",
    },
    CommandSpec {
        verb: "layer.select",
        args: "<0..3|paper|sketch|color|ink>",
        summary: "Select active drawing layer",
    },
    CommandSpec {
        verb: "layer.visible",
        args: "<0..3> [on|off|toggle]",
        summary: "Set layer visibility",
    },
    CommandSpec {
        verb: "layer.blend",
        args: "<0..3> [normal|multiply|screen|next]",
        summary: "Set layer blend mode",
    },
    CommandSpec {
        verb: "layer.opacity",
        args: "<0..3> <+N|-N|=N|next>",
        summary: "Set layer opacity (25..100%)",
    },
    CommandSpec {
        verb: "layer.clear",
        args: "",
        summary: "Clear active layer pixels",
    },
    CommandSpec {
        verb: "flip",
        args: "",
        summary: "Flip canvas horizontally",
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
        verb: "new",
        args: "",
        summary: "New blank 400x320 page",
    },
    CommandSpec {
        verb: "demo",
        args: "",
        summary: "Reload Skyward Ch.01 showcase",
    },
    CommandSpec {
        verb: "path",
        args: "<filepath>",
        summary: "Set project or import path",
    },
    CommandSpec {
        verb: "save",
        args: "[path]",
        summary: "Save lossless .ink.json",
    },
    CommandSpec {
        verb: "load",
        args: "[path]",
        summary: "Load lossless .ink.json",
    },
    CommandSpec {
        verb: "import_png",
        args: "[path]",
        summary: "Import PNG/BMP to layer",
    },
    CommandSpec {
        verb: "export",
        args: "<png|bmp|pdf|svg> [path]",
        summary: "Export PNG/BMP/PDF/SVG",
    },
    CommandSpec {
        verb: "export_svg",
        args: "[path]",
        summary: "Export vector-framed SVG",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Show Semantic v3 schema info",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh active canvas status",
    },
];

/// Merge entries emitted into a temporary logger back into the main document logger.
#[allow(dead_code)]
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

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for InkStudio Pro.
pub fn schema_json(doc: &InkDocument) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("inkstudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the bounded (`76` nodes, `75` interactive controls, `<= 96` max) OS-Native Semantic Tree v3.
pub fn build_semantic_tree(doc: &InkDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = format!(
        "{} | {} {}px {}% | L:{} | Pnl:{}",
        doc.title,
        doc.brush.name(),
        doc.brush_size,
        doc.brush_opacity,
        doc.layers[doc.active_layer].name,
        doc.panel_preset.short_label(),
    );
    tree.app_control(layout::app_control_rect(), "InkStudio Control", &ctl_summary);

    // 1. Top Toolbar (16 interactive controls)
    tree.button(NID_NEW, layout::new_btn_rect(), "New Blank Page", true, false);
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save (.ink.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load (.ink.json)", true, false);
    tree.button(NID_IMPORT_PNG, layout::import_png_rect(), "Import PNG/BMP", true, false);
    tree.button(NID_EXPORT_PNG, layout::export_png_rect(), "Export PNG", true, false);
    tree.button(NID_EXPORT_BMP, layout::export_bmp_rect(), "Export BMP", true, false);
    tree.button(NID_EXPORT_PDF, layout::export_pdf_rect(), "Export Manga PDF", true, false);

    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.checkbox(NID_FLIP_H, layout::flip_h_rect(), "Flip Horizontal (H)", doc.flipped_h, true);
    tree.button(NID_CLEAR_LAYER, layout::clear_layer_rect(), "Clear Layer", true, false);
    tree.button(NID_RELOAD_DEMO, layout::reload_demo_rect(), "Reload Showcase", true, false);

    tree.button(
        NID_SYM_OFF,
        layout::sym_off_rect(),
        "Symmetry: Off",
        true,
        doc.symmetry == SymmetryMode::Off,
    );
    tree.button(
        NID_SYM_MIRROR,
        layout::sym_mirror_rect(),
        "Symmetry: Mirror",
        true,
        doc.symmetry == SymmetryMode::VerticalMirror,
    );
    tree.button(
        NID_SYM_RADIAL,
        layout::sym_radial_rect(),
        "Symmetry: Radial 4-Way",
        true,
        doc.symmetry == SymmetryMode::Radial4Way,
    );
    let tone_lbl = format!("Tone: {}", doc.tone_pattern.label());
    tree.button(NID_TONE_PATTERN, layout::tone_pattern_rect(), &tone_lbl, true, false);

    // 2. Left Studio Rail (35 interactive controls: 6 brushes, size dec/slider/inc, opacity dec/slider/inc, 6 stab, swap, 16 swatches)
    for (i, brush) in BrushKind::ALL.iter().copied().enumerate() {
        let lbl = format!("Brush: {} ({})", brush.name(), brush.shortcut());
        tree.button(
            NID_BRUSH_BASE + i as u32,
            layout::brush_rect(i),
            &lbl,
            true,
            doc.brush == brush,
        );
    }

    let size_dec_lbl = format!("Decrease Brush Size ({}px)", doc.brush_size);
    let size_inc_lbl = format!("Increase Brush Size ({}px)", doc.brush_size);
    let size_val = format!("{}px", doc.brush_size);
    tree.button(
        NID_SIZE_DEC,
        layout::size_dec_rect(),
        &size_dec_lbl,
        doc.brush_size > MIN_BRUSH_SIZE,
        false,
    );
    tree.slider(
        NID_SIZE_SLIDER,
        layout::size_bar_rect(),
        "Brush Size (1..24px)",
        &size_val,
        true,
        false,
    );
    tree.button(
        NID_SIZE_INC,
        layout::size_inc_rect(),
        &size_inc_lbl,
        doc.brush_size < MAX_BRUSH_SIZE,
        false,
    );

    let op_dec_lbl = format!("Decrease Brush Opacity ({}%)", doc.brush_opacity);
    let op_inc_lbl = format!("Increase Brush Opacity ({}%)", doc.brush_opacity);
    let op_val = format!("{}%", doc.brush_opacity);
    tree.button(
        NID_OPACITY_DEC,
        layout::opacity_dec_rect(),
        &op_dec_lbl,
        doc.brush_opacity > MIN_BRUSH_OPACITY,
        false,
    );
    tree.slider(
        NID_OPACITY_SLIDER,
        layout::opacity_bar_rect(),
        "Brush Opacity (15..100%)",
        &op_val,
        true,
        false,
    );
    tree.button(
        NID_OPACITY_INC,
        layout::opacity_inc_rect(),
        &op_inc_lbl,
        doc.brush_opacity < MAX_BRUSH_OPACITY,
        false,
    );

    for lv in 0..=MAX_STABILIZER {
        let lbl = format!("Stabilizer {lv}");
        tree.button(
            NID_STAB_BASE + lv as u32,
            layout::stabilizer_rect(lv),
            &lbl,
            true,
            doc.stabilizer == lv,
        );
    }

    tree.button(
        NID_SWAP_COLOR,
        layout::swap_color_rect(),
        "Swap FG/BG Color (X)",
        true,
        false,
    );

    for i in 0..PALETTE_SLOTS {
        let sw = doc.palette[i];
        let lbl = format!("Swatch {}: {}", i + 1, sw.name);
        tree.button(
            NID_SWATCH_BASE + i as u32,
            layout::swatch_rect(i),
            &lbl,
            true,
            doc.fg_idx == i && doc.fg_color == sw.to_argb(),
        );
    }

    // 3. Right Studio Inspector (22 interactive controls: 4 panel presets, ScrollArea layers header, 4*4 layer controls, path textbox)
    for (i, preset) in PanelPreset::ALL.iter().copied().enumerate() {
        let lbl = format!("Panel: {}", preset.name());
        tree.button(
            NID_PANEL_BASE + i as u32,
            layout::panel_preset_rect(i),
            &lbl,
            true,
            doc.panel_preset == preset,
        );
    }

    let layers_val = format!(
        "{}/{} active: {}",
        doc.active_layer + 1,
        LAYER_COUNT,
        doc.layers[doc.active_layer].name
    );
    tree.scrollarea(
        NID_LAYERS_LIST,
        layout::layers_list_rect(),
        "Layers Stack",
        &layers_val,
    );

    for li in (0..LAYER_COUNT).rev() {
        let layer = &doc.layers[li];
        let vis_lbl = format!("Visible: {}", layer.name);
        tree.checkbox(
            NID_LAYER_VIS_BASE + li as u32,
            layout::layer_vis_rect(li),
            &vis_lbl,
            layer.visible,
            true,
        );
        let sel_val = format!(
            "{} {}%{}",
            layer.blend.name(),
            layer.opacity,
            if layer.visible { "" } else { " (hidden)" }
        );
        tree.list_item_in(
            NID_LAYER_SEL_BASE + li as u32,
            NID_LAYERS_LIST,
            layout::layer_select_rect(li),
            &layer.name,
            &sel_val,
            doc.active_layer == li,
        );
        let blend_lbl = format!("Blend {}: {}", layer.name, layer.blend.name());
        tree.button(
            NID_LAYER_BLEND_BASE + li as u32,
            layout::layer_blend_rect(li),
            &blend_lbl,
            true,
            false,
        );
        let op_lbl = format!("Opacity {}: {}%", layer.name, layer.opacity);
        tree.push(
            NID_LAYER_OPACITY_BASE + li as u32,
            Role::Button,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST,
            layout::layer_opacity_rect(li),
            &op_lbl,
            &format!("{}%", layer.opacity),
        );
    }

    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Project / Image File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );

    // 4. Center Illustration Canvas (`Role::Canvas`, `CAP_COMMAND | CAP_SCROLL`) & Status Bar
    let canvas_val = format!(
        "{}x{} | {} {}px {}% | Stab:{} | Sym:{} | L:{} | Pnl:{}",
        CANVAS_W,
        CANVAS_H,
        doc.brush.name(),
        doc.brush_size,
        doc.brush_opacity,
        doc.stabilizer,
        doc.symmetry.short_label(),
        doc.layers[doc.active_layer].name,
        doc.panel_preset.short_label(),
    );
    tree.canvas(
        NID_CANVAS,
        CANVAS_RECT,
        "Illustration & Manga Canvas",
        &canvas_val,
        doc.focus == FocusField::None,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn parse_layer_idx(tok: &str) -> Option<usize> {
    let s = tok.trim();
    if let Ok(n) = s.parse::<usize>() {
        return (n < LAYER_COUNT).then_some(n);
    }
    if verb_eq(s, "paper") || verb_eq(s, "bg") {
        Some(LAYER_PAPER)
    } else if verb_eq(s, "sketch") || verb_eq(s, "rough") {
        Some(LAYER_SKETCH)
    } else if verb_eq(s, "color") || verb_eq(s, "tone") {
        Some(LAYER_COLOR)
    } else if verb_eq(s, "ink") || verb_eq(s, "lineart") {
        Some(LAYER_INK)
    } else {
        None
    }
}

fn handle_size_adjust(doc: &mut InkDocument, raw: &str) -> SemanticOutcome {
    let clean = raw
        .trim()
        .strip_suffix("px")
        .or_else(|| raw.trim().strip_suffix("PX"))
        .unwrap_or(raw.trim());
    let Some(next) = parse_adjust_delta(
        clean,
        doc.brush_size as i32,
        2,
        MIN_BRUSH_SIZE as i32,
        MAX_BRUSH_SIZE as i32,
    ) else {
        return SemanticOutcome::Unsupported;
    };
    doc.set_brush_size(next as u8);
    SemanticOutcome::Ok
}

fn handle_opacity_adjust(doc: &mut InkDocument, raw: &str) -> SemanticOutcome {
    let clean = raw.trim().trim_end_matches('%').trim();
    let Some(next) = parse_adjust_delta(
        clean,
        doc.brush_opacity as i32,
        15,
        MIN_BRUSH_OPACITY as i32,
        MAX_BRUSH_OPACITY as i32,
    ) else {
        return SemanticOutcome::Unsupported;
    };
    doc.set_brush_opacity(next as u8);
    SemanticOutcome::Ok
}

fn handle_layers_scroll(doc: &mut InkDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    // Visual order is top=LAYER_INK(3) .. bottom=LAYER_PAPER(0)
    let next = if verb_eq(s, "up") {
        (doc.active_layer + 1).min(LAYER_COUNT - 1)
    } else if verb_eq(s, "down") {
        doc.active_layer.saturating_sub(1)
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        LAYER_COUNT - 1
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        0
    } else if let Some(v) =
        parse_adjust_delta(s, doc.active_layer as i32, 1, 0, (LAYER_COUNT - 1) as i32)
    {
        v.max(0) as usize
    } else {
        return SemanticOutcome::Unsupported;
    };
    doc.select_layer(next);
    SemanticOutcome::Ok
}

fn handle_canvas_scroll(doc: &mut InkDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let (mut cx, mut cy) = doc.cursor_px;
    if verb_eq(s, "up") {
        cy = (cy - 20).max(0);
    } else if verb_eq(s, "down") {
        cy = (cy + 20).min(CANVAS_H as i32 - 1);
    } else if verb_eq(s, "left") {
        cx = (cx - 20).max(0);
    } else if verb_eq(s, "right") {
        cx = (cx + 20).min(CANVAS_W as i32 - 1);
    } else if verb_eq(s, "in") || verb_eq(s, "zoom_in") {
        doc.adjust_brush_size(2);
        return SemanticOutcome::Ok;
    } else if verb_eq(s, "out") || verb_eq(s, "zoom_out") {
        doc.adjust_brush_size(-2);
        return SemanticOutcome::Ok;
    } else if verb_eq(s, "reset") || verb_eq(s, "home") {
        cx = (CANVAS_W as i32) / 2;
        cy = (CANVAS_H as i32) / 2;
    } else {
        return SemanticOutcome::Unsupported;
    }
    doc.cursor_px = (cx, cy);
    doc.status = format!("Canvas cursor ({cx},{cy})");
    SemanticOutcome::Ok
}

/// Execute a Semantic Control v3 command string against `InkDocument` and `FsBackend`.
pub fn execute_command(
    doc: &mut InkDocument,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let ts = now_ms();

    if verb_eq(verb, "brush") {
        let Some(b) = BrushKind::from_id_str(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_brush(b);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "brush", b.name(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "size") {
        let out = handle_size_adjust(doc, args);
        if out == SemanticOutcome::Ok {
            doc.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "size",
                "brush",
                &format!("{}px", doc.brush_size),
            );
        }
        return out;
    }

    if verb_eq(verb, "opacity") {
        let out = handle_opacity_adjust(doc, args);
        if out == SemanticOutcome::Ok {
            doc.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "opacity",
                "brush",
                &format!("{}%", doc.brush_opacity),
            );
        }
        return out;
    }

    if verb_eq(verb, "stabilizer") || verb_eq(verb, "stab") {
        let Some(lv) = parse_adjust_delta(args, doc.stabilizer as i32, 1, 0, MAX_STABILIZER as i32)
        else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_stabilizer(lv as u8);
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "stabilizer",
            "brush",
            &format!("{}", doc.stabilizer),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "symmetry") || verb_eq(verb, "sym") {
        let Some(mode) = SymmetryMode::from_id_str(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_symmetry(mode);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "symmetry", mode.name(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tone") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") {
            doc.cycle_tone_pattern();
        } else if verb_eq(a, "dot40") {
            doc.tone_pattern = ScreentonePattern::Dot40;
            doc.status = format!("Screentone Pattern: {}", doc.tone_pattern.label());
        } else if verb_eq(a, "dot65") {
            doc.tone_pattern = ScreentonePattern::Dot65;
            doc.status = format!("Screentone Pattern: {}", doc.tone_pattern.label());
        } else if verb_eq(a, "lines") || verb_eq(a, "diag") {
            doc.tone_pattern = ScreentonePattern::DiagLines;
            doc.status = format!("Screentone Pattern: {}", doc.tone_pattern.label());
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "tone", doc.tone_pattern.label(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "swatch") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if idx >= PALETTE_SLOTS {
            return SemanticOutcome::Unsupported;
        }
        doc.set_swatch(idx);
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "swatch",
            doc.palette[idx].name,
            &format!("idx={idx}"),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "color") {
        if doc.exec_canvas_command(raw).is_err() {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "color", "fg", args.trim());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "swap") {
        doc.swap_fg_bg();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "swap", "color", "fg<->bg");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "stroke") || verb_eq(verb, "line") || verb_eq(verb, "dot") || verb_eq(verb, "dab")
    {
        if doc.exec_canvas_command(raw).is_err() {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, verb, "canvas", args.trim());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "panel") {
        let Some(p) = PanelPreset::from_id_str(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_panel_preset(p);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "panel", p.name(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.select") {
        let Some(li) = parse_layer_idx(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.select_layer(li);
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "layer.select",
            &doc.layers[li].name.clone(),
            &format!("idx={li}"),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.visible") {
        let (li_tok, mode_tok) = parse_command_line(args);
        let Some(li) = parse_layer_idx(li_tok) else {
            return SemanticOutcome::Unsupported;
        };
        let m = mode_tok.trim();
        if m.is_empty() || verb_eq(m, "toggle") {
            doc.toggle_layer_visible(li);
        } else if verb_eq(m, "on") || m == "1" || verb_eq(m, "true") {
            doc.set_layer_visible(li, true);
        } else if verb_eq(m, "off") || m == "0" || verb_eq(m, "false") {
            doc.set_layer_visible(li, false);
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "layer.visible",
            &doc.layers[li].name.clone(),
            if doc.layers[li].visible { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.blend") {
        let (li_tok, mode_tok) = parse_command_line(args);
        let Some(li) = parse_layer_idx(li_tok) else {
            return SemanticOutcome::Unsupported;
        };
        let m = mode_tok.trim();
        if m.is_empty() || verb_eq(m, "next") {
            doc.cycle_layer_blend(li);
        } else if let Some(b) = BlendMode::from_id_str(m) {
            doc.set_layer_blend(li, b);
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "layer.blend",
            &doc.layers[li].name.clone(),
            doc.layers[li].blend.name(),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.opacity") {
        let (li_tok, val_tok) = parse_command_line(args);
        let Some(li) = parse_layer_idx(li_tok) else {
            return SemanticOutcome::Unsupported;
        };
        let v = val_tok.trim();
        if v.is_empty() || verb_eq(v, "next") {
            doc.cycle_layer_opacity(li);
        } else {
            let clean = v.trim_end_matches('%').trim();
            let Some(next) =
                parse_adjust_delta(clean, doc.layers[li].opacity as i32, 25, 25, 100)
            else {
                return SemanticOutcome::Unsupported;
            };
            doc.set_layer_opacity(li, next as u8);
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "layer.opacity",
            &doc.layers[li].name.clone(),
            &format!("{}%", doc.layers[li].opacity),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.clear") || verb_eq(verb, "clear") {
        doc.clear_active_layer();
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "layer.clear",
            &doc.layers[doc.active_layer].name.clone(),
            "cleared",
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "flip") {
        doc.flip_canvas_horizontal();
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "flip",
            "canvas",
            if doc.flipped_h { "flipped" } else { "normal" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "undo") {
        doc.undo();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "undo", "canvas", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        doc.redo();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "redo", "canvas", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "new") {
        doc.new_blank_page();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "new", "page", "blank");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "demo") {
        doc.reload_showcase();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "demo", "page", "skyward");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "path") {
        let p = args.trim();
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.file_path = String::from(p);
        doc.status = format!("Path set: {}", doc.file_path);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "path", "file", p);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        let p = args.trim();
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        if let Err(e) = doc.save_project_to_fs(fs) {
            doc.status = format!("Save failed: {e}");
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "save", &doc.file_path.clone(), &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "load") {
        let p = args.trim();
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        if let Err(e) = doc.load_project_from_fs(fs) {
            doc.status = format!("Load failed: {e}");
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "load", &doc.file_path.clone(), &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "import_png") {
        let p = args.trim();
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        if let Err(e) = doc.import_png_from_fs(fs) {
            doc.status = format!("Import failed: {e}");
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "import_png", &doc.file_path.clone(), &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export") {
        let (fmt_tok, path_tok) = parse_command_line(args);
        let custom_path = path_tok.trim();
        let res = if verb_eq(fmt_tok, "png") {
            if custom_path.is_empty() {
                doc.export_png_to_fs(fs)
            } else {
                doc.export_png_to_fs_at(fs, custom_path)
            }
        } else if verb_eq(fmt_tok, "bmp") {
            if custom_path.is_empty() {
                doc.export_bmp_to_fs(fs)
            } else {
                doc.export_bmp_to_fs_at(fs, custom_path)
            }
        } else if verb_eq(fmt_tok, "pdf") {
            if custom_path.is_empty() {
                doc.export_pdf_to_fs(fs)
            } else {
                doc.export_pdf_to_fs_at(fs, custom_path)
            }
        } else if verb_eq(fmt_tok, "svg") {
            if custom_path.is_empty() {
                doc.export_svg_to_fs(fs)
            } else {
                doc.export_svg_to_fs_at(fs, custom_path)
            }
        } else {
            return SemanticOutcome::Unsupported;
        };
        if let Err(e) = res {
            doc.status = format!("Export failed: {e}");
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "export", fmt_tok, &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export_svg") {
        let p = args.trim();
        let res = if p.is_empty() {
            doc.export_svg_to_fs(fs)
        } else {
            doc.export_svg_to_fs_at(fs, p)
        };
        if let Err(e) = res {
            doc.status = format!("SVG export failed: {e}");
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "export_svg", "svg", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export_png") {
        let p = args.trim();
        let res = if p.is_empty() {
            doc.export_png_to_fs(fs)
        } else {
            doc.export_png_to_fs_at(fs, p)
        };
        if let Err(e) = res {
            doc.status = format!("PNG export failed: {e}");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export_bmp") {
        let p = args.trim();
        let res = if p.is_empty() {
            doc.export_bmp_to_fs(fs)
        } else {
            doc.export_bmp_to_fs_at(fs, p)
        };
        if let Err(e) = res {
            doc.status = format!("BMP export failed: {e}");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export_pdf") {
        let p = args.trim();
        let res = if p.is_empty() {
            doc.export_pdf_to_fs(fs)
        } else {
            doc.export_pdf_to_fs_at(fs, p)
        };
        if let Err(e) = res {
            doc.status = format!("PDF export failed: {e}");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        doc.status = String::from(
            "Cmds: brush size opacity stabilizer symmetry tone swatch color stroke dot panel layer.* flip undo/redo save/load export export_svg",
        );
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "help", "inkstudio", "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "schema",
            "inkstudio",
            &format!("{} cmds {}B", COMMANDS.len(), js.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        doc.status = format!(
            "{} | {} {}px {}% | Stab:{} Sym:{} | L:{} | Pnl:{}",
            doc.title,
            doc.brush.name(),
            doc.brush_size,
            doc.brush_opacity,
            doc.stabilizer,
            doc.symmetry.short_label(),
            doc.layers[doc.active_layer].name,
            doc.panel_preset.short_label(),
        );
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "status", "inkstudio", &doc.title.clone());
        return SemanticOutcome::Ok;
    }

    doc.sem_log
        .log_error(ts, NID_APP_CTL, "cmd.unknown", verb, args);
    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `InkDocument` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut InkDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_NEW if is_click => {
            doc.new_blank_page();
            SemanticOutcome::Ok
        }
        NID_SAVE if is_click => {
            if let Err(e) = doc.save_project_to_fs(fs) {
                doc.status = format!("Save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD if is_click => {
            if let Err(e) = doc.load_project_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_IMPORT_PNG if is_click => {
            if let Err(e) = doc.import_png_from_fs(fs) {
                doc.status = format!("Import failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PNG if is_click => {
            if let Err(e) = doc.export_png_to_fs(fs) {
                doc.status = format!("PNG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_BMP if is_click => {
            if let Err(e) = doc.export_bmp_to_fs(fs) {
                doc.status = format!("BMP export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PDF if is_click => {
            if let Err(e) = doc.export_pdf_to_fs(fs) {
                doc.status = format!("PDF export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_UNDO if is_click => {
            doc.undo();
            SemanticOutcome::Ok
        }
        NID_REDO if is_click => {
            doc.redo();
            SemanticOutcome::Ok
        }
        NID_FLIP_H if is_toggle => {
            doc.flip_canvas_horizontal();
            SemanticOutcome::Ok
        }
        NID_CLEAR_LAYER if is_click => {
            doc.clear_active_layer();
            SemanticOutcome::Ok
        }
        NID_RELOAD_DEMO if is_click => {
            doc.reload_showcase();
            SemanticOutcome::Ok
        }
        NID_SYM_OFF if is_click => {
            doc.set_symmetry(SymmetryMode::Off);
            SemanticOutcome::Ok
        }
        NID_SYM_MIRROR if is_click => {
            doc.set_symmetry(SymmetryMode::VerticalMirror);
            SemanticOutcome::Ok
        }
        NID_SYM_RADIAL if is_click => {
            doc.set_symmetry(SymmetryMode::Radial4Way);
            SemanticOutcome::Ok
        }
        NID_TONE_PATTERN if is_click => {
            doc.cycle_tone_pattern();
            SemanticOutcome::Ok
        }
        id if (NID_BRUSH_BASE..NID_BRUSH_BASE + BrushKind::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            doc.set_brush(BrushKind::from_index((id - NID_BRUSH_BASE) as usize));
            SemanticOutcome::Ok
        }
        NID_SIZE_DEC => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.adjust_brush_size(-2);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_size_adjust(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_SIZE_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_size_adjust(doc, arg)
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke => {
                doc.set_brush_size(4);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SIZE_INC => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.adjust_brush_size(2);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_size_adjust(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_OPACITY_DEC => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.adjust_brush_opacity(-15);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_opacity_adjust(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_OPACITY_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_opacity_adjust(doc, arg)
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke => {
                doc.set_brush_opacity(100);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_OPACITY_INC => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.adjust_brush_opacity(15);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_opacity_adjust(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_STAB_BASE..=NID_STAB_BASE + MAX_STABILIZER as u32).contains(&id)
            && is_click =>
        {
            doc.set_stabilizer((id - NID_STAB_BASE) as u8);
            SemanticOutcome::Ok
        }
        NID_SWAP_COLOR if is_click => {
            doc.swap_fg_bg();
            SemanticOutcome::Ok
        }
        id if (NID_SWATCH_BASE..NID_SWATCH_BASE + PALETTE_SLOTS as u32).contains(&id)
            && is_click =>
        {
            doc.set_swatch((id - NID_SWATCH_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_PANEL_BASE..NID_PANEL_BASE + PanelPreset::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            doc.set_panel_preset(PanelPreset::from_index((id - NID_PANEL_BASE) as usize));
            SemanticOutcome::Ok
        }
        NID_LAYERS_LIST => match action {
            SemanticAction::Scroll(arg) => handle_layers_scroll(doc, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_LAYER_VIS_BASE..NID_LAYER_VIS_BASE + LAYER_COUNT as u32).contains(&id)
            && is_toggle =>
        {
            doc.toggle_layer_visible((id - NID_LAYER_VIS_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_LAYER_SEL_BASE..NID_LAYER_SEL_BASE + LAYER_COUNT as u32).contains(&id) => {
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    doc.select_layer((id - NID_LAYER_SEL_BASE) as usize);
                    SemanticOutcome::Ok
                }
                SemanticAction::Scroll(arg) => handle_layers_scroll(doc, arg),
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_LAYER_BLEND_BASE..NID_LAYER_BLEND_BASE + LAYER_COUNT as u32).contains(&id)
            && is_click =>
        {
            doc.cycle_layer_blend((id - NID_LAYER_BLEND_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_LAYER_OPACITY_BASE..NID_LAYER_OPACITY_BASE + LAYER_COUNT as u32).contains(&id) => {
            let li = (id - NID_LAYER_OPACITY_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    doc.cycle_layer_opacity(li);
                    SemanticOutcome::Ok
                }
                SemanticAction::Adjust(arg) => {
                    let clean = arg.trim().trim_end_matches('%').trim();
                    let Some(next) =
                        parse_adjust_delta(clean, doc.layers[li].opacity as i32, 25, 25, 100)
                    else {
                        return SemanticOutcome::Unsupported;
                    };
                    doc.set_layer_opacity(li, next as u8);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.file_path = String::from(v.trim());
                doc.status = format!("Path set: {}", doc.file_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::FilePath;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CANVAS => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Scroll(arg) => handle_canvas_scroll(doc, arg),
            SemanticAction::Invoke => {
                let (cx, cy) = doc.cursor_px;
                let x0 = (cx - 12).max(0);
                let x1 = (cx + 12).min(CANVAS_W as i32 - 1);
                doc.draw_direct_stroke(x0, cy, x1, cy);
                doc.status = format!("Sample stroke at ({cx},{cy})");
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
