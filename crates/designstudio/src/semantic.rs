//! Cross-target OS-Native Semantic UI tree builder & `OP_SEMANTIC_ACT` dispatcher
//! for DesignStudio Pro (39–63 labeled interactive controls across all tabs,
//! strictly `<= 96` bounded nodes, verified via `tree.assert_valid(WIN_W, WIN_H)`).
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};

use crate::{
    engine::{
        DesignEngine, FocusField, HitTarget, InspectorTab, PendingIo, FILES_VISIBLE, FRAME_VISIBLE,
        PAGE_VISIBLE,
    },
    model::{FrameKind, PagePreset, TextAlign, ViewMode},
};

pub mod ids {
    // Top Toolbar (10..25)
    pub const BTN_NEW: u32 = 10;
    pub const BTN_SAVE: u32 = 11;
    pub const BTN_PDF: u32 = 12;
    pub const BTN_SVG: u32 = 13;
    pub const BTN_PNG: u32 = 14;
    pub const BTN_ADD_PAGE: u32 = 15;
    pub const BTN_DUP_PAGE: u32 = 16;
    pub const BTN_DEL_PAGE: u32 = 17;
    pub const BTN_VIEW_MODE: u32 = 18;
    pub const BTN_GUIDES: u32 = 19;
    pub const BTN_CROP: u32 = 20;
    pub const BTN_PRESET: u32 = 21;
    pub const BTN_COLS: u32 = 22;
    pub const BTN_UNDO: u32 = 23;
    pub const BTN_REDO: u32 = 24;
    pub const BTN_MASTER: u32 = 25;

    // Left Sidebar: Pages & Add Frame Palette (30..49)
    pub const LIST_PAGES: u32 = 30;
    pub const BTN_PAGE_UP: u32 = 31;
    pub const BTN_PAGE_DOWN: u32 = 32;
    pub const PAGE_ITEM_BASE: u32 = 33; // 33..36
    pub const BTN_PAGES_PREV: u32 = 37;
    pub const BTN_PAGES_NEXT: u32 = 38;
    pub const BTN_ADD_TEXT: u32 = 40;
    pub const BTN_ADD_SHAPE: u32 = 41;
    pub const BTN_ADD_QUOTE: u32 = 42;
    pub const BTN_ADD_IMAGE: u32 = 43;
    pub const BTN_ADD_RULE: u32 = 44;

    // Center Publication Canvas Document (50)
    pub const DOC_PUBLICATION: u32 = 50;

    // Right Inspector Tabs (55..57)
    pub const TAB_FRAME: u32 = 55;
    pub const TAB_LAYOUT: u32 = 56;
    pub const TAB_FILES: u32 = 57;

    // Frame Inspector Tab (60..91)
    pub const FRAME_ITEM_BASE: u32 = 60; // 60..63
    pub const INPUT_FRAME_TEXT: u32 = 64;
    pub const BTN_STYLE: u32 = 65;
    pub const BTN_ALIGN_L: u32 = 66;
    pub const BTN_ALIGN_C: u32 = 67;
    pub const BTN_ALIGN_R: u32 = 68;
    pub const BTN_LINK_FLOW: u32 = 69;
    pub const BTN_COLOR_TARGET: u32 = 70;
    pub const BTN_Z_DOWN: u32 = 71;
    pub const BTN_Z_UP: u32 = 72;
    pub const SWATCH_BASE: u32 = 73; // 73..78
    pub const BTN_MOVE_L: u32 = 79;
    pub const BTN_MOVE_U: u32 = 80;
    pub const BTN_MOVE_D: u32 = 81;
    pub const BTN_MOVE_R: u32 = 82;
    pub const BTN_W_DEC: u32 = 83;
    pub const BTN_W_INC: u32 = 84;
    pub const BTN_H_DEC: u32 = 85;
    pub const BTN_H_INC: u32 = 86;
    pub const BTN_SNAP_COL: u32 = 87;
    pub const BTN_DUP_FRAME: u32 = 88;
    pub const BTN_DEL_FRAME: u32 = 89;

