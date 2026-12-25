//! Cross-target OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for PDFCraft.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::{format, string::String};
use app_semantic::{
    Role, SemanticAction, SemanticOutcome, SemanticTree, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE,
    ST_SELECTED, ST_VISIBLE,
};
use gui_core::Rect;

use crate::{
    engine::{
        FocusField, LibrarySource, PendingFsOp, Workbench, GRID_COLS, GRID_VISIBLE_SLOTS, LAYOUT,
        LIB_VISIBLE_ROWS,
    },
    pdf::PageSize,
};

/// Stable, non-zero semantic node IDs for PDFCraft.
pub mod ids {
    // Top toolbar actions (10..29)
    pub const BTN_NEW_PAGE: u32 = 10;
    pub const BTN_MERGE: u32 = 11;
    pub const BTN_ROT_L: u32 = 12;
    pub const BTN_ROT_R: u32 = 13;
    pub const BTN_MOVE_L: u32 = 14;
    pub const BTN_MOVE_R: u32 = 15;
    pub const BTN_DUP: u32 = 16;
    pub const BTN_SPLIT: u32 = 17;
    pub const BTN_DEL: u32 = 18;
    pub const BTN_UNDO: u32 = 19;
    pub const BTN_REVERSE: u32 = 20;
    pub const BTN_EXPORT: u32 = 21;

    // Left sidebar controls & visible document library rows (30..59)
    pub const INPUT_DOC_NAME: u32 = 30;
    pub const BTN_SEL_ALL: u32 = 31;
    pub const BTN_SEL_ODD: u32 = 32;
    pub const BTN_SEL_EVEN: u32 = 33;
    pub const BTN_SEL_INV: u32 = 34;
    pub const BTN_EXTRACT: u32 = 35;
    pub const BTN_SPLIT_EXPORT: u32 = 36;
    pub const BTN_LIB_UP: u32 = 37;
    pub const BTN_LIB_DN: u32 = 38;
    pub const BTN_REFRESH_LIB: u32 = 39;
    pub const LIB_ROW_BASE: u32 = 40; // 40..44 (LIB_VISIBLE_ROWS = 5)
    pub const BTN_LIB_LOAD: u32 = 45;
    pub const BTN_LIB_MERGE: u32 = 46;

    // Center page grid scroll controls & visible 3x2 cards/checks/splits (60..79)
    pub const BTN_SCROLL_UP: u32 = 60;
    pub const BTN_SCROLL_DN: u32 = 61;
    pub const PAGE_CARD_BASE: u32 = 62; // 62..67 (GRID_VISIBLE_SLOTS = 6)
    pub const PAGE_CHECK_BASE: u32 = 68; // 68..73 (GRID_VISIBLE_SLOTS = 6)
    pub const PAGE_SPLIT_BASE: u32 = 74; // 74..79 (GRID_VISIBLE_SLOTS = 6)

    // Right page inspector controls (80..99)
    pub const INPUT_PAGE_TITLE: u32 = 80;
    pub const BTN_SIZE_A4: u32 = 81;
    pub const BTN_SIZE_LETTER: u32 = 82;
    pub const BTN_SIZE_SLIDE: u32 = 83;
    pub const BTN_INSP_ROT_L: u32 = 84;
    pub const BTN_INSP_ROT_R: u32 = 85;
    pub const BTN_INSP_ROT_180: u32 = 86;
    pub const BTN_INSP_CROP: u32 = 87;
    pub const BTN_INSP_SPLIT: u32 = 88;
    pub const BTN_INSP_LAYOUT: u32 = 89;

    // Readable document summaries, inspector outputs, and status bar (120..129)
    pub const INFO_CANVAS_HEADER: u32 = 120;
    pub const INFO_INSPECTOR_HDR: u32 = 121;
    pub const INFO_PAGE_META: u32 = 122;
    pub const INFO_STREAM_PREVIEW: u32 = 123;
    pub const INFO_PDF_SUMMARY: u32 = 124;
    pub const INFO_LIBRARY_LIST: u32 = 125;
    pub const INFO_STATUS: u32 = 126;
}

