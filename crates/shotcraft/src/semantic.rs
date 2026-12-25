//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for ShotCraft.
//!
//! Exposes 55–72 labeled interactive controls (strictly <= 96 `MAX_NODES`, validated
//! via `assert_valid(900, 600)`) with direct zero-coordinate annotation commands,
//! privacy redaction controls, presentation mockup toggles, and PNG/PDF/JSON exports.

use alloc::format;
use alloc::string::String;

use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::{AppState, FocusArea, Layout, ANNS_VISIBLE, FILES_VISIBLE};
use crate::model::{Backdrop, Tool, COLOR_NAMES, MAX_STROKE, MIN_STROKE, PADDING_OPTIONS, RADIUS_OPTIONS};

// ============================================================================
// Stable Semantic Node IDs (Non-Zero, Unique)
// ============================================================================

// Row 1 Toolbar (10..=22)
pub const NID_RESET_DEMO: u32 = 10;
pub const NID_SCAN_TOP: u32 = 11;
pub const NID_SAVE_JSON: u32 = 12;
pub const NID_EXP_PNG: u32 = 13;
pub const NID_EXP_PDF: u32 = 14;
pub const NID_UNDO: u32 = 15;
pub const NID_REDO: u32 = 16;
pub const NID_DEL_TOP: u32 = 17;
pub const NID_CLEAR_ALL: u32 = 18;
pub const NID_ZOOM_OUT: u32 = 19;
pub const NID_ZOOM_FIT: u32 = 20;
pub const NID_ZOOM_IN: u32 = 21;
pub const NID_INFO_PILL: u32 = 22;

// Row 2 Presentation Mockup Strip (30..=49)
pub const NID_BACKDROP_BASE: u32 = 30; // 30..=35 (6 backdrops)
pub const NID_PADDING_BASE: u32 = 36;  // 36..=39 (4 paddings: 0, 16, 28, 40)
pub const NID_RADIUS_BASE: u32 = 40;   // 40..=42 (3 corner radii: 0, 8, 16)
pub const NID_CHROME_TOGGLE: u32 = 43;
pub const NID_SHADOW_TOGGLE: u32 = 44;
pub const NID_SELECT_MODE: u32 = 45;

// Left Tool & Style Dock (50..=69)
pub const NID_TOOL_BASE: u32 = 50;     // 50..=56 (7 tools)
pub const NID_COLOR_BASE: u32 = 57;    // 57..=62 (6 annotation colors)
pub const NID_STROKE_MINUS: u32 = 63;
pub const NID_STROKE_PLUS: u32 = 64;
pub const NID_CALLOUT_TEXT: u32 = 65;
pub const NID_APPLY_CALLOUT: u32 = 66;

// Center Canvas Document (70)
pub const NID_CANVAS: u32 = 70;

// Right Sidebar — Annotations (80..=99)
pub const NID_ANN_UP: u32 = 80;
pub const NID_ANN_DOWN: u32 = 81;
pub const NID_ANN_LIST: u32 = 82;
pub const NID_ANN_ITEM_BASE: u32 = 83; // 83..=88 (up to 6 visible rows)
pub const NID_ANN_PREV: u32 = 90;
pub const NID_ANN_NEXT: u32 = 91;
pub const NID_ANN_DUP: u32 = 92;
pub const NID_ANN_DEL: u32 = 93;

// Right Sidebar — Files & Filename (100..=119)
pub const NID_SCAN_FILES: u32 = 100;
pub const NID_FILE_LIST: u32 = 101;
pub const NID_FILE_ITEM_BASE: u32 = 102; // 102..=106 (up to 5 visible rows)
pub const NID_FILES_UP: u32 = 108;
pub const NID_FILES_DOWN: u32 = 109;
pub const NID_LOAD_DEMO_SIDE: u32 = 110;
pub const NID_FILENAME: u32 = 111;

// Bottom Status Bar (120)
pub const NID_STATUS: u32 = 120;