    // Layout / Master Page Inspector Tab (100..116)
    pub const CHK_MASTER: u32 = 100;
    pub const INPUT_MASTER_HDR: u32 = 101;
    pub const INPUT_MASTER_FTR: u32 = 102;
    pub const CHK_FOLIO: u32 = 103;
    pub const BTN_PRESET_A4: u32 = 104;
    pub const BTN_PRESET_LETTER: u32 = 105;
    pub const BTN_PRESET_MAG: u32 = 106;
    pub const BTN_COL_1: u32 = 107;
    pub const BTN_COL_2: u32 = 108;
    pub const BTN_COL_3: u32 = 109;
    pub const BTN_MARGIN_DEC: u32 = 110;
    pub const BTN_MARGIN_INC: u32 = 111;
    pub const BTN_GUTTER_DEC: u32 = 112;
    pub const BTN_GUTTER_INC: u32 = 113;
    pub const CHK_GUIDES: u32 = 114;
    pub const CHK_CROP: u32 = 115;
    pub const CHK_SPREAD: u32 = 116;

    // Files Inspector Tab (120..135)
    pub const INPUT_FILE_PATH: u32 = 120;
    pub const BTN_FILES_SAVE: u32 = 121;
    pub const BTN_FILES_PDF: u32 = 122;
    pub const BTN_FILES_SVG: u32 = 123;
    pub const BTN_FILES_PNG: u32 = 124;
    pub const BTN_FILES_REFRESH: u32 = 125;
    pub const FILE_ITEM_BASE: u32 = 126; // 126..133

    // Status Bar (199)
    pub const INFO_STATUS: u32 = 199;
}