/// Build the complete, bounded window-local semantic tree matching exact painted layout rects.
pub fn build_semantic_tree(wb: &Workbench) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // --- Top Toolbar ---
    tree.button(ids::BTN_NEW_PAGE, LAYOUT.btn_new_page, "Add New Page", true, false);
    tree.button(
        ids::BTN_MERGE,
        LAYOUT.btn_merge,
        "Merge Selected Document",
        !wb.library.is_empty(),
        false,
    );
    tree.button(ids::BTN_ROT_L, LAYOUT.btn_rot_l, "Rotate Left 90 deg", true, false);
    tree.button(ids::BTN_ROT_R, LAYOUT.btn_rot_r, "Rotate Right 90 deg", true, false);
    tree.button(ids::BTN_MOVE_L, LAYOUT.btn_move_l, "Move Page Earlier", true, false);
    tree.button(ids::BTN_MOVE_R, LAYOUT.btn_move_r, "Move Page Later", true, false);
    tree.button(ids::BTN_DUP, LAYOUT.btn_dup, "Duplicate Selected Pages", true, false);

    let focused_has_split = wb.pages.get(wb.focused_page).is_some_and(|p| p.split_after);
    tree.button(
        ids::BTN_SPLIT,
        LAYOUT.btn_split,
        "Toggle Split Cut",
        wb.pages.len() > 1 && wb.focused_page + 1 < wb.pages.len(),
        focused_has_split,
    );
    tree.button(
        ids::BTN_DEL,
        LAYOUT.btn_del,
        "Delete Selected Pages",
        wb.pages.len() > 1,
        false,
    );
    tree.button(
        ids::BTN_UNDO,
        LAYOUT.btn_undo,
        "Undo Last Action",
        wb.can_undo(),
        false,
    );
    tree.button(
        ids::BTN_REVERSE,
        LAYOUT.btn_reverse,
        "Reverse Page Order",
        wb.pages.len() > 1,
        false,
    );
    tree.button(
        ids::BTN_EXPORT,
        LAYOUT.btn_export,
        "Export PDF",
        !wb.pages.is_empty(),
        false,
    );

    // --- Left Sidebar: Output File, Selection & Split, Document Library ---
    tree.textbox(
        ids::INPUT_DOC_NAME,
        LAYOUT.input_doc_name,
        "Output PDF Filename",
        &wb.doc_name,
        wb.focus_field == FocusField::DocName,
    );
    tree.button(ids::BTN_SEL_ALL, LAYOUT.btn_sel_all, "Select All Pages", true, false);
    tree.button(ids::BTN_SEL_ODD, LAYOUT.btn_sel_odd, "Select Odd Pages", true, false);
    tree.button(
        ids::BTN_SEL_EVEN,
        LAYOUT.btn_sel_even,
        "Select Even Pages",
        wb.pages.len() >= 2,
        false,
    );
    tree.button(ids::BTN_SEL_INV, LAYOUT.btn_sel_inv, "Invert Page Selection", true, false);
    tree.button(
        ids::BTN_EXTRACT,
        LAYOUT.btn_extract,
        "Extract Selected Pages to PDF",
        !wb.pages.is_empty(),
        false,
    );
    tree.button(
        ids::BTN_SPLIT_EXPORT,
        LAYOUT.btn_split_export,
        "Split All Parts to PDFs",
        wb.pages.len() >= 2,
        false,
    );

    let sel_lib_lbl = wb
        .library
        .get(wb.selected_lib)
        .map(|e| e.label.as_str())
        .unwrap_or("None");
    let lib_summary = format!("{} docs | Selected: {}", wb.library.len(), sel_lib_lbl);
    tree.list(
        ids::INFO_LIBRARY_LIST,
        Rect::new(10, 244, 90, 264),
        "Documents Library",
        &lib_summary,
    );
    tree.button(
        ids::BTN_LIB_UP,
        LAYOUT.btn_lib_up,
        "Scroll Documents Up",
        wb.lib_scroll > 0,
        false,
    );
    tree.button(
        ids::BTN_LIB_DN,
        LAYOUT.btn_lib_dn,
        "Scroll Documents Down",
        wb.lib_scroll < wb.max_lib_scroll(),
        false,
    );
    tree.button(
        ids::BTN_REFRESH_LIB,
        LAYOUT.btn_refresh_lib,
        "Sync Saved PDFs",
        true,
        false,
    );

    for (slot, row_r) in LAYOUT.lib_rows.iter().enumerate() {
        let idx = wb.lib_scroll + slot;
        let Some(entry) = wb.library.get(idx) else {
            break;
        };
        let kind_tag = match entry.source {
            LibrarySource::DiskFile { .. } => "PDF",
            LibrarySource::BuiltinPack(_) => "KIT",
        };
        let lbl = format!("Doc {}: {}", idx + 1, entry.label);
        let val = format!("{} | {}", kind_tag, entry.detail);
        tree.list_item(
            ids::LIB_ROW_BASE + slot as u32,
            *row_r,
            &lbl,
            &val,
            wb.selected_lib == idx,
        );
    }

    tree.button(
        ids::BTN_LIB_LOAD,
        LAYOUT.btn_lib_load,
        "Open Selected Document",
        !wb.library.is_empty(),
        false,
    );
    tree.button(
        ids::BTN_LIB_MERGE,
        LAYOUT.btn_lib_merge,
        "Merge Selected Document Into Pages",
        !wb.library.is_empty(),
        false,
    );

    // --- Center Canvas: Summary Header, Scroll Controls & Visible 3x2 Page Grid ---
    let parts = wb.split_part_count();
    let canvas_summary = format!(
        "{} | {} pages, {} selected, {} part{}, Row {}/{}",
        wb.output_filename(),
        wb.pages.len(),
        wb.selected_count(),
        parts,
        if parts == 1 { "" } else { "s" },
        wb.scroll_row + 1,
        wb.max_scroll_row() + 1,
    );
    tree.label_val(
        ids::INFO_CANVAS_HEADER,
        Rect::new(196, 74, 544, 96),
        "Document Pages Summary",
        &canvas_summary,
    );
    tree.button(
        ids::BTN_SCROLL_UP,
        LAYOUT.btn_scroll_up,
        "Scroll Pages Up",
        wb.scroll_row > 0,
        false,
    );
    tree.button(
        ids::BTN_SCROLL_DN,
        LAYOUT.btn_scroll_dn,
        "Scroll Pages Down",
        wb.scroll_row < wb.max_scroll_row(),
        false,
    );

    let first_idx = wb.scroll_row * GRID_COLS;
    for slot in 0..GRID_VISIBLE_SLOTS {
        let page_idx = first_idx + slot;
        let Some(page) = wb.pages.get(page_idx) else {
            break;
        };
        let deg = page.spec.rotation.degrees();
        let card_lbl = format!("Page {}: {}", page_idx + 1, page.spec.title);
        let card_val = format!(
            "{} | {} | {} deg | Crop {}%{}",
            page.spec.size.short_label(),
            page.spec.kind.label(),
            deg,
            page.spec.crop_pct,
            if page.split_after { " | Split" } else { "" },
        );
        let mut card_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
        if page.selected {
            card_st |= ST_SELECTED;
        }
        if wb.focused_page == page_idx && wb.focus_field == FocusField::None {
            card_st |= ST_FOCUSED;
        }
        tree.push(
            ids::PAGE_CARD_BASE + slot as u32,
            Role::ListItem,
            card_st,
            LAYOUT.card_slots[slot],
            &card_lbl,
            &card_val,
        );

        let chk_lbl = format!("Select Page {}", page_idx + 1);
        tree.checkbox(
            ids::PAGE_CHECK_BASE + slot as u32,
            LAYOUT.check_slots[slot],
            &chk_lbl,
            page.selected,
            true,
        );

        if page_idx + 1 < wb.pages.len() {
            let split_lbl = format!("Split Cut After Page {}", page_idx + 1);
            tree.checkbox(
                ids::PAGE_SPLIT_BASE + slot as u32,
                LAYOUT.split_slots[slot],
                &split_lbl,
                page.split_after,
                true,
            );
        }
    }

    // --- Right Page Inspector ---
    if let Some(page) = wb.pages.get(wb.focused_page) {
        let insp_hdr = format!(
            "Page #{} of {}: {}",
            wb.focused_page + 1,
            wb.pages.len(),
            page.spec.title
        );
        tree.label_val(
            ids::INFO_INSPECTOR_HDR,
            Rect::new(630, 74, 812, 98),
            "Focused Page",
            &insp_hdr,
        );

        tree.textbox(
            ids::INPUT_PAGE_TITLE,
            LAYOUT.input_page_title,
            "Focused Page Title",
            &page.spec.title,
            wb.focus_field == FocusField::PageTitle,
        );

        let (w_pt, h_pt) = page.spec.size.points();
        let meta_val = format!(
            "{} p.{} | {}x{}pt ({}) | Rot {}d | Crop {}% | {}",
            page.spec.source_doc,
            page.spec.source_page,
            w_pt,
            h_pt,
            page.spec.size.short_label(),
            page.spec.rotation.degrees(),
            page.spec.crop_pct,
            page.spec.kind.label(),
        );
        tree.panel(ids::INFO_PAGE_META, LAYOUT.meta_box, "Page Metadata", &meta_val);

        tree.button(
            ids::BTN_SIZE_A4,
            LAYOUT.btn_size_a4,
            "Page Size A4",
            true,
            page.spec.size == PageSize::A4,
        );
        tree.button(
            ids::BTN_SIZE_LETTER,
            LAYOUT.btn_size_letter,
            "Page Size Letter",
            true,
            page.spec.size == PageSize::Letter,
        );
        tree.button(
            ids::BTN_SIZE_SLIDE,
            LAYOUT.btn_size_slide,
            "Page Size 16:9 Slide",
            true,
            page.spec.size == PageSize::Slide16x9,
        );

        tree.button(
            ids::BTN_INSP_ROT_L,
            LAYOUT.btn_insp_rot_l,
            "Inspector Rotate -90 deg",
            true,
            false,
        );
        tree.button(
            ids::BTN_INSP_ROT_R,
            LAYOUT.btn_insp_rot_r,
            "Inspector Rotate +90 deg",
            true,
            false,
        );
        tree.button(
            ids::BTN_INSP_ROT_180,
            LAYOUT.btn_insp_rot_180,
            "Inspector Rotate 180 deg",
            true,
            false,
        );

        let crop_val = format!("Crop {}%", page.spec.crop_pct);
        let mut crop_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
        if page.spec.crop_pct > 0 {
            crop_st |= ST_SELECTED;
        }
        tree.push(
            ids::BTN_INSP_CROP,
            Role::Button,
            crop_st,
            LAYOUT.btn_insp_crop,
            "Cycle Page Crop Margin",
            &crop_val,
        );

        tree.checkbox(
            ids::BTN_INSP_SPLIT,
            LAYOUT.btn_insp_split,
            "Split Cut After Focused Page",
            page.split_after,
            wb.focused_page + 1 < wb.pages.len(),
        );

        tree.push(
            ids::BTN_INSP_LAYOUT,
            Role::Button,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
            LAYOUT.btn_insp_layout,
            "Cycle Page Template Style",
            page.spec.kind.label(),
        );

        let mut stream_preview = String::new();
        stream_preview.push_str(&page.spec.subtitle);
        for line in page.spec.body_lines.iter().take(2) {
            if !stream_preview.is_empty() {
                stream_preview.push_str(" | ");
            }
            stream_preview.push_str(line);
        }
        if page.spec.body_lines.is_empty() {
            if !stream_preview.is_empty() {
                stream_preview.push_str(" | ");
            }
            stream_preview.push_str("(Blank vector sheet)");
        }
        tree.document(
            ids::INFO_STREAM_PREVIEW,
            LAYOUT.preview_box,
            "PDF Stream Text Preview",
            &stream_preview,
            false,
        );

        let (est_objs, est_bytes) = wb.estimate_output();
        let pdf_sum = format!(
            "PDF 1.4 | {} objects | ~{}.{} KB | {} part{}{}",
            est_objs,
            est_bytes / 1024,
            ((est_bytes % 1024) * 10) / 1024,
            parts,
            if parts == 1 { "" } else { "s" },
            if wb.dirty { " | Modified" } else { "" },
        );
        tree.label_val(
            ids::INFO_PDF_SUMMARY,
            Rect::new(630, 492, 812, 530),
            "PDF Export Summary",
            &pdf_sum,
        );
    }

    // --- Bottom Status Bar ---
    tree.label_val(ids::INFO_STATUS, LAYOUT.status_bar, "Status", &wb.status_text);

    tree
}

