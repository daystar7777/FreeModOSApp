//! FigStudio Pro — Complete OS-Native Semantic Control v3 tree builder, command schema,
//! bounded semantic logging integration, and `OP_SEMANTIC_ACT` router.
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::{format, string::String, vec::Vec};
use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, LogActor, Role,
    SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND,
    CAP_INVOKE, CAP_SCROLL, CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED,
    ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{now_ms, AlignKind, Document, FocusField, InspectorTab, StudioMode, ToolKind};
use crate::layout::{
    self, MAX_VISIBLE_FILES, MAX_VISIBLE_LAYERS, MAX_VISIBLE_LINK_TARGETS, MAX_VISIBLE_SCREENS,
    STATUS_RECT, VIEWPORT_RECT,
};
use crate::model::{
    token_name, AutoLayoutMode, ComponentKind, FramePreset, NodeKind, DESIGN_TOKENS, TOKEN_COUNT,
};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 is reserved)
pub const NID_NEW: u32 = 10;
pub const NID_SAVE_JSON: u32 = 11;
pub const NID_LOAD_JSON: u32 = 12;
pub const NID_EXPORT_HTML: u32 = 13;
pub const NID_EXPORT_SVG: u32 = 14;
pub const NID_EXPORT_PNG: u32 = 15;
pub const NID_UNDO: u32 = 16;
pub const NID_REDO: u32 = 17;
pub const NID_DUP: u32 = 18;
pub const NID_DEL: u32 = 19;
pub const NID_ALIGN_BASE: u32 = 20; // 20..=25
pub const NID_ZOOM_OUT: u32 = 26;
pub const NID_ZOOM_FIT: u32 = 27;
pub const NID_ZOOM_IN: u32 = 28;
pub const NID_FLOWS: u32 = 29;
pub const NID_PREVIEW_TOGGLE: u32 = 30;
pub const NID_PROTO_BACK: u32 = 31;

pub const NID_TOOL_BASE: u32 = 40; // 40..=47
pub const NID_PRESET_BASE: u32 = 50; // 50..=53
pub const NID_COMPONENT_BASE: u32 = 56; // 56..=59
pub const NID_TOKEN_BASE: u32 = 60; // 60..=67
pub const NID_SCREEN_JUMP_BASE: u32 = 70; // 70..=72
pub const NID_CANVAS_THEME: u32 = 74;
pub const NID_RESET_DEMO: u32 = 75;

pub const NID_TAB_DESIGN: u32 = 80;
pub const NID_TAB_PROTO: u32 = 81;
pub const NID_TAB_INSPECT: u32 = 82;

pub const NID_LAYERS_LIST: u32 = 88;
pub const NID_LAYER_ROW_BASE: u32 = 90; // 90..=94
pub const NID_SELECTED_INFO: u32 = 96;
pub const NID_AUTO_NONE: u32 = 97;
pub const NID_AUTO_VERT: u32 = 98;
pub const NID_AUTO_HORIZ: u32 = 99;
pub const NID_GAP_DOWN: u32 = 100;
pub const NID_GAP_UP: u32 = 101;
pub const NID_PAD_DOWN: u32 = 102;
pub const NID_PAD_UP: u32 = 103;
pub const NID_RAD_DOWN: u32 = 104;
pub const NID_RAD_UP: u32 = 105;
pub const NID_SHADOW_TOGGLE: u32 = 106;
pub const NID_BOLD_TOGGLE: u32 = 107;
pub const NID_NODE_TEXT: u32 = 108;
pub const NID_FILE_PATH: u32 = 109;
pub const NID_QUICK_SAVE: u32 = 110;
pub const NID_QUICK_HTML: u32 = 111;
pub const NID_GAP_SLIDER: u32 = 112;
pub const NID_PAD_SLIDER: u32 = 113;
pub const NID_RAD_SLIDER: u32 = 114;

pub const NID_PROTO_BIG_TOGGLE: u32 = 120;
pub const NID_PROTO_INFO: u32 = 121;
pub const NID_PROTO_CYCLE_LINK: u32 = 122;
pub const NID_PROTO_TOGGLE_BACK: u32 = 123;
pub const NID_PROTO_CLEAR_LINK: u32 = 124;
pub const NID_PROTO_TARGET_BASE: u32 = 125; // 125..=128
pub const NID_PROTO_PREVIEW_BACK: u32 = 129;

pub const NID_INSPECT_CSS: u32 = 135;
pub const NID_INSPECT_TOKENS: u32 = 136;
pub const NID_INSPECT_HTML: u32 = 137;
pub const NID_INSPECT_SVG: u32 = 138;
pub const NID_INSPECT_PNG: u32 = 139;
pub const NID_INSPECT_SAVE: u32 = 140;
pub const NID_INSPECT_LOAD: u32 = 141;
pub const NID_INSPECT_REFRESH: u32 = 142;
pub const NID_FILES_LIST: u32 = 143;
pub const NID_FILE_ROW_BASE: u32 = 144; // 144..=145

pub const NID_CANVAS: u32 = 150;
pub const NID_STATUS: u32 = 151;

