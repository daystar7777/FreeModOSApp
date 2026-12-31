//! OS-native Semantic Control v3 tree builder, command schema & `OP_SEMANTIC_ACT` router for SnapNote.
//! Pure `no_std + alloc` module shared identically by host `cargo test` and FreeModOS `x86_64-unknown-none`.

use alloc::{format, string::String};
use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, Role,
    SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND,
    CAP_INVOKE, CAP_SCROLL, CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED,
    ST_VISIBLE,
};
use gui_core::Rect;

pub use app_semantic::NID_APP_CTL;

use crate::{
    engine::{format_file_size, RedactStyle, SnapNoteEngine, PALETTE, ZOOM_LEVELS},
    layout::{
        self, BrowseDir, SidebarTab, StrokeWidth, TemplateKind, ToolKind, SIDEBAR_VISIBLE_ROWS,
        TOOLBAR_Y, WIN_W,
    },
};

// ============================================================================
// Stable Semantic Node IDs (NID_APP_CTL = 1 is reserved; others 10..139)
// ============================================================================

// Tabs & Navigation (10..29)
pub const ID_TAB_LAYERS: u32 = 10;
pub const ID_TAB_FILES: u32 = 11;
pub const ID_DIR_HOME: u32 = 12;
pub const ID_DIR_APPDATA: u32 = 13;
pub const ID_BTN_REFRESH_FILES: u32 = 14;
pub const ID_TPL_BASE: u32 = 20; // 20..=23 (Demo, Dark, Light, Grid)

// Toolbar & Subbar Action Controls (30..59)
pub const ID_TOOL_BASE: u32 = 30; // 30..=36 (7 annotation tools)
pub const ID_BTN_UNDO: u32 = 37;
pub const ID_BTN_REDO: u32 = 38;
pub const ID_BTN_CLEAR: u32 = 39;
pub const ID_BTN_SAVE_BMP: u32 = 40;
pub const ID_BTN_SAVE_PPM: u32 = 41;
pub const ID_COLOR_BASE: u32 = 42; // 42..=49 (8 color swatches)
pub const ID_STROKE_BASE: u32 = 50; // 50..=52 (S, M, L)
pub const ID_CHK_MODE_TOGGLE: u32 = 53;
pub const ID_BTN_ZOOM_OUT: u32 = 54;
pub const ID_BTN_ZOOM_RESET: u32 = 55;
pub const ID_BTN_ZOOM_IN: u32 = 56;
pub const ID_BTN_SIDEBAR_SAVE_BMP: u32 = 57;
pub const ID_BTN_SIDEBAR_SAVE_PPM: u32 = 58;

// Textboxes, Inputs & Canvas (60..79)
pub const ID_INPUT_FILENAME: u32 = 60;
pub const ID_CANVAS_DOCUMENT: u32 = 61;

// Visible List Items (80..119)
pub const ID_LAYER_ROW_BASE: u32 = 80; // 80..=87
pub const ID_LAYER_DEL_BASE: u32 = 90; // 90..=97
pub const ID_FILE_ROW_BASE: u32 = 100; // 100..=107

// Status, Readouts & Panels (120..139)
pub const ID_HEADING_TITLE: u32 = 120;
pub const ID_STATUS_MSG: u32 = 121;
pub const ID_STATUS_METRICS: u32 = 122;
pub const ID_STATUS_TOOL: u32 = 123;
pub const ID_PANEL_STUDIO_INFO: u32 = 124;
pub const ID_LIST_SIDEBAR: u32 = 125;

/// Complete declarative Semantic Control v3 command surface for SnapNote.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tool",
        args: "<arrow|rect|highlight|pen|redact|step|line>",
        summary: "Select drawing tool",
    },
    CommandSpec {
        verb: "draw",
        args: "<tool> <x0,y0> <x1,y1> [...]",
        summary: "Draw annotation on canvas",
    },
    CommandSpec {
        verb: "arrow",
        args: "x0,y0 x1,y1",
        summary: "Draw callout arrow",
    },
    CommandSpec {
        verb: "rect",
        args: "x0,y0 x1,y1",
        summary: "Draw rectangle frame/box",
    },
    CommandSpec {
        verb: "highlight",
        args: "x0,y0 x1,y1",
        summary: "Draw marker highlight",
    },
    CommandSpec {
        verb: "ink",
        args: "x0,y0 x1,y1 [...]",
        summary: "Draw freehand ink stroke",
    },
    CommandSpec {
        verb: "redact",
        args: "x0,y0 x1,y1",
        summary: "Redact sensitive area",
    },
    CommandSpec {
        verb: "pin",
        args: "x,y",
        summary: "Place numbered step pin",
    },
    CommandSpec {
        verb: "line",
        args: "x0,y0 x1,y1",
        summary: "Draw measurement line",
    },
    CommandSpec {
        verb: "color",
        args: "<0..7|name>",
        summary: "Set palette color",
    },
    CommandSpec {
        verb: "stroke",
        args: "<s|m|l|inc|dec>",
        summary: "Set stroke thickness",
    },
    CommandSpec {
        verb: "mode",
        args: "<toggle|fill|line|mosaic|solid>",
        summary: "Set rect or redact mode",
    },
    CommandSpec {
        verb: "template",
        args: "<demo|dark|light|grid>",
        summary: "Load canvas template",
    },
    CommandSpec {
        verb: "zoom",
        args: "<in|out|reset|+N|-N|=N>",
        summary: "Adjust canvas zoom",
    },
    CommandSpec {
        verb: "pan",
        args: "dx=<N> dy=<N>|reset",
        summary: "Pan canvas viewport",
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
        verb: "clear",
        args: "",
        summary: "Clear all annotations",
    },
    CommandSpec {
        verb: "layer.select",
        args: "<row|next|prev>",
        summary: "Select annotation layer",
    },
    CommandSpec {
        verb: "layer.delete",
        args: "[row]",
        summary: "Delete annotation layer",
    },
    CommandSpec {
        verb: "tab",
        args: "<layers|files>",
        summary: "Switch sidebar panel",
    },
    CommandSpec {
        verb: "dir",
        args: "<home|appdata>",
        summary: "Switch file browser dir",
    },
    CommandSpec {
        verb: "files.refresh",
        args: "",
        summary: "Reload image file list",
    },
    CommandSpec {
        verb: "file.open",
        args: "<row|name>",
        summary: "Open BMP/PPM file",
    },
    CommandSpec {
        verb: "filename",
        args: "<NAME>",
        summary: "Set export filename",
    },
    CommandSpec {
        verb: "export.bmp",
        args: "",
        summary: "Export flattened BMP",
    },
    CommandSpec {
        verb: "export.ppm",
        args: "",
        summary: "Export flattened PPM",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh canvas status",
    },
];

