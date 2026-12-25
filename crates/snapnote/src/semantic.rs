//! OS-native Semantic UI tree builder & direct `OP_SEMANTIC_ACT` router for SnapNote.
//! Pure `no_std + alloc` module shared identically by host `cargo test` and FreeModOS `x86_64-unknown-none`.

use alloc::format;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};

use crate::{
    engine::{format_file_size, RedactStyle, SnapNoteEngine, PALETTE, ZOOM_LEVELS},
    layout::{self, BrowseDir, SidebarTab, StrokeWidth, TemplateKind, ToolKind, SIDEBAR_VISIBLE_ROWS},
};

// ============================================================================
// Stable Semantic Node IDs (10..139, bounded <= 96 active nodes per window)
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

// Textboxes, Inputs & Canvas Document (60..79)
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

/// Build the complete, deterministic OS-native Semantic UI tree from the current engine state.
pub fn build_semantic_tree(eng: &SnapNoteEngine) -> SemanticTree {
    let mut tree = SemanticTree::new();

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

    // Subbar: zoom controls
    tree.button(
        ID_BTN_ZOOM_OUT,
        layout::zoom_out_rect(),
        "Zoom Out",
        eng.zoom_idx > 0,
        false,
    );
    tree.button(
        ID_BTN_ZOOM_RESET,
        layout::zoom_reset_rect(),
        "Zoom Reset 100%",
        true,
        eng.zoom_pct() == 100,
    );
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

    // Active sidebar content
    match eng.sidebar_tab {
        SidebarTab::Layers => {
            let list_val = format!("{} layer(s)", eng.annotations.len());
            tree.list(
                ID_LIST_SIDEBAR,
                layout::sidebar_layers_list_rect(),
                "Annotations",
                &list_val,
            );
            let vis = eng.annotations.len().min(SIDEBAR_VISIBLE_ROWS);
            for row in 0..vis {
                let Some(idx) = eng.visible_layer_to_index(row) else { continue };
                let ann = &eng.annotations[idx];
                let lbl = format!("Layer #{} {}", idx + 1, ann.summary());
                let val = eng.layer_semantic_value(idx);
                tree.list_item(
                    ID_LAYER_ROW_BASE + row as u32,
                    layout::layer_row_label_rect(row),
                    &lbl,
                    &val,
                    eng.selected_layer == Some(idx),
                );
                let del_lbl = format!("Delete Layer #{}", idx + 1);
                tree.button(
                    ID_LAYER_DEL_BASE + row as u32,
                    layout::layer_delete_rect(row),
                    &del_lbl,
                    true,
                    false,
                );
            }

            let sel_desc = match eng.selected_layer.and_then(|i| eng.annotations.get(i).map(|a| (i, a))) {
                Some((i, a)) => format!("#{} {}", i + 1, a.summary()),
                None => alloc::string::String::from("none"),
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

            let list_val = format!("{} in {}", eng.file_entries.len(), eng.browse_dir.path());
            tree.list(
                ID_LIST_SIDEBAR,
                layout::sidebar_files_list_rect(),
                "Image Files",
                &list_val,
            );
            let vis = eng.file_entries.len().min(SIDEBAR_VISIBLE_ROWS);
            for row in 0..vis {
                let entry = &eng.file_entries[row];
                let lbl = format!("File #{}: {}", row + 1, entry.name);
                let kind = if entry.is_ppm { "PPM" } else { "BMP" };
                let val = format!("{} {} {}", kind, format_file_size(entry.size), entry.path);
                tree.list_item(
                    ID_FILE_ROW_BASE + row as u32,
                    layout::file_row_rect(row),
                    &lbl,
                    &val,
                    eng.selected_file == Some(row),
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

    // Main canvas document readout + direct semantic drawing target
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
    tree.document(
        ID_CANVAS_DOCUMENT,
        layout::viewport_rect(),
        "Annotation Canvas",
        &canvas_val,
        !eng.filename_focused,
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

/// Pure host-testable semantic action handler returning both `SemanticOutcome` and any OS side-effect.
pub fn handle_semantic_act_with_effect(
    eng: &mut SnapNoteEngine,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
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
        let row = (node_id - ID_FILE_ROW_BASE) as usize;
        let Some(entry) = eng.file_entries.get(row) else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        let name = entry.name.clone();
        return match action {
            SemanticAction::Select | SemanticAction::Focus => {
                unfocus_if_other(eng, node_id);
                eng.selected_file = Some(row);
                eng.status_msg = format!("Selected {name} (Invoke/Enter to open)");
                eng.status_ok = true;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Invoke => {
                unfocus_if_other(eng, node_id);
                eng.selected_file = Some(row);
                eng.status_msg = format!("Opening {name}...");
                eng.status_ok = true;
                (SemanticOutcome::Ok, SemanticEffect::OpenFile(row))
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
                let eff = if changed { SemanticEffect::PersistSession } else { SemanticEffect::None };
                (SemanticOutcome::Ok, eff)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        ID_BTN_REDO => match action {
            SemanticAction::Invoke => {
                unfocus_if_other(eng, node_id);
                let changed = eng.redo();
                let eff = if changed { SemanticEffect::PersistSession } else { SemanticEffect::None };
                (SemanticOutcome::Ok, eff)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        ID_BTN_CLEAR => match action {
            SemanticAction::Invoke => {
                unfocus_if_other(eng, node_id);
                let changed = eng.clear_annotations();
                let eff = if changed { SemanticEffect::PersistSession } else { SemanticEffect::None };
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
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        ID_BTN_ZOOM_RESET => match action {
            SemanticAction::Invoke => {
                unfocus_if_other(eng, node_id);
                eng.zoom_reset();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        ID_BTN_ZOOM_IN => match action {
            SemanticAction::Invoke => {
                unfocus_if_other(eng, node_id);
                eng.zoom_in();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        ID_INPUT_FILENAME => {
            if eng.sidebar_tab != SidebarTab::Files {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Focus | SemanticAction::Invoke => {
                    eng.filename_focused = true;
                    eng.status_msg =
                        alloc::string::String::from("Editing filename — Enter to save, Esc done");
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
            SemanticAction::SetValue(cmd) => {
                eng.filename_focused = false;
                if eng.add_annotation_from_command(cmd) {
                    (SemanticOutcome::Ok, SemanticEffect::PersistSession)
                } else {
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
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
    use alloc::{string::String, vec::Vec};
    use app_semantic::{Role, ST_CHECKED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED};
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
    fn semantic_tree_valid_on_default_and_alternate_states() {
        let mut eng = SnapNoteEngine::new_demo();

        // 1. Default demo state (Layers tab, 6 annotations)
        let t_default = build_semantic_tree(&eng);
        t_default.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_default);
        assert!(t_default.len() >= 45 && t_default.len() <= app_semantic::MAX_NODES);
        assert_eq!(t_default.find(ID_STATUS_MSG).unwrap().label, "Status");
        assert!(t_default.find(ID_STATUS_METRICS).unwrap().value.contains("6 layers"));
        assert!(t_default.find(ID_TAB_LAYERS).unwrap().states & ST_SELECTED != 0);
        assert!(t_default.find(ID_INPUT_FILENAME).is_none());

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
        t_files.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_files);
        let input = t_files.find(ID_INPUT_FILENAME).expect("filename textbox visible");
        assert_eq!(input.role, Role::Textbox);
        assert_eq!(input.value, "snapnote_01.bmp");
        assert_ne!(input.states & ST_FOCUSED, 0);
        assert!(t_files.find(ID_FILE_ROW_BASE).is_some());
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
        t_many.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_many);
        let chk = t_many.find(ID_CHK_MODE_TOGGLE).expect("mode checkbox");
        assert_eq!(chk.role, Role::Checkbox);
        assert_eq!(chk.label, "Rect: Fill");
        assert_ne!(chk.states & ST_CHECKED, 0);
        assert!(t_many.find(ID_LAYER_ROW_BASE + 7).is_some());
        assert!(t_many.find(ID_LAYER_ROW_BASE + 8).is_none());
    }

    #[test]
    fn semantic_actions_invoke_select_toggle_setvalue_focus_and_not_found() {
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

        // Invoke Zoom In & Reset
        assert_eq!(
            handle_semantic_act(&mut eng, ID_BTN_ZOOM_IN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.zoom_pct(), 150);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_BTN_ZOOM_RESET, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.zoom_pct(), 100);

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

        assert_eq!(
            handle_semantic_act(&mut eng, ID_BTN_UNDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.annotations.len(), before + 1);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_BTN_REDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.annotations.len(), before + 2);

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
        assert_eq!(eng.annotations.len(), before + 1);

        // Switch to Files tab, Focus & SetValue on Save Filename textbox, and Export BMP effect
        let (out, eff) = handle_semantic_act_with_effect(&mut eng, ID_TAB_FILES, SemanticAction::Select);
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

        let (out_save, eff_save) =
            handle_semantic_act_with_effect(&mut eng, ID_BTN_SIDEBAR_SAVE_BMP, SemanticAction::Invoke);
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
}