/// Build the deterministic semantic tree matching exact painted window rects.
pub fn build_semantic_tree(eng: &DesignEngine) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let lay = eng.layout();
    let total_pages = eng.page_count();
    let page = eng.active_page();

    // --- Top Toolbar (16 interactive controls) ---
    tree.button(ids::BTN_NEW, lay.btn_new, "New Publication", true, false);
    tree.button(ids::BTN_SAVE, lay.btn_save, "Save .dpub", true, false);
    tree.button(ids::BTN_PDF, lay.btn_pdf, "Export PDF 1.4", true, false);
    tree.button(ids::BTN_SVG, lay.btn_svg, "Export SVG 1.1", true, false);
    tree.button(ids::BTN_PNG, lay.btn_png, "Export PNG Preview", true, false);
    tree.button(ids::BTN_ADD_PAGE, lay.btn_add_page, "Add Page", true, false);
    tree.button(ids::BTN_DUP_PAGE, lay.btn_dup_page, "Duplicate Page", true, false);
    tree.button(
        ids::BTN_DEL_PAGE,
        lay.btn_del_page,
        "Delete Page",
        total_pages > 1,
        false,
    );
    let view_lbl = format!("View Mode: {}", eng.view_mode.name());
    tree.button(
        ids::BTN_VIEW_MODE,
        lay.btn_view_mode,
        &view_lbl,
        true,
        eng.view_mode == ViewMode::Spread,
    );
    tree.button(
        ids::BTN_GUIDES,
        lay.btn_guides,
        "Toggle Margin & Column Guides",
        true,
        eng.pub_doc.guides.show_guides,
    );
    tree.button(
        ids::BTN_CROP,
        lay.btn_crop,
        "Toggle Bleed & Crop Marks",
        true,
        eng.pub_doc.guides.show_crop_marks,
    );
    let preset_lbl = format!("Page Preset: {}", eng.pub_doc.preset.name());
    tree.button(ids::BTN_PRESET, lay.btn_preset, &preset_lbl, true, false);
    let cols_lbl = format!("Columns: {}", eng.pub_doc.guides.columns);
    tree.button(ids::BTN_COLS, lay.btn_cols, &cols_lbl, true, false);
    tree.button(ids::BTN_UNDO, lay.btn_undo, "Undo", eng.can_undo(), false);
    tree.button(ids::BTN_REDO, lay.btn_redo, "Redo", eng.can_redo(), false);
    tree.button(
        ids::BTN_MASTER,
        lay.btn_master,
        "Toggle Master Page",
        true,
        eng.pub_doc.master.enabled,
    );

    // --- Left Sidebar: Pages & Add Frame Palette ---
    let pages_val = format!("{total_pages} pages");
    tree.list(ids::LIST_PAGES, lay.pages_hdr, "Pages List", &pages_val);
    tree.button(
        ids::BTN_PAGE_UP,
        lay.btn_page_up,
        "Move Page Up",
        eng.current_page > 0,
        false,
    );
    tree.button(
        ids::BTN_PAGE_DOWN,
        lay.btn_page_down,
        "Move Page Down",
        eng.current_page + 1 < total_pages,
        false,
    );
    for vis in 0..PAGE_VISIBLE {
        let abs = eng.page_scroll + vis;
        if let Some(p) = eng.pub_doc.pages.get(abs) {
            let lbl = format!("Page {:02}: {}", abs + 1, p.label);
            let meta = format!("{} frames", p.frames.len());
            tree.list_item(
                ids::PAGE_ITEM_BASE + vis as u32,
                lay.page_card(vis),
                &lbl,
                &meta,
                abs == eng.current_page,
            );
        }
    }
    tree.button(
        ids::BTN_PAGES_PREV,
        lay.btn_pages_prev,
        "Scroll Pages Up",
        eng.page_scroll > 0,
        false,
    );
    tree.button(
        ids::BTN_PAGES_NEXT,
        lay.btn_pages_next,
        "Scroll Pages Down",
        eng.page_scroll + PAGE_VISIBLE < total_pages,
        false,
    );
    tree.button(ids::BTN_ADD_TEXT, lay.btn_add_text, "Add Text Frame", true, false);
    tree.button(ids::BTN_ADD_SHAPE, lay.btn_add_shape, "Add Shape Box", true, false);
    tree.button(ids::BTN_ADD_QUOTE, lay.btn_add_quote, "Add Pull-Quote", true, false);
    tree.button(ids::BTN_ADD_IMAGE, lay.btn_add_image, "Add Image Frame", true, false);
    tree.button(ids::BTN_ADD_RULE, lay.btn_add_rule, "Add Divider Rule", true, false);

    // --- Center Publication Canvas Document ---
    let doc_label = format!(
        "{} — Page {} of {}",
        eng.pub_doc.title,
        eng.current_page + 1,
        total_pages
    );
    let doc_val = format!(
        "{} | {} | {} Cols | Master:{} | {}",
        eng.pub_doc.preset.name(),
        eng.view_mode.name(),
        eng.pub_doc.guides.columns,
        if eng.pub_doc.master.enabled { "ON" } else { "OFF" },
        page.summary()
    );
    tree.document(
        ids::DOC_PUBLICATION,
        lay.canvas_viewport,
        &doc_label,
        &doc_val,
        eng.focus == FocusField::None,
    );

    // --- Right Inspector Tabs ---
    tree.tab(
        ids::TAB_FRAME,
        lay.tab_frame,
        "Frame Inspector",
        eng.inspector_tab == InspectorTab::Frame,
        false,
    );
    tree.tab(
        ids::TAB_LAYOUT,
        lay.tab_layout,
        "Master & Layout",
        eng.inspector_tab == InspectorTab::Layout,
        false,
    );
    tree.tab(
        ids::TAB_FILES,
        lay.tab_files,
        "Files & Export",
        eng.inspector_tab == InspectorTab::Files,
        false,
    );

    match eng.inspector_tab {
        InspectorTab::Frame => {
            for vis in 0..FRAME_VISIBLE {
                let abs = eng.frame_scroll + vis;
                if let Some(f) = page.frames.get(abs) {
                    let meta = format!("({},{}) {}x{}", f.x, f.y, f.w, f.h);
                    tree.list_item(
                        ids::FRAME_ITEM_BASE + vis as u32,
                        lay.frame_row(vis),
                        &f.short_label(),
                        &meta,
                        eng.selected_frame == Some(abs),
                    );
                }
            }
            let has_f = eng.active_frame().is_some();
            let f_text = eng.active_frame().map(|f| f.text.as_str()).unwrap_or("");
            tree.textbox(
                ids::INPUT_FRAME_TEXT,
                lay.frame_text_input,
                "Frame Text Content",
                f_text,
                eng.focus == FocusField::FrameText,
            );
            let style_lbl = eng
                .active_frame()
                .map(|f| format!("Style: {}", f.style.name()))
                .unwrap_or_else(|| String::from("Typography Style"));
            tree.button(ids::BTN_STYLE, lay.btn_style, &style_lbl, has_f, false);
            let cur_align = eng.active_frame().map(|f| f.align);
            tree.button(
                ids::BTN_ALIGN_L,
                lay.btn_align_l,
                "Align Left",
                has_f,
                cur_align == Some(TextAlign::Left),
            );
            tree.button(
                ids::BTN_ALIGN_C,
                lay.btn_align_c,
                "Align Center",
                has_f,
                cur_align == Some(TextAlign::Center),
            );
            tree.button(
                ids::BTN_ALIGN_R,
                lay.btn_align_r,
                "Align Right",
                has_f,
                cur_align == Some(TextAlign::Right),
            );
            let is_text = eng.active_frame().is_some_and(|f| f.kind == FrameKind::Text);
            let is_linked = eng.active_frame().is_some_and(|f| f.next_frame_id.is_some());
            tree.button(
                ids::BTN_LINK_FLOW,
                lay.btn_link_flow,
                if is_linked {
                    "Unlink Text Overflow"
                } else {
                    "Link Text Overflow"
                },
                is_text,
                is_linked,
            );
            let target_lbl = format!("Color Target: {}", eng.color_target.name());
            tree.button(ids::BTN_COLOR_TARGET, lay.btn_color_target, &target_lbl, has_f, false);
            tree.button(ids::BTN_Z_DOWN, lay.btn_z_down, "Send Backward", has_f, false);
            tree.button(ids::BTN_Z_UP, lay.btn_z_up, "Bring Forward", has_f, false);
            for i in 0..6 {
                let lbl = format!("Editorial Swatch {}", i + 1);
                tree.button(ids::SWATCH_BASE + i as u32, lay.swatch(i), &lbl, has_f, false);
            }
            tree.button(ids::BTN_MOVE_L, lay.btn_move_l, "Move Frame Left", has_f, false);
            tree.button(ids::BTN_MOVE_U, lay.btn_move_u, "Move Frame Up", has_f, false);
            tree.button(ids::BTN_MOVE_D, lay.btn_move_d, "Move Frame Down", has_f, false);
            tree.button(ids::BTN_MOVE_R, lay.btn_move_r, "Move Frame Right", has_f, false);
            tree.button(ids::BTN_W_DEC, lay.btn_w_dec, "Decrease Width", has_f, false);
            tree.button(ids::BTN_W_INC, lay.btn_w_inc, "Increase Width", has_f, false);
            tree.button(ids::BTN_H_DEC, lay.btn_h_dec, "Decrease Height", has_f, false);
            tree.button(ids::BTN_H_INC, lay.btn_h_inc, "Increase Height", has_f, false);
            tree.button(ids::BTN_SNAP_COL, lay.btn_snap_col, "Snap Frame to Column", has_f, false);
            tree.button(ids::BTN_DUP_FRAME, lay.btn_dup_frame, "Duplicate Frame", has_f, false);
            tree.button(ids::BTN_DEL_FRAME, lay.btn_del_frame, "Delete Frame", has_f, false);
        }
        InspectorTab::Layout => {
            tree.checkbox(
                ids::CHK_MASTER,
                lay.chk_master,
                "Enable Master Page",
                eng.pub_doc.master.enabled,
                true,
            );
            tree.textbox(
                ids::INPUT_MASTER_HDR,
                lay.input_master_hdr,
                "Master Running Header",
                &eng.pub_doc.master.header_text,
                eng.focus == FocusField::MasterHeader,
            );
            tree.textbox(
                ids::INPUT_MASTER_FTR,
                lay.input_master_ftr,
                "Master Running Footer",
                &eng.pub_doc.master.footer_text,
                eng.focus == FocusField::MasterFooter,
            );
            tree.checkbox(
                ids::CHK_FOLIO,
                lay.chk_folio,
                "Auto Folio Page Numbers",
                eng.pub_doc.master.show_folio,
                true,
            );
            tree.button(
                ids::BTN_PRESET_A4,
                lay.btn_preset_a4,
                "Preset A4 (595x842)",
                true,
                eng.pub_doc.preset == PagePreset::A4,
            );
            tree.button(
                ids::BTN_PRESET_LETTER,
                lay.btn_preset_letter,
                "Preset Letter (612x792)",
                true,
                eng.pub_doc.preset == PagePreset::Letter,
            );
            tree.button(
                ids::BTN_PRESET_MAG,
                lay.btn_preset_mag,
                "Preset Magazine (540x720)",
                true,
                eng.pub_doc.preset == PagePreset::Magazine,
            );
            tree.button(
                ids::BTN_COL_1,
                lay.btn_col_1,
                "1 Column Layout",
                true,
                eng.pub_doc.guides.columns == 1,
            );
            tree.button(
                ids::BTN_COL_2,
                lay.btn_col_2,
                "2 Column Layout",
                true,
                eng.pub_doc.guides.columns == 2,
            );
            tree.button(
                ids::BTN_COL_3,
                lay.btn_col_3,
                "3 Column Layout",
                true,
                eng.pub_doc.guides.columns == 3,
            );
            tree.button(ids::BTN_MARGIN_DEC, lay.btn_margin_dec, "Decrease Margins", true, false);
            tree.button(ids::BTN_MARGIN_INC, lay.btn_margin_inc, "Increase Margins", true, false);
            tree.button(ids::BTN_GUTTER_DEC, lay.btn_gutter_dec, "Decrease Gutter", true, false);
            tree.button(ids::BTN_GUTTER_INC, lay.btn_gutter_inc, "Increase Gutter", true, false);
            tree.checkbox(
                ids::CHK_GUIDES,
                lay.chk_guides,
                "Show Margin & Column Guides",
                eng.pub_doc.guides.show_guides,
                true,
            );
            tree.checkbox(
                ids::CHK_CROP,
                lay.chk_crop,
                "Bleed & Printer Crop Marks",
                eng.pub_doc.guides.show_crop_marks,
                true,
            );
            tree.checkbox(
                ids::CHK_SPREAD,
                lay.chk_spread,
                "Facing-Page Spread View",
                eng.view_mode == ViewMode::Spread,
                true,
            );
        }
        InspectorTab::Files => {
            tree.textbox(
                ids::INPUT_FILE_PATH,
                lay.input_file_path,
                "Publication File Path (.dpub)",
                &eng.file_path,
                eng.focus == FocusField::FilePath,
            );
            tree.button(ids::BTN_FILES_SAVE, lay.btn_files_save, "Save .dpub File", true, false);
            tree.button(ids::BTN_FILES_PDF, lay.btn_files_pdf, "Export Multi-Page PDF", true, false);
            tree.button(ids::BTN_FILES_SVG, lay.btn_files_svg, "Export SVG Spread", true, false);
            tree.button(ids::BTN_FILES_PNG, lay.btn_files_png, "Export PNG Preview", true, false);
            tree.button(
                ids::BTN_FILES_REFRESH,
                lay.btn_files_refresh,
                "Refresh /home Files",
                true,
                false,
            );
            for vis in 0..FILES_VISIBLE {
                if let Some(f) = eng.home_files.get(vis) {
                    let meta = format!("{} B", f.size);
                    tree.list_item(
                        ids::FILE_ITEM_BASE + vis as u32,
                        lay.file_row(vis),
                        &f.name,
                        &meta,
                        eng.file_path == f.path,
                    );
                }
            }
        }
    }

    tree.label_val(ids::INFO_STATUS, lay.status_bar, "Status", &eng.status_msg);
    tree
}

