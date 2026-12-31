//! Cross-target OS-Native Semantic Control v3 tree builder, command schema, and
//! `OP_SEMANTIC_ACT` dispatcher for PDFCraft.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, Role, SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_INVOKE,
    CAP_SELECT, CAP_SET_VALUE, CAP_TOGGLE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED,
    ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use gui_core::Rect;

use crate::{
    engine::{
        FocusField, LibrarySource, PendingFsOp, StatusKind, Workbench, GRID_COLS,
        GRID_VISIBLE_SLOTS, LAYOUT, LIB_VISIBLE_ROWS, TITLEBAR_H, WIN_W,
    },
    pdf::{PageKind, PageSize, Rotation},
};

/// Reserved root `NID_APP_CTL` (`id=1`) rect inside the titlebar band (strictly in-bounds,
/// disjoint from window controls and toolbar).
pub const APP_CTL_RECT: Rect = Rect::from_xywh(8, 4, (WIN_W as i32) - 80, TITLEBAR_H - 8);

/// Stable, non-zero semantic node IDs for PDFCraft (`NID_APP_CTL = 1` is reserved).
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

    // Readable document summaries, scroll containers, inspector outputs, and status bar (120..129)
    pub const INFO_CANVAS_HEADER: u32 = 120;
    pub const INFO_INSPECTOR_HDR: u32 = 121;
    pub const INFO_PAGE_META: u32 = 122;
    pub const INFO_STREAM_PREVIEW: u32 = 123;
    pub const INFO_PDF_SUMMARY: u32 = 124;
    pub const INFO_LIBRARY_LIST: u32 = 125;
    pub const INFO_STATUS: u32 = 126;
}

