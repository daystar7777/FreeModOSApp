//! Cross-target OS-Native Semantic UI v3 tree builder, declarative command schema,
//! and `OP_SEMANTIC_ACT` dispatcher for DeckStudio Pro.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec,
    LogActor, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
};

pub use app_semantic::NID_APP_CTL;

use crate::{
    engine::{
        DeckEngine, FocusField, HitTarget, InspectorTab, PendingIo, StatusKind, ELEM_VISIBLE,
        FILES_VISIBLE, THUMB_VISIBLE,
    },
    model::{parse_hex6, LayoutKind, ThemeKind},
};

pub mod ids {
    // Toolbar buttons (10..24) — ID 1 is reserved for NID_APP_CTL
    pub const BTN_NEW: u32 = 10;
    pub const BTN_OPEN: u32 = 11;
    pub const BTN_SAVE: u32 = 12;
    pub const BTN_PDF: u32 = 13;
    pub const BTN_PRESENT: u32 = 14;
    pub const BTN_ADD_SLIDE: u32 = 15;
    pub const BTN_DUP_SLIDE: u32 = 16;
    pub const BTN_DEL_SLIDE: u32 = 17;
    pub const BTN_THEME: u32 = 18;
    pub const BTN_LAYOUT: u32 = 19;
    pub const BTN_ADD_TEXT: u32 = 20;
    pub const BTN_ADD_SHAPE: u32 = 21;
    pub const BTN_ADD_TABLE: u32 = 22;
    pub const BTN_UNDO: u32 = 23;
    pub const BTN_REDO: u32 = 24;

    // Left filmstrip (30..44)
    pub const LIST_SLIDES: u32 = 30;
    pub const BTN_SLIDE_UP: u32 = 31;
    pub const BTN_SLIDE_DOWN: u32 = 32;
    pub const BTN_FILM_PREV: u32 = 33;
    pub const BTN_FILM_NEXT: u32 = 34;
    pub const SLIDE_ITEM_BASE: u32 = 40; // 40..44

    // Center stage & speaker notes (50..51)
    pub const DOC_ACTIVE_SLIDE: u32 = 50;
    pub const INPUT_SPEAKER_NOTES: u32 = 51;

    // Element list container & font size slider (58..59)
    pub const LIST_ELEMENTS: u32 = 58;
    pub const SLIDER_FONT_SIZE: u32 = 59;

    // Right inspector tabs & Element controls (60..85)
    pub const TAB_ELEMENT: u32 = 60;
    pub const TAB_FILES: u32 = 61;
    pub const ELEM_ITEM_BASE: u32 = 62; // 62..65
    pub const INPUT_ELEM_TEXT: u32 = 66;
    pub const BTN_FONT_DEC: u32 = 67;
    pub const BTN_FONT_INC: u32 = 68;
    pub const CHK_BOLD: u32 = 69;
    pub const BTN_CYCLE_STYLE: u32 = 70;
    pub const SWATCH_BASE: u32 = 71; // 71..76
    pub const BTN_MOVE_L: u32 = 77;
    pub const BTN_MOVE_U: u32 = 78;
    pub const BTN_MOVE_D: u32 = 79;
    pub const BTN_MOVE_R: u32 = 80;
    pub const BTN_W_DEC: u32 = 81;
    pub const BTN_W_INC: u32 = 82;
    pub const BTN_H_DEC: u32 = 83;
    pub const BTN_H_INC: u32 = 84;
    pub const BTN_REMOVE_ELEM: u32 = 85;

    // Right inspector Files tab (86..98)
    pub const INPUT_FILE_PATH: u32 = 86;
    pub const BTN_FILES_SAVE: u32 = 87;
    pub const BTN_FILES_PDF: u32 = 88;
    pub const BTN_FILES_REFRESH: u32 = 89;
    pub const FILE_ITEM_BASE: u32 = 90; // 90..97
    pub const LIST_FILES: u32 = 98;

    // Status bar (99)
    pub const INFO_STATUS: u32 = 99;

    // Presenter mode controls (100..103)
    pub const BTN_PRES_PREV: u32 = 100;
    pub const BTN_PRES_NEXT: u32 = 101;
    pub const BTN_PRES_EXIT: u32 = 102;
    pub const INFO_PRES_COUNTER: u32 = 103;
}

