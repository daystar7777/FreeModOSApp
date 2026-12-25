//! Cross-target OS-Native Semantic UI tree builder & `OP_SEMANTIC_ACT` dispatcher
//! for DeckStudio Pro (`<= 96` bounded nodes, verified with `tree.assert_valid(WIN_W, WIN_H)`).
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};

use crate::engine::{
    DeckEngine, FocusField, HitTarget, InspectorTab, PendingIo, ELEM_VISIBLE, FILES_VISIBLE,
    THUMB_VISIBLE,
};

pub mod ids {
    // Toolbar buttons (10..24)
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

    // Right inspector Files tab (86..97)
    pub const INPUT_FILE_PATH: u32 = 86;
    pub const BTN_FILES_SAVE: u32 = 87;
    pub const BTN_FILES_PDF: u32 = 88;
    pub const BTN_FILES_REFRESH: u32 = 89;
    pub const FILE_ITEM_BASE: u32 = 90; // 90..97

    // Status bar (99)
    pub const INFO_STATUS: u32 = 99;

    // Presenter mode controls (100..103)
    pub const BTN_PRES_PREV: u32 = 100;
    pub const BTN_PRES_NEXT: u32 = 101;
    pub const BTN_PRES_EXIT: u32 = 102;
    pub const INFO_PRES_COUNTER: u32 = 103;
}

/// Build the bounded semantic tree matching exact painted window rectangles.
pub fn build_semantic_tree(eng: &DeckEngine) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let lay = eng.layout();
    let slide = eng.active_slide();
    let total_slides = eng.slide_count();

    if eng.presenting {
        let doc_label = format!(
            "Presentation Slide {} of {}: {}",
            eng.current_slide + 1,
            total_slides,
            slide.title_text()
        );
        tree.document(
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

    // --- Left Filmstrip ---
    let slides_val = format!("{total_slides} slides");
    tree.list(ids::LIST_SLIDES, lay.filmstrip_hdr, "Slides Filmstrip", &slides_val);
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
            tree.list_item(
                ids::SLIDE_ITEM_BASE + vis as u32,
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

    // --- Center Stage & Speaker Notes ---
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
    tree.document(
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
            for vis in 0..ELEM_VISIBLE {
                let abs = eng.elem_scroll + vis;
                if let Some(el) = slide.elements.get(abs) {
                    let pos = format!("({},{}) {}x{}", el.x, el.y, el.w, el.h);
                    tree.list_item(
                        ids::ELEM_ITEM_BASE + vis as u32,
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

    // --- Status Bar ---
    tree.label_val(ids::INFO_STATUS, lay.status_bar, "Status", &eng.status_msg);
    tree
}

/// Dispatch a zero-coordinate `OP_SEMANTIC_ACT` against `DeckEngine`.
pub fn handle_semantic_act(
    eng: &mut DeckEngine,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, Option<PendingIo>) {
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
            _ => (SemanticOutcome::NotFound, None),
        };
    }

    // Direct textboxes supporting SetValue & Focus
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
                    eng.file_path = alloc::string::String::from(val);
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
                _ => (SemanticOutcome::Unsupported, None),
            };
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
            _ => (SemanticOutcome::Unsupported, None),
        };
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
        ids::BTN_FONT_DEC if eng.inspector_tab == InspectorTab::Element => Some(HitTarget::BtnFontDec),
        ids::BTN_FONT_INC if eng.inspector_tab == InspectorTab::Element => Some(HitTarget::BtnFontInc),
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
            SemanticAction::SetValue(_) => (SemanticOutcome::Unsupported, None),
        }
    } else {
        (SemanticOutcome::NotFound, None)
    }
}