/// Dispatch zero-coordinate `OP_SEMANTIC_ACT` calls against `DesignEngine`.
pub fn handle_semantic_act(
    eng: &mut DesignEngine,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, Option<PendingIo>) {
    // Textboxes supporting Focus & SetValue
    match node_id {
        ids::INPUT_FRAME_TEXT => {
            if eng.inspector_tab != InspectorTab::Frame {
                return (SemanticOutcome::NotFound, None);
            }
            return match action {
                SemanticAction::Focus => {
                    eng.focus = FocusField::FrameText;
                    (SemanticOutcome::Ok, None)
                }
                SemanticAction::SetValue(val) => {
                    if eng.set_selected_text(val) {
                        (SemanticOutcome::Ok, None)
                    } else {
                        (SemanticOutcome::Unsupported, None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, None),
            };
        }
        ids::INPUT_MASTER_HDR => {
            if eng.inspector_tab != InspectorTab::Layout {
                return (SemanticOutcome::NotFound, None);
            }
            return match action {
                SemanticAction::Focus => {
                    eng.focus = FocusField::MasterHeader;
                    (SemanticOutcome::Ok, None)
                }
                SemanticAction::SetValue(val) => {
                    eng.pub_doc.master.header_text = String::from(val);
                    eng.dirty = true;
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            };
        }
        ids::INPUT_MASTER_FTR => {
            if eng.inspector_tab != InspectorTab::Layout {
                return (SemanticOutcome::NotFound, None);
            }
            return match action {
                SemanticAction::Focus => {
                    eng.focus = FocusField::MasterFooter;
                    (SemanticOutcome::Ok, None)
                }
                SemanticAction::SetValue(val) => {
                    eng.pub_doc.master.footer_text = String::from(val);
                    eng.dirty = true;
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            };
        }
        ids::INPUT_FILE_PATH => {
            if eng.inspector_tab != InspectorTab::Files {
                return (SemanticOutcome::NotFound, None);
            }
            return match action {
                SemanticAction::Focus => {
                    eng.focus = FocusField::FilePath;
                    (SemanticOutcome::Ok, None)
                }
                SemanticAction::SetValue(val) => {
                    eng.file_path = String::from(val);
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            };
        }
        ids::DOC_PUBLICATION => {
            return match action {
                SemanticAction::Focus => {
                    eng.focus = FocusField::None;
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            };
        }
        _ => {}
    }

    // Page list items (33..36)
    if (ids::PAGE_ITEM_BASE..ids::PAGE_ITEM_BASE + PAGE_VISIBLE as u32).contains(&node_id) {
        let vis = (node_id - ids::PAGE_ITEM_BASE) as usize;
        if eng.page_scroll + vis >= eng.page_count() {
            return (SemanticOutcome::NotFound, None);
        }
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                eng.select_page(eng.page_scroll + vis);
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        };
    }

    // Frame list items (60..63)
    if (ids::FRAME_ITEM_BASE..ids::FRAME_ITEM_BASE + FRAME_VISIBLE as u32).contains(&node_id) {
        if eng.inspector_tab != InspectorTab::Frame {
            return (SemanticOutcome::NotFound, None);
        }
        let vis = (node_id - ids::FRAME_ITEM_BASE) as usize;
        if eng.frame_scroll + vis >= eng.active_page().frames.len() {
            return (SemanticOutcome::NotFound, None);
        }
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                eng.select_frame(eng.frame_scroll + vis);
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        };
    }

    // Editorial color swatches (73..78)
    if (ids::SWATCH_BASE..ids::SWATCH_BASE + 6).contains(&node_id) {
        if eng.inspector_tab != InspectorTab::Frame {
            return (SemanticOutcome::NotFound, None);
        }
        let idx = (node_id - ids::SWATCH_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                eng.apply_swatch(idx);
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        };
    }

    // Home `.dpub` file rows (126..133)
    if (ids::FILE_ITEM_BASE..ids::FILE_ITEM_BASE + FILES_VISIBLE as u32).contains(&node_id) {
        if eng.inspector_tab != InspectorTab::Files {
            return (SemanticOutcome::NotFound, None);
        }
        let vis = (node_id - ids::FILE_ITEM_BASE) as usize;
        let Some(f) = eng.home_files.get(vis) else {
            return (SemanticOutcome::NotFound, None);
        };
        let path = f.path.clone();
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                (SemanticOutcome::Ok, Some(PendingIo::LoadDpub(path)))
            }
            _ => (SemanticOutcome::Unsupported, None),
        };
    }

    // Buttons, tabs & checkboxes mapped cleanly to HitTarget
    let mapped = match node_id {
        ids::BTN_NEW => Some(HitTarget::BtnNew),
        ids::BTN_SAVE => Some(HitTarget::BtnSave),
        ids::BTN_PDF => Some(HitTarget::BtnPdf),
        ids::BTN_SVG => Some(HitTarget::BtnSvg),
        ids::BTN_PNG => Some(HitTarget::BtnPng),
        ids::BTN_ADD_PAGE => Some(HitTarget::BtnAddPage),
        ids::BTN_DUP_PAGE => Some(HitTarget::BtnDupPage),
        ids::BTN_DEL_PAGE => Some(HitTarget::BtnDelPage),
        ids::BTN_VIEW_MODE => Some(HitTarget::BtnViewMode),
        ids::BTN_GUIDES => Some(HitTarget::BtnGuides),
        ids::BTN_CROP => Some(HitTarget::BtnCrop),
        ids::BTN_PRESET => Some(HitTarget::BtnPreset),
        ids::BTN_COLS => Some(HitTarget::BtnCols),
        ids::BTN_UNDO => Some(HitTarget::BtnUndo),
        ids::BTN_REDO => Some(HitTarget::BtnRedo),
        ids::BTN_MASTER => Some(HitTarget::BtnMaster),
        ids::BTN_PAGE_UP => Some(HitTarget::BtnPageUp),
        ids::BTN_PAGE_DOWN => Some(HitTarget::BtnPageDown),
        ids::BTN_PAGES_PREV => Some(HitTarget::BtnPagesPrev),
        ids::BTN_PAGES_NEXT => Some(HitTarget::BtnPagesNext),
        ids::BTN_ADD_TEXT => Some(HitTarget::BtnAddText),
        ids::BTN_ADD_SHAPE => Some(HitTarget::BtnAddShape),
        ids::BTN_ADD_QUOTE => Some(HitTarget::BtnAddQuote),
        ids::BTN_ADD_IMAGE => Some(HitTarget::BtnAddImage),
        ids::BTN_ADD_RULE => Some(HitTarget::BtnAddRule),
        ids::TAB_FRAME => Some(HitTarget::TabFrame),
        ids::TAB_LAYOUT => Some(HitTarget::TabLayout),
        ids::TAB_FILES => Some(HitTarget::TabFiles),

        ids::BTN_STYLE if eng.inspector_tab == InspectorTab::Frame => Some(HitTarget::BtnStyle),
        ids::BTN_ALIGN_L if eng.inspector_tab == InspectorTab::Frame => Some(HitTarget::BtnAlignL),
        ids::BTN_ALIGN_C if eng.inspector_tab == InspectorTab::Frame => Some(HitTarget::BtnAlignC),
        ids::BTN_ALIGN_R if eng.inspector_tab == InspectorTab::Frame => Some(HitTarget::BtnAlignR),
        ids::BTN_LINK_FLOW if eng.inspector_tab == InspectorTab::Frame => Some(HitTarget::BtnLinkFlow),
        ids::BTN_COLOR_TARGET if eng.inspector_tab == InspectorTab::Frame => {
            Some(HitTarget::BtnColorTarget)
        }
        ids::BTN_Z_DOWN if eng.inspector_tab == InspectorTab::Frame => Some(HitTarget::BtnZDown),
        ids::BTN_Z_UP if eng.inspector_tab == InspectorTab::Frame => Some(HitTarget::BtnZUp),
        ids::BTN_MOVE_L if eng.inspector_tab == InspectorTab::Frame => Some(HitTarget::BtnMoveL),
        ids::BTN_MOVE_U if eng.inspector_tab == InspectorTab::Frame => Some(HitTarget::BtnMoveU),
        ids::BTN_MOVE_D if eng.inspector_tab == InspectorTab::Frame => Some(HitTarget::BtnMoveD),
        ids::BTN_MOVE_R if eng.inspector_tab == InspectorTab::Frame => Some(HitTarget::BtnMoveR),
        ids::BTN_W_DEC if eng.inspector_tab == InspectorTab::Frame => Some(HitTarget::BtnWDec),
        ids::BTN_W_INC if eng.inspector_tab == InspectorTab::Frame => Some(HitTarget::BtnWInc),
        ids::BTN_H_DEC if eng.inspector_tab == InspectorTab::Frame => Some(HitTarget::BtnHDec),
        ids::BTN_H_INC if eng.inspector_tab == InspectorTab::Frame => Some(HitTarget::BtnHInc),
        ids::BTN_SNAP_COL if eng.inspector_tab == InspectorTab::Frame => Some(HitTarget::BtnSnapCol),
        ids::BTN_DUP_FRAME if eng.inspector_tab == InspectorTab::Frame => Some(HitTarget::BtnDupFrame),
        ids::BTN_DEL_FRAME if eng.inspector_tab == InspectorTab::Frame => Some(HitTarget::BtnDelFrame),

        ids::CHK_MASTER if eng.inspector_tab == InspectorTab::Layout => Some(HitTarget::ChkMaster),
        ids::CHK_FOLIO if eng.inspector_tab == InspectorTab::Layout => Some(HitTarget::ChkFolio),
        ids::BTN_PRESET_A4 if eng.inspector_tab == InspectorTab::Layout => {
            Some(HitTarget::BtnPresetA4)
        }
        ids::BTN_PRESET_LETTER if eng.inspector_tab == InspectorTab::Layout => {
            Some(HitTarget::BtnPresetLetter)
        }
        ids::BTN_PRESET_MAG if eng.inspector_tab == InspectorTab::Layout => {
            Some(HitTarget::BtnPresetMag)
        }
        ids::BTN_COL_1 if eng.inspector_tab == InspectorTab::Layout => Some(HitTarget::BtnCol1),
        ids::BTN_COL_2 if eng.inspector_tab == InspectorTab::Layout => Some(HitTarget::BtnCol2),
        ids::BTN_COL_3 if eng.inspector_tab == InspectorTab::Layout => Some(HitTarget::BtnCol3),
        ids::BTN_MARGIN_DEC if eng.inspector_tab == InspectorTab::Layout => {
            Some(HitTarget::BtnMarginDec)
        }
        ids::BTN_MARGIN_INC if eng.inspector_tab == InspectorTab::Layout => {
            Some(HitTarget::BtnMarginInc)
        }
        ids::BTN_GUTTER_DEC if eng.inspector_tab == InspectorTab::Layout => {
            Some(HitTarget::BtnGutterDec)
        }
        ids::BTN_GUTTER_INC if eng.inspector_tab == InspectorTab::Layout => {
            Some(HitTarget::BtnGutterInc)
        }
        ids::CHK_GUIDES if eng.inspector_tab == InspectorTab::Layout => Some(HitTarget::ChkGuides),
        ids::CHK_CROP if eng.inspector_tab == InspectorTab::Layout => Some(HitTarget::ChkCrop),
        ids::CHK_SPREAD if eng.inspector_tab == InspectorTab::Layout => Some(HitTarget::ChkSpread),

        ids::BTN_FILES_SAVE if eng.inspector_tab == InspectorTab::Files => {
            Some(HitTarget::BtnFilesSave)
        }
        ids::BTN_FILES_PDF if eng.inspector_tab == InspectorTab::Files => {
            Some(HitTarget::BtnFilesPdf)
        }
        ids::BTN_FILES_SVG if eng.inspector_tab == InspectorTab::Files => {
            Some(HitTarget::BtnFilesSvg)
        }
        ids::BTN_FILES_PNG if eng.inspector_tab == InspectorTab::Files => {
            Some(HitTarget::BtnFilesPng)
        }
        ids::BTN_FILES_REFRESH if eng.inspector_tab == InspectorTab::Files => {
            Some(HitTarget::BtnFilesRefresh)
        }
        _ => None,
    };

    if let Some(hit) = mapped {
        match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle => {
                let op = eng.handle_click(hit);
                (SemanticOutcome::Ok, op)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, None),
            SemanticAction::SetValue(_) => (SemanticOutcome::Unsupported, None),
        }
    } else {
        (SemanticOutcome::NotFound, None)
    }
}