/// Complete declarative Semantic Control v3 command surface for DeckStudio Pro.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "deck.new",
        args: "",
        summary: "Create new blank 16:9 presentation",
    },
    CommandSpec {
        verb: "deck.title",
        args: "<TEXT>",
        summary: "Set presentation deck title",
    },
    CommandSpec {
        verb: "slide.select",
        args: "<1..N|prev|next|first|last>",
        summary: "Select active slide",
    },
    CommandSpec {
        verb: "slide.add",
        args: "[title|bullets|two_col|kpi|table]",
        summary: "Insert slide after current",
    },
    CommandSpec {
        verb: "slide.dup",
        args: "",
        summary: "Duplicate active slide",
    },
    CommandSpec {
        verb: "slide.delete",
        args: "",
        summary: "Delete active slide",
    },
    CommandSpec {
        verb: "slide.move",
        args: "<up|down>",
        summary: "Reorder active slide",
    },
    CommandSpec {
        verb: "slide.layout",
        args: "<next|title|bullets|two_col|kpi|table>",
        summary: "Change active slide layout",
    },
    CommandSpec {
        verb: "slide.notes",
        args: "<TEXT>",
        summary: "Set speaker notes for active slide",
    },
    CommandSpec {
        verb: "theme",
        args: "<next|midnight|paper|blue|emerald|sunset>",
        summary: "Apply executive deck theme",
    },
    CommandSpec {
        verb: "elem.select",
        args: "<idx>",
        summary: "Select slide element (0-based)",
    },
    CommandSpec {
        verb: "elem.add",
        args: "<text|shape|table>",
        summary: "Add element to active slide",
    },
    CommandSpec {
        verb: "elem.text",
        args: "<TEXT>",
        summary: "Set selected element text or table",
    },
    CommandSpec {
        verb: "elem.font",
        args: "<+N|-N|=N|inc|dec|min|max>",
        summary: "Adjust selected element font size",
    },
    CommandSpec {
        verb: "elem.bold",
        args: "<on|off|toggle>",
        summary: "Set or toggle bold text",
    },
    CommandSpec {
        verb: "elem.style",
        args: "",
        summary: "Cycle role/shape or append table row",
    },
    CommandSpec {
        verb: "elem.color",
        args: "<0..5|#RRGGBB>",
        summary: "Apply theme swatch or hex color",
    },
    CommandSpec {
        verb: "elem.move",
        args: "dx=<N> dy=<N> | x=<N> y=<N>",
        summary: "Move selected element on slide",
    },
    CommandSpec {
        verb: "elem.resize",
        args: "dw=<N> dh=<N> | w=<N> h=<N>",
        summary: "Resize selected element",
    },
    CommandSpec {
        verb: "elem.delete",
        args: "",
        summary: "Remove selected element",
    },
    CommandSpec {
        verb: "present",
        args: "<on|off|toggle|next|prev>",
        summary: "Control presenter mode",
    },
    CommandSpec {
        verb: "tab",
        args: "<element|files>",
        summary: "Switch right inspector tab",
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
        summary: "Set presentation file path",
    },
    CommandSpec {
        verb: "file.refresh",
        args: "",
        summary: "Scan /home for .pptx files",
    },
    CommandSpec {
        verb: "file.open",
        args: "[PATH]",
        summary: "Open .pptx presentation",
    },
    CommandSpec {
        verb: "file.save",
        args: "[PATH]",
        summary: "Save OOXML .pptx file",
    },
    CommandSpec {
        verb: "export.pdf",
        args: "[PATH]",
        summary: "Export 16:9 multi-page PDF",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "Show command summary in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema stats",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh deck status summary",
    },
];