/// Dispatch a direct zero-coordinate OS-native `OP_SEMANTIC_ACT` request onto `Workbench`.
pub fn handle_semantic_act(
    wb: &mut Workbench,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, Option<PendingFsOp>) {
    // Keep text input focus only when acting on that input itself.
    if node_id != ids::INPUT_DOC_NAME && node_id != ids::INPUT_PAGE_TITLE {
        wb.focus_field = FocusField::None;
    }

    match node_id {
        // --- Top toolbar ---
        ids::BTN_NEW_PAGE => match action {
            SemanticAction::Invoke => {
                wb.add_new_page();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_MERGE => match action {
            SemanticAction::Invoke => {
                let op = wb.load_or_merge_selected_library(true);
                (SemanticOutcome::Ok, op)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_ROT_L | ids::BTN_INSP_ROT_L => match action {
            SemanticAction::Invoke => {
                wb.rotate_selected_ccw();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_ROT_R | ids::BTN_INSP_ROT_R => match action {
            SemanticAction::Invoke => {
                wb.rotate_selected_cw();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_INSP_ROT_180 => match action {
            SemanticAction::Invoke => {
                wb.rotate_selected_180();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_MOVE_L => match action {
            SemanticAction::Invoke => {
                wb.move_selected_left();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_MOVE_R => match action {
            SemanticAction::Invoke => {
                wb.move_selected_right();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_DUP => match action {
            SemanticAction::Invoke => {
                wb.duplicate_selected();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_SPLIT | ids::BTN_INSP_SPLIT => {
            if wb.pages.is_empty() {
                return (SemanticOutcome::NotFound, None);
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    let idx = wb.focused_page;
                    wb.toggle_split_after(idx);
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        ids::BTN_DEL => match action {
            SemanticAction::Invoke => {
                wb.delete_selected();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_UNDO => match action {
            SemanticAction::Invoke => {
                wb.undo();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_REVERSE => match action {
            SemanticAction::Invoke => {
                wb.reverse_order();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_EXPORT => match action {
            SemanticAction::Invoke => {
                let op = wb.build_full_export();
                (SemanticOutcome::Ok, op)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },

        // --- Left sidebar ---
        ids::INPUT_DOC_NAME => match action {
            SemanticAction::SetValue(text) => {
                wb.set_doc_name(text);
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                wb.focus_doc_name();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_SEL_ALL => match action {
            SemanticAction::Invoke => {
                wb.select_all();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_SEL_ODD => match action {
            SemanticAction::Invoke => {
                wb.select_odd();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_SEL_EVEN => match action {
            SemanticAction::Invoke => {
                wb.select_even();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_SEL_INV => match action {
            SemanticAction::Invoke => {
                wb.select_invert();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_EXTRACT => match action {
            SemanticAction::Invoke => {
                let op = wb.build_extract_export();
                (SemanticOutcome::Ok, op)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_SPLIT_EXPORT => match action {
            SemanticAction::Invoke => {
                let op = wb.build_split_export();
                (SemanticOutcome::Ok, op)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_LIB_UP => match action {
            SemanticAction::Invoke => {
                wb.scroll_lib_by(-1);
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_LIB_DN => match action {
            SemanticAction::Invoke => {
                wb.scroll_lib_by(1);
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_REFRESH_LIB => match action {
            SemanticAction::Invoke => {
                wb.set_status(
                    crate::engine::StatusKind::Info,
                    String::from("Refreshed /home/.appdata/pdfcraft"),
                );
                (SemanticOutcome::Ok, Some(PendingFsOp::RefreshDiskFiles))
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        id if (ids::LIB_ROW_BASE..ids::LIB_ROW_BASE + LIB_VISIBLE_ROWS as u32).contains(&id) => {
            let slot = (id - ids::LIB_ROW_BASE) as usize;
            let idx = wb.lib_scroll + slot;
            if idx >= wb.library.len() {
                return (SemanticOutcome::NotFound, None);
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    wb.select_library(idx);
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        ids::BTN_LIB_LOAD => match action {
            SemanticAction::Invoke => {
                let op = wb.load_or_merge_selected_library(false);
                (SemanticOutcome::Ok, op)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_LIB_MERGE => match action {
            SemanticAction::Invoke => {
                let op = wb.load_or_merge_selected_library(true);
                (SemanticOutcome::Ok, op)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },

        // --- Center page grid ---
        ids::BTN_SCROLL_UP => match action {
            SemanticAction::Invoke => {
                wb.scroll_by(-1);
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_SCROLL_DN => match action {
            SemanticAction::Invoke => {
                wb.scroll_by(1);
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        id if (ids::PAGE_CARD_BASE..ids::PAGE_CARD_BASE + GRID_VISIBLE_SLOTS as u32)
            .contains(&id) =>
        {
            let slot = (id - ids::PAGE_CARD_BASE) as usize;
            let idx = wb.scroll_row * GRID_COLS + slot;
            if idx >= wb.pages.len() {
                return (SemanticOutcome::NotFound, None);
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    wb.select_single(idx);
                    (SemanticOutcome::Ok, None)
                }
                SemanticAction::Toggle => {
                    wb.toggle_select(idx);
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        id if (ids::PAGE_CHECK_BASE..ids::PAGE_CHECK_BASE + GRID_VISIBLE_SLOTS as u32)
            .contains(&id) =>
        {
            let slot = (id - ids::PAGE_CHECK_BASE) as usize;
            let idx = wb.scroll_row * GRID_COLS + slot;
            if idx >= wb.pages.len() {
                return (SemanticOutcome::NotFound, None);
            }
            match action {
                SemanticAction::Toggle | SemanticAction::Invoke | SemanticAction::Select => {
                    wb.toggle_select(idx);
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        id if (ids::PAGE_SPLIT_BASE..ids::PAGE_SPLIT_BASE + GRID_VISIBLE_SLOTS as u32)
            .contains(&id) =>
        {
            let slot = (id - ids::PAGE_SPLIT_BASE) as usize;
            let idx = wb.scroll_row * GRID_COLS + slot;
            if idx + 1 >= wb.pages.len() {
                return (SemanticOutcome::NotFound, None);
            }
            match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    wb.toggle_split_after(idx);
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            }
        }

        // --- Right page inspector ---
        ids::INPUT_PAGE_TITLE => {
            if wb.pages.is_empty() {
                return (SemanticOutcome::NotFound, None);
            }
            match action {
                SemanticAction::SetValue(text) => {
                    if wb.set_focused_page_title(text) {
                        (SemanticOutcome::Ok, None)
                    } else {
                        (SemanticOutcome::NotFound, None)
                    }
                }
                SemanticAction::Focus | SemanticAction::Invoke => {
                    wb.focus_page_title();
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        ids::BTN_SIZE_A4 => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                wb.set_selected_size(PageSize::A4);
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_SIZE_LETTER => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                wb.set_selected_size(PageSize::Letter);
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_SIZE_SLIDE => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                wb.set_selected_size(PageSize::Slide16x9);
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_INSP_CROP => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                wb.cycle_selected_crop();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_INSP_LAYOUT => match action {
            SemanticAction::Invoke => {
                wb.cycle_focused_layout();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::INFO_STREAM_PREVIEW => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                wb.set_status(
                    crate::engine::StatusKind::Info,
                    format!("Inspecting PDF stream text for page #{}", wb.focused_page + 1),
                );
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },

        _ => (SemanticOutcome::NotFound, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        engine::{WIN_H, WIN_W},
        pdf::{PageKind, Rotation},
    };
    use alloc::{string::ToString, vec};
    use app_semantic::ST_CHECKED;

    #[test]
    fn semantic_tree_valid_on_default_and_alternate_states() {
        let mut wb = Workbench::new();
        let t0 = build_semantic_tree(&wb);
        t0.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(t0.len() >= 55 && t0.len() <= app_semantic::MAX_NODES);
        assert_eq!(t0.find(ids::INPUT_DOC_NAME).unwrap().value, "q4_packet");
        assert_eq!(t0.find(ids::INPUT_PAGE_TITLE).unwrap().value, "Q4 Launch Plan");
        assert!(t0.find(ids::INFO_STATUS).unwrap().value.contains("Ready"));
        assert!(t0
            .find(ids::INFO_STREAM_PREVIEW)
            .unwrap()
            .value
            .contains("FreeModOS"));

        // Alternate state 1: focused textbox + split cut + rotated + cropped
        wb.focus_doc_name();
        wb.toggle_split_after(0);
        wb.rotate_selected_cw();
        wb.cycle_selected_crop();
        let t1 = build_semantic_tree(&wb);
        t1.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_ne!(t1.find(ids::INPUT_DOC_NAME).unwrap().states & ST_FOCUSED, 0);
        assert_ne!(t1.find(ids::BTN_INSP_SPLIT).unwrap().states & ST_CHECKED, 0);
        assert!(t1.find(ids::INFO_PAGE_META).unwrap().value.contains("Rot 90d"));
        assert!(t1.find(ids::INFO_PAGE_META).unwrap().value.contains("Crop 6%"));
        assert_ne!(t0.fingerprint(), t1.fingerprint());

        // Alternate state 2: 12+ pages scrolled + 7 library docs scrolled
        wb.load_or_merge_selected_library(true); // +3 -> 9 pages (auto-scrolls to row 1)
        wb.load_or_merge_selected_library(true); // +3 -> 12 pages (auto-scrolls to row 2)
        assert_eq!(wb.scroll_row, 2);
        wb.refresh_library_entries(&[
            ("doc_a.pdf".to_string(), 4096),
            ("doc_b.pdf".to_string(), 8192),
            ("doc_c.pdf".to_string(), 12288),
        ]); // 3 disk + 4 builtin = 7 entries
        wb.scroll_lib_by(2);
        let t2 = build_semantic_tree(&wb);
        t2.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_ne!(t2.find(ids::BTN_SCROLL_UP).unwrap().states & ST_ENABLED, 0);
        assert_ne!(t2.find(ids::BTN_LIB_UP).unwrap().states & ST_ENABLED, 0);
        assert!(t2.find(ids::PAGE_CARD_BASE).unwrap().label.starts_with("Page 7:"));
        wb.scroll_by(-1);
        let t2b = build_semantic_tree(&wb);
        t2b.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(t2b.find(ids::PAGE_CARD_BASE).unwrap().label.starts_with("Page 4:"));

        // Alternate state 3: single-page document (Blank sheet)
        let blank_idx = wb
            .library
            .iter()
            .position(|e| e.filename == "blank_a4.pdf")
            .unwrap();
        wb.select_library(blank_idx);
        wb.load_or_merge_selected_library(false);
        assert_eq!(wb.pages.len(), 1);
        let t3 = build_semantic_tree(&wb);
        t3.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(t3.find(ids::PAGE_SPLIT_BASE).is_none());
        assert_eq!(t3.find(ids::BTN_DEL).unwrap().states & ST_ENABLED, 0);
    }

    #[test]
    fn semantic_act_supports_invoke_select_toggle_setvalue_focus_and_notfound() {
        let mut wb = Workbench::new();

        // Invoke: Rotate Right
        let (out, op) = handle_semantic_act(&mut wb, ids::BTN_ROT_R, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(op.is_none());
        assert_eq!(wb.pages[0].spec.rotation, Rotation::Deg90);

        // Toggle: Page #2 checkbox (multi-select) & Split cut after Page #1
        let (out, _) = handle_semantic_act(&mut wb, ids::PAGE_CHECK_BASE + 1, SemanticAction::Toggle);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(wb.selected_count(), 2);

        let (out, _) = handle_semantic_act(&mut wb, ids::BTN_INSP_SPLIT, SemanticAction::Toggle);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(wb.split_part_count(), 2);

        // Select: Page #3 card & Page Size 16:9 & Library row #2 (Invoice Kit)
        let (out, _) = handle_semantic_act(&mut wb, ids::PAGE_CARD_BASE + 2, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(wb.focused_page, 2);

        let (out, _) = handle_semantic_act(&mut wb, ids::BTN_SIZE_SLIDE, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(wb.pages[2].spec.size, PageSize::Slide16x9);

        let (out, _) = handle_semantic_act(&mut wb, ids::LIB_ROW_BASE + 2, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(wb.selected_lib, 2);

        // SetValue: Output PDF Filename & Focused Page Title
        let (out, _) = handle_semantic_act(
            &mut wb,
            ids::INPUT_DOC_NAME,
            SemanticAction::SetValue("release_board_2026.pdf"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(wb.output_filename(), "release_board_2026.pdf");

        let (out, _) = handle_semantic_act(
            &mut wb,
            ids::INPUT_PAGE_TITLE,
            SemanticAction::SetValue("Board Metrics Q4"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(wb.pages[2].spec.title, "Board Metrics Q4");

        // Focus: Output PDF Filename & Stream Preview
        let (out, _) = handle_semantic_act(&mut wb, ids::INPUT_DOC_NAME, SemanticAction::Focus);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(wb.focus_field, FocusField::DocName);

        let (out, _) = handle_semantic_act(&mut wb, ids::INFO_STREAM_PREVIEW, SemanticAction::Focus);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(wb.focus_field, FocusField::None);

        // Invoke: Cycle template layout & Export PDF returns PendingFsOp
        let prev_kind = wb.pages[2].spec.kind;
        let (out, _) = handle_semantic_act(&mut wb, ids::BTN_INSP_LAYOUT, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(wb.pages[2].spec.kind, prev_kind.next());
        assert_ne!(wb.pages[2].spec.kind, PageKind::Imported);

        let (out, op) = handle_semantic_act(&mut wb, ids::BTN_EXPORT, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(matches!(op, Some(PendingFsOp::ExportSingle { .. })));

        // Unsupported action on a valid button
        let (out, _) = handle_semantic_act(
            &mut wb,
            ids::BTN_EXPORT,
            SemanticAction::SetValue("invalid"),
        );
        assert_eq!(out, SemanticOutcome::Unsupported);

        // NotFound for unknown node ID 999999 and out-of-range dynamic slots
        let (out, _) = handle_semantic_act(&mut wb, 999_999, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::NotFound);
        let (out, _) = handle_semantic_act(&mut wb, ids::LIB_ROW_BASE + 4, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::NotFound);

        // Verify updated semantic tree reflects every mutation cleanly
        let tree = build_semantic_tree(&wb);
        tree.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(tree.find(ids::INPUT_DOC_NAME).unwrap().value, "release_board_2026");
        assert_eq!(tree.find(ids::INPUT_PAGE_TITLE).unwrap().value, "Board Metrics Q4");
        assert!(tree
            .find(ids::INFO_CANVAS_HEADER)
            .unwrap()
            .value
            .contains("release_board_2026.pdf"));
    }

    #[test]
    fn library_scroll_and_focus_cycling_behave_cleanly() {
        let mut wb = Workbench::new();
        wb.refresh_library_entries(&vec![
            ("a.pdf".to_string(), 1000),
            ("b.pdf".to_string(), 2000),
            ("c.pdf".to_string(), 3000),
        ]);
        assert_eq!(wb.library.len(), 7);
        assert_eq!(wb.max_lib_scroll(), 2);

        wb.scroll_lib_by(1);
        assert_eq!(wb.lib_scroll, 1);
        wb.scroll_lib_by(5);
        assert_eq!(wb.lib_scroll, 2);
        wb.scroll_lib_by(-5);
        assert_eq!(wb.lib_scroll, 0);

        // Tab cycling: None -> DocName -> PageTitle -> None
        assert_eq!(wb.focus_field, FocusField::None);
        wb.cycle_focus_field(false);
        assert_eq!(wb.focus_field, FocusField::DocName);
        wb.cycle_focus_field(false);
        assert_eq!(wb.focus_field, FocusField::PageTitle);
        wb.cycle_focus_field(false);
        assert_eq!(wb.focus_field, FocusField::None);
        wb.cycle_focus_field(true);
        assert_eq!(wb.focus_field, FocusField::PageTitle);
    }
}
