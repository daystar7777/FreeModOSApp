//! FigStudio Pro — Complete OS-Native Semantic UI tree builder & `OP_SEMANTIC_ACT` router.
//! Exposes 60+ labeled interactive controls (strictly bounded <= 96 `MAX_NODES`) on both
//! host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::{format, string::String, vec::Vec};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::{AlignKind, Document, FocusField, InspectorTab, StudioMode, ToolKind};
use crate::layout::{
    self, MAX_VISIBLE_FILES, MAX_VISIBLE_LAYERS, MAX_VISIBLE_LINK_TARGETS, MAX_VISIBLE_SCREENS,
    STATUS_RECT, VIEWPORT_RECT,
};
use crate::model::{
    token_name, AutoLayoutMode, ComponentKind, FramePreset, NodeKind, TOKEN_COUNT,
};

// Stable unique non-zero semantic node IDs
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
pub const NID_FILE_ROW_BASE: u32 = 144; // 144..=145

pub const NID_CANVAS: u32 = 150;
pub const NID_STATUS: u32 = 151;

/// Build the complete bounded (`<= 96` nodes) OS-Native Semantic UI tree for FigStudio Pro.
pub fn build_semantic_tree(doc: &Document) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let has_sel = doc.selected_id.is_some();
    let in_preview = doc.mode == StudioMode::Prototype;

    // 1. Top Toolbar (22 interactive nodes)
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
    tree.button(NID_ZOOM_FIT, layout::zoom_fit_rect(), "Zoom Fit All", true, doc.fit_mode);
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

    // 2. Left Rail: Tools, Frame Presets, Components, Color Tokens, Screen Jump (up to 29 interactive nodes)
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

    // 3. Right Inspector Tabs (3 nodes)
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
            for (row, &(nid, _depth)) in layers.iter().take(MAX_VISIBLE_LAYERS).enumerate() {
                if let Some(n) = doc.nodes.iter().find(|x| x.id == nid) {
                    let val = format!("{} #{}", n.kind.name(), n.id);
                    tree.list_item(
                        NID_LAYER_ROW_BASE + (row as u32),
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

            let cur_auto = doc
                .active_layout_frame_id()
                .and_then(|fid| doc.nodes.iter().find(|n| n.id == fid))
                .map(|f| f.auto_layout)
                .unwrap_or(AutoLayoutMode::None);

            tree.button(NID_AUTO_NONE, layout::auto_none_rect(), "Auto-Layout: None", true, cur_auto == AutoLayoutMode::None);
            tree.button(NID_AUTO_VERT, layout::auto_vert_rect(), "Auto-Layout: Vertical", true, cur_auto == AutoLayoutMode::Vertical);
            tree.button(NID_AUTO_HORIZ, layout::auto_horiz_rect(), "Auto-Layout: Horizontal", true, cur_auto == AutoLayoutMode::Horizontal);

            tree.button(NID_GAP_DOWN, layout::gap_down_rect(), "Decrease Gap", true, false);
            tree.button(NID_GAP_UP, layout::gap_up_rect(), "Increase Gap", true, false);
            tree.button(NID_PAD_DOWN, layout::pad_down_rect(), "Decrease Padding", true, false);
            tree.button(NID_PAD_UP, layout::pad_up_rect(), "Increase Padding", true, false);

            tree.button(NID_RAD_DOWN, layout::rad_down_rect(), "Decrease Corner Radius", has_sel, false);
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

            for (row, path) in doc.home_files.iter().take(MAX_VISIBLE_FILES).enumerate() {
                let fname = path.rsplit('/').next().unwrap_or(path.as_str());
                tree.list_item(
                    NID_FILE_ROW_BASE + (row as u32),
                    layout::inspect_file_row_rect(row),
                    fname,
                    path,
                    doc.file_path == *path,
                );
            }
        }
    }

    // 5. Canvas Document & Status Bar (2 nodes)
    let mode_lbl = if in_preview { "Prototype Preview" } else { "Design Canvas" };
    let canvas_val = format!(
        "{} | {} screens | {} nodes | Screen: {}",
        mode_lbl,
        doc.top_frames().len(),
        doc.nodes.len(),
        doc.node_name(if in_preview { doc.preview_frame_id } else { doc.active_frame_id })
    );
    tree.document(
        NID_CANVAS,
        VIEWPORT_RECT,
        "FigStudio Canvas",
        &canvas_val,
        doc.focus == FocusField::None,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` against `Document` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut Document,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_NEW if is_click => {
            doc.new_blank_project();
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
            SemanticOutcome::Ok
        }
        NID_REDO if is_click => {
            doc.redo();
            SemanticOutcome::Ok
        }
        NID_DUP if is_click => {
            doc.duplicate_selected();
            SemanticOutcome::Ok
        }
        NID_DEL if is_click => {
            doc.delete_selected();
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
        NID_ZOOM_FIT if is_click => {
            doc.zoom_fit();
            SemanticOutcome::Ok
        }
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
        id if (NID_LAYER_ROW_BASE..NID_LAYER_ROW_BASE + MAX_VISIBLE_LAYERS as u32).contains(&id)
            && is_click =>
        {
            let row = (id - NID_LAYER_ROW_BASE) as usize;
            let layers = doc.inspector_layer_ids();
            if let Some(&(nid, _)) = layers.get(row) {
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
        NID_PAD_DOWN if is_click => {
            doc.adjust_padding(-4);
            SemanticOutcome::Ok
        }
        NID_PAD_UP if is_click => {
            doc.adjust_padding(4);
            SemanticOutcome::Ok
        }
        NID_RAD_DOWN if is_click => {
            doc.adjust_radius(-4);
            SemanticOutcome::Ok
        }
        NID_RAD_UP if is_click => {
            doc.adjust_radius(4);
            SemanticOutcome::Ok
        }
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
                }
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_CANVAS => match action {
            SemanticAction::Invoke => {
                if doc.mode == StudioMode::Prototype {
                    // Trigger first linked hotspot on current preview screen!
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
            _ => SemanticOutcome::Unsupported,
        },
        _ => SemanticOutcome::NotFound,
    }
}