/// Format compact valid Semantic Control v3 JSON schema (`<= 8 KiB`) for DeckStudio Pro.
pub fn schema_json(eng: &DeckEngine) -> String {
    let tree = build_semantic_tree(eng);
    format_schema_json("deckstudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge entries logged into a temporary logger during `dispatch_semantic_act_logged`
/// back into the persistent `DeckEngine::sem_log`.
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

/// Build the bounded Semantic UI v3 tree matching exact painted window rectangles.
pub fn build_semantic_tree(eng: &DeckEngine) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let lay = eng.layout();
    let slide = eng.active_slide();
    let total_slides = eng.slide_count();

    // 0. Root Command/Action Controller (NID_APP_CTL = 1, always present in edit & presenter mode)
    let mode_tag = if eng.presenting { "Present" } else { "Edit" };
    let ctl_summary = format!(
        "{} | Slide {}/{} | {} | {} | {}",
        mode_tag,
        eng.current_slide + 1,
        total_slides,
        eng.deck.theme.name(),
        slide.layout.name(),
        eng.status_msg
    );
    tree.app_control(lay.app_control_rect(), "DeckStudio Control", &ctl_summary);

    if eng.presenting {
        let doc_label = format!(
            "Presentation Slide {} of {}: {}",
            eng.current_slide + 1,
            total_slides,
            slide.title_text()
        );
        tree.canvas(
            ids::DOC_ACTIVE_SLIDE,
            lay.pres_canvas,
            &doc_label,
            &slide.content_summary(),
            true,
        );
        tree.button(
            ids::BTN_PRES_PREV,
            lay.btn_pres_prev,
            "Previous Slide",
            eng.current_slide > 0,
            false,
        );
        let cnt = format!("Slide {} / {}", eng.current_slide + 1, total_slides);
        tree.label_val(ids::INFO_PRES_COUNTER, lay.pres_counter, "Slide Counter", &cnt);
        tree.button(
            ids::BTN_PRES_NEXT,
            lay.btn_pres_next,
            "Next Slide",
            eng.current_slide + 1 < total_slides,
            false,
        );
        tree.button(
            ids::BTN_PRES_EXIT,
            lay.btn_pres_exit,
            "Exit Presenter Mode",
            true,
            false,
        );
        return tree;
    }

    // --- Top Toolbar (15 buttons) ---
    tree.button(ids::BTN_NEW, lay.btn_new, "New Deck", true, false);
    tree.button(
        ids::BTN_OPEN,
        lay.btn_open,
        "Open /home",
        true,
        eng.inspector_tab == InspectorTab::Files,
    );
    tree.button(ids::BTN_SAVE, lay.btn_save, "Save PPTX", true, false);
    tree.button(ids::BTN_PDF, lay.btn_pdf, "Export PDF", true, false);
    tree.button(ids::BTN_PRESENT, lay.btn_present, "Present (F5)", true, false);
    tree.button(ids::BTN_ADD_SLIDE, lay.btn_add_slide, "Add Slide", true, false);
    tree.button(
        ids::BTN_DUP_SLIDE,
        lay.btn_dup_slide,
        "Duplicate Slide",
        true,
        false,
    );
    tree.button(
        ids::BTN_DEL_SLIDE,
        lay.btn_del_slide,
        "Delete Slide",
        total_slides > 1,
        false,
    );
    let theme_lbl = format!("Theme: {}", eng.deck.theme.name());
    tree.button(ids::BTN_THEME, lay.btn_theme, &theme_lbl, true, false);
    let layout_lbl = format!("Layout: {}", slide.layout.name());
    tree.button(ids::BTN_LAYOUT, lay.btn_layout, &layout_lbl, true, false);
    tree.button(ids::BTN_ADD_TEXT, lay.btn_add_text, "Add TextBox", true, false);
    tree.button(ids::BTN_ADD_SHAPE, lay.btn_add_shape, "Add Shape", true, false);
    tree.button(ids::BTN_ADD_TABLE, lay.btn_add_table, "Add Table", true, false);
    tree.button(ids::BTN_UNDO, lay.btn_undo, "Undo", eng.can_undo(), false);
    tree.button(ids::BTN_REDO, lay.btn_redo, "Redo", eng.can_redo(), false);

    // --- Left Filmstrip (ScrollArea container + child slide items) ---
    let slides_val = format!("{total_slides} slides (offset {})", eng.film_scroll);
    tree.scrollarea(
        ids::LIST_SLIDES,
        lay.filmstrip_list_rect(),
        "Slides Filmstrip",
        &slides_val,
    );
    tree.button(
        ids::BTN_SLIDE_UP,
        lay.btn_slide_up,
        "Move Slide Up",
        eng.current_slide > 0,
        false,
    );
    tree.button(
        ids::BTN_SLIDE_DOWN,
        lay.btn_slide_down,
        "Move Slide Down",
        eng.current_slide + 1 < total_slides,
        false,
    );
    for vis in 0..THUMB_VISIBLE {
        let abs = eng.film_scroll + vis;
        if let Some(s) = eng.deck.slides.get(abs) {
            let lbl = format!("Slide {}: {}", abs + 1, s.title_text());
            tree.list_item_in(
                ids::SLIDE_ITEM_BASE + vis as u32,
                ids::LIST_SLIDES,
                lay.thumb_rect(vis),
                &lbl,
                s.layout.name(),
                abs == eng.current_slide,
            );
        }
    }
    tree.button(
        ids::BTN_FILM_PREV,
        lay.btn_film_prev,
        "Scroll Filmstrip Up",
        eng.film_scroll > 0,
        false,
    );
    tree.button(
        ids::BTN_FILM_NEXT,
        lay.btn_film_next,
        "Scroll Filmstrip Down",
        eng.film_scroll + THUMB_VISIBLE < total_slides,
        false,
    );

    // --- Center Stage Canvas & Speaker Notes ---
    let doc_label = format!(
        "Slide {} of {}: {}",
        eng.current_slide + 1,
        total_slides,
        slide.title_text()
    );
    let doc_val = format!(
        "{} | {} | {}",
        eng.deck.theme.name(),
        slide.layout.name(),
        slide.content_summary()
    );
    tree.canvas(
        ids::DOC_ACTIVE_SLIDE,
        lay.canvas,
        &doc_label,
        &doc_val,
        eng.focus == FocusField::None,
    );
    tree.textbox(
        ids::INPUT_SPEAKER_NOTES,
        lay.notes_input,
        "Speaker Notes",
        &slide.notes,
        eng.focus == FocusField::SpeakerNotes,
    );

    // --- Right Inspector Tabs ---
    tree.tab(
        ids::TAB_ELEMENT,
        lay.tab_element,
        "Element",
        eng.inspector_tab == InspectorTab::Element,
        false,
    );
    tree.tab(
        ids::TAB_FILES,
        lay.tab_files,
        "Files",
        eng.inspector_tab == InspectorTab::Files,
        false,
    );

    match eng.inspector_tab {
        InspectorTab::Element => {
            let el_summary = format!(
                "{} elements (offset {})",
                slide.elements.len(),
                eng.elem_scroll
            );
            tree.scrollarea(
                ids::LIST_ELEMENTS,
                lay.elem_list_rect(),
                "Slide Elements",
                &el_summary,
            );
            for vis in 0..ELEM_VISIBLE {
                let abs = eng.elem_scroll + vis;
                if let Some(el) = slide.elements.get(abs) {
                    let pos = format!("({},{}) {}x{}", el.x, el.y, el.w, el.h);
                    tree.list_item_in(
                        ids::ELEM_ITEM_BASE + vis as u32,
                        ids::LIST_ELEMENTS,
                        lay.elem_row(vis),
                        &el.short_label(),
                        &pos,
                        eng.selected_elem == Some(abs),
                    );
                }
            }
            let has_el = eng.active_element().is_some();
            let el_val = eng
                .active_element()
                .map(|e| e.text_value())
                .unwrap_or_default();
            tree.textbox(
                ids::INPUT_ELEM_TEXT,
                lay.elem_text_input,
                "Element Text",
                &el_val,
                eng.focus == FocusField::ElementText,
            );
            tree.button(
                ids::BTN_FONT_DEC,
                lay.btn_font_dec,
                "Decrease Font Size",
                has_el,
                false,
            );
            let font_val = eng
                .active_element()
                .map(|e| format!("{}pt", e.font_size()))
                .unwrap_or_else(|| String::from("--"));
            tree.slider(
                ids::SLIDER_FONT_SIZE,
                lay.font_badge,
                "Element Font Size",
                &font_val,
                has_el,
                false,
            );
            tree.button(
                ids::BTN_FONT_INC,
                lay.btn_font_inc,
                "Increase Font Size",
                has_el,
                false,
            );
            let is_bold = eng.active_element().is_some_and(|e| e.is_bold());
            tree.checkbox(ids::CHK_BOLD, lay.btn_bold, "Bold", is_bold, has_el);
            tree.button(
                ids::BTN_CYCLE_STYLE,
                lay.btn_cycle_style,
                "Cycle Element Style",
                has_el,
                false,
            );
            for i in 0..6 {
                let lbl = format!("Color Swatch {}", i + 1);
                tree.button(
                    ids::SWATCH_BASE + i as u32,
                    lay.swatch(i),
                    &lbl,
                    has_el,
                    false,
                );
            }
            tree.button(ids::BTN_MOVE_L, lay.btn_move_l, "Move Left", has_el, false);
            tree.button(ids::BTN_MOVE_U, lay.btn_move_u, "Move Up", has_el, false);
            tree.button(ids::BTN_MOVE_D, lay.btn_move_d, "Move Down", has_el, false);
            tree.button(ids::BTN_MOVE_R, lay.btn_move_r, "Move Right", has_el, false);
            tree.button(ids::BTN_W_DEC, lay.btn_w_dec, "Decrease Width", has_el, false);
            tree.button(ids::BTN_W_INC, lay.btn_w_inc, "Increase Width", has_el, false);
            tree.button(ids::BTN_H_DEC, lay.btn_h_dec, "Decrease Height", has_el, false);
            tree.button(ids::BTN_H_INC, lay.btn_h_inc, "Increase Height", has_el, false);
            tree.button(
                ids::BTN_REMOVE_ELEM,
                lay.btn_remove_elem,
                "Remove Element",
                has_el,
                false,
            );
        }
        InspectorTab::Files => {
            tree.textbox(
                ids::INPUT_FILE_PATH,
                lay.file_path_input,
                "Presentation File Path",
                &eng.file_path,
                eng.focus == FocusField::FilePath,
            );
            tree.button(
                ids::BTN_FILES_SAVE,
                lay.btn_files_save,
                "Save PPTX File",
                true,
                false,
            );
            tree.button(
                ids::BTN_FILES_PDF,
                lay.btn_files_pdf,
                "Export PDF File",
                true,
                false,
            );
            tree.button(
                ids::BTN_FILES_REFRESH,
                lay.btn_files_refresh,
                "Refresh /home Files",
                true,
                false,
            );
            let files_val = format!("{} .pptx file(s)", eng.home_files.len());
            tree.list(
                ids::LIST_FILES,
                lay.file_list_rect(),
                "Home PPTX Files",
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

    // --- Status Bar ---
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

fn parse_theme(raw: &str) -> Option<ThemeKind> {
    let s = raw.trim();
    if verb_eq(s, "midnight") || verb_eq(s, "midnight_pro") || s == "0" {
        Some(ThemeKind::MidnightPro)
    } else if verb_eq(s, "paper") || verb_eq(s, "clean") || verb_eq(s, "clean_paper") || s == "1" {
        Some(ThemeKind::CleanPaper)
    } else if verb_eq(s, "blue") || verb_eq(s, "corporate") || verb_eq(s, "corporate_blue") || s == "2" {
        Some(ThemeKind::CorporateBlue)
    } else if verb_eq(s, "emerald") || verb_eq(s, "emerald_tech") || s == "3" {
        Some(ThemeKind::EmeraldTech)
    } else if verb_eq(s, "sunset") || verb_eq(s, "warm") || verb_eq(s, "warm_sunset") || s == "4" {
        Some(ThemeKind::WarmSunset)
    } else {
        None
    }
}

fn parse_layout(raw: &str) -> Option<LayoutKind> {
    let s = raw.trim();
    if verb_eq(s, "title") || verb_eq(s, "cover") || verb_eq(s, "title_cover") || s == "0" {
        Some(LayoutKind::TitleCover)
    } else if verb_eq(s, "bullets") || verb_eq(s, "title_bullets") || s == "1" {
        Some(LayoutKind::TitleBullets)
    } else if verb_eq(s, "two_col") || verb_eq(s, "twocol") || verb_eq(s, "two_column") || s == "2" {
        Some(LayoutKind::TwoColumn)
    } else if verb_eq(s, "kpi") || verb_eq(s, "metrics") || verb_eq(s, "kpi_metrics") || s == "3" {
        Some(LayoutKind::KpiMetrics)
    } else if verb_eq(s, "table") || verb_eq(s, "data") || verb_eq(s, "data_table") || s == "4" {
        Some(LayoutKind::DataTable)
    } else {
        None
    }
}

fn handle_font_adjust(eng: &mut DeckEngine, raw: &str) -> SemanticOutcome {
    let Some(cur) = eng.active_element().map(|e| e.font_size() as i32) else {
        return SemanticOutcome::Unsupported;
    };
    let clean = raw
        .trim()
        .strip_suffix("pt")
        .or_else(|| raw.trim().strip_suffix("PT"))
        .unwrap_or(raw.trim());
    let Some(next) = parse_adjust_delta(clean, cur, 2, 10, 48) else {
        return SemanticOutcome::Unsupported;
    };
    if eng.set_selected_font_size(next as u16) {
        eng.set_status(StatusKind::Info, format!("Font size: {next}pt"));
        SemanticOutcome::Ok
    } else {
        SemanticOutcome::Unsupported
    }
}

fn handle_scroll_filmstrip(eng: &mut DeckEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = eng.slide_count().saturating_sub(THUMB_VISIBLE);
    if verb_eq(s, "up") {
        eng.scroll_filmstrip(-1);
    } else if verb_eq(s, "down") {
        eng.scroll_filmstrip(1);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        eng.scroll_filmstrip(-(THUMB_VISIBLE as i32));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        eng.scroll_filmstrip(THUMB_VISIBLE as i32);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        eng.film_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        eng.film_scroll = max_s;
    } else if let Some(v) = parse_adjust_delta(s, eng.film_scroll as i32, 1, 0, max_s as i32) {
        eng.film_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    SemanticOutcome::Ok
}

fn handle_scroll_elements(eng: &mut DeckEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = eng.active_slide().elements.len().saturating_sub(ELEM_VISIBLE);
    if verb_eq(s, "up") {
        eng.scroll_elements(-1);
    } else if verb_eq(s, "down") {
        eng.scroll_elements(1);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        eng.scroll_elements(-(ELEM_VISIBLE as i32));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        eng.scroll_elements(ELEM_VISIBLE as i32);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        eng.elem_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        eng.elem_scroll = max_s;
    } else if let Some(v) = parse_adjust_delta(s, eng.elem_scroll as i32, 1, 0, max_s as i32) {
        eng.elem_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    SemanticOutcome::Ok
}

fn handle_scroll_slide(eng: &mut DeckEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let last = eng.slide_count().saturating_sub(1);
    if verb_eq(s, "up") || verb_eq(s, "prev") || verb_eq(s, "left") || verb_eq(s, "page_up") {
        eng.prev_slide();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") || verb_eq(s, "next") || verb_eq(s, "right") || verb_eq(s, "page_down") {
        eng.next_slide();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "top") || verb_eq(s, "home") || verb_eq(s, "first") {
        eng.select_slide(0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "bottom") || verb_eq(s, "end") || verb_eq(s, "last") {
        eng.select_slide(last);
        return SemanticOutcome::Ok;
    }
    if let Some(target) = parse_adjust_delta(s, eng.current_slide as i32, 1, 0, last as i32) {
        eng.select_slide(target.max(0) as usize);
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

/// Execute a Semantic Control v3 command string against `DeckEngine`.
pub fn execute_command(
    eng: &mut DeckEngine,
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
            "deckstudio",
            if args.is_empty() { "ok" } else { args },
        );
    }
    (outcome, io)
}

fn execute_command_inner(
    eng: &mut DeckEngine,
    verb: &str,
    args: &str,
) -> (SemanticOutcome, Option<PendingIo>) {
    if verb_eq(verb, "deck.new") {
        eng.new_deck();
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "deck.title") {
        let title = unquote(args);
        if title.is_empty() {
            return (SemanticOutcome::Unsupported, None);
        }
        eng.deck.title = String::from(title);
        eng.dirty = true;
        eng.set_status(StatusKind::Info, format!("Deck title: {title}"));
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "slide.select") {
        let a = args.trim();
        if a.is_empty() {
            return (SemanticOutcome::Unsupported, None);
        }
        if verb_eq(a, "prev") {
            eng.prev_slide();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "next") {
            eng.next_slide();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "first") {
            eng.select_slide(0);
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "last") {
            let last = eng.slide_count().saturating_sub(1);
            eng.select_slide(last);
            return (SemanticOutcome::Ok, None);
        }
        let Ok(num) = a.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, None);
        };
        if num == 0 || num > eng.slide_count() {
            return (SemanticOutcome::Unsupported, None);
        }
        eng.select_slide(num - 1);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "slide.add") {
        let a = args.trim();
        let layout = if a.is_empty() {
            eng.active_slide().layout.next()
        } else if let Some(l) = parse_layout(a) {
            l
        } else {
            return (SemanticOutcome::Unsupported, None);
        };
        eng.add_slide(layout);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "slide.dup") {
        eng.duplicate_slide();
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "slide.delete") {
        return if eng.delete_slide() {
            (SemanticOutcome::Ok, None)
        } else {
            (SemanticOutcome::Unsupported, None)
        };
    }

    if verb_eq(verb, "slide.move") {
        let a = args.trim();
        if verb_eq(a, "up") {
            eng.move_slide_up();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "down") {
            eng.move_slide_down();
            return (SemanticOutcome::Ok, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }

    if verb_eq(verb, "slide.layout") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") {
            eng.cycle_layout();
            return (SemanticOutcome::Ok, None);
        }
        let Some(layout) = parse_layout(a) else {
            return (SemanticOutcome::Unsupported, None);
        };
        eng.set_layout(layout);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "slide.notes") {
        let text = unquote(args);
        eng.set_speaker_notes(text);
        eng.set_status(StatusKind::Info, "Updated speaker notes");
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "theme") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") {
            eng.cycle_theme();
            return (SemanticOutcome::Ok, None);
        }
        let Some(theme) = parse_theme(a) else {
            return (SemanticOutcome::Unsupported, None);
        };
        eng.set_theme(theme);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "elem.select") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return (SemanticOutcome::Unsupported, None);
        };
        return if eng.select_element(idx) {
            (SemanticOutcome::Ok, None)
        } else {
            (SemanticOutcome::Unsupported, None)
        };
    }

    if verb_eq(verb, "elem.add") {
        let a = args.trim();
        if verb_eq(a, "text") || verb_eq(a, "textbox") {
            eng.add_textbox();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "shape") {
            eng.add_shape();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "table") {
            eng.add_table();
            return (SemanticOutcome::Ok, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }

    if verb_eq(verb, "elem.text") {
        let text = unquote(args);
        return if eng.set_selected_text(text) {
            eng.set_status(StatusKind::Info, "Updated element text");
            (SemanticOutcome::Ok, None)
        } else {
            (SemanticOutcome::Unsupported, None)
        };
    }

    if verb_eq(verb, "elem.font") {
        return (handle_font_adjust(eng, args), None);
    }

    if verb_eq(verb, "elem.bold") {
        let a = args.trim();
        let ok = if a.is_empty() || verb_eq(a, "toggle") {
            eng.toggle_selected_bold()
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            eng.set_selected_bold(true)
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            eng.set_selected_bold(false)
        } else {
            return (SemanticOutcome::Unsupported, None);
        };
        return if ok {
            (SemanticOutcome::Ok, None)
        } else {
            (SemanticOutcome::Unsupported, None)
        };
    }

    if verb_eq(verb, "elem.style") {
        return if eng.cycle_selected_style() {
            (SemanticOutcome::Ok, None)
        } else {
            (SemanticOutcome::Unsupported, None)
        };
    }

    if verb_eq(verb, "elem.color") {
        let a = args.trim();
        if let Ok(idx) = a.parse::<usize>() {
            return if eng.apply_swatch(idx) {
                (SemanticOutcome::Ok, None)
            } else {
                (SemanticOutcome::Unsupported, None)
            };
        }
        if let Some(rgb) = parse_hex6(a) {
            return if eng.set_selected_color(rgb) {
                (SemanticOutcome::Ok, None)
            } else {
                (SemanticOutcome::Unsupported, None)
            };
        }
        return (SemanticOutcome::Unsupported, None);
    }

    if verb_eq(verb, "elem.move") {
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

    if verb_eq(verb, "elem.resize") {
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

    if verb_eq(verb, "elem.delete") {
        return if eng.remove_selected_element() {
            (SemanticOutcome::Ok, None)
        } else {
            (SemanticOutcome::Unsupported, None)
        };
    }

    if verb_eq(verb, "present") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            eng.toggle_presenter();
        } else if verb_eq(a, "on") || verb_eq(a, "start") || a == "1" {
            eng.enter_presenter();
        } else if verb_eq(a, "off") || verb_eq(a, "exit") || a == "0" {
            eng.exit_presenter();
        } else if verb_eq(a, "next") {
            if !eng.next_slide() && eng.presenting {
                eng.exit_presenter();
            }
        } else if verb_eq(a, "prev") {
            eng.prev_slide();
        } else {
            return (SemanticOutcome::Unsupported, None);
        }
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "tab") {
        let a = args.trim();
        if verb_eq(a, "element") || verb_eq(a, "elem") {
            eng.inspector_tab = InspectorTab::Element;
            eng.focus = FocusField::None;
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "files") || verb_eq(a, "file") {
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
                eng.pptx_save_path()
            } else {
                String::from(a)
            }
        };
        return (SemanticOutcome::Ok, Some(PendingIo::LoadFile(path)));
    }

    if verb_eq(verb, "file.save") {
        let path = {
            let a = unquote(args);
            if a.is_empty() {
                eng.pptx_save_path()
            } else {
                eng.file_path = String::from(a);
                eng.pptx_save_path()
            }
        };
        return (SemanticOutcome::Ok, Some(PendingIo::SavePptx(path)));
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

    if verb_eq(verb, "help") {
        eng.set_status(
            StatusKind::Info,
            "Cmds: deck.* slide.* theme elem.* present tab undo redo file.* export.pdf schema status",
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
            "{} | Slide {}/{} ({}) | {} elems | Theme: {}",
            eng.deck.title,
            eng.current_slide + 1,
            eng.slide_count(),
            eng.active_slide().layout.name(),
            eng.active_slide().elements.len(),
            eng.deck.theme.name()
        );
        eng.set_status(StatusKind::Info, msg);
        return (SemanticOutcome::Ok, None);
    }

    (SemanticOutcome::Unsupported, None)
}

/// Dispatch a zero-coordinate `OP_SEMANTIC_ACT` against `DeckEngine` covering all 8
/// `SemanticAction` variants (`Invoke`, `SetValue`, `Toggle`, `Select`, `Focus`,
/// `Scroll`, `Adjust`, `Command`).
pub fn handle_semantic_act(
    eng: &mut DeckEngine,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, Option<PendingIo>) {
    // 0. Root Command/Action Controller (NID_APP_CTL = 1) — active in both edit & presenter mode!
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(raw) | SemanticAction::SetValue(raw) => {
                execute_command(eng, raw)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, None),
            _ => (SemanticOutcome::Unsupported, None),
        };
    }

    if eng.presenting {
        return match (node_id, action) {
            (ids::BTN_PRES_PREV, SemanticAction::Invoke | SemanticAction::Select) => {
                eng.prev_slide();
                (SemanticOutcome::Ok, None)
            }
            (ids::BTN_PRES_NEXT, SemanticAction::Invoke | SemanticAction::Select) => {
                if !eng.next_slide() {
                    eng.exit_presenter();
                }
                (SemanticOutcome::Ok, None)
            }
            (ids::BTN_PRES_EXIT, SemanticAction::Invoke | SemanticAction::Select) => {
                eng.exit_presenter();
                (SemanticOutcome::Ok, None)
            }
            (ids::DOC_ACTIVE_SLIDE, SemanticAction::Focus) => (SemanticOutcome::Ok, None),
            (ids::DOC_ACTIVE_SLIDE, SemanticAction::Invoke) => {
                if !eng.next_slide() {
                    eng.exit_presenter();
                }
                (SemanticOutcome::Ok, None)
            }
            (ids::DOC_ACTIVE_SLIDE, SemanticAction::Scroll(arg)) => {
                (handle_scroll_slide(eng, arg), None)
            }
            (ids::DOC_ACTIVE_SLIDE, SemanticAction::Command(raw)) => execute_command(eng, raw),
            (
                ids::BTN_PRES_PREV | ids::BTN_PRES_NEXT | ids::BTN_PRES_EXIT,
                SemanticAction::Focus,
            ) => (SemanticOutcome::Ok, None),
            (ids::INFO_PRES_COUNTER, _) => (SemanticOutcome::Unsupported, None),
            _ => (SemanticOutcome::NotFound, None),
        };
    }

    // Direct textboxes, canvas, scroll areas & sliders
    match node_id {
        ids::INPUT_ELEM_TEXT => {
            if eng.inspector_tab != InspectorTab::Element {
                return (SemanticOutcome::NotFound, None);
            }
            return match action {
                SemanticAction::Focus => {
                    eng.focus = FocusField::ElementText;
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
        ids::INPUT_SPEAKER_NOTES => {
            return match action {
                SemanticAction::Focus => {
                    eng.focus = FocusField::SpeakerNotes;
                    (SemanticOutcome::Ok, None)
                }
                SemanticAction::SetValue(val) => {
                    eng.set_speaker_notes(val);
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
        ids::DOC_ACTIVE_SLIDE => {
            return match action {
                SemanticAction::Focus => {
                    eng.focus = FocusField::None;
                    (SemanticOutcome::Ok, None)
                }
                SemanticAction::Scroll(arg) => (handle_scroll_slide(eng, arg), None),
                SemanticAction::Command(raw) => execute_command(eng, raw),
                _ => (SemanticOutcome::Unsupported, None),
            };
        }
        ids::LIST_SLIDES => {
            return match action {
                SemanticAction::Scroll(arg) => (handle_scroll_filmstrip(eng, arg), None),
                SemanticAction::Focus => (SemanticOutcome::Ok, None),
                _ => (SemanticOutcome::Unsupported, None),
            };
        }
        ids::LIST_ELEMENTS => {
            if eng.inspector_tab != InspectorTab::Element {
                return (SemanticOutcome::NotFound, None);
            }
            return match action {
                SemanticAction::Scroll(arg) => (handle_scroll_elements(eng, arg), None),
                SemanticAction::Focus => (SemanticOutcome::Ok, None),
                _ => (SemanticOutcome::Unsupported, None),
            };
        }
        ids::SLIDER_FONT_SIZE => {
            if eng.inspector_tab != InspectorTab::Element {
                return (SemanticOutcome::NotFound, None);
            }
            return match action {
                SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                    (handle_font_adjust(eng, arg), None)
                }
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

    // Slide filmstrip items (40..44)
    if (ids::SLIDE_ITEM_BASE..ids::SLIDE_ITEM_BASE + THUMB_VISIBLE as u32).contains(&node_id) {
        let vis = (node_id - ids::SLIDE_ITEM_BASE) as usize;
        if eng.film_scroll + vis >= eng.slide_count() {
            return (SemanticOutcome::NotFound, None);
        }
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                eng.select_slide(eng.film_scroll + vis);
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        };
    }

    // Element list items (62..65)
    if (ids::ELEM_ITEM_BASE..ids::ELEM_ITEM_BASE + ELEM_VISIBLE as u32).contains(&node_id) {
        if eng.inspector_tab != InspectorTab::Element {
            return (SemanticOutcome::NotFound, None);
        }
        let vis = (node_id - ids::ELEM_ITEM_BASE) as usize;
        if eng.elem_scroll + vis >= eng.active_slide().elements.len() {
            return (SemanticOutcome::NotFound, None);
        }
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                eng.select_element(eng.elem_scroll + vis);
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        };
    }

    // Color swatches (71..76)
    if (ids::SWATCH_BASE..ids::SWATCH_BASE + 6).contains(&node_id) {
        if eng.inspector_tab != InspectorTab::Element {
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

    // File list items (90..97)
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
                (SemanticOutcome::Ok, Some(PendingIo::LoadFile(path)))
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, None),
            _ => (SemanticOutcome::Unsupported, None),
        };
    }

    // Bold checkbox
    if node_id == ids::CHK_BOLD {
        if eng.inspector_tab != InspectorTab::Element {
            return (SemanticOutcome::NotFound, None);
        }
        return match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                eng.toggle_selected_bold();
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, None),
            _ => (SemanticOutcome::Unsupported, None),
        };
    }

    // Font dec/inc also accept Adjust
    if (node_id == ids::BTN_FONT_DEC || node_id == ids::BTN_FONT_INC)
        && eng.inspector_tab == InspectorTab::Element
    {
        if let SemanticAction::Adjust(arg) = action {
            return (handle_font_adjust(eng, arg), None);
        }
    }

    // Buttons & Tabs mapped cleanly to HitTarget
    let mapped = match node_id {
        ids::BTN_NEW => Some(HitTarget::BtnNew),
        ids::BTN_OPEN => Some(HitTarget::BtnOpen),
        ids::BTN_SAVE => Some(HitTarget::BtnSave),
        ids::BTN_PDF => Some(HitTarget::BtnPdf),
        ids::BTN_PRESENT => Some(HitTarget::BtnPresent),
        ids::BTN_ADD_SLIDE => Some(HitTarget::BtnAddSlide),
        ids::BTN_DUP_SLIDE => Some(HitTarget::BtnDupSlide),
        ids::BTN_DEL_SLIDE => Some(HitTarget::BtnDelSlide),
        ids::BTN_THEME => Some(HitTarget::BtnTheme),
        ids::BTN_LAYOUT => Some(HitTarget::BtnLayout),
        ids::BTN_ADD_TEXT => Some(HitTarget::BtnAddText),
        ids::BTN_ADD_SHAPE => Some(HitTarget::BtnAddShape),
        ids::BTN_ADD_TABLE => Some(HitTarget::BtnAddTable),
        ids::BTN_UNDO => Some(HitTarget::BtnUndo),
        ids::BTN_REDO => Some(HitTarget::BtnRedo),
        ids::BTN_SLIDE_UP => Some(HitTarget::BtnSlideUp),
        ids::BTN_SLIDE_DOWN => Some(HitTarget::BtnSlideDown),
        ids::BTN_FILM_PREV => Some(HitTarget::BtnFilmPrev),
        ids::BTN_FILM_NEXT => Some(HitTarget::BtnFilmNext),
        ids::TAB_ELEMENT => Some(HitTarget::TabElement),
        ids::TAB_FILES => Some(HitTarget::TabFiles),
        ids::BTN_FONT_DEC if eng.inspector_tab == InspectorTab::Element => {
            Some(HitTarget::BtnFontDec)
        }
        ids::BTN_FONT_INC if eng.inspector_tab == InspectorTab::Element => {
            Some(HitTarget::BtnFontInc)
        }
        ids::BTN_CYCLE_STYLE if eng.inspector_tab == InspectorTab::Element => {
            Some(HitTarget::BtnCycleStyle)
        }
        ids::BTN_MOVE_L if eng.inspector_tab == InspectorTab::Element => Some(HitTarget::BtnMoveL),
        ids::BTN_MOVE_U if eng.inspector_tab == InspectorTab::Element => Some(HitTarget::BtnMoveU),
        ids::BTN_MOVE_D if eng.inspector_tab == InspectorTab::Element => Some(HitTarget::BtnMoveD),
        ids::BTN_MOVE_R if eng.inspector_tab == InspectorTab::Element => Some(HitTarget::BtnMoveR),
        ids::BTN_W_DEC if eng.inspector_tab == InspectorTab::Element => Some(HitTarget::BtnWDec),
        ids::BTN_W_INC if eng.inspector_tab == InspectorTab::Element => Some(HitTarget::BtnWInc),
        ids::BTN_H_DEC if eng.inspector_tab == InspectorTab::Element => Some(HitTarget::BtnHDec),
        ids::BTN_H_INC if eng.inspector_tab == InspectorTab::Element => Some(HitTarget::BtnHInc),
        ids::BTN_REMOVE_ELEM if eng.inspector_tab == InspectorTab::Element => {
            Some(HitTarget::BtnRemoveElem)
        }
        ids::BTN_FILES_SAVE if eng.inspector_tab == InspectorTab::Files => {
            Some(HitTarget::BtnFilesSave)
        }
        ids::BTN_FILES_PDF if eng.inspector_tab == InspectorTab::Files => {
            Some(HitTarget::BtnFilesPdf)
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
