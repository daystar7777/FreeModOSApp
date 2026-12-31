//! Cross-target OS-Native Semantic UI v3 tree builder, declarative command schema,
//! and `OP_SEMANTIC_ACT` dispatcher for DesignStudio Pro.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec,
    LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree, CAP_ADJUST,
    CAP_INVOKE, CAP_SET_VALUE, ST_ENABLED, ST_INTERACTIVE, ST_VISIBLE,
};

pub use app_semantic::NID_APP_CTL;

use crate::{
    engine::{
        ColorTarget, DesignEngine, FocusField, HitTarget, InspectorTab, PendingIo, StatusKind,
        FILES_VISIBLE, FRAME_VISIBLE, PAGE_VISIBLE,
    },
    model::{
        FrameKind, ImageMotif, PagePreset, Rgb, TextAlign, TextStyle, ViewMode, EDITORIAL_SWATCHES,
    },
};

pub mod ids {
    // Top Toolbar (10..25) — ID 1 is reserved for NID_APP_CTL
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

    // Left Sidebar: Pages & Add Frame Palette (30..44)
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

    // Center Publication Canvas (50)
    pub const DOC_PUBLICATION: u32 = 50;

    // Right Inspector Tabs (55..57) & Frame ScrollArea (58)
    pub const TAB_FRAME: u32 = 55;
    pub const TAB_LAYOUT: u32 = 56;
    pub const TAB_FILES: u32 = 57;
    pub const LIST_FRAMES: u32 = 58;

    // Frame Inspector Tab (60..89)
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

    // Layout / Master Page Inspector Tab (100..118)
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
    pub const SLIDER_MARGIN: u32 = 117;
    pub const SLIDER_GUTTER: u32 = 118;

    // Files Inspector Tab (120..134)
    pub const INPUT_FILE_PATH: u32 = 120;
    pub const BTN_FILES_SAVE: u32 = 121;
    pub const BTN_FILES_PDF: u32 = 122;
    pub const BTN_FILES_SVG: u32 = 123;
    pub const BTN_FILES_PNG: u32 = 124;
    pub const BTN_FILES_REFRESH: u32 = 125;
    pub const FILE_ITEM_BASE: u32 = 126; // 126..133
    pub const LIST_FILES: u32 = 134;

    // Status Bar (199)
    pub const INFO_STATUS: u32 = 199;
}