/// Complete declarative Semantic Control v3 command surface for FigStudio Pro.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "new",
        args: "",
        summary: "Create blank Mobile 390 project",
    },
    CommandSpec {
        verb: "reset_demo",
        args: "",
        summary: "Reset 3-screen starter prototype",
    },
    CommandSpec {
        verb: "tab",
        args: "<design|prototype|inspect>",
        summary: "Switch right inspector tab",
    },
    CommandSpec {
        verb: "tool",
        args: "<select|frame|button|text|input|card|avatar|badge>",
        summary: "Select tool or insert UI node",
    },
    CommandSpec {
        verb: "add.frame",
        args: "<desktop|mobile|tablet|card>",
        summary: "Add device screen frame preset",
    },
    CommandSpec {
        verb: "add.node",
        args: "<frame|button|text|input|card|avatar|badge> [text=<T>] [token=<0..7>]",
        summary: "Insert UI element into active frame",
    },
    CommandSpec {
        verb: "add.component",
        args: "<button|navbar|metric|input_group>",
        summary: "Insert reusable UI component",
    },
    CommandSpec {
        verb: "select",
        args: "<node_id>",
        summary: "Select node by ID",
    },
    CommandSpec {
        verb: "screen",
        args: "<idx|id>",
        summary: "Focus active or preview screen",
    },
    CommandSpec {
        verb: "layer.select",
        args: "<row>",
        summary: "Select layer by visible row",
    },
    CommandSpec {
        verb: "layer.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll inspector layers list",
    },
    CommandSpec {
        verb: "move",
        args: "dx=<N> dy=<N>",
        summary: "Nudge selected node by delta",
    },
    CommandSpec {
        verb: "resize",
        args: "w=<N> h=<N>",
        summary: "Resize selected node",
    },
    CommandSpec {
        verb: "text",
        args: "<TEXT>",
        summary: "Set text of selected node",
    },
    CommandSpec {
        verb: "token",
        args: "<0..7|name>",
        summary: "Apply design color token",
    },
    CommandSpec {
        verb: "align",
        args: "<left|center_h|right|top|center_v|bottom>",
        summary: "Align selected node in frame",
    },
    CommandSpec {
        verb: "autolayout",
        args: "<none|vertical|horizontal>",
        summary: "Set Auto-Layout flex direction",
    },
    CommandSpec {
        verb: "gap",
        args: "<+N|-N|=N|N>",
        summary: "Adjust Auto-Layout gap (0..64)",
    },
    CommandSpec {
        verb: "padding",
        args: "<+N|-N|=N|N>",
        summary: "Adjust Auto-Layout padding (0..64)",
    },
    CommandSpec {
        verb: "radius",
        args: "<+N|-N|=N|N>",
        summary: "Adjust corner radius (0..48)",
    },
    CommandSpec {
        verb: "shadow",
        args: "<on|off|toggle>",
        summary: "Toggle drop shadow on selection",
    },
    CommandSpec {
        verb: "bold",
        args: "<on|off|toggle>",
        summary: "Toggle bold typography",
    },
    CommandSpec {
        verb: "duplicate",
        args: "",
        summary: "Duplicate selected node or frame",
    },
    CommandSpec {
        verb: "delete",
        args: "",
        summary: "Delete selected node or frame",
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
        verb: "zoom",
        args: "<in|out|fit|+N|-N|=N>",
        summary: "Adjust or fit canvas zoom",
    },
    CommandSpec {
        verb: "pan",
        args: "dx=<N> dy=<N>",
        summary: "Pan design viewport",
    },
    CommandSpec {
        verb: "theme",
        args: "<dark|light|toggle>",
        summary: "Switch dark or light canvas",
    },
    CommandSpec {
        verb: "flows",
        args: "<on|off|toggle>",
        summary: "Toggle prototype flow arrows",
    },
    CommandSpec {
        verb: "link",
        args: "<frame_id|back|clear|cycle>",
        summary: "Wire hotspot prototype link",
    },
    CommandSpec {
        verb: "preview",
        args: "<on|off|toggle|back|trigger>",
        summary: "Control interactive prototype preview",
    },
    CommandSpec {
        verb: "path",
        args: "<file_path>",
        summary: "Set project file path",
    },
    CommandSpec {
        verb: "save",
        args: "[path]",
        summary: "Save .fig.json project",
    },
    CommandSpec {
        verb: "load",
        args: "[path]",
        summary: "Load .fig.json project",
    },
    CommandSpec {
        verb: "export",
        args: "<html|svg|png>",
        summary: "Export HTML+CSS, SVG 1.1, or PNG",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List commands in status bar",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full studio status summary",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for FigStudio Pro.
pub fn schema_json(doc: &Document) -> String {
    let tree = build_semantic_tree(doc);
    app_semantic::format_schema_json("figstudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge domain log entries produced during a semantic action closure into the live logger.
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

/// Build the complete bounded (`<= 120` nodes) OS-Native Semantic UI v3 tree for FigStudio Pro.
pub fn build_semantic_tree(doc: &Document) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let has_sel = doc.selected_id.is_some();
    let in_preview = doc.mode == StudioMode::Prototype;
    let mode_tag = if in_preview { "Preview" } else { "Design" };

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`)
    let zoom_pct = (doc.zoom * 100.0) as i32;
    let ctl_summary = format!(
        "{} | {} screens {} nodes | {} | {}",
        mode_tag,
        doc.top_frames().len(),
        doc.nodes.len(),
        if doc.fit_mode {
            String::from("Fit")
        } else {
            format!("{zoom_pct}%")
        },
        doc.status
    );
    tree.app_control(layout::app_control_rect(), "FigStudio Control", &ctl_summary);

    // 1. Top Toolbar
    tree.button(NID_NEW, layout::new_btn_rect(), "New Blank Project", true, false);
    tree.button(NID_SAVE_JSON, layout::save_btn_rect(), "Save Project JSON", true, false);
    tree.button(NID_LOAD_JSON, layout::load_btn_rect(), "Load Project JSON", true, false);
    tree.button(NID_EXPORT_HTML, layout::html_btn_rect(), "Export HTML+CSS", true, false);
    tree.button(NID_EXPORT_SVG, layout::svg_btn_rect(), "Export SVG 1.1", true, false);
    tree.button(NID_EXPORT_PNG, layout::png_btn_rect(), "Export PNG", true, false);

    tree.button(NID_UNDO, layout::undo_rect(), "Undo", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo", doc.can_redo(), false);
    tree.button(NID_DUP, layout::dup_rect(), "Duplicate Node", has_sel, false);
    tree.button(NID_DEL, layout::del_rect(), "Delete Node", has_sel, false);

    for (i, a) in AlignKind::ALL.iter().copied().enumerate() {
        tree.button(NID_ALIGN_BASE + (i as u32), layout::align_rect(i), a.name(), has_sel, false);
    }

    tree.button(NID_ZOOM_OUT, layout::zoom_out_rect(), "Zoom Out", true, false);
    let mut zoom_st =
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_ADJUST | CAP_SET_VALUE | CAP_INVOKE;
    if doc.fit_mode {
        zoom_st |= ST_SELECTED;
    }
    let zoom_val = if doc.fit_mode {
        format!("Fit ({zoom_pct}%)")
    } else {
        format!("{zoom_pct}%")
    };
    tree.push(
        NID_ZOOM_FIT,
        Role::Slider,
        zoom_st,
        layout::zoom_fit_rect(),
        "Zoom Fit / Level",
        &zoom_val,
    );
    tree.button(NID_ZOOM_IN, layout::zoom_in_rect(), "Zoom In", true, false);

    tree.checkbox(NID_FLOWS, layout::flows_rect(), "Show Prototype Flows", doc.show_flows, true);
    tree.button(
        NID_PREVIEW_TOGGLE,
        layout::preview_btn_rect(),
        if in_preview { "Exit Prototype Preview" } else { "Play Prototype Preview (P)" },
        true,
        in_preview,
    );
    tree.button(
        NID_PROTO_BACK,
        layout::proto_back_rect(),
        "Prototype Back",
        !doc.preview_history.is_empty(),
        false,
    );

    // 2. Left Rail: Tools, Frame Presets, Components, Color Tokens, Screen Jump
    for (i, tool) in ToolKind::ALL.iter().copied().enumerate() {
        let lbl = format!("Tool: {}", tool.name());
        tree.button(NID_TOOL_BASE + (i as u32), layout::tool_rect(i), &lbl, true, doc.tool == tool);
    }
    for (i, preset) in FramePreset::ALL.iter().copied().enumerate() {
        let lbl = format!("Add Frame: {}", preset.name());
        tree.button(NID_PRESET_BASE + (i as u32), layout::frame_preset_rect(i), &lbl, true, false);
    }
    for (i, comp) in ComponentKind::ALL.iter().copied().enumerate() {
        let lbl = format!("Insert Component: {}", comp.name());
        tree.button(NID_COMPONENT_BASE + (i as u32), layout::component_rect(i), &lbl, true, false);
    }
    for i in 0..TOKEN_COUNT {
        let lbl = format!("Color Token: {}", token_name(i));
        tree.button(
            NID_TOKEN_BASE + (i as u32),
            layout::token_swatch_rect(i),
            &lbl,
            true,
            doc.active_token_idx == i,
        );
    }

    let screens = doc.top_frames();
    for (i, scr) in screens.iter().take(MAX_VISIBLE_SCREENS).enumerate() {
        let lbl = format!("Screen: {}", scr.name);
        let active = if in_preview {
            doc.preview_frame_id == scr.id
        } else {
            doc.active_frame_id == scr.id
        };
        tree.button(NID_SCREEN_JUMP_BASE + (i as u32), layout::screen_jump_rect(i), &lbl, true, active);
    }

    tree.button(
        NID_CANVAS_THEME,
        layout::canvas_theme_rect(),
        if doc.canvas_dark { "Canvas: Dark Theme" } else { "Canvas: Light Theme" },
        true,
        doc.canvas_dark,
    );
    tree.button(NID_RESET_DEMO, layout::reset_demo_rect(), "Reset 3-Screen Demo", true, false);

    // 3. Right Inspector Tabs
    tree.tab(
        NID_TAB_DESIGN,
        layout::tab_design_rect(),
        "Design",
        doc.inspector_tab == InspectorTab::Design,
        false,
    );
    tree.tab(
        NID_TAB_PROTO,
        layout::tab_proto_rect(),
        "Prototype",
        doc.inspector_tab == InspectorTab::Prototype,
        false,
    );
    tree.tab(
        NID_TAB_INSPECT,
        layout::tab_inspect_rect(),
        "Inspect",
        doc.inspector_tab == InspectorTab::Inspect,
        false,
    );

    // 4. Active Inspector Tab Body
    match doc.inspector_tab {
        InspectorTab::Design => {
            let layers = doc.inspector_layer_ids();
            let max_scroll = layers.len().saturating_sub(MAX_VISIBLE_LAYERS);
            let scroll = doc.layer_scroll.min(max_scroll);
            let visible = layers.len().saturating_sub(scroll).min(MAX_VISIBLE_LAYERS);
            let layers_val = if layers.is_empty() {
                String::from("0 layers")
            } else {
                format!("{} total ({}-{})", layers.len(), scroll + 1, scroll + visible)
            };
            tree.scrollarea(NID_LAYERS_LIST, layout::layers_list_rect(), "Layers List", &layers_val);

            for (row, &(nid, _depth)) in layers.iter().skip(scroll).take(MAX_VISIBLE_LAYERS).enumerate() {
                if let Some(n) = doc.nodes.iter().find(|x| x.id == nid) {
                    let val = format!("{} #{}", n.kind.name(), n.id);
                    tree.list_item_in(
                        NID_LAYER_ROW_BASE + (row as u32),
                        NID_LAYERS_LIST,
                        layout::layer_row_rect(row),
                        &n.name,
                        &val,
                        doc.selected_id == Some(nid),
                    );
                }
            }

            let sel_summary = if let Some(n) = doc.selected_node() {
                format!("{} {}x{} @({},{}) R:{}", n.kind.name(), n.w, n.h, n.x, n.y, n.radius)
            } else {
                String::from("No selection")
            };
            tree.label_val(NID_SELECTED_INFO, layout::selected_info_rect(), "Selected", &sel_summary);

            let lf = doc
                .active_layout_frame_id()
                .and_then(|fid| doc.nodes.iter().find(|n| n.id == fid));
            let cur_auto = lf.map(|f| f.auto_layout).unwrap_or(AutoLayoutMode::None);
            let cur_gap = lf.map(|f| f.gap).unwrap_or(0);
            let cur_pad = lf.map(|f| f.pad_x).unwrap_or(0);
            let cur_rad = doc.selected_node().map(|n| n.radius).unwrap_or(0);

            tree.button(NID_AUTO_NONE, layout::auto_none_rect(), "Auto-Layout: None", true, cur_auto == AutoLayoutMode::None);
            tree.button(NID_AUTO_VERT, layout::auto_vert_rect(), "Auto-Layout: Vertical", true, cur_auto == AutoLayoutMode::Vertical);
            tree.button(NID_AUTO_HORIZ, layout::auto_horiz_rect(), "Auto-Layout: Horizontal", true, cur_auto == AutoLayoutMode::Horizontal);

            tree.button(NID_GAP_DOWN, layout::gap_down_rect(), "Decrease Gap", true, false);
            tree.slider(
                NID_GAP_SLIDER,
                layout::gap_value_rect(),
                "Auto-Layout Gap",
                &format!("{cur_gap}px"),
                true,
                false,
            );
            tree.button(NID_GAP_UP, layout::gap_up_rect(), "Increase Gap", true, false);

            tree.button(NID_PAD_DOWN, layout::pad_down_rect(), "Decrease Padding", true, false);
            tree.slider(
                NID_PAD_SLIDER,
                layout::pad_value_rect(),
                "Auto-Layout Padding",
                &format!("{cur_pad}px"),
                true,
                false,
            );
            tree.button(NID_PAD_UP, layout::pad_up_rect(), "Increase Padding", true, false);

            tree.button(NID_RAD_DOWN, layout::rad_down_rect(), "Decrease Corner Radius", has_sel, false);
            tree.slider(
                NID_RAD_SLIDER,
                layout::rad_value_rect(),
                "Corner Radius",
                &format!("{cur_rad}px"),
                has_sel,
                false,
            );
            tree.button(NID_RAD_UP, layout::rad_up_rect(), "Increase Corner Radius", has_sel, false);

            let has_shadow = doc.selected_node().map(|n| n.shadow).unwrap_or(false);
            let is_bold = doc.selected_node().map(|n| n.bold).unwrap_or(false);
            tree.checkbox(NID_SHADOW_TOGGLE, layout::shadow_toggle_rect(), "Drop Shadow", has_shadow, has_sel);
            tree.checkbox(NID_BOLD_TOGGLE, layout::bold_toggle_rect(), "Bold Typography", is_bold, has_sel);

            tree.textbox(
                NID_NODE_TEXT,
                layout::node_text_input_rect(),
                "Element Text",
                doc.selected_text(),
                doc.focus == FocusField::NodeText,
            );
            tree.textbox(
                NID_FILE_PATH,
                layout::file_path_design_rect(),
                "Project File Path",
                &doc.file_path,
                doc.focus == FocusField::FilePath,
            );
            tree.button(NID_QUICK_SAVE, layout::quick_save_json_rect(), "Save .fig.json", true, false);
            tree.button(NID_QUICK_HTML, layout::quick_export_html_rect(), "Export HTML", true, false);
        }
        InspectorTab::Prototype => {
            tree.button(
                NID_PROTO_BIG_TOGGLE,
                layout::proto_toggle_big_rect(),
                if in_preview { "Return to Design Mode" } else { "Launch Interactive Preview" },
                true,
                in_preview,
            );

            let link_desc = if let Some(n) = doc.selected_node() {
                if n.link_back {
                    format!("{} -> History Back", n.name)
                } else if let Some(tid) = n.link_target {
                    format!("{} -> {}", n.name, doc.node_name(tid))
                } else {
                    format!("{} -> (no link)", n.name)
                }
            } else {
                String::from("Select an element to wire flow")
            };
            tree.label_val(NID_PROTO_INFO, layout::proto_info_rect(), "Hotspot Link", &link_desc);
            tree.button(NID_PROTO_CYCLE_LINK, layout::proto_cycle_rect(), "Cycle Prototype Target", has_sel, false);
            let is_back = doc.selected_node().map(|n| n.link_back).unwrap_or(false);
            tree.checkbox(NID_PROTO_TOGGLE_BACK, layout::proto_toggle_back_rect(), "Back Navigation Action", is_back, has_sel);
            tree.button(NID_PROTO_CLEAR_LINK, layout::proto_clear_link_rect(), "Clear Link", has_sel, false);

            let target_screens: Vec<(u32, String)> = doc
                .top_frames()
                .into_iter()
                .take(MAX_VISIBLE_LINK_TARGETS)
                .map(|f| (f.id, f.name.clone()))
                .collect();
            let cur_target = doc.selected_node().and_then(|n| n.link_target);
            for (row, (fid, fname)) in target_screens.iter().enumerate() {
                let lbl = format!("Link to: {fname}");
                tree.button(
                    NID_PROTO_TARGET_BASE + (row as u32),
                    layout::proto_target_frame_rect(row),
                    &lbl,
                    has_sel,
                    cur_target == Some(*fid),
                );
            }

            tree.button(
                NID_PROTO_PREVIEW_BACK,
                layout::proto_preview_back_rect(),
                "Navigate Back in Preview",
                !doc.preview_history.is_empty(),
                false,
            );
        }
        InspectorTab::Inspect => {
            let css_one_line = doc.selected_css().replace('\n', " ");
            tree.label_val(NID_INSPECT_CSS, layout::inspect_css_box_rect(), "CSS Snippet", &css_one_line);
            tree.label_val(
                NID_INSPECT_TOKENS,
                layout::inspect_tokens_rect(),
                "Design Tokens",
                "--primary #2563EB | --accent #06B6D4 | --success #10B981",
            );
            tree.textbox(
                NID_FILE_PATH,
                layout::file_path_inspect_rect(),
                "Project File Path",
                &doc.file_path,
                doc.focus == FocusField::FilePath,
            );
            tree.button(NID_INSPECT_HTML, layout::inspect_export_html_rect(), "Export Standalone HTML+CSS", true, false);
            tree.button(NID_INSPECT_SVG, layout::inspect_export_svg_rect(), "Export SVG 1.1", true, false);
            tree.button(NID_INSPECT_PNG, layout::inspect_export_png_rect(), "Export PNG", true, false);
            tree.button(NID_INSPECT_SAVE, layout::inspect_save_json_rect(), "Save JSON", true, false);
            tree.button(NID_INSPECT_LOAD, layout::inspect_load_json_rect(), "Load JSON", true, false);
            tree.button(NID_INSPECT_REFRESH, layout::inspect_refresh_rect(), "Refresh /home", true, false);

            let files_val = format!("{} files", doc.home_files.len());
            tree.list(NID_FILES_LIST, layout::files_list_rect(), "Project Files", &files_val);
            for (row, path) in doc.home_files.iter().take(MAX_VISIBLE_FILES).enumerate() {
                let fname = path.rsplit('/').next().unwrap_or(path.as_str());
                tree.list_item_in(
                    NID_FILE_ROW_BASE + (row as u32),
                    NID_FILES_LIST,
                    layout::inspect_file_row_rect(row),
                    fname,
                    path,
                    doc.file_path == *path,
                );
            }
        }
    }

    // 5. Interactive Design/Prototype Canvas & Status Bar
    let mode_lbl = if in_preview { "Prototype Preview" } else { "Design Canvas" };
    let canvas_val = format!(
        "{} | {} screens | {} nodes | Screen: {}",
        mode_lbl,
        doc.top_frames().len(),
        doc.nodes.len(),
        doc.node_name(if in_preview { doc.preview_frame_id } else { doc.active_frame_id })
    );
    let mut canvas_st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SCROLL
        | CAP_ADJUST
        | CAP_INVOKE;
    if doc.focus == FocusField::None {
        canvas_st |= ST_FOCUSED;
    }
    tree.push(
        NID_CANVAS,
        Role::Canvas,
        canvas_st,
        VIEWPORT_RECT,
        "FigStudio Canvas",
        &canvas_val,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn unquote_if_wrapped(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let bytes = t.as_bytes();
        let first = bytes[0];
        let last = bytes[bytes.len() - 1];
        if (first == b'"' && last == b'"') || (first == b'\'' && last == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn parse_bool_toggle(arg: &str, cur: bool) -> Option<bool> {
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

fn parse_tool_kind(s: &str) -> Option<ToolKind> {
    let t = s.trim();
    if verb_eq(t, "select") || verb_eq(t, "sel") {
        Some(ToolKind::Select)
    } else if verb_eq(t, "frame") || verb_eq(t, "frm") {
        Some(ToolKind::Frame)
    } else if verb_eq(t, "button") || verb_eq(t, "btn") {
        Some(ToolKind::Button)
    } else if verb_eq(t, "text") || verb_eq(t, "txt") {
        Some(ToolKind::Text)
    } else if verb_eq(t, "input") || verb_eq(t, "inp") {
        Some(ToolKind::Input)
    } else if verb_eq(t, "card") || verb_eq(t, "crd") {
        Some(ToolKind::Card)
    } else if verb_eq(t, "avatar") || verb_eq(t, "avt") {
        Some(ToolKind::Avatar)
    } else if verb_eq(t, "badge") || verb_eq(t, "bdg") {
        Some(ToolKind::Badge)
    } else {
        None
    }
}

fn parse_frame_preset(s: &str) -> Option<FramePreset> {
    let t = s.trim();
    if verb_eq(t, "desktop") || verb_eq(t, "desktop1440") || verb_eq(t, "desk") || t == "0" {
        Some(FramePreset::Desktop1440)
    } else if verb_eq(t, "mobile") || verb_eq(t, "mobile390") || verb_eq(t, "mob") || t == "1" {
        Some(FramePreset::Mobile390)
    } else if verb_eq(t, "tablet") || verb_eq(t, "tablet768") || verb_eq(t, "tab") || t == "2" {
        Some(FramePreset::Tablet768)
    } else if verb_eq(t, "card") || verb_eq(t, "card320") || t == "3" {
        Some(FramePreset::Card320)
    } else {
        None
    }
}

fn parse_component_kind(s: &str) -> Option<ComponentKind> {
    let t = s.trim();
    if verb_eq(t, "button") || verb_eq(t, "primary_button") || verb_eq(t, "primarybutton") || t == "0" {
        Some(ComponentKind::PrimaryButton)
    } else if verb_eq(t, "navbar") || verb_eq(t, "nav") || verb_eq(t, "nav_bar") || t == "1" {
        Some(ComponentKind::NavBar)
    } else if verb_eq(t, "metric") || verb_eq(t, "metric_card") || verb_eq(t, "metriccard") || t == "2" {
        Some(ComponentKind::MetricCard)
    } else if verb_eq(t, "input_group") || verb_eq(t, "inputgroup") || verb_eq(t, "input") || t == "3" {
        Some(ComponentKind::InputGroup)
    } else {
        None
    }
}

fn parse_token_idx(s: &str) -> Option<usize> {
    let t = s.trim();
    if let Ok(idx) = t.parse::<usize>() {
        return (idx < TOKEN_COUNT).then_some(idx);
    }
    DESIGN_TOKENS
        .iter()
        .position(|tok| tok.name.eq_ignore_ascii_case(t))
}

fn parse_align_kind(s: &str) -> Option<AlignKind> {
    let t = s.trim();
    if verb_eq(t, "left") || verb_eq(t, "l") {
        Some(AlignKind::Left)
    } else if verb_eq(t, "center_h") || verb_eq(t, "centerh") || verb_eq(t, "ch") {
        Some(AlignKind::CenterH)
    } else if verb_eq(t, "right") || verb_eq(t, "r") {
        Some(AlignKind::Right)
    } else if verb_eq(t, "top") || verb_eq(t, "t") {
        Some(AlignKind::Top)
    } else if verb_eq(t, "center_v") || verb_eq(t, "centerv") || verb_eq(t, "cv") {
        Some(AlignKind::CenterV)
    } else if verb_eq(t, "bottom") || verb_eq(t, "b") {
        Some(AlignKind::Bottom)
    } else {
        None
    }
}

fn handle_layer_scroll(doc: &mut Document, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let total = doc.inspector_layer_ids().len();
    let max_scroll = total.saturating_sub(MAX_VISIBLE_LAYERS);
    if verb_eq(s, "up") {
        doc.layer_scroll = doc.layer_scroll.saturating_sub(1);
    } else if verb_eq(s, "down") {
        doc.layer_scroll = (doc.layer_scroll + 1).min(max_scroll);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        doc.layer_scroll = doc.layer_scroll.saturating_sub(MAX_VISIBLE_LAYERS);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        doc.layer_scroll = (doc.layer_scroll + MAX_VISIBLE_LAYERS).min(max_scroll);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        doc.layer_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        doc.layer_scroll = max_scroll;
    } else if let Some(next) =
        parse_adjust_delta(s, doc.layer_scroll as i32, 1, 0, max_scroll as i32)
    {
        doc.layer_scroll = next.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    doc.status = format!("Layers scroll {}/{}", doc.layer_scroll, max_scroll);
    SemanticOutcome::Ok
}

fn handle_zoom_arg(doc: &mut Document, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "fit") || verb_eq(s, "reset") {
        doc.zoom_fit();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "in") {
        doc.zoom_in();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "out") {
        doc.zoom_out();
        return SemanticOutcome::Ok;
    }
    let clean = s.strip_suffix('%').unwrap_or(s).trim();
    let cur_pct = (doc.zoom * 100.0) as i32;
    let Some(next) = parse_adjust_delta(clean, cur_pct, 10, 20, 200) else {
        return SemanticOutcome::Unsupported;
    };
    doc.set_zoom_pct(next);
    SemanticOutcome::Ok
}

fn handle_canvas_scroll(doc: &mut Document, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "up") {
        doc.pan_by(0, 48);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") {
        doc.pan_by(0, -48);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "left") {
        doc.pan_by(48, 0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") {
        doc.pan_by(-48, 0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        doc.pan_by(0, 140);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        doc.pan_by(0, -140);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "reset") || verb_eq(s, "fit") || verb_eq(s, "home") {
        doc.zoom_fit();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "zoom_in") || verb_eq(s, "in") {
        doc.zoom_in();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "zoom_out") || verb_eq(s, "out") {
        doc.zoom_out();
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
        doc.pan_by(dx, dy);
        return SemanticOutcome::Ok;
    }
    if let Some(next_y) = parse_adjust_delta(s, doc.pan_y as i32, 48, -1200, 1200) {
        let dy = next_y - (doc.pan_y as i32);
        doc.pan_by(0, dy);
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

/// Execute a Semantic Control v3 command string against `Document` and `FsBackend`.
pub fn execute_command(
    doc: &mut Document,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let ts = now_ms();
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.empty", "figstudio", "empty command");
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "new") {
        doc.new_blank_project();
        doc.layer_scroll = 0;
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "new", "project", "blank");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "reset_demo") || verb_eq(verb, "reset") {
        doc.reset_starter_prototype();
        doc.layer_scroll = 0;
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "reset_demo", "project", "3-screen");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tab") {
        let t = args.trim();
        let tab = if verb_eq(t, "design") {
            InspectorTab::Design
        } else if verb_eq(t, "prototype") || verb_eq(t, "proto") {
            InspectorTab::Prototype
        } else if verb_eq(t, "inspect") {
            InspectorTab::Inspect
        } else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "tab", t, "unknown tab");
            return SemanticOutcome::Unsupported;
        };
        doc.inspector_tab = tab;
        if tab == InspectorTab::Inspect {
            doc.refresh_home_files(fs);
        }
        doc.status = format!("Inspector tab: {t}");
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "tab", t, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tool") {
        let Some(tool) = parse_tool_kind(args) else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "tool", args, "unknown tool");
            return SemanticOutcome::Unsupported;
        };
        if let Some(nk) = tool.to_node_kind() {
            let id = doc.add_element(nk);
            doc.tool = ToolKind::Select;
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "tool", tool.name(), &format!("added #{id}"));
        } else {
            doc.tool = ToolKind::Select;
            doc.status = String::from("Tool: Select");
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "tool", "Select", "ok");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "add.frame") || verb_eq(verb, "frame") {
        let Some(preset) = parse_frame_preset(args) else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "add.frame", args, "unknown preset");
            return SemanticOutcome::Unsupported;
        };
        let id = doc.add_frame_preset(preset);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "add.frame", preset.name(), &format!("#{id}"));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "add.node") || verb_eq(verb, "add") {
        let (kind_tok, rest) = parse_command_line(args);
        let Some(tool) = parse_tool_kind(kind_tok) else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "add.node", kind_tok, "unknown node kind");
            return SemanticOutcome::Unsupported;
        };
        let Some(nk) = tool.to_node_kind() else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "add.node", kind_tok, "select is not a node kind");
            return SemanticOutcome::Unsupported;
        };
        let id = doc.add_element(nk);
        if let Some(txt) = parse_kv_arg(rest, "text") {
            doc.set_selected_text(txt);
        }
        if let Some(tok_s) = parse_kv_arg(rest, "token") {
            if let Some(idx) = parse_token_idx(tok_s) {
                doc.apply_color_token(idx);
            }
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "add.node", nk.name(), &format!("#{id}"));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "add.component") || verb_eq(verb, "component") {
        let Some(comp) = parse_component_kind(args) else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "add.component", args, "unknown component");
            return SemanticOutcome::Unsupported;
        };
        let id = doc.insert_component(comp);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "add.component", comp.name(), &format!("#{id}"));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "select") {
        let Ok(nid) = args.trim().parse::<u32>() else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "select", args, "invalid node_id");
            return SemanticOutcome::Unsupported;
        };
        if doc.nodes.iter().any(|n| n.id == nid) {
            doc.select_node(Some(nid));
            let name = doc.node_name(nid);
            doc.status = format!("Selected {name} (#{nid})");
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "select", &name, &format!("#{nid}"));
            return SemanticOutcome::Ok;
        }
        doc.sem_log.log_error(ts, NID_APP_CTL, "select", args, "node not found");
        return SemanticOutcome::NotFound;
    }

    if verb_eq(verb, "screen") {
        let Ok(n) = args.trim().parse::<u32>() else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "screen", args, "invalid screen index/id");
            return SemanticOutcome::Unsupported;
        };
        // Match by top-frame ID first, otherwise 0-based screen index.
        let top_ids: Vec<u32> = doc.top_frames().iter().map(|f| f.id).collect();
        if let Some(pos) = top_ids.iter().position(|&fid| fid == n) {
            doc.select_screen_by_index(pos);
            doc.layer_scroll = 0;
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "screen", &doc.node_name(n), &format!("id={n}"));
            return SemanticOutcome::Ok;
        }
        if doc.select_screen_by_index(n as usize) {
            doc.layer_scroll = 0;
            let fid = doc.active_frame_id;
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "screen", &doc.node_name(fid), &format!("idx={n}"));
            return SemanticOutcome::Ok;
        }
        doc.sem_log.log_error(ts, NID_APP_CTL, "screen", args, "screen not found");
        return SemanticOutcome::NotFound;
    }

    if verb_eq(verb, "layer.select") {
        let Ok(row) = args.trim().parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        let layers = doc.inspector_layer_ids();
        let idx = doc.layer_scroll.saturating_add(row);
        if let Some(&(nid, _)) = layers.get(idx) {
            doc.select_node(Some(nid));
            let name = doc.node_name(nid);
            doc.status = format!("Selected {name}");
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "layer.select", &name, &format!("row={row}"));
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::NotFound;
    }

    if verb_eq(verb, "layer.scroll") {
        let out = handle_layer_scroll(doc, args);
        if out == SemanticOutcome::Ok {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "layer.scroll", "Layers List", args);
        }
        return out;
    }

    if verb_eq(verb, "move") || verb_eq(verb, "nudge") {
        let dx_arg = parse_kv_arg(args, "dx");
        let dy_arg = parse_kv_arg(args, "dy");
        if dx_arg.is_none() && dy_arg.is_none() {
            return SemanticOutcome::Unsupported;
        }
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
        return if doc.nudge_selected(dx, dy) {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "move", "selection", &format!("dx={dx} dy={dy}"));
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "resize") {
        let w_arg = parse_kv_arg(args, "w");
        let h_arg = parse_kv_arg(args, "h");
        if w_arg.is_none() && h_arg.is_none() {
            return SemanticOutcome::Unsupported;
        }
        let nw = match w_arg {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => Some(n),
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => None,
        };
        let nh = match h_arg {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => Some(n),
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => None,
        };
        return if doc.resize_selected(nw, nh) {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "resize", "selection", args);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "text") {
        let text = unquote_if_wrapped(args);
        return if doc.set_selected_text(text) {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "text", "selection", text);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "token") {
        let Some(idx) = parse_token_idx(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.apply_color_token(idx);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "token", token_name(idx), &format!("idx={idx}"));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "align") {
        let Some(a) = parse_align_kind(args) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.align_selected(a) {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "align", a.name(), "ok");
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "autolayout") || verb_eq(verb, "layout") {
        let t = args.trim();
        let mode = if verb_eq(t, "none") || verb_eq(t, "off") {
            AutoLayoutMode::None
        } else if verb_eq(t, "vertical") || verb_eq(t, "vert") || verb_eq(t, "v") {
            AutoLayoutMode::Vertical
        } else if verb_eq(t, "horizontal") || verb_eq(t, "horiz") || verb_eq(t, "h") {
            AutoLayoutMode::Horizontal
        } else {
            return SemanticOutcome::Unsupported;
        };
        if doc.set_auto_layout(mode) {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "autolayout", mode.name(), "ok");
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "gap") {
        let cur = doc
            .active_layout_frame_id()
            .and_then(|fid| doc.nodes.iter().find(|n| n.id == fid))
            .map(|f| f.gap)
            .unwrap_or(0);
        let clean = args.trim().strip_suffix("px").unwrap_or(args.trim());
        let Some(next) = parse_adjust_delta(clean, cur, 4, 0, 64) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.set_gap(next) {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "gap", "Auto-Layout", &format!("{next}px"));
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "padding") || verb_eq(verb, "pad") {
        let cur = doc
            .active_layout_frame_id()
            .and_then(|fid| doc.nodes.iter().find(|n| n.id == fid))
            .map(|f| f.pad_x)
            .unwrap_or(0);
        let clean = args.trim().strip_suffix("px").unwrap_or(args.trim());
        let Some(next) = parse_adjust_delta(clean, cur, 4, 0, 64) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.set_padding(next) {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "padding", "Auto-Layout", &format!("{next}px"));
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "radius") || verb_eq(verb, "rad") {
        let Some(cur) = doc.selected_node().map(|n| n.radius as i32) else {
            return SemanticOutcome::Unsupported;
        };
        let clean = args.trim().strip_suffix("px").unwrap_or(args.trim());
        let Some(next) = parse_adjust_delta(clean, cur, 4, 0, 48) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.set_radius(next) {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "radius", "Corner Radius", &format!("{next}px"));
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "shadow") {
        let Some(cur) = doc.selected_node().map(|n| n.shadow) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(next) = parse_bool_toggle(args, cur) else {
            return SemanticOutcome::Unsupported;
        };
        if next != cur {
            doc.toggle_shadow();
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "shadow", "selection", if next { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "bold") {
        let Some(cur) = doc.selected_node().map(|n| n.bold) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(next) = parse_bool_toggle(args, cur) else {
            return SemanticOutcome::Unsupported;
        };
        if next != cur {
            doc.toggle_bold();
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "bold", "selection", if next { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "duplicate") || verb_eq(verb, "dup") {
        if doc.duplicate_selected() {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "duplicate", "selection", &doc.status);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "delete") || verb_eq(verb, "del") {
        if doc.delete_selected() {
            doc.clamp_layer_scroll();
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "delete", "selection", &doc.status);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "undo") {
        doc.undo();
        doc.clamp_layer_scroll();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "undo", "document", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        doc.redo();
        doc.clamp_layer_scroll();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "redo", "document", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "zoom") {
        let out = handle_zoom_arg(doc, args);
        if out == SemanticOutcome::Ok {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "zoom", "canvas", &doc.status);
        }
        return out;
    }

    if verb_eq(verb, "pan") {
        let out = handle_canvas_scroll(doc, args);
        if out == SemanticOutcome::Ok {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "pan", "canvas", args);
        }
        return out;
    }

    if verb_eq(verb, "theme") {
        let t = args.trim();
        let next = if t.is_empty() || verb_eq(t, "toggle") {
            !doc.canvas_dark
        } else if verb_eq(t, "dark") {
            true
        } else if verb_eq(t, "light") {
            false
        } else {
            return SemanticOutcome::Unsupported;
        };
        doc.canvas_dark = next;
        doc.status = String::from(if next { "Canvas: Dark Studio" } else { "Canvas: Light Studio" });
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "theme", "canvas", if next { "dark" } else { "light" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "flows") {
        let Some(next) = parse_bool_toggle(args, doc.show_flows) else {
            return SemanticOutcome::Unsupported;
        };
        doc.show_flows = next;
        doc.status = String::from(if next { "Prototype Flows ON" } else { "Prototype Flows OFF" });
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "flows", "canvas", if next { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "link") {
        let t = args.trim();
        if verb_eq(t, "clear") || verb_eq(t, "none") {
            return if doc.set_link_target(None) {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "link", "clear", "ok");
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            };
        }
        if verb_eq(t, "cycle") {
            return if doc.cycle_link_target() {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "link", "cycle", &doc.status);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            };
        }
        if verb_eq(t, "back") {
            return if doc.toggle_link_back() {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "link", "back", &doc.status);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            };
        }
        if let Ok(fid) = t.parse::<u32>() {
            if doc.top_frames().iter().any(|f| f.id == fid) && doc.set_link_target(Some(fid)) {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "link", &format!("frame#{fid}"), &doc.status);
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "preview") {
        let t = args.trim();
        if t.is_empty() || verb_eq(t, "toggle") {
            doc.toggle_preview_mode();
        } else if verb_eq(t, "on") || verb_eq(t, "play") {
            if doc.mode != StudioMode::Prototype {
                doc.toggle_preview_mode();
            }
        } else if verb_eq(t, "off") || verb_eq(t, "design") {
            if doc.mode == StudioMode::Prototype {
                doc.toggle_preview_mode();
            }
        } else if verb_eq(t, "back") {
            doc.preview_go_back();
        } else if verb_eq(t, "trigger") {
            if doc.mode != StudioMode::Prototype {
                doc.toggle_preview_mode();
            }
            let first_hotspot = doc
                .nodes
                .iter()
                .find(|n| {
                    n.visible
                        && n.is_hotspot()
                        && crate::model::root_frame_of(&doc.nodes, n.id)
                            == Some(doc.preview_frame_id)
                })
                .map(|n| n.id);
            if let Some(hid) = first_hotspot {
                doc.trigger_hotspot(hid);
            }
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "preview", if t.is_empty() { "toggle" } else { t }, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "path") {
        let p = unquote_if_wrapped(args);
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.file_path = String::from(p);
        doc.status = format!("Path set: {}", doc.file_path);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "path", p, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        let p = unquote_if_wrapped(args);
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        match doc.save_json_to_fs(fs) {
            Ok(saved) => {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "save", &saved, "ok");
                return SemanticOutcome::Ok;
            }
            Err(e) => {
                doc.status = format!("Save JSON failed: {e}");
                return SemanticOutcome::Ok;
            }
        }
    }

    if verb_eq(verb, "load") {
        let p = unquote_if_wrapped(args);
        let target = if p.is_empty() {
            doc.normalized_json_path()
        } else {
            String::from(p)
        };
        match doc.load_json_from_fs(fs, &target) {
            Ok(()) => {
                doc.layer_scroll = 0;
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "load", &target, "ok");
                return SemanticOutcome::Ok;
            }
            Err(e) => {
                doc.status = format!("Load JSON failed: {e}");
                return SemanticOutcome::Ok;
            }
        }
    }

    if verb_eq(verb, "export") {
        let fmt = args.trim();
        let res = if verb_eq(fmt, "html") {
            doc.export_html_to_fs(fs)
        } else if verb_eq(fmt, "svg") {
            doc.export_svg_to_fs(fs)
        } else if verb_eq(fmt, "png") {
            doc.export_png_to_fs(fs)
        } else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "export", fmt, "expected html|svg|png");
            return SemanticOutcome::Unsupported;
        };
        match res {
            Ok(path) => {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "export", fmt, &path);
                return SemanticOutcome::Ok;
            }
            Err(e) => {
                doc.status = format!("Export {fmt} failed: {e}");
                return SemanticOutcome::Ok;
            }
        }
    }

    if verb_eq(verb, "help") {
        doc.status = format!(
            "Commands ({}): add.frame add.node add.component select screen align autolayout gap padding radius link preview save load export",
            COMMANDS.len()
        );
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "help", "figstudio", "listed");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let j = schema_json(doc);
        doc.status = format!(
            "Schema v3: {} commands, {} bytes JSON",
            COMMANDS.len(),
            j.len()
        );
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "schema", "figstudio", &format!("{}B", j.len()));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let mode = if doc.mode == StudioMode::Prototype { "Preview" } else { "Design" };
        doc.status = format!(
            "{} | {} screens | {} nodes | Active: {} | Sel: {:?}",
            mode,
            doc.top_frames().len(),
            doc.nodes.len(),
            doc.node_name(doc.active_frame_id),
            doc.selected_id
        );
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "status", "figstudio", &doc.status);
        return SemanticOutcome::Ok;
    }

    doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.unknown", verb, args);
    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` (all 8 `SemanticAction` variants) against `Document` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut Document,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Invoke => execute_command(doc, fs, "status"),
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_NEW if is_click => {
            doc.new_blank_project();
            doc.layer_scroll = 0;
            SemanticOutcome::Ok
        }
        NID_SAVE_JSON | NID_QUICK_SAVE | NID_INSPECT_SAVE if is_click => {
            if let Err(e) = doc.save_json_to_fs(fs) {
                doc.status = format!("Save JSON failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD_JSON | NID_INSPECT_LOAD if is_click => {
            let path = doc.normalized_json_path();
            if let Err(e) = doc.load_json_from_fs(fs, &path) {
                doc.status = format!("Load JSON failed: {e}");
            } else {
                doc.layer_scroll = 0;
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_HTML | NID_QUICK_HTML | NID_INSPECT_HTML if is_click => {
            if let Err(e) = doc.export_html_to_fs(fs) {
                doc.status = format!("Export HTML failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_SVG | NID_INSPECT_SVG if is_click => {
            if let Err(e) = doc.export_svg_to_fs(fs) {
                doc.status = format!("Export SVG failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PNG | NID_INSPECT_PNG if is_click => {
            if let Err(e) = doc.export_png_to_fs(fs) {
                doc.status = format!("Export PNG failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_INSPECT_REFRESH if is_click => {
            doc.refresh_home_files(fs);
            doc.status = format!("Refreshed /home ({} project files)", doc.home_files.len());
            SemanticOutcome::Ok
        }
        NID_UNDO if is_click => {
            doc.undo();
            doc.clamp_layer_scroll();
            SemanticOutcome::Ok
        }
        NID_REDO if is_click => {
            doc.redo();
            doc.clamp_layer_scroll();
            SemanticOutcome::Ok
        }
        NID_DUP if is_click => {
            doc.duplicate_selected();
            SemanticOutcome::Ok
        }
        NID_DEL if is_click => {
            doc.delete_selected();
            doc.clamp_layer_scroll();
            SemanticOutcome::Ok
        }
        id if (NID_ALIGN_BASE..NID_ALIGN_BASE + AlignKind::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            doc.align_selected(AlignKind::ALL[(id - NID_ALIGN_BASE) as usize]);
            SemanticOutcome::Ok
        }
        NID_ZOOM_OUT if is_click => {
            doc.zoom_out();
            SemanticOutcome::Ok
        }
        NID_ZOOM_FIT => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.zoom_fit();
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_zoom_arg(doc, arg)
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ZOOM_IN if is_click => {
            doc.zoom_in();
            SemanticOutcome::Ok
        }
        NID_FLOWS if is_toggle => {
            doc.show_flows = !doc.show_flows;
            doc.status = String::from(if doc.show_flows {
                "Prototype Flows ON"
            } else {
                "Prototype Flows OFF"
            });
            SemanticOutcome::Ok
        }
        NID_PREVIEW_TOGGLE | NID_PROTO_BIG_TOGGLE if is_click => {
            doc.toggle_preview_mode();
            SemanticOutcome::Ok
        }
        NID_PROTO_BACK | NID_PROTO_PREVIEW_BACK if is_click => {
            doc.preview_go_back();
            SemanticOutcome::Ok
        }
        id if (NID_TOOL_BASE..NID_TOOL_BASE + ToolKind::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let tool = ToolKind::from_index((id - NID_TOOL_BASE) as usize);
            if let Some(nk) = tool.to_node_kind() {
                doc.add_element(nk);
                doc.tool = ToolKind::Select;
            } else {
                doc.tool = ToolKind::Select;
                doc.status = String::from("Tool: Select");
            }
            SemanticOutcome::Ok
        }
        id if (NID_PRESET_BASE..NID_PRESET_BASE + FramePreset::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let preset = FramePreset::ALL[(id - NID_PRESET_BASE) as usize];
            doc.add_frame_preset(preset);
            SemanticOutcome::Ok
        }
        id if (NID_COMPONENT_BASE..NID_COMPONENT_BASE + ComponentKind::ALL.len() as u32)
            .contains(&id)
            && is_click =>
        {
            let comp = ComponentKind::ALL[(id - NID_COMPONENT_BASE) as usize];
            doc.insert_component(comp);
            SemanticOutcome::Ok
        }
        id if (NID_TOKEN_BASE..NID_TOKEN_BASE + TOKEN_COUNT as u32).contains(&id) && is_click => {
            doc.apply_color_token((id - NID_TOKEN_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_SCREEN_JUMP_BASE..NID_SCREEN_JUMP_BASE + MAX_VISIBLE_SCREENS as u32)
            .contains(&id)
            && is_click =>
        {
            let idx = (id - NID_SCREEN_JUMP_BASE) as usize;
            if doc.select_screen_by_index(idx) {
                doc.layer_scroll = 0;
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_CANVAS_THEME if is_click => {
            doc.canvas_dark = !doc.canvas_dark;
            doc.status = String::from(if doc.canvas_dark {
                "Canvas: Dark Studio"
            } else {
                "Canvas: Light Studio"
            });
            SemanticOutcome::Ok
        }
        NID_RESET_DEMO if is_click => {
            doc.reset_starter_prototype();
            doc.layer_scroll = 0;
            SemanticOutcome::Ok
        }
        NID_TAB_DESIGN if is_click => {
            doc.inspector_tab = InspectorTab::Design;
            SemanticOutcome::Ok
        }
        NID_TAB_PROTO if is_click => {
            doc.inspector_tab = InspectorTab::Prototype;
            SemanticOutcome::Ok
        }
        NID_TAB_INSPECT if is_click => {
            doc.inspector_tab = InspectorTab::Inspect;
            doc.refresh_home_files(fs);
            SemanticOutcome::Ok
        }
        NID_LAYERS_LIST => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                handle_layer_scroll(doc, arg)
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_LAYER_ROW_BASE..NID_LAYER_ROW_BASE + MAX_VISIBLE_LAYERS as u32).contains(&id)
            && is_click =>
        {
            let row = (id - NID_LAYER_ROW_BASE) as usize;
            let layers = doc.inspector_layer_ids();
            let idx = doc.layer_scroll.saturating_add(row);
            if let Some(&(nid, _)) = layers.get(idx) {
                doc.select_node(Some(nid));
                doc.status = format!("Selected {}", doc.node_name(nid));
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_AUTO_NONE if is_click => {
            doc.set_auto_layout(AutoLayoutMode::None);
            SemanticOutcome::Ok
        }
        NID_AUTO_VERT if is_click => {
            doc.set_auto_layout(AutoLayoutMode::Vertical);
            SemanticOutcome::Ok
        }
        NID_AUTO_HORIZ if is_click => {
            doc.set_auto_layout(AutoLayoutMode::Horizontal);
            SemanticOutcome::Ok
        }
        NID_GAP_DOWN if is_click => {
            doc.adjust_gap(-4);
            SemanticOutcome::Ok
        }
        NID_GAP_UP if is_click => {
            doc.adjust_gap(4);
            SemanticOutcome::Ok
        }
        NID_GAP_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let cur = doc
                    .active_layout_frame_id()
                    .and_then(|fid| doc.nodes.iter().find(|n| n.id == fid))
                    .map(|f| f.gap)
                    .unwrap_or(0);
                let clean = arg.trim().strip_suffix("px").unwrap_or(arg.trim());
                let Some(next) = parse_adjust_delta(clean, cur, 4, 0, 64) else {
                    return SemanticOutcome::Unsupported;
                };
                if doc.set_gap(next) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_PAD_DOWN if is_click => {
            doc.adjust_padding(-4);
            SemanticOutcome::Ok
        }
        NID_PAD_UP if is_click => {
            doc.adjust_padding(4);
            SemanticOutcome::Ok
        }
        NID_PAD_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let cur = doc
                    .active_layout_frame_id()
                    .and_then(|fid| doc.nodes.iter().find(|n| n.id == fid))
                    .map(|f| f.pad_x)
                    .unwrap_or(0);
                let clean = arg.trim().strip_suffix("px").unwrap_or(arg.trim());
                let Some(next) = parse_adjust_delta(clean, cur, 4, 0, 64) else {
                    return SemanticOutcome::Unsupported;
                };
                if doc.set_padding(next) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_RAD_DOWN if is_click => {
            doc.adjust_radius(-4);
            SemanticOutcome::Ok
        }
        NID_RAD_UP if is_click => {
            doc.adjust_radius(4);
            SemanticOutcome::Ok
        }
        NID_RAD_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let Some(cur) = doc.selected_node().map(|n| n.radius as i32) else {
                    return SemanticOutcome::Unsupported;
                };
                let clean = arg.trim().strip_suffix("px").unwrap_or(arg.trim());
                let Some(next) = parse_adjust_delta(clean, cur, 4, 0, 48) else {
                    return SemanticOutcome::Unsupported;
                };
                if doc.set_radius(next) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_SHADOW_TOGGLE if is_toggle => {
            doc.toggle_shadow();
            SemanticOutcome::Ok
        }
        NID_BOLD_TOGGLE if is_toggle => {
            doc.toggle_bold();
            SemanticOutcome::Ok
        }
        NID_NODE_TEXT => match action {
            SemanticAction::SetValue(v) => {
                doc.set_selected_text(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::NodeText;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILE_PATH => match action {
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
        NID_PROTO_CYCLE_LINK if is_click => {
            doc.cycle_link_target();
            SemanticOutcome::Ok
        }
        NID_PROTO_TOGGLE_BACK if is_toggle => {
            doc.toggle_link_back();
            SemanticOutcome::Ok
        }
        NID_PROTO_CLEAR_LINK if is_click => {
            doc.set_link_target(None);
            SemanticOutcome::Ok
        }
        id if (NID_PROTO_TARGET_BASE..NID_PROTO_TARGET_BASE + MAX_VISIBLE_LINK_TARGETS as u32)
            .contains(&id)
            && is_click =>
        {
            let row = (id - NID_PROTO_TARGET_BASE) as usize;
            let targets: Vec<u32> = doc.top_frames().into_iter().map(|f| f.id).collect();
            if let Some(&fid) = targets.get(row) {
                doc.set_link_target(Some(fid));
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        id if (NID_FILE_ROW_BASE..NID_FILE_ROW_BASE + MAX_VISIBLE_FILES as u32).contains(&id)
            && is_click =>
        {
            let row = (id - NID_FILE_ROW_BASE) as usize;
            if let Some(path) = doc.home_files.get(row).cloned() {
                if let Err(e) = doc.load_json_from_fs(fs, &path) {
                    doc.status = format!("Load failed: {e}");
                } else {
                    doc.layer_scroll = 0;
                }
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_CANVAS => match action {
            SemanticAction::Invoke => {
                if doc.mode == StudioMode::Prototype {
                    let first_hotspot = doc
                        .nodes
                        .iter()
                        .find(|n| {
                            n.visible
                                && n.is_hotspot()
                                && crate::model::root_frame_of(&doc.nodes, n.id)
                                    == Some(doc.preview_frame_id)
                        })
                        .map(|n| n.id);
                    if let Some(hid) = first_hotspot {
                        doc.trigger_hotspot(hid);
                    }
                } else {
                    let nk = doc.tool.to_node_kind().unwrap_or(NodeKind::Button);
                    doc.add_element(nk);
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_canvas_scroll(doc, arg),
            SemanticAction::Adjust(arg) => handle_zoom_arg(doc, arg),
            SemanticAction::Command(cmd) => execute_command(doc, fs, cmd),
            _ => SemanticOutcome::Unsupported,
        },
        _ => SemanticOutcome::NotFound,
    }
}