/// Build the complete, deterministic OS-native `SemanticTree` for ShotCraft (<= 96 nodes).
pub fn build_semantic_tree(state: &AppState, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let zoom = state.effective_zoom_pct(l.canvas);

    // 1. Row 1 Toolbar
    tree.button(NID_RESET_DEMO, l.btn_demo, "Reset Demo Capture", true, false);
    tree.button(NID_SCAN_TOP, l.btn_scan_top, "Scan Capture Files", true, false);
    tree.button(NID_SAVE_JSON, l.btn_save_json, "Save Shot JSON", true, false);
    tree.button(NID_EXP_PNG, l.btn_exp_png, "Export Annotated PNG", true, false);
    tree.button(NID_EXP_PDF, l.btn_exp_pdf, "Export Annotated PDF", true, false);
    tree.button(NID_UNDO, l.btn_undo, "Undo", state.doc.undo_len() > 0, false);
    tree.button(NID_REDO, l.btn_redo, "Redo", state.doc.redo_len() > 0, false);
    tree.button(NID_DEL_TOP, l.btn_del_top, "Delete Selected Annotation", state.doc.selected_id.is_some(), false);
    tree.button(NID_CLEAR_ALL, l.btn_clear, "Clear All Annotations", !state.doc.annotations.is_empty(), false);
    tree.button(NID_ZOOM_OUT, l.btn_zoom_out, "Zoom Out", zoom > 25, false);
    tree.button(NID_ZOOM_FIT, l.btn_zoom_fit, "Zoom Fit", true, state.zoom_fit);
    tree.button(NID_ZOOM_IN, l.btn_zoom_in, "Zoom In", zoom < 300, false);
    {
        let info = format!(
            "{}x{} -> {}x{} | {} ann",
            state.doc.capture.width,
            state.doc.capture.height,
            state.composite.width,
            state.composite.height,
            state.doc.annotations.len()
        );
        tree.label_val(NID_INFO_PILL, l.info_pill, "Canvas Info", &info);
    }

    // 2. Row 2 Presentation Mockup Strip
    for (i, &(bg, rect)) in l.backdrop_btns.iter().enumerate() {
        tree.button(
            NID_BACKDROP_BASE + i as u32,
            rect,
            &format!("Backdrop: {}", bg.label()),
            true,
            state.doc.mockup.backdrop == bg,
        );
    }
    for (i, &(pad, rect)) in l.padding_btns.iter().enumerate() {
        tree.button(
            NID_PADDING_BASE + i as u32,
            rect,
            &format!("Padding {}px", pad),
            true,
            state.doc.mockup.padding == pad,
        );
    }
    for (i, &(rad, rect)) in l.radius_btns.iter().enumerate() {
        tree.button(
            NID_RADIUS_BASE + i as u32,
            rect,
            &format!("Corner Radius {}px", rad),
            true,
            state.doc.mockup.corner_radius == rad,
        );
    }
    tree.checkbox(
        NID_CHROME_TOGGLE,
        l.btn_chrome,
        "Window Chrome",
        state.doc.mockup.window_chrome,
        true,
    );
    tree.checkbox(
        NID_SHADOW_TOGGLE,
        l.btn_shadow,
        "Soft Shadow",
        state.doc.mockup.soft_shadow,
        true,
    );
    tree.checkbox(
        NID_SELECT_MODE,
        l.btn_select_mode,
        "Select Move Mode",
        state.select_mode,
        true,
    );

    // 3. Left Tool & Style Dock
    for (i, &(tool, rect)) in l.tool_btns.iter().enumerate() {
        tree.button(
            NID_TOOL_BASE + i as u32,
            rect,
            tool.label(),
            true,
            !state.select_mode && state.doc.active_tool == tool,
        );
    }
    for (i, &rect) in l.swatch_rects.iter().enumerate() {
        tree.button(
            NID_COLOR_BASE + i as u32,
            rect,
            &format!("Color: {}", COLOR_NAMES[i]),
            true,
            state.doc.color_index == i,
        );
    }
    tree.button(
        NID_STROKE_MINUS,
        l.btn_stroke_minus,
        "Stroke Width -",
        state.doc.stroke_width > MIN_STROKE,
        false,
    );
    tree.button(
        NID_STROKE_PLUS,
        l.btn_stroke_plus,
        "Stroke Width +",
        state.doc.stroke_width < MAX_STROKE,
        false,
    );
    tree.textbox(
        NID_CALLOUT_TEXT,
        l.callout_box,
        "Callout Pill Label",
        &state.doc.callout_text,
        state.focus == FocusArea::CalloutText,
    );
    tree.button(
        NID_APPLY_CALLOUT,
        l.btn_apply_callout,
        "Apply or Add Text Callout",
        true,
        false,
    );

    // 4. Center Canvas Document (supports direct annotation commands via SetValue)
    {
        let val = format!(
            "{}x{} | Mockup {}x{} | {} | Tool: {} | {} ann ({} redacted)",
            state.doc.capture.width,
            state.doc.capture.height,
            state.composite.width,
            state.composite.height,
            state.doc.mockup.backdrop.label(),
            state.doc.active_tool.label(),
            state.doc.annotations.len(),
            state.doc.redaction_count()
        );
        tree.document(
            NID_CANVAS,
            l.canvas,
            "ShotCraft Presentation Canvas",
            &val,
            state.focus == FocusArea::Canvas,
        );
    }

    // 5. Right Sidebar — Annotations
    let has_sel = state.doc.selected_id.is_some();
    let sel_idx = state.doc.selected_index();
    tree.button(
        NID_ANN_UP,
        l.btn_ann_up,
        "Move Annotation Up",
        sel_idx.map(|i| i > 0).unwrap_or(false),
        false,
    );
    tree.button(
        NID_ANN_DOWN,
        l.btn_ann_down,
        "Move Annotation Down",
        sel_idx.map(|i| i + 1 < state.doc.annotations.len()).unwrap_or(false),
        false,
    );
    tree.list(
        NID_ANN_LIST,
        l.ann_list_rect,
        "Annotations List",
        &format!("{} items", state.doc.annotations.len()),
    );
    for slot in 0..ANNS_VISIBLE {
        let idx = state.ann_scroll + slot;
        let Some(ann) = state.doc.annotations.get(idx) else {
            break;
        };
        let selected = state.doc.selected_id == Some(ann.id);
        tree.list_item(
            NID_ANN_ITEM_BASE + slot as u32,
            l.ann_rows[slot],
            &format!("#{} {}", ann.id, ann.kind.short_badge()),
            &ann.summary(),
            selected,
        );
    }
    tree.button(NID_ANN_PREV, l.btn_ann_prev, "Previous Annotation", !state.doc.annotations.is_empty(), false);
    tree.button(NID_ANN_NEXT, l.btn_ann_next, "Next Annotation", !state.doc.annotations.is_empty(), false);
    tree.button(NID_ANN_DUP, l.btn_ann_dup, "Duplicate Annotation", has_sel, false);
    tree.button(NID_ANN_DEL, l.btn_ann_del, "Delete Annotation", has_sel, false);

    // 6. Right Sidebar — Capture Files & Export Filename
    tree.button(NID_SCAN_FILES, l.btn_scan_files, "Refresh /home & Pictures", true, false);
    tree.list(
        NID_FILE_LIST,
        l.file_list_rect,
        "Capture Files List",
        &format!("{} files", state.files.len()),
    );
    for slot in 0..FILES_VISIBLE {
        let idx = state.file_scroll + slot;
        let Some(ent) = state.files.get(idx) else {
            break;
        };
        let selected = state.doc.source_path == ent.path;
        tree.list_item(
            NID_FILE_ITEM_BASE + slot as u32,
            l.file_rows[slot],
            &format!("[{}] {}", ent.badge, ent.name),
            &ent.path,
            selected,
        );
    }
    tree.button(
        NID_FILES_UP,
        l.btn_files_up,
        "Scroll Files Up",
        state.file_scroll > 0,
        false,
    );
    tree.button(
        NID_FILES_DOWN,
        l.btn_files_down,
        "Scroll Files Down",
        state.file_scroll + FILES_VISIBLE < state.files.len(),
        false,
    );
    tree.button(NID_LOAD_DEMO_SIDE, l.btn_load_demo_side, "Load Demo Capture", true, state.doc.is_demo);
    tree.textbox(
        NID_FILENAME,
        l.filename_box,
        "Export Filename",
        &state.filename,
        state.focus == FocusArea::Filename,
    );

    // 7. Bottom Status Bar
    tree.label_val(NID_STATUS, l.status_bar, "Status", &state.status);

    tree
}