/// Complete declarative Semantic Control v3 command surface for DesignStudio Pro.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "pub.new",
        args: "",
        summary: "Create blank publication",
    },
    CommandSpec {
        verb: "pub.title",
        args: "<TEXT>",
        summary: "Set publication title",
    },
    CommandSpec {
        verb: "page.select",
        args: "<1..N|prev|next|first|last>",
        summary: "Navigate to page",
    },
    CommandSpec {
        verb: "page.add",
        args: "",
        summary: "Insert editorial page",
    },
    CommandSpec {
        verb: "page.dup",
        args: "",
        summary: "Duplicate active page",
    },
    CommandSpec {
        verb: "page.delete",
        args: "",
        summary: "Delete active page",
    },
    CommandSpec {
        verb: "page.move",
        args: "<up|down>",
        summary: "Reorder active page",
    },
    CommandSpec {
        verb: "view",
        args: "<single|spread|toggle>",
        summary: "Toggle spread view",
    },
    CommandSpec {
        verb: "guides",
        args: "<on|off|toggle>",
        summary: "Toggle column guides",
    },
    CommandSpec {
        verb: "crop",
        args: "<on|off|toggle>",
        summary: "Toggle crop marks",
    },
    CommandSpec {
        verb: "preset",
        args: "<next|a4|letter|magazine>",
        summary: "Set page size preset",
    },
    CommandSpec {
        verb: "columns",
        args: "<1|2|3|next|+1|-1>",
        summary: "Set column grid count",
    },
    CommandSpec {
        verb: "margins",
        args: "<+N|-N|=N|inc|dec|min|max>",
        summary: "Adjust page margins (pt)",
    },
    CommandSpec {
        verb: "gutter",
        args: "<+N|-N|=N|inc|dec|min|max>",
        summary: "Adjust column gutter (pt)",
    },
    CommandSpec {
        verb: "master",
        args: "<on|off|toggle>",
        summary: "Toggle master page",
    },
    CommandSpec {
        verb: "master.header",
        args: "<TEXT>",
        summary: "Set master running header",
    },
    CommandSpec {
        verb: "master.footer",
        args: "<TEXT>",
        summary: "Set master running footer",
    },
    CommandSpec {
        verb: "master.folio",
        args: "<on|off|toggle>",
        summary: "Toggle auto folio numbers",
    },
    CommandSpec {
        verb: "frame.select",
        args: "<idx>",
        summary: "Select frame (0-based)",
    },
    CommandSpec {
        verb: "frame.add",
        args: "<text|shape|quote|image|rule>",
        summary: "Add layout frame",
    },
    CommandSpec {
        verb: "frame.text",
        args: "<TEXT>",
        summary: "Set selected frame text",
    },
    CommandSpec {
        verb: "frame.style",
        args: "<next|display|heading|subhead|body|caption|pullquote>",
        summary: "Set style or image motif",
    },
    CommandSpec {
        verb: "frame.align",
        args: "<left|center|right>",
        summary: "Set text alignment",
    },
    CommandSpec {
        verb: "frame.link",
        args: "[toggle|unlink]",
        summary: "Link/unlink text overflow",
    },
    CommandSpec {
        verb: "frame.color",
        args: "[text|fill|stroke] <0..5|#RRGGBB|none>",
        summary: "Set frame color",
    },
    CommandSpec {
        verb: "frame.z",
        args: "<up|down>",
        summary: "Adjust frame Z-order",
    },
    CommandSpec {
        verb: "frame.move",
        args: "dx=<N> dy=<N> | x=<N> y=<N>",
        summary: "Move selected frame",
    },
    CommandSpec {
        verb: "frame.resize",
        args: "dw=<N> dh=<N> | w=<N> h=<N>",
        summary: "Resize selected frame",
    },
    CommandSpec {
        verb: "frame.snap",
        args: "",
        summary: "Snap frame to column",
    },
    CommandSpec {
        verb: "frame.dup",
        args: "",
        summary: "Duplicate selected frame",
    },
    CommandSpec {
        verb: "frame.delete",
        args: "",
        summary: "Delete selected frame",
    },
    CommandSpec {
        verb: "tab",
        args: "<frame|layout|files>",
        summary: "Switch inspector tab",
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
        verb: "file.path",
        args: "<PATH>",
        summary: "Set .dpub file path",
    },
    CommandSpec {
        verb: "file.refresh",
        args: "",
        summary: "Scan /home for .dpub",
    },
    CommandSpec {
        verb: "file.open",
        args: "[PATH]",
        summary: "Load .dpub publication",
    },
    CommandSpec {
        verb: "file.save",
        args: "[PATH]",
        summary: "Save .dpub publication",
    },
    CommandSpec {
        verb: "export.pdf",
        args: "[PATH]",
        summary: "Export multi-page PDF 1.4",
    },
    CommandSpec {
        verb: "export.svg",
        args: "[PATH]",
        summary: "Export SVG 1.1 page/spread",
    },
    CommandSpec {
        verb: "export.png",
        args: "[PATH]",
        summary: "Export PNG raster preview",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "Show command summary",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh status summary",
    },
];