/// Side-effect requested by a pure semantic action for the OS event loop to execute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticEffect {
    None,
    PersistSession,
    SaveBmp,
    SavePpm,
    RefreshFiles,
    OpenFile(usize),
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for SnapNote.
pub fn schema_json(eng: &SnapNoteEngine) -> String {
    let tree = build_semantic_tree(eng);
    app_semantic::format_schema_json("snapnote", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Replay entries recorded on a temporary domain logger into the primary logger.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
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

/// Build the complete, deterministic OS-native Semantic Control v3 tree from engine state.
pub fn build_semantic_tree(eng: &SnapNoteEngine) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Root Command/Action Controller (NID_APP_CTL = 1)
    let ctl_summary = format!(
        "{} | {} layers | {} [{}] | {}% | {}",
        eng.source_label,
        eng.annotations.len(),
        eng.tool.label(),
        eng.active_color_name(),
        eng.zoom_pct(),
        eng.status_msg
    );
    tree.app_control(
        Rect::from_xywh(0, 0, WIN_W as i32, TOOLBAR_Y),
        "SnapNote Control",
        &ctl_summary,
    );

    // Window heading
    tree.heading(
        ID_HEADING_TITLE,
        layout::title_heading_rect(),
        "SnapNote — Screenshot & Canvas Studio",
    );

    // Top toolbar: 7 annotation tools
    for (i, &tool) in ToolKind::ALL.iter().enumerate() {
        let lbl = format!("Tool: {}", tool.label());
        tree.button(
            ID_TOOL_BASE + i as u32,
            layout::tool_rect(tool),
            &lbl,
            true,
            eng.tool == tool,
        );
    }

    // Top toolbar: history & export actions
    tree.button(
        ID_BTN_UNDO,
        layout::undo_rect(),
        "Undo",
        !eng.undo_stack.is_empty(),
        false,
    );
    tree.button(
        ID_BTN_REDO,
        layout::redo_rect(),
        "Redo",
        !eng.redo_stack.is_empty(),
        false,
    );
    tree.button(
        ID_BTN_CLEAR,
        layout::clear_rect(),
        "Clear Annotations",
        !eng.annotations.is_empty(),
        false,
    );
    tree.button(ID_BTN_SAVE_BMP, layout::save_bmp_rect(), "Save BMP", true, false);
    tree.button(ID_BTN_SAVE_PPM, layout::save_ppm_rect(), "Save PPM", true, false);

    // Subbar: 8 color swatches
    for (i, swatch) in PALETTE.iter().enumerate() {
        let lbl = format!("Color: {}", swatch.name);
        tree.button(
            ID_COLOR_BASE + i as u32,
            layout::color_swatch_rect(i),
            &lbl,
            true,
            eng.color_idx == i,
        );
    }

    // Subbar: 3 stroke widths
    for (i, &sw) in StrokeWidth::ALL.iter().enumerate() {
        let lbl = format!("Stroke Size: {} ({}px)", sw.label(), sw.px());
        tree.button(
            ID_STROKE_BASE + i as u32,
            layout::stroke_rect(sw),
            &lbl,
            true,
            eng.stroke == sw,
        );
    }

    // Subbar: mode toggle checkbox (Rect Fill vs Redact Solid)
    let mode_checked = if eng.tool == ToolKind::Rect {
        eng.rect_fill
    } else {
        eng.redact_style == RedactStyle::Solid
    };
    tree.checkbox(
        ID_CHK_MODE_TOGGLE,
        layout::toggle_mode_rect(),
        eng.mode_toggle_label(),
        mode_checked,
        true,
    );

    // Subbar: 4 canvas templates
    for (i, &tpl) in TemplateKind::ALL.iter().enumerate() {
        let lbl = format!("Template: {}", tpl.label());
        tree.button(
            ID_TPL_BASE + i as u32,
            layout::template_rect(tpl),
            &lbl,
            true,
            eng.active_template == Some(tpl),
        );
    }

    // Subbar: zoom controls (Reset is upgraded to Slider with CAP_INVOKE | CAP_ADJUST | CAP_SET_VALUE)
    tree.button(
        ID_BTN_ZOOM_OUT,
        layout::zoom_out_rect(),
        "Zoom Out",
        eng.zoom_idx > 0,
        false,
    );
    {
        let mut z_st = ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_INVOKE
            | CAP_ADJUST
            | CAP_SET_VALUE;
        if eng.zoom_pct() == 100 {
            z_st |= ST_SELECTED;
        }
        tree.push(
            ID_BTN_ZOOM_RESET,
            Role::Slider,
            z_st,
            layout::zoom_reset_rect(),
            "Zoom Reset 100%",
            &format!("{}%", eng.zoom_pct()),
        );
    }
    tree.button(
        ID_BTN_ZOOM_IN,
        layout::zoom_in_rect(),
        "Zoom In",
        eng.zoom_idx + 1 < ZOOM_LEVELS.len(),
        false,
    );

    // Sidebar tabs
    tree.tab(
        ID_TAB_LAYERS,
        layout::sidebar_tab_rect(SidebarTab::Layers),
        "Layers",
        eng.sidebar_tab == SidebarTab::Layers,
        eng.sidebar_tab == SidebarTab::Layers && !eng.filename_focused,
    );
    tree.tab(
        ID_TAB_FILES,
        layout::sidebar_tab_rect(SidebarTab::Files),
        "Files",
        eng.sidebar_tab == SidebarTab::Files,
        eng.sidebar_tab == SidebarTab::Files && !eng.filename_focused,
    );

    // Active sidebar content (ScrollArea container + parent_id linked children)
    match eng.sidebar_tab {
        SidebarTab::Layers => {
            let list_val = format!("{} layer(s) (off={})", eng.annotations.len(), eng.layer_scroll);
            tree.scrollarea(
                ID_LIST_SIDEBAR,
                layout::sidebar_layers_list_rect(),
                "Annotations",
                &list_val,
            );
            let vis = eng.annotations.len().min(SIDEBAR_VISIBLE_ROWS);
            for row in 0..vis {
                let Some(idx) = eng.visible_layer_to_index(row) else {
                    continue;
                };
                let ann = &eng.annotations[idx];
                let lbl = format!("Layer #{} {}", idx + 1, ann.summary());
                let val = eng.layer_semantic_value(idx);
                tree.list_item_in(
                    ID_LAYER_ROW_BASE + row as u32,
                    ID_LIST_SIDEBAR,
                    layout::layer_row_label_rect(row),
                    &lbl,
                    &val,
                    eng.selected_layer == Some(idx),
                );
                let del_lbl = format!("Delete Layer #{}", idx + 1);
                tree.push_child(
                    ID_LAYER_DEL_BASE + row as u32,
                    ID_LIST_SIDEBAR,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
                    layout::layer_delete_rect(row),
                    &del_lbl,
                    "",
                );
            }

            let sel_desc = match eng
                .selected_layer
                .and_then(|i| eng.annotations.get(i).map(|a| (i, a)))
            {
                Some((i, a)) => format!("#{} {}", i + 1, a.summary()),
                None => String::from("none"),
            };
            let info_val = format!(
                "{} | {}x{} ({}%) | sel: {}",
                eng.source_label,
                eng.base.width,
                eng.base.height,
                eng.zoom_pct(),
                sel_desc
            );
            tree.panel(
                ID_PANEL_STUDIO_INFO,
                layout::studio_info_rect(),
                "Studio Info",
                &info_val,
            );
        }
        SidebarTab::Files => {
            tree.button(
                ID_DIR_HOME,
                layout::browse_dir_rect(BrowseDir::Home),
                "Folder /home",
                true,
                eng.browse_dir == BrowseDir::Home,
            );
            tree.button(
                ID_DIR_APPDATA,
                layout::browse_dir_rect(BrowseDir::AppData),
                "Folder AppData",
                true,
                eng.browse_dir == BrowseDir::AppData,
            );
            tree.button(
                ID_BTN_REFRESH_FILES,
                layout::refresh_files_rect(),
                "Reload Files",
                true,
                false,
            );

            let list_val = format!(
                "{} in {} (off={})",
                eng.file_entries.len(),
                eng.browse_dir.path(),
                eng.file_scroll
            );
            tree.scrollarea(
                ID_LIST_SIDEBAR,
                layout::sidebar_files_list_rect(),
                "Image Files",
                &list_val,
            );
            let vis = eng.file_entries.len().min(SIDEBAR_VISIBLE_ROWS);
            for row in 0..vis {
                let Some(idx) = eng.visible_file_to_index(row) else {
                    continue;
                };
                let entry = &eng.file_entries[idx];
                let lbl = format!("File #{}: {}", idx + 1, entry.name);
                let kind = if entry.is_ppm { "PPM" } else { "BMP" };
                let val = format!("{} {} {}", kind, format_file_size(entry.size), entry.path);
                tree.list_item_in(
                    ID_FILE_ROW_BASE + row as u32,
                    ID_LIST_SIDEBAR,
                    layout::file_row_rect(row),
                    &lbl,
                    &val,
                    eng.selected_file == Some(idx),
                );
            }

            tree.textbox(
                ID_INPUT_FILENAME,
                layout::filename_input_rect(),
                "Save Filename",
                &eng.save_name,
                eng.filename_focused,
            );
            tree.button(
                ID_BTN_SIDEBAR_SAVE_BMP,
                layout::sidebar_save_bmp_rect(),
                "Export BMP",
                true,
                false,
            );
            tree.button(
                ID_BTN_SIDEBAR_SAVE_PPM,
                layout::sidebar_save_ppm_rect(),
                "Export PPM",
                true,
                false,
            );
        }
    }

    // Main canvas (Role::Canvas with CAP_COMMAND | CAP_SET_VALUE | CAP_SCROLL | CAP_ADJUST | CAP_INVOKE)
    let canvas_val = format!(
        "{} {}x{} @{}% | {} layers | {} [{}]",
        eng.source_label,
        eng.base.width,
        eng.base.height,
        eng.zoom_pct(),
        eng.annotations.len(),
        eng.tool.label(),
        eng.active_color_name()
    );
    let mut cst = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SET_VALUE
        | CAP_SCROLL
        | CAP_ADJUST
        | CAP_INVOKE;
    if !eng.filename_focused {
        cst |= ST_FOCUSED;
    }
    tree.push(
        ID_CANVAS_DOCUMENT,
        Role::Canvas,
        cst,
        layout::viewport_rect(),
        "Annotation Canvas",
        &canvas_val,
    );

    // Status bar readouts (deterministic — omits ephemeral pointer hover coordinates)
    tree.label_val(
        ID_STATUS_MSG,
        layout::status_msg_rect(),
        "Status",
        &eng.status_msg,
    );
    let dirty_mark = if eng.dirty { "*" } else { "" };
    let metrics = format!(
        "{}x{} | {}% | {} layers{} | U:{} R:{}",
        eng.base.width,
        eng.base.height,
        eng.zoom_pct(),
        eng.annotations.len(),
        dirty_mark,
        eng.undo_stack.len(),
        eng.redo_stack.len()
    );
    tree.label_val(
        ID_STATUS_METRICS,
        layout::status_metrics_rect(),
        "Canvas Summary",
        &metrics,
    );
    let active_tool_val = format!(
        "{} [{}] {}px {}",
        eng.tool.label(),
        eng.active_color_name(),
        eng.stroke.px(),
        eng.mode_toggle_label()
    );
    tree.label_val(
        ID_STATUS_TOOL,
        layout::status_tool_rect(),
        "Active Tool",
        &active_tool_val,
    );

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

fn handle_zoom_arg(eng: &mut SnapNoteEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "reset") || verb_eq(s, "100") || verb_eq(s, "100%") {
        eng.zoom_reset();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "in") || verb_eq(s, "inc") {
        eng.zoom_in();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "out") || verb_eq(s, "dec") {
        eng.zoom_out();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "min") {
        eng.set_zoom_pct(ZOOM_LEVELS[0]);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "max") {
        eng.set_zoom_pct(ZOOM_LEVELS[ZOOM_LEVELS.len() - 1]);
        return SemanticOutcome::Ok;
    }
    let clean = s.strip_suffix('%').unwrap_or(s).trim();
    let Some(next) = parse_adjust_delta(clean, eng.zoom_pct(), 25, 50, 200) else {
        return SemanticOutcome::Unsupported;
    };
    eng.set_zoom_pct(next);
    SemanticOutcome::Ok
}

fn handle_canvas_scroll(eng: &mut SnapNoteEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "up") {
        eng.pan_by(0, 32);
        eng.status_msg = format!("Pan ({},{})", eng.pan_x, eng.pan_y);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") {
        eng.pan_by(0, -32);
        eng.status_msg = format!("Pan ({},{})", eng.pan_x, eng.pan_y);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "left") {
        eng.pan_by(32, 0);
        eng.status_msg = format!("Pan ({},{})", eng.pan_x, eng.pan_y);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") {
        eng.pan_by(-32, 0);
        eng.status_msg = format!("Pan ({},{})", eng.pan_x, eng.pan_y);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "reset") || verb_eq(s, "home") || verb_eq(s, "top") {
        eng.pan_x = 0;
        eng.pan_y = 0;
        eng.status_msg = String::from("Pan reset (0,0)");
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "in") || verb_eq(s, "zoom_in") {
        eng.zoom_in();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "out") || verb_eq(s, "zoom_out") {
        eng.zoom_out();
        return SemanticOutcome::Ok;
    }
    let dx_arg = parse_kv_arg(s, "dx");
    let dy_arg = parse_kv_arg(s, "dy");
    if dx_arg.is_some() || dy_arg.is_some() {
        let dx = match dx_arg {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        let dy = match dy_arg {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        eng.pan_by(dx, dy);
        eng.status_msg = format!("Pan ({},{})", eng.pan_x, eng.pan_y);
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn handle_sidebar_scroll(eng: &mut SnapNoteEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let (cur, max_s, label) = match eng.sidebar_tab {
        SidebarTab::Layers => (
            eng.layer_scroll,
            eng.annotations.len().saturating_sub(SIDEBAR_VISIBLE_ROWS),
            "Layers",
        ),
        SidebarTab::Files => (
            eng.file_scroll,
            eng.file_entries.len().saturating_sub(SIDEBAR_VISIBLE_ROWS),
            "Files",
        ),
    };
    let next = if verb_eq(s, "up") {
        cur.saturating_sub(1)
    } else if verb_eq(s, "down") {
        (cur + 1).min(max_s)
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        cur.saturating_sub(SIDEBAR_VISIBLE_ROWS)
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        (cur + SIDEBAR_VISIBLE_ROWS).min(max_s)
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        0
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        max_s
    } else if let Some(v) = parse_adjust_delta(s, cur as i32, 1, 0, max_s as i32) {
        v.max(0) as usize
    } else {
        return SemanticOutcome::Unsupported;
    };
    match eng.sidebar_tab {
        SidebarTab::Layers => eng.layer_scroll = next,
        SidebarTab::Files => eng.file_scroll = next,
    }
    eng.status_msg = format!("{label} scroll {next}/{max_s}");
    eng.status_ok = true;
    SemanticOutcome::Ok
}

fn parse_color_idx(s: &str) -> Option<usize> {
    let t = s.trim();
    if let Ok(idx) = t.parse::<usize>() {
        return (idx < PALETTE.len()).then_some(idx);
    }
    PALETTE
        .iter()
        .position(|sw| sw.name.eq_ignore_ascii_case(t))
}

/// Execute a Semantic Control v3 command string against `SnapNoteEngine`.
pub fn execute_command(eng: &mut SnapNoteEngine, raw: &str) -> (SemanticOutcome, SemanticEffect) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }
    eng.filename_focused = false;

    if verb_eq(verb, "tool") {
        let a = args.trim();
        let tool = if verb_eq(a, "ink") {
            Some(ToolKind::Pen)
        } else if verb_eq(a, "pin") {
            Some(ToolKind::Step)
        } else if verb_eq(a, "hilite") {
            Some(ToolKind::Highlight)
        } else {
            ToolKind::from_id_str(&a.to_ascii_lowercase())
        };
        let Some(t) = tool else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        eng.set_tool(t);
        return (SemanticOutcome::Ok, SemanticEffect::PersistSession);
    }

    if verb_eq(verb, "draw") {
        let trimmed = args.trim();
        if trimmed.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        // Map `ink`/`pin` prefix inside `draw` too
        let (first, rest) = parse_command_line(trimmed);
        let mapped = if verb_eq(first, "ink") {
            format!("pen {rest}")
        } else if verb_eq(first, "pin") {
            format!("step {rest}")
        } else {
            String::from(trimmed)
        };
        return if eng.add_annotation_from_command(&mapped) {
            (SemanticOutcome::Ok, SemanticEffect::PersistSession)
        } else {
            (SemanticOutcome::Unsupported, SemanticEffect::None)
        };
    }

    if verb_eq(verb, "ink") {
        let rewritten = format!("pen {args}");
        return if eng.add_annotation_from_command(&rewritten) {
            (SemanticOutcome::Ok, SemanticEffect::PersistSession)
        } else {
            (SemanticOutcome::Unsupported, SemanticEffect::None)
        };
    }

    if verb_eq(verb, "pin") {
        let rewritten = format!("step {args}");
        return if eng.add_annotation_from_command(&rewritten) {
            (SemanticOutcome::Ok, SemanticEffect::PersistSession)
        } else {
            (SemanticOutcome::Unsupported, SemanticEffect::None)
        };
    }

    if verb_eq(verb, "arrow")
        || verb_eq(verb, "rect")
        || verb_eq(verb, "highlight")
        || verb_eq(verb, "hilite")
        || verb_eq(verb, "pen")
        || verb_eq(verb, "redact")
        || verb_eq(verb, "step")
        || verb_eq(verb, "line")
    {
        return if eng.add_annotation_from_command(raw) {
            (SemanticOutcome::Ok, SemanticEffect::PersistSession)
        } else {
            (SemanticOutcome::Unsupported, SemanticEffect::None)
        };
    }

    if verb_eq(verb, "color") {
        let Some(idx) = parse_color_idx(args) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        eng.set_color(idx);
        return (SemanticOutcome::Ok, SemanticEffect::PersistSession);
    }

    if verb_eq(verb, "stroke") {
        let a = args.trim();
        let sw = if verb_eq(a, "inc") || verb_eq(a, "next") || a == "+" {
            eng.stroke.next()
        } else if verb_eq(a, "dec") || verb_eq(a, "prev") || a == "-" {
            eng.stroke.prev()
        } else if verb_eq(a, "thin") || verb_eq(a, "s") || a == "2" {
            StrokeWidth::Thin
        } else if verb_eq(a, "medium") || verb_eq(a, "med") || verb_eq(a, "m") || a == "4" {
            StrokeWidth::Medium
        } else if verb_eq(a, "thick") || verb_eq(a, "large") || verb_eq(a, "l") || a == "7" {
            StrokeWidth::Thick
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        eng.set_stroke(sw);
        return (SemanticOutcome::Ok, SemanticEffect::PersistSession);
    }

    if verb_eq(verb, "mode") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            eng.toggle_mode();
        } else if verb_eq(a, "fill") {
            eng.rect_fill = true;
            eng.status_msg = String::from("Rect style: Filled Tint");
        } else if verb_eq(a, "line") || verb_eq(a, "outline") {
            eng.rect_fill = false;
            eng.status_msg = String::from("Rect style: Outline Only");
        } else if verb_eq(a, "mosaic") {
            eng.redact_style = RedactStyle::Mosaic;
            eng.status_msg = String::from("Redact mode: Mosaic");
        } else if verb_eq(a, "solid") {
            eng.redact_style = RedactStyle::Solid;
            eng.status_msg = String::from("Redact mode: Solid");
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.status_ok = true;
        return (SemanticOutcome::Ok, SemanticEffect::PersistSession);
    }

    if verb_eq(verb, "template") || verb_eq(verb, "tpl") {
        let Some(tpl) = TemplateKind::from_id_str(&args.trim().to_ascii_lowercase()) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        eng.load_template(tpl);
        eng.layer_scroll = 0;
        return (SemanticOutcome::Ok, SemanticEffect::PersistSession);
    }

    if verb_eq(verb, "zoom") {
        return (handle_zoom_arg(eng, args), SemanticEffect::None);
    }

    if verb_eq(verb, "pan") {
        return (handle_canvas_scroll(eng, args), SemanticEffect::None);
    }

    if verb_eq(verb, "undo") {
        let changed = eng.undo();
        let eff = if changed {
            SemanticEffect::PersistSession
        } else {
            SemanticEffect::None
        };
        return (SemanticOutcome::Ok, eff);
    }

    if verb_eq(verb, "redo") {
        let changed = eng.redo();
        let eff = if changed {
            SemanticEffect::PersistSession
        } else {
            SemanticEffect::None
        };
        return (SemanticOutcome::Ok, eff);
    }

    if verb_eq(verb, "clear") {
        let changed = eng.clear_annotations();
        eng.layer_scroll = 0;
        let eff = if changed {
            SemanticEffect::PersistSession
        } else {
            SemanticEffect::None
        };
        return (SemanticOutcome::Ok, eff);
    }

    if verb_eq(verb, "layer.select") {
        let a = args.trim();
        if verb_eq(a, "next") {
            eng.select_next_layer();
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(a, "prev") {
            eng.select_prev_layer();
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        let Ok(row) = a.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        if eng.visible_layer_to_index(row).is_none() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.select_visible_layer(row);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "layer.delete") {
        let a = args.trim();
        let changed = if a.is_empty() {
            eng.delete_selected_layer()
        } else {
            let Ok(row) = a.parse::<usize>() else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            };
            match eng.visible_layer_to_index(row) {
                Some(idx) => eng.delete_layer_by_index(idx),
                None => return (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        };
        let eff = if changed {
            SemanticEffect::PersistSession
        } else {
            SemanticEffect::None
        };
        return (SemanticOutcome::Ok, eff);
    }

    if verb_eq(verb, "tab") {
        let a = args.trim();
        if verb_eq(a, "layers") {
            eng.sidebar_tab = SidebarTab::Layers;
            eng.status_msg = format!("Layers panel ({} annotation(s))", eng.annotations.len());
            eng.status_ok = true;
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(a, "files") {
            eng.sidebar_tab = SidebarTab::Files;
            eng.status_msg = format!("Files panel ({})", eng.browse_dir.path());
            eng.status_ok = true;
            return (SemanticOutcome::Ok, SemanticEffect::RefreshFiles);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "dir") {
        let a = args.trim();
        if verb_eq(a, "home") || a == "/home" {
            eng.browse_dir = BrowseDir::Home;
        } else if verb_eq(a, "appdata") {
            eng.browse_dir = BrowseDir::AppData;
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.file_scroll = 0;
        eng.status_msg = format!("Browsing {}", eng.browse_dir.path());
        eng.status_ok = true;
        return (SemanticOutcome::Ok, SemanticEffect::RefreshFiles);
    }

    if verb_eq(verb, "files.refresh") {
        eng.status_msg = format!("Reloading {}...", eng.browse_dir.path());
        eng.status_ok = true;
        return (SemanticOutcome::Ok, SemanticEffect::RefreshFiles);
    }

    if verb_eq(verb, "file.open") {
        let a = unquote_if_wrapped(args);
        if a.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let idx = if let Ok(i) = a.parse::<usize>() {
            (i < eng.file_entries.len()).then_some(i)
        } else {
            eng.file_entries
                .iter()
                .position(|e| e.name.eq_ignore_ascii_case(a))
        };
        let Some(i) = idx else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        let name = eng.file_entries[i].name.clone();
        eng.selected_file = Some(i);
        eng.status_msg = format!("Opening {name}...");
        eng.status_ok = true;
        return (SemanticOutcome::Ok, SemanticEffect::OpenFile(i));
    }

    if verb_eq(verb, "filename") {
        let name = unquote_if_wrapped(args);
        if name.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.set_save_name(name);
        return (SemanticOutcome::Ok, SemanticEffect::PersistSession);
    }

    if verb_eq(verb, "export.bmp") || verb_eq(verb, "save.bmp") || verb_eq(verb, "save") {
        eng.status_msg = format!("Saving BMP ({})...", eng.save_name);
        eng.status_ok = true;
        return (SemanticOutcome::Ok, SemanticEffect::SaveBmp);
    }

    if verb_eq(verb, "export.ppm") || verb_eq(verb, "save.ppm") {
        eng.status_msg = format!("Saving PPM ({})...", eng.save_name);
        eng.status_ok = true;
        return (SemanticOutcome::Ok, SemanticEffect::SavePpm);
    }

    if verb_eq(verb, "help") {
        eng.status_msg = String::from(
            "Cmds: tool draw arrow rect highlight ink redact pin line color stroke mode template zoom pan undo/redo export.bmp/ppm",
        );
        eng.status_ok = true;
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(eng);
        eng.status_msg = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        eng.status_ok = true;
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "status") {
        eng.status_msg = format!(
            "{} {}x{} | {}% | {} layers | {} [{}] | {}",
            eng.source_label,
            eng.base.width,
            eng.base.height,
            eng.zoom_pct(),
            eng.annotations.len(),
            eng.tool.label(),
            eng.active_color_name(),
            eng.save_name
        );
        eng.status_ok = true;
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    (SemanticOutcome::Unsupported, SemanticEffect::None)
}

/// Pure host-testable semantic action handler returning both `SemanticOutcome` and any OS side-effect.
pub fn handle_semantic_act_with_effect(
    eng: &mut SnapNoteEngine,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    // Root Command/Action Controller (NID_APP_CTL = 1)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(eng, cmd)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // Any action outside the filename textbox unfocuses filename input cleanly.
    let unfocus_if_other = |e: &mut SnapNoteEngine, nid: u32| {
        if nid != ID_INPUT_FILENAME {
            e.filename_focused = false;
        }
    };

    // 7 Annotation Tools
    if (ID_TOOL_BASE..ID_TOOL_BASE + ToolKind::ALL.len() as u32).contains(&node_id) {
        let idx = (node_id - ID_TOOL_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                unfocus_if_other(eng, node_id);
                eng.set_tool(ToolKind::ALL[idx]);
                (SemanticOutcome::Ok, SemanticEffect::PersistSession)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // 8 Color Swatches
    if (ID_COLOR_BASE..ID_COLOR_BASE + PALETTE.len() as u32).contains(&node_id) {
        let idx = (node_id - ID_COLOR_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                unfocus_if_other(eng, node_id);
                eng.set_color(idx);
                (SemanticOutcome::Ok, SemanticEffect::PersistSession)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // 3 Stroke Sizes
    if (ID_STROKE_BASE..ID_STROKE_BASE + StrokeWidth::ALL.len() as u32).contains(&node_id) {
        let idx = (node_id - ID_STROKE_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                unfocus_if_other(eng, node_id);
                eng.set_stroke(StrokeWidth::ALL[idx]);
                (SemanticOutcome::Ok, SemanticEffect::PersistSession)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // 4 Templates
    if (ID_TPL_BASE..ID_TPL_BASE + TemplateKind::ALL.len() as u32).contains(&node_id) {
        let idx = (node_id - ID_TPL_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                unfocus_if_other(eng, node_id);
                eng.load_template(TemplateKind::ALL[idx]);
                eng.layer_scroll = 0;
                (SemanticOutcome::Ok, SemanticEffect::PersistSession)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // Visible Layer Rows (only active on Layers tab)
    if (ID_LAYER_ROW_BASE..ID_LAYER_ROW_BASE + SIDEBAR_VISIBLE_ROWS as u32).contains(&node_id) {
        if eng.sidebar_tab != SidebarTab::Layers {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        }
        if let SemanticAction::Scroll(arg) = action {
            return (handle_sidebar_scroll(eng, arg), SemanticEffect::None);
        }
        let row = (node_id - ID_LAYER_ROW_BASE) as usize;
        if eng.visible_layer_to_index(row).is_none() {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        }
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                unfocus_if_other(eng, node_id);
                eng.select_visible_layer(row);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // Visible Layer Delete Buttons (only active on Layers tab)
    if (ID_LAYER_DEL_BASE..ID_LAYER_DEL_BASE + SIDEBAR_VISIBLE_ROWS as u32).contains(&node_id) {
        if eng.sidebar_tab != SidebarTab::Layers {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        }
        let row = (node_id - ID_LAYER_DEL_BASE) as usize;
        let Some(idx) = eng.visible_layer_to_index(row) else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        return match action {
            SemanticAction::Invoke => {
                unfocus_if_other(eng, node_id);
                eng.delete_layer_by_index(idx);
                (SemanticOutcome::Ok, SemanticEffect::PersistSession)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // Visible File Rows (only active on Files tab)
    if (ID_FILE_ROW_BASE..ID_FILE_ROW_BASE + SIDEBAR_VISIBLE_ROWS as u32).contains(&node_id) {
        if eng.sidebar_tab != SidebarTab::Files {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        }
        if let SemanticAction::Scroll(arg) = action {
            return (handle_sidebar_scroll(eng, arg), SemanticEffect::None);
        }
        let row = (node_id - ID_FILE_ROW_BASE) as usize;
        let Some(idx) = eng.visible_file_to_index(row) else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        let name = eng.file_entries[idx].name.clone();
        return match action {
            SemanticAction::Select | SemanticAction::Focus => {
                unfocus_if_other(eng, node_id);
                eng.selected_file = Some(idx);
                eng.status_msg = format!("Selected {name} (Invoke/Enter to open)");
                eng.status_ok = true;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Invoke => {
                unfocus_if_other(eng, node_id);
                eng.selected_file = Some(idx);
                eng.status_msg = format!("Opening {name}...");
                eng.status_ok = true;
                (SemanticOutcome::Ok, SemanticEffect::OpenFile(idx))
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    match node_id {
        ID_TAB_LAYERS => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                unfocus_if_other(eng, node_id);
                eng.sidebar_tab = SidebarTab::Layers;
                eng.status_msg = format!("Layers panel ({} annotation(s))", eng.annotations.len());
                eng.status_ok = true;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        ID_TAB_FILES => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                unfocus_if_other(eng, node_id);
                eng.sidebar_tab = SidebarTab::Files;
                eng.status_msg = format!("Files panel ({})", eng.browse_dir.path());
                eng.status_ok = true;
                (SemanticOutcome::Ok, SemanticEffect::RefreshFiles)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        ID_LIST_SIDEBAR => match action {
            SemanticAction::Scroll(arg) => (handle_sidebar_scroll(eng, arg), SemanticEffect::None),
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        ID_DIR_HOME | ID_DIR_APPDATA => {
            if eng.sidebar_tab != SidebarTab::Files {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    unfocus_if_other(eng, node_id);
                    eng.browse_dir = if node_id == ID_DIR_HOME {
                        BrowseDir::Home
                    } else {
                        BrowseDir::AppData
                    };
                    eng.file_scroll = 0;
                    eng.status_msg = format!("Browsing {}", eng.browse_dir.path());
                    eng.status_ok = true;
                    (SemanticOutcome::Ok, SemanticEffect::RefreshFiles)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        ID_BTN_REFRESH_FILES => {
            if eng.sidebar_tab != SidebarTab::Files {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    unfocus_if_other(eng, node_id);
                    eng.status_msg = format!("Reloading {}...", eng.browse_dir.path());
                    eng.status_ok = true;
                    (SemanticOutcome::Ok, SemanticEffect::RefreshFiles)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        ID_BTN_UNDO => match action {
            SemanticAction::Invoke => {
                unfocus_if_other(eng, node_id);
                let changed = eng.undo();
                let eff = if changed {
                    SemanticEffect::PersistSession
                } else {
                    SemanticEffect::None
                };
                (SemanticOutcome::Ok, eff)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        ID_BTN_REDO => match action {
            SemanticAction::Invoke => {
                unfocus_if_other(eng, node_id);
                let changed = eng.redo();
                let eff = if changed {
                    SemanticEffect::PersistSession
                } else {
                    SemanticEffect::None
                };
                (SemanticOutcome::Ok, eff)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        ID_BTN_CLEAR => match action {
            SemanticAction::Invoke => {
                unfocus_if_other(eng, node_id);
                let changed = eng.clear_annotations();
                eng.layer_scroll = 0;
                let eff = if changed {
                    SemanticEffect::PersistSession
                } else {
                    SemanticEffect::None
                };
                (SemanticOutcome::Ok, eff)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        ID_BTN_SAVE_BMP => match action {
            SemanticAction::Invoke => {
                unfocus_if_other(eng, node_id);
                eng.status_msg = format!("Saving BMP ({})...", eng.save_name);
                eng.status_ok = true;
                (SemanticOutcome::Ok, SemanticEffect::SaveBmp)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        ID_BTN_SAVE_PPM => match action {
            SemanticAction::Invoke => {
                unfocus_if_other(eng, node_id);
                eng.status_msg = format!("Saving PPM ({})...", eng.save_name);
                eng.status_ok = true;
                (SemanticOutcome::Ok, SemanticEffect::SavePpm)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        ID_BTN_SIDEBAR_SAVE_BMP => {
            if eng.sidebar_tab != SidebarTab::Files {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    unfocus_if_other(eng, node_id);
                    eng.status_msg = format!("Exporting BMP ({})...", eng.save_name);
                    eng.status_ok = true;
                    (SemanticOutcome::Ok, SemanticEffect::SaveBmp)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        ID_BTN_SIDEBAR_SAVE_PPM => {
            if eng.sidebar_tab != SidebarTab::Files {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    unfocus_if_other(eng, node_id);
                    eng.status_msg = format!("Exporting PPM ({})...", eng.save_name);
                    eng.status_ok = true;
                    (SemanticOutcome::Ok, SemanticEffect::SavePpm)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        ID_CHK_MODE_TOGGLE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                unfocus_if_other(eng, node_id);
                eng.toggle_mode();
                (SemanticOutcome::Ok, SemanticEffect::PersistSession)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        ID_BTN_ZOOM_OUT => match action {
            SemanticAction::Invoke => {
                unfocus_if_other(eng, node_id);
                eng.zoom_out();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Adjust(arg) => (handle_zoom_arg(eng, arg), SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        ID_BTN_ZOOM_RESET => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                unfocus_if_other(eng, node_id);
                eng.zoom_reset();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                (handle_zoom_arg(eng, arg), SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        ID_BTN_ZOOM_IN => match action {
            SemanticAction::Invoke => {
                unfocus_if_other(eng, node_id);
                eng.zoom_in();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Adjust(arg) => (handle_zoom_arg(eng, arg), SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        ID_INPUT_FILENAME => {
            if eng.sidebar_tab != SidebarTab::Files {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Focus | SemanticAction::Invoke => {
                    eng.filename_focused = true;
                    eng.status_msg = String::from("Editing filename — Enter to save, Esc done");
                    eng.status_ok = true;
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::SetValue(text) => {
                    eng.filename_focused = true;
                    eng.set_save_name(text);
                    (SemanticOutcome::Ok, SemanticEffect::PersistSession)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        ID_CANVAS_DOCUMENT => match action {
            SemanticAction::Focus => {
                eng.filename_focused = false;
                eng.status_msg = format!(
                    "Canvas focused — Tool: {} [{}]",
                    eng.tool.label(),
                    eng.active_color_name()
                );
                eng.status_ok = true;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Invoke => {
                eng.filename_focused = false;
                if eng.add_quick_annotation() {
                    (SemanticOutcome::Ok, SemanticEffect::PersistSession)
                } else {
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            }
            SemanticAction::Scroll(arg) => {
                eng.filename_focused = false;
                (handle_canvas_scroll(eng, arg), SemanticEffect::None)
            }
            SemanticAction::Adjust(arg) => {
                eng.filename_focused = false;
                (handle_zoom_arg(eng, arg), SemanticEffect::None)
            }
            SemanticAction::Command(cmd) => {
                eng.filename_focused = false;
                execute_command(eng, cmd)
            }
            SemanticAction::SetValue(cmd) => {
                eng.filename_focused = false;
                if eng.add_annotation_from_command(cmd) {
                    (SemanticOutcome::Ok, SemanticEffect::PersistSession)
                } else {
                    execute_command(eng, cmd)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        ID_HEADING_TITLE
        | ID_STATUS_MSG
        | ID_STATUS_METRICS
        | ID_STATUS_TOOL
        | ID_PANEL_STUDIO_INFO => (SemanticOutcome::Unsupported, SemanticEffect::None),
        _ => (SemanticOutcome::NotFound, SemanticEffect::None),
    }
}

/// Convenience wrapper matching the canonical `handle_semantic_act(...) -> SemanticOutcome` signature.
#[cfg_attr(target_os = "none", allow(dead_code))]
pub fn handle_semantic_act(
    eng: &mut SnapNoteEngine,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    handle_semantic_act_with_effect(eng, node_id, action).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role,
        SCHEMA_JSON_MAX, ST_CHECKED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED,
    };
    use crate::engine::FileEntry;
    use crate::layout::{WIN_H, WIN_W};

    fn assert_unique_interactive_labels(tree: &SemanticTree) {
        let mut labels: Vec<&str> = Vec::new();
        for n in tree.nodes() {
            if (n.states & ST_INTERACTIVE) != 0 {
                assert!(
                    !labels.contains(&n.label.as_str()),
                    "duplicate interactive semantic label: '{}' (node {})",
                    n.label,
                    n.id
                );
                labels.push(n.label.as_str());
            }
        }
    }

    #[test]
    fn semantic_tree_valid_v3_on_default_and_alternate_states() {
        let mut eng = SnapNoteEngine::new_demo();

        // 1. Default demo state (Layers tab, 6 annotations)
        let t_default = build_semantic_tree(&eng);
        t_default.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_default);
        assert_eq!(t_default.find(NID_APP_CTL).unwrap().label, "SnapNote Control");
        assert!(t_default.len() >= 45 && t_default.len() <= app_semantic::MAX_NODES);
        assert_eq!(t_default.find(ID_STATUS_MSG).unwrap().label, "Status");
        assert!(t_default.find(ID_STATUS_METRICS).unwrap().value.contains("6 layers"));
        assert!(t_default.find(ID_TAB_LAYERS).unwrap().states & ST_SELECTED != 0);
        assert!(t_default.find(ID_INPUT_FILENAME).is_none());
        assert_eq!(
            t_default.find(ID_LAYER_ROW_BASE).unwrap().parent_id,
            ID_LIST_SIDEBAR
        );
        assert_eq!(t_default.find(ID_CANVAS_DOCUMENT).unwrap().role, Role::Canvas);

        // 2. Files tab with populated files + focused filename input
        eng.sidebar_tab = SidebarTab::Files;
        eng.filename_focused = true;
        eng.file_entries = alloc::vec![
            FileEntry {
                name: String::from("shot_01.bmp"),
                path: String::from("/home/shot_01.bmp"),
                size: 604854,
                is_ppm: false,
            },
            FileEntry {
                name: String::from("diagram.ppm"),
                path: String::from("/home/diagram.ppm"),
                size: 20480,
                is_ppm: true,
            },
        ];
        let t_files = build_semantic_tree(&eng);
        t_files.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_files);
        let input = t_files.find(ID_INPUT_FILENAME).expect("filename textbox visible");
        assert_eq!(input.role, Role::Textbox);
        assert_eq!(input.value, "snapnote_01.bmp");
        assert_ne!(input.states & ST_FOCUSED, 0);
        assert_eq!(
            t_files.find(ID_FILE_ROW_BASE).unwrap().parent_id,
            ID_LIST_SIDEBAR
        );
        assert!(t_files.find(ID_FILE_ROW_BASE + 1).is_some());

        // 3. Alternate templates & Rect Fill mode & >8 annotations (capped to 8 visible rows)
        eng.sidebar_tab = SidebarTab::Layers;
        eng.load_template(TemplateKind::DarkBoard);
        eng.set_tool(ToolKind::Rect);
        eng.toggle_mode(); // Rect Fill ON
        for _ in 0..10 {
            assert!(eng.add_quick_annotation());
        }
        let t_many = build_semantic_tree(&eng);
        t_many.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_many);
        let chk = t_many.find(ID_CHK_MODE_TOGGLE).expect("mode checkbox");
        assert_eq!(chk.role, Role::Checkbox);
        assert_eq!(chk.label, "Rect: Fill");
        assert_ne!(chk.states & ST_CHECKED, 0);
        assert!(t_many.find(ID_LAYER_ROW_BASE + 7).is_some());
        assert!(t_many.find(ID_LAYER_ROW_BASE + 8).is_none());
    }

    #[test]
    fn semantic_actions_all_8_variants_and_not_found() {
        let mut eng = SnapNoteEngine::new_demo();

        // Unknown ID -> NotFound
        assert_eq!(
            handle_semantic_act(&mut eng, 999_999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        // Inactive-tab node -> NotFound
        assert_eq!(
            handle_semantic_act(&mut eng, ID_INPUT_FILENAME, SemanticAction::Focus),
            SemanticOutcome::NotFound
        );

        // Select tool (Highlight = index 2)
        assert_eq!(
            handle_semantic_act(&mut eng, ID_TOOL_BASE + 2, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.tool, ToolKind::Highlight);

        // Select color swatch (Cyan = index 3) and stroke (L = index 2)
        assert_eq!(
            handle_semantic_act(&mut eng, ID_COLOR_BASE + 3, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.color_idx, 3);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_STROKE_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.stroke, StrokeWidth::Thick);

        // Toggle mode checkbox (Redact Mosaic -> Solid)
        assert_eq!(eng.redact_style, RedactStyle::Mosaic);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_CHK_MODE_TOGGLE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.redact_style, RedactStyle::Solid);

        // Unsupported action type on a button
        assert_eq!(
            handle_semantic_act(&mut eng, ID_BTN_ZOOM_IN, SemanticAction::Toggle),
            SemanticOutcome::Unsupported
        );

        // Invoke Zoom In, Adjust Slider, Reset
        assert_eq!(
            handle_semantic_act(&mut eng, ID_BTN_ZOOM_IN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.zoom_pct(), 150);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_BTN_ZOOM_RESET, SemanticAction::Adjust("inc")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.zoom_pct(), 200);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_BTN_ZOOM_RESET, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.zoom_pct(), 100);

        // Scroll on Canvas and Sidebar ScrollArea
        assert_eq!(
            handle_semantic_act(&mut eng, ID_CANVAS_DOCUMENT, SemanticAction::Scroll("dx=40 dy=-20")),
            SemanticOutcome::Ok
        );
        assert_eq!((eng.pan_x, eng.pan_y), (40, -20));
        assert_eq!(
            handle_semantic_act(&mut eng, ID_CANVAS_DOCUMENT, SemanticAction::Scroll("reset")),
            SemanticOutcome::Ok
        );
        assert_eq!((eng.pan_x, eng.pan_y), (0, 0));
        assert_eq!(
            handle_semantic_act(&mut eng, ID_CANVAS_DOCUMENT, SemanticAction::Adjust("150")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.zoom_pct(), 150);

        // Canvas Focus, Invoke (quick annotate), SetValue (structured command), and Undo/Redo
        assert_eq!(
            handle_semantic_act(&mut eng, ID_CANVAS_DOCUMENT, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        let before = eng.annotations.len();
        assert_eq!(
            handle_semantic_act(&mut eng, ID_CANVAS_DOCUMENT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.annotations.len(), before + 1);

        assert_eq!(
            handle_semantic_act(
                &mut eng,
                ID_CANVAS_DOCUMENT,
                SemanticAction::SetValue("arrow 80,220 240,120")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.annotations.len(), before + 2);
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                ID_CANVAS_DOCUMENT,
                SemanticAction::SetValue("not_valid_coords")
            ),
            SemanticOutcome::Unsupported
        );

        // Add enough layers to verify sidebar scrolling
        for _ in 0..4 {
            assert!(eng.add_quick_annotation());
        }
        assert_eq!(
            handle_semantic_act(&mut eng, ID_LIST_SIDEBAR, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.layer_scroll, 1);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_LIST_SIDEBAR, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.layer_scroll, 0);

        // Undo & Redo
        let count_now = eng.annotations.len();
        assert_eq!(
            handle_semantic_act(&mut eng, ID_BTN_UNDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.annotations.len(), count_now - 1);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_BTN_REDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.annotations.len(), count_now);

        // Select and Delete top visible layer
        assert_eq!(
            handle_semantic_act(&mut eng, ID_LAYER_ROW_BASE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert!(eng.selected_layer.is_some());
        assert_eq!(
            handle_semantic_act(&mut eng, ID_LAYER_DEL_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.annotations.len(), count_now - 1);

        // Switch to Files tab, Focus & SetValue on Save Filename textbox, and Export BMP effect
        let (out, eff) =
            handle_semantic_act_with_effect(&mut eng, ID_TAB_FILES, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eff, SemanticEffect::RefreshFiles);
        assert_eq!(eng.sidebar_tab, SidebarTab::Files);

        assert_eq!(
            handle_semantic_act(&mut eng, ID_INPUT_FILENAME, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert!(eng.filename_focused);

        assert_eq!(
            handle_semantic_act(
                &mut eng,
                ID_INPUT_FILENAME,
                SemanticAction::SetValue("qa_capture_02.bmp")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.save_name, "qa_capture_02.bmp");

        let (out_save, eff_save) = handle_semantic_act_with_effect(
            &mut eng,
            ID_BTN_SIDEBAR_SAVE_BMP,
            SemanticAction::Invoke,
        );
        assert_eq!(out_save, SemanticOutcome::Ok);
        assert_eq!(eff_save, SemanticEffect::SaveBmp);

        // Fingerprint changes when state changes
        let fp1 = build_semantic_tree(&eng).fingerprint();
        assert_eq!(
            handle_semantic_act(&mut eng, ID_TPL_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        let fp2 = build_semantic_tree(&eng).fingerprint();
        assert_ne!(fp1, fp2);
    }

    #[test]
    fn app_ctl_commands_set_value_fallback_logger_and_schema_sync() {
        let mut eng = SnapNoteEngine::new_demo();
        eng.record_startup(50, "demo");
        eng.file_entries = alloc::vec![FileEntry {
            name: String::from("note_01.bmp"),
            path: String::from("/home/note_01.bmp"),
            size: 12345,
            is_ppm: false,
        }];

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::SetValue("ink 20,20 60,40 100,30")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.annotations.len(), 7);

        // Draw commands: pin, arrow, rect, highlight, redact, line, draw
        for cmd in [
            "pin 150,90",
            "arrow 40,40 180,100",
            "rect 50,50 160,120",
            "highlight 30,200 220,220",
            "redact 40,140 180,170",
            "line 20,300 200,300",
            "draw pin 220,120",
        ] {
            assert_eq!(
                handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "command failed: {cmd}"
            );
        }
        assert_eq!(eng.annotations.len(), 14);

        // Tool, color, stroke, mode, zoom, pan, layer.*, undo/redo, clear, template
        assert_eq!(handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("tool highlight")), SemanticOutcome::Ok);
        assert_eq!(eng.tool, ToolKind::Highlight);
        assert_eq!(handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("color emerald")), SemanticOutcome::Ok);
        assert_eq!(eng.color_idx, 2);
        assert_eq!(handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("stroke l")), SemanticOutcome::Ok);
        assert_eq!(eng.stroke, StrokeWidth::Thick);
        assert_eq!(handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("mode solid")), SemanticOutcome::Ok);
        assert_eq!(eng.redact_style, RedactStyle::Solid);
        assert_eq!(handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("zoom 150")), SemanticOutcome::Ok);
        assert_eq!(eng.zoom_pct(), 150);
        assert_eq!(handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("pan dx=20 dy=-10")), SemanticOutcome::Ok);
        assert_eq!((eng.pan_x, eng.pan_y), (20, -10));
        assert_eq!(handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("layer.select 0")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("layer.delete")), SemanticOutcome::Ok);
        assert_eq!(eng.annotations.len(), 13);
        assert_eq!(handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("undo")), SemanticOutcome::Ok);
        assert_eq!(eng.annotations.len(), 14);
        assert_eq!(handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("redo")), SemanticOutcome::Ok);
        assert_eq!(eng.annotations.len(), 13);
        assert_eq!(handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("clear")), SemanticOutcome::Ok);
        assert!(eng.annotations.is_empty());
        assert_eq!(handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("template grid")), SemanticOutcome::Ok);
        assert_eq!(eng.active_template, Some(TemplateKind::DotGrid));

        // Tab, dir, files, filename, exports, help, schema, status
        assert_eq!(
            handle_semantic_act_with_effect(&mut eng, NID_APP_CTL, SemanticAction::Command("tab files")),
            (SemanticOutcome::Ok, SemanticEffect::RefreshFiles)
        );
        assert_eq!(
            handle_semantic_act_with_effect(&mut eng, NID_APP_CTL, SemanticAction::Command("dir appdata")),
            (SemanticOutcome::Ok, SemanticEffect::RefreshFiles)
        );
        assert_eq!(
            handle_semantic_act_with_effect(&mut eng, NID_APP_CTL, SemanticAction::Command("files.refresh")),
            (SemanticOutcome::Ok, SemanticEffect::RefreshFiles)
        );
        assert_eq!(
            handle_semantic_act_with_effect(&mut eng, NID_APP_CTL, SemanticAction::Command("file.open 0")),
            (SemanticOutcome::Ok, SemanticEffect::OpenFile(0))
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("filename release_note.bmp")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.save_name, "release_note.bmp");
        assert_eq!(
            handle_semantic_act_with_effect(&mut eng, NID_APP_CTL, SemanticAction::Command("export.bmp")),
            (SemanticOutcome::Ok, SemanticEffect::SaveBmp)
        );
        assert_eq!(
            handle_semantic_act_with_effect(&mut eng, NID_APP_CTL, SemanticAction::Command("export.ppm")),
            (SemanticOutcome::Ok, SemanticEffect::SavePpm)
        );
        assert_eq!(handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("help")), SemanticOutcome::Ok);
        assert!(eng.status_msg.contains("ink"));
        assert_eq!(handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("schema")), SemanticOutcome::Ok);
        assert!(eng.status_msg.contains("Schema v3"));
        assert_eq!(handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("status")), SemanticOutcome::Ok);
        assert!(eng.status_msg.contains("release_note.bmp"));

        // Malformed commands return Unsupported cleanly
        for bad in ["", "unknown", "tool laser", "color magenta", "stroke xl", "template neon", "dir bogus"] {
            assert_eq!(
                handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {bad:?}"
            );
        }

        // dispatch_action_logged + bounded/redacted logger contract
        let pre_tree = build_semantic_tree(&eng);
        let mut log = core::mem::replace(&mut eng.sem_log, SemanticLogger::new("snapnote"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            99,
            Some(SemanticAction::SetValue("template demo")),
            &mut log,
            1500,
            Some(&pre_tree),
            |nid, act| handle_semantic_act(&mut eng, nid, act),
        );
        let domain = core::mem::replace(&mut eng.sem_log, log);
        merge_semantic_log(&mut eng.sem_log, &domain);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.sem_log.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(eng.sem_log.last().unwrap().target, "SnapNote Control");
        assert_logger_bounded_and_redacted(&mut eng.sem_log);

        // Checked-in semantic.schema.json valid, <= 8 KiB, and synced
        let fresh = SnapNoteEngine::new_demo();
        let js = schema_json(&fresh);
        assert!(js.len() <= SCHEMA_JSON_MAX, "snapnote schema_json exceeded 8 KiB: {}", js.len());
        assert!(js.contains("\"app_id\":\"snapnote\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(js.contains(&needle), "missing command verb {}", cmd.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(disk, js, "checked-in snapnote/semantic.schema.json must match schema_json()");
    }
}