/// Complete declarative Semantic Control v3 command catalog for `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "page.add",
        args: "",
        summary: "Insert a new page after focused page",
    },
    CommandSpec {
        verb: "page.select",
        args: "<1..N|all|odd|even|invert>",
        summary: "Select page index or page set",
    },
    CommandSpec {
        verb: "page.rotate",
        args: "<cw|ccw|180|0|90|270>",
        summary: "Rotate selected page(s)",
    },
    CommandSpec {
        verb: "page.move",
        args: "<left|right>",
        summary: "Move selected page(s) earlier or later",
    },
    CommandSpec {
        verb: "page.reorder",
        args: "from=<1..N> to=<1..N>",
        summary: "Drag-reorder page to target position",
    },
    CommandSpec {
        verb: "page.reverse",
        args: "",
        summary: "Reverse document page order",
    },
    CommandSpec {
        verb: "page.dup",
        args: "",
        summary: "Duplicate selected page(s)",
    },
    CommandSpec {
        verb: "page.delete",
        args: "",
        summary: "Delete selected page(s)",
    },
    CommandSpec {
        verb: "page.title",
        args: "<TEXT>",
        summary: "Rename focused page title",
    },
    CommandSpec {
        verb: "page.size",
        args: "<a4|letter|slide|legal|square>",
        summary: "Set selected page(s) MediaBox size",
    },
    CommandSpec {
        verb: "page.crop",
        args: "<+N|-N|=N|0..25|cycle>",
        summary: "Adjust or set page CropBox margin (%)",
    },
    CommandSpec {
        verb: "page.layout",
        args: "<cover|report|chart|table|invoice|notes|blank|next>",
        summary: "Set page template layout style",
    },
    CommandSpec {
        verb: "split.toggle",
        args: "[1..N]",
        summary: "Toggle split cut after page",
    },
    CommandSpec {
        verb: "split.export",
        args: "",
        summary: "Export split PDF parts to appdata",
    },
    CommandSpec {
        verb: "extract",
        args: "",
        summary: "Extract selected pages to PDF",
    },
    CommandSpec {
        verb: "export",
        args: "[name=<FILE>]",
        summary: "Export full PDF 1.4 document",
    },
    CommandSpec {
        verb: "doc.name",
        args: "<NAME>",
        summary: "Set output PDF filename stem",
    },
    CommandSpec {
        verb: "meta",
        args: "[title=<TEXT>] [author=<TEXT>]",
        summary: "Update PDF document Info metadata",
    },
    CommandSpec {
        verb: "watermark",
        args: "<TEXT|clear>",
        summary: "Set or clear PDF page watermark",
    },
    CommandSpec {
        verb: "lib.select",
        args: "<idx|name>",
        summary: "Select document in library",
    },
    CommandSpec {
        verb: "lib.open",
        args: "[idx|name]",
        summary: "Open selected library document",
    },
    CommandSpec {
        verb: "lib.merge",
        args: "[idx|name]",
        summary: "Merge library document into pages",
    },
    CommandSpec {
        verb: "lib.refresh",
        args: "",
        summary: "Refresh saved PDFs from disk",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|top|bottom>",
        summary: "Scroll center page grid",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last workbench action",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full document status summary",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for PDFCraft.
pub fn schema_json(wb: &Workbench) -> String {
    let tree = build_semantic_tree(wb);
    format_schema_json("pdfcraft", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the complete, bounded window-local Semantic Control v3 tree matching painted layout rects.
pub fn build_semantic_tree(wb: &Workbench) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let parts = wb.split_part_count();

    // --- 0. Root Command/Action Controller (`NID_APP_CTL = 1`) ---
    let wm_tag = if wb.watermark.is_empty() {
        String::new()
    } else {
        format!(" | WM:{}", wb.watermark)
    };
    let ctl_summary = format!(
        "{} | {}p ({} sel, {} part{}) | by {}{}",
        wb.output_filename(),
        wb.pages.len(),
        wb.selected_count(),
        parts,
        if parts == 1 { "" } else { "s" },
        wb.author,
        wm_tag,
    );
    tree.app_control(APP_CTL_RECT, "PDFCraft Control", &ctl_summary);

    // --- 1. Top Toolbar ---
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

    // --- 2. Left Sidebar: Output File, Selection & Split, Document Library ---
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
    tree.scrollarea(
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
        tree.list_item_in(
            ids::LIB_ROW_BASE + slot as u32,
            ids::INFO_LIBRARY_LIST,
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

    // --- 3. Center Canvas: ScrollArea Header, Scroll Controls & Visible 3x2 Page Grid ---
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
    tree.scrollarea(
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
        let mut card_st =
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SELECT | CAP_INVOKE | CAP_TOGGLE;
        if page.selected {
            card_st |= ST_SELECTED;
        }
        if wb.focused_page == page_idx && wb.focus_field == FocusField::None {
            card_st |= ST_FOCUSED;
        }
        tree.push_child(
            ids::PAGE_CARD_BASE + slot as u32,
            ids::INFO_CANVAS_HEADER,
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

    // --- 4. Right Page Inspector ---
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
        let mut crop_st = ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_ADJUST
            | CAP_SET_VALUE
            | CAP_INVOKE
            | CAP_TOGGLE;
        if page.spec.crop_pct > 0 {
            crop_st |= ST_SELECTED;
        }
        tree.push(
            ids::BTN_INSP_CROP,
            Role::Slider,
            crop_st,
            LAYOUT.btn_insp_crop,
            "Page Crop Margin",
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
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT,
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

    // --- 5. Bottom Status Bar ---
    tree.label_val(ids::INFO_STATUS, LAYOUT.status_bar, "Status", &wb.status_text);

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

fn handle_grid_scroll(wb: &mut Workbench, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_row = wb.max_scroll_row();
    if verb_eq(s, "up") {
        wb.scroll_by(-1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") {
        wb.scroll_by(1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        wb.scroll_by(-2);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        wb.scroll_by(2);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "top") || verb_eq(s, "home") {
        wb.scroll_row = 0;
        wb.set_status(StatusKind::Info, String::from("Scrolled to top of pages"));
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "bottom") || verb_eq(s, "end") {
        wb.scroll_row = max_row;
        wb.set_status(StatusKind::Info, String::from("Scrolled to bottom of pages"));
        return SemanticOutcome::Ok;
    }
    if let Some(next) = parse_adjust_delta(s, wb.scroll_row as i32, 1, 0, max_row as i32) {
        wb.scroll_row = next.max(0) as usize;
        wb.set_status(
            StatusKind::Info,
            format!("Viewing page row {}/{}", wb.scroll_row + 1, max_row + 1),
        );
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn handle_lib_scroll(wb: &mut Workbench, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = wb.max_lib_scroll();
    if verb_eq(s, "up") {
        wb.scroll_lib_by(-1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") {
        wb.scroll_lib_by(1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        wb.scroll_lib_by(-(LIB_VISIBLE_ROWS as i32));
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        wb.scroll_lib_by(LIB_VISIBLE_ROWS as i32);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "top") || verb_eq(s, "home") {
        wb.lib_scroll = 0;
        wb.set_status(StatusKind::Info, String::from("Library scrolled to top"));
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "bottom") || verb_eq(s, "end") {
        wb.lib_scroll = max_s;
        wb.set_status(StatusKind::Info, String::from("Library scrolled to bottom"));
        return SemanticOutcome::Ok;
    }
    if let Some(next) = parse_adjust_delta(s, wb.lib_scroll as i32, 1, 0, max_s as i32) {
        wb.lib_scroll = next.max(0) as usize;
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn handle_crop_arg(wb: &mut Workbench, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "cycle") {
        wb.cycle_selected_crop();
        return SemanticOutcome::Ok;
    }
    let clean = s.strip_suffix('%').unwrap_or(s).trim();
    let cur = wb
        .pages
        .get(wb.focused_page)
        .map(|p| p.spec.crop_pct as i32)
        .unwrap_or(0);
    let Some(next) = parse_adjust_delta(clean, cur, 3, 0, 25) else {
        return SemanticOutcome::Unsupported;
    };
    wb.set_selected_crop_pct(next.clamp(0, 25) as u8);
    SemanticOutcome::Ok
}

fn resolve_library_index(wb: &Workbench, arg: &str) -> Option<usize> {
    let a = unquote_if_wrapped(arg);
    if a.is_empty() {
        return None;
    }
    if let Ok(idx) = a.parse::<usize>() {
        if idx < wb.library.len() {
            return Some(idx);
        }
        return None;
    }
    let lower = a.to_ascii_lowercase();
    wb.library.iter().position(|e| {
        e.filename.to_ascii_lowercase() == lower
            || e.label.to_ascii_lowercase() == lower
            || e.filename.to_ascii_lowercase().contains(&lower)
            || e.label.to_ascii_lowercase().contains(&lower)
    })
}

/// Execute a Semantic Control v3 command string against `Workbench`.
pub fn execute_command(wb: &mut Workbench, raw: &str) -> (SemanticOutcome, Option<PendingFsOp>) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, None);
    }

    if verb_eq(verb, "page.add") || verb_eq(verb, "add") {
        wb.add_new_page();
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "page.select") {
        let a = args.trim();
        if verb_eq(a, "all") {
            wb.select_all();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "odd") {
            wb.select_odd();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "even") {
            wb.select_even();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "invert") || verb_eq(a, "inv") {
            wb.select_invert();
            return (SemanticOutcome::Ok, None);
        }
        let Ok(page_num) = a.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, None);
        };
        if page_num == 0 || page_num > wb.pages.len() {
            return (SemanticOutcome::Unsupported, None);
        }
        wb.select_single(page_num - 1);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "page.rotate") || verb_eq(verb, "rotate") {
        let a = args.trim();
        if verb_eq(a, "cw") || verb_eq(a, "right") || a == "+90" {
            wb.rotate_selected_cw();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "ccw") || verb_eq(a, "left") || a == "-90" {
            wb.rotate_selected_ccw();
            return (SemanticOutcome::Ok, None);
        }
        if a == "180" || verb_eq(a, "flip") {
            wb.rotate_selected_180();
            return (SemanticOutcome::Ok, None);
        }
        if a == "0" {
            wb.set_selected_rotation(Rotation::Deg0);
            return (SemanticOutcome::Ok, None);
        }
        if a == "90" {
            wb.set_selected_rotation(Rotation::Deg90);
            return (SemanticOutcome::Ok, None);
        }
        if a == "270" {
            wb.set_selected_rotation(Rotation::Deg270);
            return (SemanticOutcome::Ok, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }

    if verb_eq(verb, "page.move") {
        let a = args.trim();
        if verb_eq(a, "left") || verb_eq(a, "earlier") || verb_eq(a, "prev") {
            wb.move_selected_left();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "right") || verb_eq(a, "later") || verb_eq(a, "next") {
            wb.move_selected_right();
            return (SemanticOutcome::Ok, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }

    if verb_eq(verb, "page.reorder") || verb_eq(verb, "reorder") {
        let from_opt = parse_kv_arg(args, "from").and_then(|v| v.parse::<usize>().ok());
        let to_opt = parse_kv_arg(args, "to").and_then(|v| v.parse::<usize>().ok());
        let (from_1, to_1) = match (from_opt, to_opt) {
            (Some(f), Some(t)) => (f, t),
            _ => {
                let mut parts = args.split_ascii_whitespace();
                let (Some(f), Some(t)) = (
                    parts.next().and_then(|v| v.parse::<usize>().ok()),
                    parts.next().and_then(|v| v.parse::<usize>().ok()),
                ) else {
                    return (SemanticOutcome::Unsupported, None);
                };
                (f, t)
            }
        };
        if from_1 == 0 || to_1 == 0 || from_1 > wb.pages.len() || to_1 > wb.pages.len() {
            return (SemanticOutcome::Unsupported, None);
        }
        wb.reorder_page(from_1 - 1, to_1 - 1);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "page.reverse") || verb_eq(verb, "reverse") {
        wb.reverse_order();
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "page.dup") || verb_eq(verb, "page.duplicate") || verb_eq(verb, "duplicate") {
        wb.duplicate_selected();
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "page.delete") || verb_eq(verb, "delete") {
        wb.delete_selected();
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "page.title") {
        let text = unquote_if_wrapped(args);
        if text.is_empty() {
            return (SemanticOutcome::Unsupported, None);
        }
        return if wb.set_focused_page_title(text) {
            (SemanticOutcome::Ok, None)
        } else {
            (SemanticOutcome::NotFound, None)
        };
    }

    if verb_eq(verb, "page.size") {
        let a = args.trim();
        let sz = if verb_eq(a, "a4") {
            Some(PageSize::A4)
        } else if verb_eq(a, "letter") || verb_eq(a, "ltr") {
            Some(PageSize::Letter)
        } else if verb_eq(a, "slide") || verb_eq(a, "16:9") || verb_eq(a, "slide16x9") {
            Some(PageSize::Slide16x9)
        } else if verb_eq(a, "legal") || verb_eq(a, "lgl") {
            Some(PageSize::Legal)
        } else if verb_eq(a, "square") || verb_eq(a, "sq") {
            Some(PageSize::Square)
        } else {
            None
        };
        let Some(size) = sz else {
            return (SemanticOutcome::Unsupported, None);
        };
        wb.set_selected_size(size);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "page.crop") || verb_eq(verb, "crop") {
        return (handle_crop_arg(wb, args), None);
    }

    if verb_eq(verb, "page.layout") {
        let a = args.trim();
        if verb_eq(a, "next") || verb_eq(a, "cycle") {
            wb.cycle_focused_layout();
            return (SemanticOutcome::Ok, None);
        }
        let kind = if verb_eq(a, "cover") {
            Some(PageKind::Cover)
        } else if verb_eq(a, "report") {
            Some(PageKind::Report)
        } else if verb_eq(a, "chart") {
            Some(PageKind::Chart)
        } else if verb_eq(a, "table") {
            Some(PageKind::Table)
        } else if verb_eq(a, "invoice") {
            Some(PageKind::Invoice)
        } else if verb_eq(a, "notes") {
            Some(PageKind::Notes)
        } else if verb_eq(a, "blank") {
            Some(PageKind::Blank)
        } else {
            None
        };
        let Some(k) = kind else {
            return (SemanticOutcome::Unsupported, None);
        };
        wb.set_selected_layout(k);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "split.toggle") || verb_eq(verb, "split") {
        let a = args.trim();
        let idx = if a.is_empty() {
            wb.focused_page
        } else if let Ok(p) = a.parse::<usize>() {
            if p == 0 || p > wb.pages.len() {
                return (SemanticOutcome::Unsupported, None);
            }
            p - 1
        } else {
            return (SemanticOutcome::Unsupported, None);
        };
        wb.toggle_split_after(idx);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "split.export") {
        let op = wb.build_split_export();
        return (SemanticOutcome::Ok, op);
    }

    if verb_eq(verb, "extract") {
        let op = wb.build_extract_export();
        return (SemanticOutcome::Ok, op);
    }

    if verb_eq(verb, "export") {
        if let Some(name) = parse_kv_arg(args, "name") {
            wb.set_doc_name(name);
            wb.focus_field = FocusField::None;
        }
        let op = wb.build_full_export();
        return (SemanticOutcome::Ok, op);
    }

    if verb_eq(verb, "doc.name") {
        let name = unquote_if_wrapped(args);
        if name.is_empty() {
            return (SemanticOutcome::Unsupported, None);
        }
        wb.set_doc_name(name);
        wb.focus_field = FocusField::None;
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "meta") || verb_eq(verb, "metadata") {
        let title_arg = parse_kv_arg(args, "title");
        let author_arg = parse_kv_arg(args, "author");
        if title_arg.is_none() && author_arg.is_none() {
            return (SemanticOutcome::Unsupported, None);
        }
        if let Some(t) = title_arg {
            wb.set_doc_name(t);
            wb.focus_field = FocusField::None;
        }
        if let Some(a) = author_arg {
            wb.set_author(a);
        }
        wb.set_status(
            StatusKind::Success,
            format!("Meta updated: {} | Author: {}", wb.output_filename(), wb.author),
        );
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "watermark") {
        if args.trim().is_empty() {
            return (SemanticOutcome::Unsupported, None);
        }
        wb.set_watermark(unquote_if_wrapped(args));
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "lib.select") {
        let Some(idx) = resolve_library_index(wb, args) else {
            return (SemanticOutcome::Unsupported, None);
        };
        wb.select_library(idx);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "lib.open") {
        if !args.trim().is_empty() {
            let Some(idx) = resolve_library_index(wb, args) else {
                return (SemanticOutcome::Unsupported, None);
            };
            wb.select_library(idx);
        }
        let op = wb.load_or_merge_selected_library(false);
        return (SemanticOutcome::Ok, op);
    }

    if verb_eq(verb, "lib.merge") || verb_eq(verb, "merge") {
        if !args.trim().is_empty() {
            let Some(idx) = resolve_library_index(wb, args) else {
                return (SemanticOutcome::Unsupported, None);
            };
            wb.select_library(idx);
        }
        let op = wb.load_or_merge_selected_library(true);
        return (SemanticOutcome::Ok, op);
    }

    if verb_eq(verb, "lib.refresh") {
        wb.set_status(
            StatusKind::Info,
            String::from("Refreshed /home/.appdata/pdfcraft"),
        );
        return (SemanticOutcome::Ok, Some(PendingFsOp::RefreshDiskFiles));
    }

    if verb_eq(verb, "scroll") {
        return (handle_grid_scroll(wb, args), None);
    }

    if verb_eq(verb, "undo") {
        wb.undo();
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "help") {
        wb.set_status(
            StatusKind::Info,
            String::from(
                "Cmds: page.* split.* extract export doc.name meta watermark lib.* scroll undo",
            ),
        );
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(wb);
        wb.set_status(
            StatusKind::Info,
            format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len()),
        );
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "status") {
        let (_, est_bytes) = wb.estimate_output();
        wb.set_status(
            StatusKind::Info,
            format!(
                "{} | {}p ({} sel, {} parts) | ~{} KB | by {}{}",
                wb.output_filename(),
                wb.pages.len(),
                wb.selected_count(),
                wb.split_part_count(),
                (est_bytes + 512) / 1024,
                wb.author,
                if wb.watermark.is_empty() {
                    String::new()
                } else {
                    format!(" | WM:{}", wb.watermark)
                }
            ),
        );
        return (SemanticOutcome::Ok, None);
    }

    (SemanticOutcome::Unsupported, None)
}

/// Dispatch a direct zero-coordinate OS-native `OP_SEMANTIC_ACT` request onto `Workbench`.
pub fn handle_semantic_act(
    wb: &mut Workbench,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, Option<PendingFsOp>) {
    // Root Command/Action Controller (`NID_APP_CTL = 1`) — supports Command + SetValue fallback.
    if node_id == NID_APP_CTL {
        wb.focus_field = FocusField::None;
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(wb, cmd)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, None),
            _ => (SemanticOutcome::Unsupported, None),
        };
    }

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
            SemanticAction::Adjust(arg) => {
                if arg.trim().starts_with('+') || verb_eq(arg.trim(), "inc") {
                    wb.rotate_selected_cw();
                } else {
                    wb.rotate_selected_ccw();
                }
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_ROT_R | ids::BTN_INSP_ROT_R => match action {
            SemanticAction::Invoke => {
                wb.rotate_selected_cw();
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Adjust(arg) => {
                if arg.trim().starts_with('-') || verb_eq(arg.trim(), "dec") {
                    wb.rotate_selected_ccw();
                } else {
                    wb.rotate_selected_cw();
                }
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
        ids::INFO_LIBRARY_LIST => match action {
            SemanticAction::Scroll(arg) => (handle_lib_scroll(wb, arg), None),
            SemanticAction::Focus => (SemanticOutcome::Ok, None),
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_LIB_UP => match action {
            SemanticAction::Invoke => {
                wb.scroll_lib_by(-1);
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Scroll(arg) => (handle_lib_scroll(wb, arg), None),
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_LIB_DN => match action {
            SemanticAction::Invoke => {
                wb.scroll_lib_by(1);
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Scroll(arg) => (handle_lib_scroll(wb, arg), None),
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_REFRESH_LIB => match action {
            SemanticAction::Invoke => {
                wb.set_status(
                    StatusKind::Info,
                    String::from("Refreshed /home/.appdata/pdfcraft"),
                );
                (SemanticOutcome::Ok, Some(PendingFsOp::RefreshDiskFiles))
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        id if (ids::LIB_ROW_BASE..ids::LIB_ROW_BASE + LIB_VISIBLE_ROWS as u32).contains(&id) => {
            if let SemanticAction::Scroll(arg) = action {
                return (handle_lib_scroll(wb, arg), None);
            }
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
        ids::INFO_CANVAS_HEADER => match action {
            SemanticAction::Scroll(arg) => (handle_grid_scroll(wb, arg), None),
            SemanticAction::Focus => (SemanticOutcome::Ok, None),
            SemanticAction::Command(cmd) => execute_command(wb, cmd),
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_SCROLL_UP => match action {
            SemanticAction::Invoke => {
                wb.scroll_by(-1);
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Scroll(arg) => (handle_grid_scroll(wb, arg), None),
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_SCROLL_DN => match action {
            SemanticAction::Invoke => {
                wb.scroll_by(1);
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Scroll(arg) => (handle_grid_scroll(wb, arg), None),
            _ => (SemanticOutcome::Unsupported, None),
        },
        id if (ids::PAGE_CARD_BASE..ids::PAGE_CARD_BASE + GRID_VISIBLE_SLOTS as u32)
            .contains(&id) =>
        {
            if let SemanticAction::Scroll(arg) = action {
                return (handle_grid_scroll(wb, arg), None);
            }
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
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                (handle_crop_arg(wb, arg), None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, None),
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_INSP_LAYOUT => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                wb.cycle_focused_layout();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::INFO_STREAM_PREVIEW => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                wb.set_status(
                    StatusKind::Info,
                    format!("Inspecting PDF stream text for page #{}", wb.focused_page + 1),
                );
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::SetValue(text) => {
                if wb.set_focused_subtitle(text) {
                    (SemanticOutcome::Ok, None)
                } else {
                    (SemanticOutcome::NotFound, None)
                }
            }
            SemanticAction::Scroll(arg) => (handle_grid_scroll(wb, arg), None),
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::INFO_INSPECTOR_HDR
        | ids::INFO_PAGE_META
        | ids::INFO_PDF_SUMMARY
        | ids::INFO_STATUS => (SemanticOutcome::Unsupported, None),

        _ => (SemanticOutcome::NotFound, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        engine::{WIN_H, WIN_W},
        pdf::{parse_pdf, verify_pdf_structure, PageKind, Rotation},
    };
    use alloc::{string::ToString, vec};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, CAP_COMMAND,
        CAP_SCROLL, SCHEMA_JSON_MAX, ST_CHECKED,
    };

    #[test]
    fn semantic_tree_valid_v3_on_default_and_alternate_states() {
        let mut wb = Workbench::new();
        let t0 = build_semantic_tree(&wb);
        t0.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(t0.len() >= 55 && t0.len() <= app_semantic::MAX_NODES);

        let ctl = t0.find(NID_APP_CTL).unwrap();
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "PDFCraft Control");
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        assert_ne!(ctl.states & CAP_SET_VALUE, 0);

        let grid = t0.find(ids::INFO_CANVAS_HEADER).unwrap();
        assert_eq!(grid.role, Role::ScrollArea);
        assert_ne!(grid.states & CAP_SCROLL, 0);
        assert_eq!(
            t0.find(ids::PAGE_CARD_BASE).unwrap().parent_id,
            ids::INFO_CANVAS_HEADER
        );

        let lib = t0.find(ids::INFO_LIBRARY_LIST).unwrap();
        assert_eq!(lib.role, Role::ScrollArea);
        assert_ne!(lib.states & CAP_SCROLL, 0);
        assert_eq!(
            t0.find(ids::LIB_ROW_BASE).unwrap().parent_id,
            ids::INFO_LIBRARY_LIST
        );

        let crop = t0.find(ids::BTN_INSP_CROP).unwrap();
        assert_eq!(crop.role, Role::Slider);
        assert_ne!(crop.states & CAP_ADJUST, 0);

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
        t1.assert_valid_v3(WIN_W as i32, WIN_H as i32);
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
        t2.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_ne!(t2.find(ids::BTN_SCROLL_UP).unwrap().states & ST_ENABLED, 0);
        assert_ne!(t2.find(ids::BTN_LIB_UP).unwrap().states & ST_ENABLED, 0);
        assert!(t2.find(ids::PAGE_CARD_BASE).unwrap().label.starts_with("Page 7:"));
        wb.scroll_by(-1);
        let t2b = build_semantic_tree(&wb);
        t2b.assert_valid_v3(WIN_W as i32, WIN_H as i32);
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
        t3.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(t3.find(ids::PAGE_SPLIT_BASE).is_none());
        assert_eq!(t3.find(ids::BTN_DEL).unwrap().states & ST_ENABLED, 0);
    }

    #[test]
    fn semantic_act_supports_all_8_actions_and_notfound() {
        let mut wb = Workbench::new();

        // 1. Invoke: Rotate Right
        let (out, op) = handle_semantic_act(&mut wb, ids::BTN_ROT_R, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(op.is_none());
        assert_eq!(wb.pages[0].spec.rotation, Rotation::Deg90);

        // 2. Toggle: Page #2 checkbox (multi-select) & Split cut after Page #1
        let (out, _) = handle_semantic_act(&mut wb, ids::PAGE_CHECK_BASE + 1, SemanticAction::Toggle);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(wb.selected_count(), 2);

        let (out, _) = handle_semantic_act(&mut wb, ids::BTN_INSP_SPLIT, SemanticAction::Toggle);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(wb.split_part_count(), 2);

        // 3. Select: Page #3 card & Page Size 16:9 & Library row #2 (Invoice Kit)
        let (out, _) = handle_semantic_act(&mut wb, ids::PAGE_CARD_BASE + 2, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(wb.focused_page, 2);

        let (out, _) = handle_semantic_act(&mut wb, ids::BTN_SIZE_SLIDE, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(wb.pages[2].spec.size, PageSize::Slide16x9);

        let (out, _) = handle_semantic_act(&mut wb, ids::LIB_ROW_BASE + 2, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(wb.selected_lib, 2);

        // 4. SetValue: Output PDF Filename & Focused Page Title & Stream Subtitle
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

        let (out, _) = handle_semantic_act(
            &mut wb,
            ids::INFO_STREAM_PREVIEW,
            SemanticAction::SetValue("Quarterly KPI breakdown"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(wb.pages[2].spec.subtitle, "Quarterly KPI breakdown");

        // 5. Focus: Output PDF Filename & Stream Preview
        let (out, _) = handle_semantic_act(&mut wb, ids::INPUT_DOC_NAME, SemanticAction::Focus);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(wb.focus_field, FocusField::DocName);

        let (out, _) = handle_semantic_act(&mut wb, ids::INFO_STREAM_PREVIEW, SemanticAction::Focus);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(wb.focus_field, FocusField::None);

        // 6. Adjust: Crop slider (+10, -4, =15, min, max)
        assert_eq!(
            handle_semantic_act(&mut wb, ids::BTN_INSP_CROP, SemanticAction::Adjust("+10")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.pages[2].spec.crop_pct, 10);
        assert_eq!(
            handle_semantic_act(&mut wb, ids::BTN_INSP_CROP, SemanticAction::Adjust("-4")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.pages[2].spec.crop_pct, 6);
        assert_eq!(
            handle_semantic_act(&mut wb, ids::BTN_INSP_CROP, SemanticAction::Adjust("max")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.pages[2].spec.crop_pct, 25);
        assert_eq!(
            handle_semantic_act(&mut wb, ids::BTN_INSP_CROP, SemanticAction::Adjust("min")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.pages[2].spec.crop_pct, 0);

        // 7. Scroll: Merge pages so grid has >2 rows, then scroll page grid & library
        wb.load_or_merge_selected_library(true); // +2 pages -> 8 pages (3 rows, max_scroll=1)
        wb.load_or_merge_selected_library(true); // +2 pages -> 10 pages (4 rows, max_scroll=2)
        assert_eq!(
            handle_semantic_act(&mut wb, ids::INFO_CANVAS_HEADER, SemanticAction::Scroll("top")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.scroll_row, 0);
        assert_eq!(
            handle_semantic_act(&mut wb, ids::INFO_CANVAS_HEADER, SemanticAction::Scroll("down")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.scroll_row, 1);
        assert_eq!(
            handle_semantic_act(&mut wb, ids::INFO_CANVAS_HEADER, SemanticAction::Scroll("bottom"))
                .0,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.scroll_row, wb.max_scroll_row());

        wb.refresh_library_entries(&[
            ("a.pdf".to_string(), 1024),
            ("b.pdf".to_string(), 2048),
            ("c.pdf".to_string(), 3072),
        ]);
        assert_eq!(
            handle_semantic_act(&mut wb, ids::INFO_LIBRARY_LIST, SemanticAction::Scroll("top")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.lib_scroll, 0);
        assert_eq!(
            handle_semantic_act(&mut wb, ids::INFO_LIBRARY_LIST, SemanticAction::Scroll("down")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.lib_scroll, 1);

        // 8. Command: on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command("page.select 3")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.focused_page, 2);

        // Invoke: Cycle template layout & Export PDF returns PendingFsOp
        let prev_kind = wb.pages[2].spec.kind;
        let (out, _) = handle_semantic_act(&mut wb, ids::BTN_INSP_LAYOUT, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(wb.pages[2].spec.kind, prev_kind.next());
        assert_ne!(wb.pages[2].spec.kind, PageKind::Imported);

        let (out, op) = handle_semantic_act(&mut wb, ids::BTN_EXPORT, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(matches!(op, Some(PendingFsOp::ExportSingle { .. })));

        // Unsupported action on a valid button & status label
        let (out, _) = handle_semantic_act(
            &mut wb,
            ids::BTN_EXPORT,
            SemanticAction::SetValue("invalid"),
        );
        assert_eq!(out, SemanticOutcome::Unsupported);
        let (out, _) = handle_semantic_act(&mut wb, ids::INFO_STATUS, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Unsupported);

        // NotFound for unknown node ID 999999
        let (out, _) = handle_semantic_act(&mut wb, 999_999, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::NotFound);

        // Verify updated semantic tree passes strict v3 invariants
        let tree = build_semantic_tree(&wb);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(tree.find(ids::INPUT_DOC_NAME).unwrap().value, "release_board_2026");
        assert_eq!(tree.find(ids::INPUT_PAGE_TITLE).unwrap().value, "Board Metrics Q4");
        assert!(tree
            .find(ids::INFO_CANVAS_HEADER)
            .unwrap()
            .value
            .contains("release_board_2026.pdf"));
    }

    #[test]
    fn v3_commands_cover_merge_split_rotate_reorder_watermark_meta_and_export() {
        let mut wb = Workbench::new();

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(
                &mut wb,
                NID_APP_CTL,
                SemanticAction::SetValue("meta title=\"Release Brief\" author=\"Alice Engineer\"")
            )
            .0,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.output_filename(), "release_brief.pdf");
        assert_eq!(wb.author, "Alice Engineer");

        // Watermark command + roundtrip in PDF 1.4 export!
        assert_eq!(
            handle_semantic_act(
                &mut wb,
                NID_APP_CTL,
                SemanticAction::Command("watermark \"CONFIDENTIAL DRAFT\"")
            )
            .0,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.watermark, "CONFIDENTIAL DRAFT");

        let (out_exp, op_exp) =
            handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command("export"));
        assert_eq!(out_exp, SemanticOutcome::Ok);
        let PendingFsOp::ExportSingle { bytes, .. } = op_exp.expect("export op") else {
            panic!("expected ExportSingle");
        };
        verify_pdf_structure(&bytes).expect("watermarked PDF 1.4 must validate strictly");
        let parsed = parse_pdf(&bytes, "release_brief.pdf").expect("parse watermarked pdf");
        assert_eq!(parsed.meta.author, "Alice Engineer");
        assert_eq!(parsed.meta.watermark, "CONFIDENTIAL DRAFT");
        assert_eq!(parsed.pages[0].title, "Q4 Launch Plan");

        // Clear watermark
        assert_eq!(
            handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command("watermark clear")).0,
            SemanticOutcome::Ok
        );
        assert!(wb.watermark.is_empty());

        // Rotate, reorder, reverse, size, crop, layout, page title, add, dup, delete, undo
        assert_eq!(
            handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command("page.rotate cw")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.pages[0].spec.rotation, Rotation::Deg90);
        assert_eq!(
            handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command("page.rotate 270")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.pages[0].spec.rotation, Rotation::Deg270);

        let first_title = wb.pages[0].spec.title.clone();
        assert_eq!(
            handle_semantic_act(
                &mut wb,
                NID_APP_CTL,
                SemanticAction::Command("page.reorder from=1 to=4")
            )
            .0,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.pages[3].spec.title, first_title);

        assert_eq!(
            handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command("page.size letter"))
                .0,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.pages[3].spec.size, PageSize::Letter);

        assert_eq!(
            handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command("page.crop =12")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.pages[3].spec.crop_pct, 12);

        assert_eq!(
            handle_semantic_act(
                &mut wb,
                NID_APP_CTL,
                SemanticAction::Command("page.layout invoice")
            )
            .0,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.pages[3].spec.kind, PageKind::Invoice);

        assert_eq!(
            handle_semantic_act(
                &mut wb,
                NID_APP_CTL,
                SemanticAction::Command("page.title \"Updated Sheet\"")
            )
            .0,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.pages[3].spec.title, "Updated Sheet");

        // Merge library pack, split toggle, split export, extract, help, schema, status
        assert_eq!(
            handle_semantic_act(
                &mut wb,
                NID_APP_CTL,
                SemanticAction::Command("lib.merge tech_specs")
            )
            .0,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.pages.len(), 9);

        assert_eq!(
            handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command("split.toggle 3")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.split_part_count(), 2);

        let (out_sp, op_sp) =
            handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command("split.export"));
        assert_eq!(out_sp, SemanticOutcome::Ok);
        assert!(matches!(op_sp, Some(PendingFsOp::ExportSplitParts { .. })));

        let (out_ex, op_ex) =
            handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command("extract"));
        assert_eq!(out_ex, SemanticOutcome::Ok);
        assert!(matches!(op_ex, Some(PendingFsOp::ExportSingle { .. })));

        assert_eq!(
            handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command("help")).0,
            SemanticOutcome::Ok
        );
        assert!(wb.status_text.contains("watermark"));
        assert_eq!(
            handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command("schema")).0,
            SemanticOutcome::Ok
        );
        assert!(wb.status_text.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command("status")).0,
            SemanticOutcome::Ok
        );
        assert!(wb.status_text.contains("release_brief.pdf"));

        // Malformed commands return Unsupported cleanly
        for bad in [
            "",
            "bogus_cmd",
            "page.select 999",
            "page.rotate 45",
            "page.reorder from=1 to=99",
            "page.size tabloid",
            "page.crop bogus",
            "page.layout unknown",
            "meta",
            "watermark",
            "lib.select nonexistent_doc",
        ] {
            assert_eq!(
                handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command(bad)).0,
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        build_semantic_tree(&wb).assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut wb = Workbench::new();
        let tree = build_semantic_tree(&wb);
        let mut logger = wb.sem_log.clone();

        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("watermark \"INTERNAL\"")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut wb, nid, act).0,
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(wb.watermark, "INTERNAL");
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().verb, "command");
        assert_eq!(logger.last().unwrap().target, "PDFCraft Control");

        wb.sem_log = logger;
        assert_logger_bounded_and_redacted(&mut wb.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_synced() {
        let wb = Workbench::new();
        let json = schema_json(&wb);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"pdfcraft\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&Workbench::new())"
        );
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