/// Format compact valid Semantic Control v3 JSON schema (`<= 8 KiB`) for DesignStudio Pro.
pub fn schema_json(eng: &DesignEngine) -> String {
    let tree = build_semantic_tree(eng);
    format_schema_json("designstudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge entries recorded during `dispatch_semantic_act_logged` back into `DesignEngine::sem_log`.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger, fallback_act_id: u32) {
    for e in src.entries() {
        dst.record(
            e.ts_ms,
            e.node_id,
            if e.act_id != 0 { e.act_id } else { fallback_act_id },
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

/// Build the deterministic Semantic UI v3 tree matching exact painted window rects.
pub fn build_semantic_tree(eng: &DesignEngine) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let lay = eng.layout();
    let total_pages = eng.page_count();
    let page = eng.active_page();

    // 0. Root Command/Action Controller (NID_APP_CTL = 1)
    let ctl_summary = format!(
        "Pg {}/{} | {} | {} | {} cols | {}",
        eng.current_page + 1,
        total_pages,
        eng.pub_doc.preset.name(),
        eng.view_mode.name(),
        eng.pub_doc.guides.columns,
        eng.status_msg
    );
    tree.app_control(lay.app_control_rect(), "DesignStudio Control", &ctl_summary);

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
    let cols_val = format!("{} col", eng.pub_doc.guides.columns);
    tree.push(
        ids::BTN_COLS,
        Role::Slider,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST | CAP_SET_VALUE,
        lay.btn_cols,
        "Columns",
        &cols_val,
    );
    tree.button(ids::BTN_UNDO, lay.btn_undo, "Undo", eng.can_undo(), false);
    tree.button(ids::BTN_REDO, lay.btn_redo, "Redo", eng.can_redo(), false);
    tree.button(
        ids::BTN_MASTER,
        lay.btn_master,
        "Toggle Master Page",
        true,
        eng.pub_doc.master.enabled,
    );

    // --- Left Sidebar: Pages ScrollArea & Add Frame Palette ---
    let pages_val = format!("{total_pages} pages (offset {})", eng.page_scroll);
    tree.scrollarea(ids::LIST_PAGES, lay.page_list_rect(), "Pages List", &pages_val);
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
            tree.list_item_in(
                ids::PAGE_ITEM_BASE + vis as u32,
                ids::LIST_PAGES,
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

    // --- Center Publication Canvas (Role::Canvas, CAP_COMMAND | CAP_SCROLL) ---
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
    tree.canvas(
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
            let frames_val = format!("{} frames (offset {})", page.frames.len(), eng.frame_scroll);
            tree.scrollarea(
                ids::LIST_FRAMES,
                lay.frame_list_rect(),
                "Page Frames",
                &frames_val,
            );
            for vis in 0..FRAME_VISIBLE {
                let abs = eng.frame_scroll + vis;
                if let Some(f) = page.frames.get(abs) {
                    let meta = format!("({},{}) {}x{}", f.x, f.y, f.w, f.h);
                    tree.list_item_in(
                        ids::FRAME_ITEM_BASE + vis as u32,
                        ids::LIST_FRAMES,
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
            let m_val = format!("{}pt", eng.pub_doc.guides.margin_top);
            tree.slider(
                ids::SLIDER_MARGIN,
                lay.margin_slider_rect(),
                "Page Margins",
                &m_val,
                true,
                false,
            );
            let g_val = format!("{}pt", eng.pub_doc.guides.gutter);
            tree.slider(
                ids::SLIDER_GUTTER,
                lay.gutter_slider_rect(),
                "Column Gutter",
                &g_val,
                true,
                false,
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
            let files_val = format!("{} .dpub file(s)", eng.home_files.len());
            tree.list(
                ids::LIST_FILES,
                lay.file_list_rect(),
                "Home Publication Files",
                &files_val,
            );
            for vis in 0..FILES_VISIBLE {
                if let Some(f) = eng.home_files.get(vis) {
                    let meta = format!("{} B", f.size);
                    tree.list_item_in(
                        ids::FILE_ITEM_BASE + vis as u32,
                        ids::LIST_FILES,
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

fn unquote(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'"' && b[b.len() - 1] == b'"')
            || (b[0] == b'\'' && b[b.len() - 1] == b'\'')
        {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn handle_columns_adjust(eng: &mut DesignEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() || verb_eq(s, "next") {
        eng.cycle_columns();
        return SemanticOutcome::Ok;
    }
    let cur = eng.pub_doc.guides.columns as i32;
    let Some(next) = parse_adjust_delta(s, cur, 1, 1, 3) else {
        return SemanticOutcome::Unsupported;
    };
    eng.set_columns(next as u8);
    SemanticOutcome::Ok
}

fn handle_margin_adjust(eng: &mut DesignEngine, raw: &str) -> SemanticOutcome {
    let clean = raw
        .trim()
        .strip_suffix("pt")
        .or_else(|| raw.trim().strip_suffix("PT"))
        .unwrap_or(raw.trim());
    let cur = eng.pub_doc.guides.margin_top;
    let Some(next) = parse_adjust_delta(clean, cur, 4, 24, 96) else {
        return SemanticOutcome::Unsupported;
    };
    eng.set_margins(next);
    SemanticOutcome::Ok
}

fn handle_gutter_adjust(eng: &mut DesignEngine, raw: &str) -> SemanticOutcome {
    let clean = raw
        .trim()
        .strip_suffix("pt")
        .or_else(|| raw.trim().strip_suffix("PT"))
        .unwrap_or(raw.trim());
    let cur = eng.pub_doc.guides.gutter;
    let Some(next) = parse_adjust_delta(clean, cur, 4, 6, 48) else {
        return SemanticOutcome::Unsupported;
    };
    eng.set_gutter(next);
    SemanticOutcome::Ok
}

fn handle_scroll_pages(eng: &mut DesignEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = eng.page_count().saturating_sub(PAGE_VISIBLE);
    if verb_eq(s, "up") {
        eng.scroll_pages(-1);
    } else if verb_eq(s, "down") {
        eng.scroll_pages(1);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        eng.scroll_pages(-(PAGE_VISIBLE as i32));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        eng.scroll_pages(PAGE_VISIBLE as i32);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        eng.page_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        eng.page_scroll = max_s;
    } else if let Some(v) = parse_adjust_delta(s, eng.page_scroll as i32, 1, 0, max_s as i32) {
        eng.page_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    SemanticOutcome::Ok
}

fn handle_scroll_frames(eng: &mut DesignEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = eng.active_page().frames.len().saturating_sub(FRAME_VISIBLE);
    if verb_eq(s, "up") {
        eng.scroll_frames(-1);
    } else if verb_eq(s, "down") {
        eng.scroll_frames(1);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        eng.scroll_frames(-(FRAME_VISIBLE as i32));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        eng.scroll_frames(FRAME_VISIBLE as i32);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        eng.frame_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        eng.frame_scroll = max_s;
    } else if let Some(v) = parse_adjust_delta(s, eng.frame_scroll as i32, 1, 0, max_s as i32) {
        eng.frame_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    SemanticOutcome::Ok
}

fn handle_scroll_canvas(eng: &mut DesignEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let last = eng.page_count().saturating_sub(1);
    if verb_eq(s, "up") || verb_eq(s, "prev") || verb_eq(s, "left") || verb_eq(s, "page_up") {
        eng.prev_page();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") || verb_eq(s, "next") || verb_eq(s, "right") || verb_eq(s, "page_down") {
        eng.next_page();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "top") || verb_eq(s, "home") || verb_eq(s, "first") {
        eng.select_page(0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "bottom") || verb_eq(s, "end") || verb_eq(s, "last") {
        eng.select_page(last);
        return SemanticOutcome::Ok;
    }
    if let Some(target) = parse_adjust_delta(s, eng.current_page as i32, 1, 0, last as i32) {
        eng.select_page(target.max(0) as usize);
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

/// Execute a Semantic Control v3 command string against `DesignEngine`.
pub fn execute_command(
    eng: &mut DesignEngine,
    raw: &str,
) -> (SemanticOutcome, Option<PendingIo>) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, None);
    }

    let (outcome, io) = execute_command_inner(eng, verb, args);
    if outcome == SemanticOutcome::Ok {
        eng.sem_log.log_cmd(
            eng.clock_ms,
            LogActor::Agent,
            0,
            verb,
            "designstudio",
            if args.is_empty() { "ok" } else { args },
        );
    }
    (outcome, io)
}

fn execute_command_inner(
    eng: &mut DesignEngine,
    verb: &str,
    args: &str,
) -> (SemanticOutcome, Option<PendingIo>) {
    if verb_eq(verb, "pub.new") {
        eng.new_publication();
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "pub.title") {
        let title = unquote(args);
        if title.is_empty() {
            return (SemanticOutcome::Unsupported, None);
        }
        eng.pub_doc.title = String::from(title);
        eng.dirty = true;
        eng.set_status(StatusKind::Info, format!("Publication title: {title}"));
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "page.select") {
        let a = args.trim();
        if a.is_empty() {
            return (SemanticOutcome::Unsupported, None);
        }
        if verb_eq(a, "prev") {
            eng.prev_page();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "next") {
            eng.next_page();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "first") {
            eng.select_page(0);
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "last") {
            let last = eng.page_count().saturating_sub(1);
            eng.select_page(last);
            return (SemanticOutcome::Ok, None);
        }
        let Ok(num) = a.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, None);
        };
        if num == 0 || num > eng.page_count() {
            return (SemanticOutcome::Unsupported, None);
        }
        eng.select_page(num - 1);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "page.add") {
        eng.add_page();
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "page.dup") {
        eng.duplicate_page();
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "page.delete") {
        return if eng.delete_page() {
            (SemanticOutcome::Ok, None)
        } else {
            (SemanticOutcome::Unsupported, None)
        };
    }

    if verb_eq(verb, "page.move") {
        let a = args.trim();
        if verb_eq(a, "up") {
            eng.move_page_up();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "down") {
            eng.move_page_down();
            return (SemanticOutcome::Ok, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }

    if verb_eq(verb, "view") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            eng.toggle_view_mode();
        } else if verb_eq(a, "single") {
            eng.view_mode = ViewMode::Single;
            eng.set_status(StatusKind::Info, "View mode: Single");
        } else if verb_eq(a, "spread") {
            eng.view_mode = ViewMode::Spread;
            eng.set_status(StatusKind::Info, "View mode: Spread");
        } else {
            return (SemanticOutcome::Unsupported, None);
        }
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "guides") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            eng.toggle_guides();
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            eng.pub_doc.guides.show_guides = true;
            eng.set_status(StatusKind::Info, "Margin & column guides ON");
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            eng.pub_doc.guides.show_guides = false;
            eng.set_status(StatusKind::Info, "Margin & column guides OFF");
        } else {
            return (SemanticOutcome::Unsupported, None);
        }
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "crop") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            eng.toggle_crop_marks();
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            eng.pub_doc.guides.show_crop_marks = true;
            eng.set_status(StatusKind::Info, "Bleed & printer crop marks ON");
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            eng.pub_doc.guides.show_crop_marks = false;
            eng.set_status(StatusKind::Info, "Bleed & printer crop marks OFF");
        } else {
            return (SemanticOutcome::Unsupported, None);
        }
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "preset") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") {
            eng.cycle_preset();
            return (SemanticOutcome::Ok, None);
        }
        let Some(preset) = PagePreset::from_name(a) else {
            return (SemanticOutcome::Unsupported, None);
        };
        eng.set_preset(preset);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "columns") {
        return (handle_columns_adjust(eng, args), None);
    }

    if verb_eq(verb, "margins") {
        return (handle_margin_adjust(eng, args), None);
    }

    if verb_eq(verb, "gutter") {
        return (handle_gutter_adjust(eng, args), None);
    }

    if verb_eq(verb, "master") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            eng.toggle_master_page();
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            if !eng.pub_doc.master.enabled {
                eng.toggle_master_page();
            }
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            if eng.pub_doc.master.enabled {
                eng.toggle_master_page();
            }
        } else {
            return (SemanticOutcome::Unsupported, None);
        }
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "master.header") {
        let text = unquote(args);
        eng.pub_doc.master.header_text = String::from(text);
        eng.dirty = true;
        eng.set_status(StatusKind::Info, "Updated master header");
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "master.footer") {
        let text = unquote(args);
        eng.pub_doc.master.footer_text = String::from(text);
        eng.dirty = true;
        eng.set_status(StatusKind::Info, "Updated master footer");
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "master.folio") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            eng.toggle_master_folio();
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            if !eng.pub_doc.master.show_folio {
                eng.toggle_master_folio();
            }
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            if eng.pub_doc.master.show_folio {
                eng.toggle_master_folio();
            }
        } else {
            return (SemanticOutcome::Unsupported, None);
        }
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "frame.select") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return (SemanticOutcome::Unsupported, None);
        };
        return if eng.select_frame(idx) {
            (SemanticOutcome::Ok, None)
        } else {
            (SemanticOutcome::Unsupported, None)
        };
    }

    if verb_eq(verb, "frame.add") {
        let Some(kind) = FrameKind::from_name(args.trim()) else {
            return (SemanticOutcome::Unsupported, None);
        };
        eng.add_frame(kind);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "frame.text") {
        let text = unquote(args);
        return if eng.set_selected_text(text) {
            (SemanticOutcome::Ok, None)
        } else {
            (SemanticOutcome::Unsupported, None)
        };
    }

    if verb_eq(verb, "frame.style") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") {
            return if eng.cycle_selected_style() {
                (SemanticOutcome::Ok, None)
            } else {
                (SemanticOutcome::Unsupported, None)
            };
        }
        if let Some(style) = TextStyle::from_name(a) {
            return if eng.set_selected_style(style) {
                (SemanticOutcome::Ok, None)
            } else {
                (SemanticOutcome::Unsupported, None)
            };
        }
        if let Some(motif) = ImageMotif::from_name(a) {
            return if eng.set_selected_motif(motif) {
                (SemanticOutcome::Ok, None)
            } else {
                (SemanticOutcome::Unsupported, None)
            };
        }
        return (SemanticOutcome::Unsupported, None);
    }

    if verb_eq(verb, "frame.align") {
        let Some(align) = TextAlign::from_name(args.trim()) else {
            return (SemanticOutcome::Unsupported, None);
        };
        return if eng.set_selected_align(align) {
            (SemanticOutcome::Ok, None)
        } else {
            (SemanticOutcome::Unsupported, None)
        };
    }

    if verb_eq(verb, "frame.link") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            return if eng.toggle_link_selected_frame() {
                (SemanticOutcome::Ok, None)
            } else {
                (SemanticOutcome::Unsupported, None)
            };
        }
        if verb_eq(a, "unlink") || verb_eq(a, "off") {
            if let Some(f) = eng.active_frame_mut() {
                f.next_frame_id = None;
                eng.dirty = true;
                eng.set_status(StatusKind::Info, "Unlinked frame text overflow");
                return (SemanticOutcome::Ok, None);
            }
            return (SemanticOutcome::Unsupported, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }

    if verb_eq(verb, "frame.color") {
        let (first, rest) = parse_command_line(args);
        if first.is_empty() {
            return (SemanticOutcome::Unsupported, None);
        }
        let (target, color_str) = if verb_eq(first, "text") {
            (ColorTarget::Text, rest.trim())
        } else if verb_eq(first, "fill") {
            (ColorTarget::Fill, rest.trim())
        } else if verb_eq(first, "stroke") {
            (ColorTarget::Stroke, rest.trim())
        } else {
            (eng.color_target, first)
        };
        if color_str.is_empty() {
            return (SemanticOutcome::Unsupported, None);
        }
        let color_opt = if verb_eq(color_str, "none") || verb_eq(color_str, "transparent") {
            if target == ColorTarget::Text {
                return (SemanticOutcome::Unsupported, None);
            }
            None
        } else if let Ok(idx) = color_str.parse::<usize>() {
            let Some(&rgb) = EDITORIAL_SWATCHES.get(idx) else {
                return (SemanticOutcome::Unsupported, None);
            };
            Some(rgb)
        } else if let Some(rgb) = Rgb::from_hex(color_str) {
            Some(rgb)
        } else {
            return (SemanticOutcome::Unsupported, None);
        };
        return if eng.set_selected_color(target, color_opt) {
            (SemanticOutcome::Ok, None)
        } else {
            (SemanticOutcome::Unsupported, None)
        };
    }

    if verb_eq(verb, "frame.z") {
        let a = args.trim();
        let forward = if verb_eq(a, "up") || verb_eq(a, "forward") || verb_eq(a, "front") {
            true
        } else if verb_eq(a, "down") || verb_eq(a, "back") || verb_eq(a, "backward") {
            false
        } else {
            return (SemanticOutcome::Unsupported, None);
        };
        eng.z_move_selected(forward);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "frame.move") {
        let x_arg = parse_kv_arg(args, "x");
        let y_arg = parse_kv_arg(args, "y");
        if x_arg.is_some() || y_arg.is_some() {
            let x = match x_arg {
                Some(v) => match v.parse::<i32>() {
                    Ok(n) => Some(n),
                    Err(_) => return (SemanticOutcome::Unsupported, None),
                },
                None => None,
            };
            let y = match y_arg {
                Some(v) => match v.parse::<i32>() {
                    Ok(n) => Some(n),
                    Err(_) => return (SemanticOutcome::Unsupported, None),
                },
                None => None,
            };
            return if eng.set_selected_bounds(x, y, None, None) {
                (SemanticOutcome::Ok, None)
            } else {
                (SemanticOutcome::Unsupported, None)
            };
        }
        let dx_arg = parse_kv_arg(args, "dx");
        let dy_arg = parse_kv_arg(args, "dy");
        if dx_arg.is_none() && dy_arg.is_none() {
            return (SemanticOutcome::Unsupported, None);
        }
        let dx = match dx_arg {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return (SemanticOutcome::Unsupported, None),
            },
            None => 0,
        };
        let dy = match dy_arg {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return (SemanticOutcome::Unsupported, None),
            },
            None => 0,
        };
        return if eng.nudge_selected(dx, dy) {
            (SemanticOutcome::Ok, None)
        } else {
            (SemanticOutcome::Unsupported, None)
        };
    }

    if verb_eq(verb, "frame.resize") {
        let w_arg = parse_kv_arg(args, "w");
        let h_arg = parse_kv_arg(args, "h");
        if w_arg.is_some() || h_arg.is_some() {
            let w = match w_arg {
                Some(v) => match v.parse::<i32>() {
                    Ok(n) => Some(n),
                    Err(_) => return (SemanticOutcome::Unsupported, None),
                },
                None => None,
            };
            let h = match h_arg {
                Some(v) => match v.parse::<i32>() {
                    Ok(n) => Some(n),
                    Err(_) => return (SemanticOutcome::Unsupported, None),
                },
                None => None,
            };
            return if eng.set_selected_bounds(None, None, w, h) {
                (SemanticOutcome::Ok, None)
            } else {
                (SemanticOutcome::Unsupported, None)
            };
        }
        let dw_arg = parse_kv_arg(args, "dw");
        let dh_arg = parse_kv_arg(args, "dh");
        if dw_arg.is_none() && dh_arg.is_none() {
            return (SemanticOutcome::Unsupported, None);
        }
        let dw = match dw_arg {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return (SemanticOutcome::Unsupported, None),
            },
            None => 0,
        };
        let dh = match dh_arg {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return (SemanticOutcome::Unsupported, None),
            },
            None => 0,
        };
        return if eng.resize_selected(dw, dh) {
            (SemanticOutcome::Ok, None)
        } else {
            (SemanticOutcome::Unsupported, None)
        };
    }

    if verb_eq(verb, "frame.snap") {
        return if eng.snap_selected_to_column() {
            (SemanticOutcome::Ok, None)
        } else {
            (SemanticOutcome::Unsupported, None)
        };
    }

    if verb_eq(verb, "frame.dup") {
        return if eng.duplicate_selected_frame() {
            (SemanticOutcome::Ok, None)
        } else {
            (SemanticOutcome::Unsupported, None)
        };
    }

    if verb_eq(verb, "frame.delete") {
        return if eng.delete_selected_frame() {
            (SemanticOutcome::Ok, None)
        } else {
            (SemanticOutcome::Unsupported, None)
        };
    }

    if verb_eq(verb, "tab") {
        let a = args.trim();
        if verb_eq(a, "frame") {
            eng.inspector_tab = InspectorTab::Frame;
            eng.focus = FocusField::None;
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "layout") || verb_eq(a, "master") {
            eng.inspector_tab = InspectorTab::Layout;
            eng.focus = FocusField::None;
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "files") || verb_eq(a, "file") || verb_eq(a, "export") {
            eng.inspector_tab = InspectorTab::Files;
            eng.focus = FocusField::None;
            return (SemanticOutcome::Ok, Some(PendingIo::RefreshFiles));
        }
        return (SemanticOutcome::Unsupported, None);
    }

    if verb_eq(verb, "undo") {
        eng.undo();
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "redo") {
        eng.redo();
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "file.path") {
        let path = unquote(args);
        if path.is_empty() {
            return (SemanticOutcome::Unsupported, None);
        }
        eng.file_path = String::from(path);
        eng.set_status(StatusKind::Info, format!("File path: {path}"));
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "file.refresh") {
        return (SemanticOutcome::Ok, Some(PendingIo::RefreshFiles));
    }

    if verb_eq(verb, "file.open") {
        let path = {
            let a = unquote(args);
            if a.is_empty() {
                eng.dpub_save_path()
            } else {
                String::from(a)
            }
        };
        return (SemanticOutcome::Ok, Some(PendingIo::LoadDpub(path)));
    }

    if verb_eq(verb, "file.save") {
        let path = {
            let a = unquote(args);
            if a.is_empty() {
                eng.dpub_save_path()
            } else {
                eng.file_path = String::from(a);
                eng.dpub_save_path()
            }
        };
        return (SemanticOutcome::Ok, Some(PendingIo::SaveDpub(path)));
    }

    if verb_eq(verb, "export.pdf") {
        let path = {
            let a = unquote(args);
            if a.is_empty() {
                eng.pdf_export_path()
            } else {
                String::from(a)
            }
        };
        return (SemanticOutcome::Ok, Some(PendingIo::ExportPdf(path)));
    }

    if verb_eq(verb, "export.svg") {
        let path = {
            let a = unquote(args);
            if a.is_empty() {
                eng.svg_export_path()
            } else {
                String::from(a)
            }
        };
        return (SemanticOutcome::Ok, Some(PendingIo::ExportSvg(path)));
    }

    if verb_eq(verb, "export.png") {
        let path = {
            let a = unquote(args);
            if a.is_empty() {
                eng.png_export_path()
            } else {
                String::from(a)
            }
        };
        return (SemanticOutcome::Ok, Some(PendingIo::ExportPng(path)));
    }

    if verb_eq(verb, "help") {
        eng.set_status(
            StatusKind::Info,
            "Cmds: pub.* page.* view guides crop preset columns margins gutter master.* frame.* file.* export.*",
        );
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(eng);
        eng.set_status(
            StatusKind::Info,
            format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len()),
        );
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "status") {
        let msg = format!(
            "{} | Pg {}/{} | {} | {} | {} cols | {} frames",
            eng.pub_doc.title,
            eng.current_page + 1,
            eng.page_count(),
            eng.pub_doc.preset.name(),
            eng.view_mode.name(),
            eng.pub_doc.guides.columns,
            eng.active_page().frames.len()
        );
        eng.set_status(StatusKind::Info, msg);
        return (SemanticOutcome::Ok, None);
    }

    (SemanticOutcome::Unsupported, None)
}