/// Dispatch zero-coordinate OS-native `SemanticAction` directly onto `AppState`.
pub fn handle_semantic_act<F: FsBackend>(
    state: &mut AppState,
    l: &Layout,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_RESET_DEMO | NID_LOAD_DEMO_SIDE => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.reset_demo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SCAN_TOP | NID_SCAN_FILES => match action {
            SemanticAction::Invoke => {
                state.scan_capture_files(fs);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE_JSON => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.save_shot_json(fs) {
                    state.status = format!("Save JSON failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_PNG => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_png(fs) {
                    state.status = format!("Export PNG failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_PDF => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_pdf(fs) {
                    state.status = format!("Export PDF failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_UNDO => match action {
            SemanticAction::Invoke => {
                state.undo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REDO => match action {
            SemanticAction::Invoke => {
                state.redo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DEL_TOP | NID_ANN_DEL => match action {
            SemanticAction::Invoke => {
                state.delete_selected();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CLEAR_ALL => match action {
            SemanticAction::Invoke => {
                state.clear_all();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ZOOM_OUT => match action {
            SemanticAction::Invoke => {
                state.zoom_out(l.canvas);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ZOOM_FIT => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.zoom_to_fit();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ZOOM_IN => match action {
            SemanticAction::Invoke => {
                state.zoom_in(l.canvas);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_BACKDROP_BASE..NID_BACKDROP_BASE + 6).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_BACKDROP_BASE) as usize;
                state.set_backdrop(Backdrop::ALL[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_PADDING_BASE..NID_PADDING_BASE + 4).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_PADDING_BASE) as usize;
                state.set_padding(PADDING_OPTIONS[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_RADIUS_BASE..NID_RADIUS_BASE + 3).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_RADIUS_BASE) as usize;
                state.set_corner_radius(RADIUS_OPTIONS[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CHROME_TOGGLE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_window_chrome();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SHADOW_TOGGLE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_soft_shadow();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SELECT_MODE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_select_mode();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_TOOL_BASE..NID_TOOL_BASE + 7).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_TOOL_BASE) as usize;
                state.set_tool(Tool::ALL[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_COLOR_BASE..NID_COLOR_BASE + 6).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_COLOR_BASE) as usize;
                state.set_color_index(idx);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_STROKE_MINUS => match action {
            SemanticAction::Invoke => {
                state.adjust_stroke(-1);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_STROKE_PLUS => match action {
            SemanticAction::Invoke => {
                state.adjust_stroke(1);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CALLOUT_TEXT => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusArea::CalloutText;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                let clean: String = val
                    .chars()
                    .filter(|c| (*c as u32) >= 0x20)
                    .take(32)
                    .collect();
                state.doc.callout_text = clean;
                state.focus = FocusArea::CalloutText;
                state.status = format!("Callout label set: \"{}\"", state.doc.callout_text);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_APPLY_CALLOUT => match action {
            SemanticAction::Invoke => {
                state.apply_or_insert_callout();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CANVAS => match action {
            SemanticAction::Focus => {
                state.focus = FocusArea::Canvas;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(cmd) => {
                state.focus = FocusArea::Canvas;
                match state.execute_annotation_command(cmd) {
                    Ok(()) => SemanticOutcome::Ok,
                    Err(e) => {
                        state.status = e;
                        SemanticOutcome::Unsupported
                    }
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ANN_UP => match action {
            SemanticAction::Invoke => {
                if state.doc.reorder_selected(-1) {
                    state.ensure_selected_visible();
                    state.recomposite();
                    state.status = String::from("Moved annotation earlier in z-order");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ANN_DOWN => match action {
            SemanticAction::Invoke => {
                if state.doc.reorder_selected(1) {
                    state.ensure_selected_visible();
                    state.recomposite();
                    state.status = String::from("Moved annotation later in z-order");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_ANN_ITEM_BASE..NID_ANN_ITEM_BASE + ANNS_VISIBLE as u32).contains(&id) => {
            let slot = (id - NID_ANN_ITEM_BASE) as usize;
            let idx = state.ann_scroll + slot;
            if let Some(ann) = state.doc.annotations.get(idx) {
                match action {
                    SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                        state.doc.selected_id = Some(ann.id);
                        state.status = format!("Selected {}", ann.summary());
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                }
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_ANN_PREV => match action {
            SemanticAction::Invoke => {
                if state.doc.select_cycle(-1) {
                    state.ensure_selected_visible();
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ANN_NEXT => match action {
            SemanticAction::Invoke => {
                if state.doc.select_cycle(1) {
                    state.ensure_selected_visible();
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ANN_DUP => match action {
            SemanticAction::Invoke => {
                if state.doc.duplicate_selected().is_some() {
                    state.ensure_selected_visible();
                    state.recomposite();
                    state.status = String::from("Duplicated selected annotation");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_FILE_ITEM_BASE..NID_FILE_ITEM_BASE + FILES_VISIBLE as u32).contains(&id) => {
            let slot = (id - NID_FILE_ITEM_BASE) as usize;
            let idx = state.file_scroll + slot;
            if let Some(entry) = state.files.get(idx).cloned() {
                match action {
                    SemanticAction::Invoke | SemanticAction::Select => {
                        if let Err(e) = state.open_file_path(&entry.path, fs) {
                            state.status = format!("Open failed: {e}");
                        }
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                }
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_FILES_UP => match action {
            SemanticAction::Invoke => {
                state.file_scroll = state.file_scroll.saturating_sub(1);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILES_DOWN => match action {
            SemanticAction::Invoke => {
                let max_s = state.files.len().saturating_sub(FILES_VISIBLE);
                state.file_scroll = (state.file_scroll + 1).min(max_s);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILENAME => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusArea::Filename;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                let clean: String = val
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
                    .take(36)
                    .collect();
                if !clean.is_empty() {
                    state.filename = clean;
                }
                state.focus = FocusArea::Filename;
                state.status = format!("Export filename: {}", state.filename);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        _ => SemanticOutcome::NotFound,
    }
}