/// Dispatch zero-coordinate `OP_SEMANTIC_ACT` calls against `DesignEngine` covering all 8
/// `SemanticAction` variants (`Invoke`, `SetValue`, `Toggle`, `Select`, `Focus`,
/// `Scroll`, `Adjust`, `Command`).
pub fn handle_semantic_act(
    eng: &mut DesignEngine,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, Option<PendingIo>) {
    // 0. Root Command/Action Controller (NID_APP_CTL = 1)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(raw) | SemanticAction::SetValue(raw) => {
                execute_command(eng, raw)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, None),
            _ => (SemanticOutcome::Unsupported, None),
        };
    }

    // Textboxes, Canvas, ScrollAreas & Sliders
    match node_id {
        ids::BTN_COLS => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    eng.cycle_columns();
                    (SemanticOutcome::Ok, None)
                }
                SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                    (handle_columns_adjust(eng, arg), None)
                }
                SemanticAction::Focus => (SemanticOutcome::Ok, None),
                _ => (SemanticOutcome::Unsupported, None),
            };
        }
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
        ids::SLIDER_MARGIN => {
            if eng.inspector_tab != InspectorTab::Layout {
                return (SemanticOutcome::NotFound, None);
            }
            return match action {
                SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                    (handle_margin_adjust(eng, arg), None)
                }
                SemanticAction::Focus => (SemanticOutcome::Ok, None),
                _ => (SemanticOutcome::Unsupported, None),
            };
        }
        ids::SLIDER_GUTTER => {
            if eng.inspector_tab != InspectorTab::Layout {
                return (SemanticOutcome::NotFound, None);
            }
            return match action {
                SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                    (handle_gutter_adjust(eng, arg), None)
                }
                SemanticAction::Focus => (SemanticOutcome::Ok, None),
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
                SemanticAction::Scroll(arg) => (handle_scroll_canvas(eng, arg), None),
                SemanticAction::Command(raw) => execute_command(eng, raw),
                _ => (SemanticOutcome::Unsupported, None),
            };
        }
        ids::LIST_PAGES => {
            return match action {
                SemanticAction::Scroll(arg) => (handle_scroll_pages(eng, arg), None),
                SemanticAction::Focus => (SemanticOutcome::Ok, None),
                _ => (SemanticOutcome::Unsupported, None),
            };
        }
        ids::LIST_FRAMES => {
            if eng.inspector_tab != InspectorTab::Frame {
                return (SemanticOutcome::NotFound, None);
            }
            return match action {
                SemanticAction::Scroll(arg) => (handle_scroll_frames(eng, arg), None),
                SemanticAction::Focus => (SemanticOutcome::Ok, None),
                _ => (SemanticOutcome::Unsupported, None),
            };
        }
        ids::LIST_FILES => {
            if eng.inspector_tab != InspectorTab::Files {
                return (SemanticOutcome::NotFound, None);
            }
            return match action {
                SemanticAction::Focus => (SemanticOutcome::Ok, None),
                _ => (SemanticOutcome::Unsupported, None),
            };
        }
        ids::INFO_STATUS => {
            return (SemanticOutcome::Unsupported, None);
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
            SemanticAction::Focus => (SemanticOutcome::Ok, None),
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
            SemanticAction::Focus => (SemanticOutcome::Ok, None),
            _ => (SemanticOutcome::Unsupported, None),
        };
    }

    // Margin/gutter buttons also accept Adjust
    if eng.inspector_tab == InspectorTab::Layout {
        if node_id == ids::BTN_MARGIN_DEC || node_id == ids::BTN_MARGIN_INC {
            if let SemanticAction::Adjust(arg) = action {
                return (handle_margin_adjust(eng, arg), None);
            }
        }
        if node_id == ids::BTN_GUTTER_DEC || node_id == ids::BTN_GUTTER_INC {
            if let SemanticAction::Adjust(arg) = action {
                return (handle_gutter_adjust(eng, arg), None);
            }
        }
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
        ids::BTN_LINK_FLOW if eng.inspector_tab == InspectorTab::Frame => {
            Some(HitTarget::BtnLinkFlow)
        }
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
        ids::BTN_SNAP_COL if eng.inspector_tab == InspectorTab::Frame => {
            Some(HitTarget::BtnSnapCol)
        }
        ids::BTN_DUP_FRAME if eng.inspector_tab == InspectorTab::Frame => {
            Some(HitTarget::BtnDupFrame)
        }
        ids::BTN_DEL_FRAME if eng.inspector_tab == InspectorTab::Frame => {
            Some(HitTarget::BtnDelFrame)
        }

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
            SemanticAction::SetValue(_)
            | SemanticAction::Scroll(_)
            | SemanticAction::Adjust(_)
            | SemanticAction::Command(_) => (SemanticOutcome::Unsupported, None),
        }
    } else {
        (SemanticOutcome::NotFound, None)
    }
}
