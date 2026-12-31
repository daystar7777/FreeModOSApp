//! CardDeck FSRS — Native FreeModOS `uitk` spaced-repetition flashcard trainer.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

mod engine;
mod layout;
mod semantic;
#[cfg(target_os = "none")]
mod storage;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
    use gui_core::Font8x16;
    use uitk::{key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, MOD_SHIFT,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
        VK_DELETE, VK_DOWN, VK_ESCAPE, VK_NEXT, VK_PRIOR, VK_RETURN, VK_SPACE, VK_TAB, VK_UP,
        WS_VISIBLE,
    };

    use crate::engine::{format_count, now_ms, AppState, FocusField, Rating};
    use crate::layout::{hit_test, Hit, Tab, BROWSE_VISIBLE_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y};
    use crate::semantic::{
        self, build_semantic_tree, handle_semantic_act_with_effect, SemanticEffect, NID_APP_CTL,
    };
    use crate::storage::{
        clipboard_get_text, clipboard_set_text, read_text_file, write_text_file, STATE_PATH,
    };
    use crate::ui::{self, PointerState};

    struct CardDeckApp {
        state: AppState,
        pointer: PointerState,
        drag: Option<(i32, i32)>,
        font: Font8x16<'static>,
        semantic_hash: u64,
        last_win_pos: (i32, i32),
    }

    impl CardDeckApp {
        fn new() -> Self {
            let state = match read_text_file(STATE_PATH) {
                Ok(raw) => match AppState::deserialize_state(&raw) {
                    Some(mut restored) => {
                        restored.sem_log.log_file(
                            now_ms(),
                            LogActor::App,
                            "state.load",
                            STATE_PATH,
                            &format!("{} decks", restored.decks.len()),
                        );
                        restored
                    }
                    None => {
                        let mut st = AppState::new_default();
                        st.sem_log.log_error(
                            now_ms(),
                            0,
                            "state.load",
                            STATE_PATH,
                            "corrupt state file",
                        );
                        st
                    }
                },
                Err(_) => AppState::new_default(),
            };
            Self {
                state,
                pointer: PointerState::default(),
                drag: None,
                font: Font8x16::embedded(),
                semantic_hash: 0,
                last_win_pos: (i32::MIN, i32::MIN),
            }
        }

        fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
            self.state.sem_log.record(
                now_ms(),
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::Human,
                false,
                true,
                "app.exit",
                "carddeck",
                reason,
            );
            let _ = self.state.sem_log.flush_to_os(client, wid);
        }

        fn persist_if_dirty(&mut self) {
            if !self.state.dirty {
                return;
            }
            let data = self.state.serialize_state();
            if write_text_file(STATE_PATH, &data).is_ok() {
                self.state.dirty = false;
                self.state.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "state.save",
                    STATE_PATH,
                    &format!("{} B", data.len()),
                );
            } else {
                self.state.sem_log.log_error(
                    now_ms(),
                    semantic::NODE_BTN_CSV_SAVE,
                    "state.save",
                    STATE_PATH,
                    "write failed",
                );
            }
        }

        fn persist_explicit(&mut self) {
            let data = self.state.serialize_state();
            match write_text_file(STATE_PATH, &data) {
                Ok(()) => {
                    self.state.dirty = false;
                    self.state.status_msg = format!(
                        "Saved {} across {} to {}",
                        format_count(self.state.total_cards_all_decks(), "card", "cards"),
                        format_count(self.state.decks.len(), "deck", "decks"),
                        STATE_PATH
                    );
                    self.state.sem_log.log_file(
                        now_ms(),
                        LogActor::Human,
                        "state.save",
                        STATE_PATH,
                        &format!("{} B", data.len()),
                    );
                }
                Err(_) => {
                    self.state.status_msg =
                        format!("Could not write {} (progress kept in memory)", STATE_PATH);
                    self.state.sem_log.log_error(
                        now_ms(),
                        semantic::NODE_BTN_CSV_SAVE,
                        "state.save",
                        STATE_PATH,
                        "write failed",
                    );
                }
            }
        }

        fn csv_export_file(&mut self) {
            let csv = self.state.export_active_deck_csv();
            let path: alloc::string::String = self.state.csv_path.trim().into();
            if path.is_empty() {
                self.state.status_msg = "Enter a CSV destination path first".into();
                self.state.sem_log.log_error(
                    now_ms(),
                    semantic::NODE_BTN_CSV_EXPORT,
                    "csv.export",
                    "empty",
                    "empty CSV path",
                );
            } else {
                match write_text_file(&path, &csv) {
                    Ok(()) => {
                        let n = self.state.active_deck().map(|d| d.cards.len()).unwrap_or(0);
                        self.state.status_msg = format!(
                            "Exported {} to {}",
                            format_count(n, "card", "cards"),
                            path
                        );
                        self.state.sem_log.log_file(
                            now_ms(),
                            LogActor::App,
                            "csv.export",
                            &path,
                            &format!("{n} cards"),
                        );
                    }
                    Err(_) => {
                        self.state.status_msg =
                            format!("Export failed for {} (check directory)", path);
                        self.state.sem_log.log_error(
                            now_ms(),
                            semantic::NODE_BTN_CSV_EXPORT,
                            "csv.export",
                            &path,
                            "write failed",
                        );
                    }
                }
            }
        }

        fn csv_import_file(&mut self) {
            let p: alloc::string::String = self.state.csv_path.trim().into();
            match read_text_file(&p) {
                Ok(txt) => {
                    let n = self.state.import_csv_into_active_deck(&txt);
                    self.state.sem_log.log_file(
                        now_ms(),
                        LogActor::App,
                        "csv.import",
                        &p,
                        &format!("{n} cards"),
                    );
                    if n > 0 {
                        self.persist_if_dirty();
                    }
                }
                Err(_) => {
                    self.state.status_msg =
                        format!("Could not open {} — try Export first or Load Demo CSV", p);
                    self.state.sem_log.log_error(
                        now_ms(),
                        semantic::NODE_BTN_CSV_IMPORT,
                        "csv.import",
                        &p,
                        "open failed",
                    );
                }
            }
        }

        fn csv_copy_clip(&mut self) {
            let csv = self.state.export_active_deck_csv();
            if clipboard_set_text(&csv) {
                self.state.status_msg = "Copied active deck CSV to clipboard".into();
                self.state.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "csv.copy",
                    "clipboard",
                    &format!("{} B", csv.len()),
                );
            } else {
                self.state.status_msg = "Clipboard unavailable".into();
                self.state.sem_log.log_error(
                    now_ms(),
                    semantic::NODE_BTN_CSV_COPY,
                    "csv.copy",
                    "clipboard",
                    "unavailable",
                );
            }
        }

        fn csv_paste_clip(&mut self) {
            if let Some(txt) = clipboard_get_text() {
                let n = self.state.import_csv_into_active_deck(&txt);
                self.state.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "csv.paste",
                    "clipboard",
                    &format!("{n} cards"),
                );
                if n > 0 {
                    self.persist_if_dirty();
                }
            } else {
                self.state.status_msg = "Clipboard is empty".into();
                self.state.sem_log.log_error(
                    now_ms(),
                    semantic::NODE_BTN_CSV_PASTE,
                    "csv.paste",
                    "clipboard",
                    "empty",
                );
            }
        }

        fn apply_semantic_effect(&mut self, eff: SemanticEffect) {
            match eff {
                SemanticEffect::None => {}
                SemanticEffect::PersistIfDirty => self.persist_if_dirty(),
                SemanticEffect::PersistExplicit => self.persist_explicit(),
                SemanticEffect::CsvExportFile => self.csv_export_file(),
                SemanticEffect::CsvImportFile => self.csv_import_file(),
                SemanticEffect::CsvCopyClip => self.csv_copy_clip(),
                SemanticEffect::CsvPasteClip => self.csv_paste_clip(),
            }
        }

        fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            let tree = build_semantic_tree(&self.state);
            let _ = tree.commit_if_changed(client, win, &mut self.semantic_hash);
            self.last_win_pos = (win.x, win.y);
        }

        fn handle_hit(&mut self, hit: Hit) {
            let ts = now_ms();
            match hit {
                Hit::Tab(t) => {
                    self.state.set_tab(t);
                    self.state
                        .sem_log
                        .log_human(ts, NID_APP_CTL, "tab", t.label(), "click");
                }
                Hit::Undo => {
                    self.state.undo_last_review();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_UNDO,
                        "undo",
                        "review",
                        &self.state.status_msg.clone(),
                    );
                    self.persist_if_dirty();
                }
                Hit::QuickAddCard => {
                    self.state.start_add_card();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_QUICK_ADD,
                        "card.add_start",
                        "editor",
                        "click",
                    );
                }
                Hit::NewDeckToggle => {
                    self.state.toggle_adding_deck();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_NEW_DECK_TOGGLE,
                        "deck.new_toggle",
                        "sidebar",
                        if self.state.adding_deck { "open" } else { "close" },
                    );
                }
                Hit::NewDeckInput => {
                    self.state.focus = FocusField::NewDeckName;
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_INPUT_NEW_DECK,
                        "focus",
                        "New Deck Name",
                        "edit",
                    );
                }
                Hit::NewDeckConfirm => {
                    if self.state.create_new_deck() {
                        let dname = self
                            .state
                            .active_deck()
                            .map(|d| d.name.clone())
                            .unwrap_or_default();
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_BTN_NEW_DECK_CONFIRM,
                            "deck.new",
                            &dname,
                            "created",
                        );
                        self.persist_if_dirty();
                    }
                }
                Hit::DeckRow(idx) => {
                    self.state.focus = FocusField::None;
                    self.state.select_deck(idx);
                    let dname = self
                        .state
                        .active_deck()
                        .map(|d| d.name.clone())
                        .unwrap_or_default();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_DECK_LIST,
                        "deck.select",
                        &dname,
                        &format!("idx={idx}"),
                    );
                }
                Hit::CardSurface | Hit::ShowAnswer => {
                    self.state.focus = FocusField::None;
                    self.state.flip_card();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_SHOW_ANSWER,
                        "study.flip",
                        "card",
                        if self.state.showing_answer { "answer" } else { "question" },
                    );
                }
                Hit::ToggleHint => {
                    self.state.toggle_hint();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_HINT,
                        "study.hint",
                        "card",
                        if self.state.showing_hint { "on" } else { "off" },
                    );
                }
                Hit::SkipCard => {
                    self.state.skip_current_card();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_SKIP,
                        "study.skip",
                        "queue",
                        "click",
                    );
                }
                Hit::Rate(r) => {
                    if let Some(rating) = Rating::from_u8(r) {
                        if self.state.rate_current(rating) {
                            let st = self.state.status_msg.clone();
                            self.state.sem_log.log_human(
                                ts,
                                semantic::NODE_BTN_RATE_AGAIN + (r.saturating_sub(1) as u32),
                                "study.rate",
                                rating.label(),
                                &st,
                            );
                            self.persist_if_dirty();
                        }
                    }
                }
                Hit::AdvanceDay => {
                    self.state.advance_day();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_ADVANCE_DAY,
                        "day.advance",
                        "clock",
                        &format!("day={}", self.state.current_day),
                    );
                    self.persist_if_dirty();
                }
                Hit::CramDeck => {
                    self.state.cram_active_deck();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_CRAM_DECK,
                        "deck.cram",
                        "deck",
                        &self.state.status_msg.clone(),
                    );
                    self.persist_if_dirty();
                }
                Hit::ResetDeck => {
                    self.state.reset_active_deck();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_RESET_DECK,
                        "deck.reset",
                        "deck",
                        &self.state.status_msg.clone(),
                    );
                    self.persist_if_dirty();
                }
                Hit::SearchInput => {
                    self.state.focus = FocusField::BrowseSearch;
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_INPUT_BROWSE_SEARCH,
                        "focus",
                        "Search Cards",
                        "edit",
                    );
                }
                Hit::BrowseAddBtn => {
                    self.state.start_add_card();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_BROWSE_ADD,
                        "card.add_start",
                        "browse",
                        "click",
                    );
                }
                Hit::BrowseEditBtn => {
                    self.state.start_edit_selected_card();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_BROWSE_EDIT,
                        "card.edit_start",
                        "browse",
                        "click",
                    );
                }
                Hit::BrowseResetBtn => {
                    if self.state.reset_selected_browse_card() {
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_BTN_BROWSE_RESET,
                            "card.reset",
                            "browse",
                            "click",
                        );
                        self.persist_if_dirty();
                    }
                }
                Hit::BrowseDeleteBtn => {
                    if self.state.delete_selected_browse_card() {
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_BTN_BROWSE_DELETE,
                            "card.delete",
                            "browse",
                            "click",
                        );
                        self.persist_if_dirty();
                    }
                }
                Hit::BrowseRow(idx) => {
                    self.state.browse_selected = idx;
                    self.state.focus = FocusField::None;
                    self.state.editor.active = false;
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_BROWSE_LIST,
                        "browse.select",
                        "card",
                        &format!("row={idx}"),
                    );
                }
                Hit::EditorFrontInput => {
                    self.state.focus = FocusField::EditorFront;
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_INPUT_EDITOR_FRONT,
                        "focus",
                        "Card Front",
                        "edit",
                    );
                }
                Hit::EditorBackInput => {
                    self.state.focus = FocusField::EditorBack;
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_INPUT_EDITOR_BACK,
                        "focus",
                        "Card Back",
                        "edit",
                    );
                }
                Hit::EditorHintInput => {
                    self.state.focus = FocusField::EditorHint;
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_INPUT_EDITOR_HINT,
                        "focus",
                        "Card Hint",
                        "edit",
                    );
                }
                Hit::EditorSave => {
                    if self.state.save_editor_card() {
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_BTN_EDITOR_SAVE,
                            "card.save",
                            "editor",
                            &self.state.status_msg.clone(),
                        );
                        self.persist_if_dirty();
                    }
                }
                Hit::EditorCancel => {
                    self.state.editor.active = false;
                    self.state.focus = FocusField::None;
                    self.state.status_msg = "Cancelled card editing".into();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_EDITOR_CANCEL,
                        "card.cancel",
                        "editor",
                        "click",
                    );
                }
                Hit::RetentionOption(pct) => {
                    self.state.set_retention_pct(pct);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_SLIDER_RETENTION,
                        "retention",
                        "fsrs",
                        &format!("{pct}%"),
                    );
                    self.persist_if_dirty();
                }
                Hit::CsvPathInput => {
                    self.state.focus = FocusField::CsvPath;
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_INPUT_CSV_PATH,
                        "focus",
                        "CSV File Path",
                        "edit",
                    );
                }
                Hit::CsvExportFile => {
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_CSV_EXPORT,
                        "csv.export",
                        "csv",
                        "click",
                    );
                    self.csv_export_file();
                }
                Hit::CsvImportFile => {
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_CSV_IMPORT,
                        "csv.import",
                        "csv",
                        "click",
                    );
                    self.csv_import_file();
                }
                Hit::CsvLoadDemo => {
                    let n = self.state.import_demo_csv();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_CSV_DEMO,
                        "csv.demo",
                        "demo",
                        &format!("{n} cards"),
                    );
                    if n > 0 {
                        self.persist_if_dirty();
                    }
                }
                Hit::CsvSaveState => {
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_CSV_SAVE,
                        "save",
                        "state",
                        "click",
                    );
                    self.persist_explicit();
                }
                Hit::CsvCopyClip => {
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_CSV_COPY,
                        "csv.copy",
                        "clipboard",
                        "click",
                    );
                    self.csv_copy_clip();
                }
                Hit::CsvPasteClip => {
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_CSV_PASTE,
                        "csv.paste",
                        "clipboard",
                        "click",
                    );
                    self.csv_paste_clip();
                }
            }
        }

        fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
            // Alt+1..4 switches tabs anywhere
            if mods & MOD_ALT != 0 {
                let next = match vk {
                    0x31 => Some(Tab::Study),
                    0x32 => Some(Tab::Browse),
                    0x33 => Some(Tab::Stats),
                    0x34 => Some(Tab::Csv),
                    _ => None,
                };
                if let Some(t) = next {
                    self.state.set_tab(t);
                    return true;
                }
            }

            // Ctrl shortcuts
            if mods & MOD_CTRL != 0 {
                if vk == 0x46 {
                    // Ctrl+F: switch to Browse and focus search filter
                    self.state.tab = Tab::Browse;
                    self.state.editor.active = false;
                    self.state.focus = FocusField::BrowseSearch;
                    self.state.status_msg = "Search cards · Type to filter, Esc to clear".into();
                    return true;
                }
                if vk == 0x4E {
                    // Ctrl+N: start adding a new card
                    self.state.start_add_card();
                    return true;
                }
                if vk == 0x5A && self.state.focus == FocusField::None {
                    let ok = self.state.undo_last_review();
                    self.persist_if_dirty();
                    return ok;
                }
                if vk == 0x53 {
                    // Ctrl+S: save active card editor (if valid) and persist state immediately
                    if self.state.editor.active
                        && !self.state.editor.front.trim().is_empty()
                        && !self.state.editor.back.trim().is_empty()
                    {
                        self.state.save_editor_card();
                    }
                    self.persist_explicit();
                    return true;
                }
                if vk == 0x56 && self.state.focus != FocusField::None {
                    // Ctrl+V paste into focused text input
                    if let Some(clip) = clipboard_get_text() {
                        let mut changed = false;
                        for ch in clip.chars() {
                            if ch == '\r' || ch == '\n' {
                                break;
                            }
                            if !ch.is_control() {
                                changed |= self.state.type_char(ch);
                            }
                        }
                        return changed;
                    }
                }
                return false;
            }

            // Focused text field editing
            if self.state.focus != FocusField::None {
                match vk {
                    VK_ESCAPE => {
                        match self.state.focus {
                            FocusField::EditorFront
                            | FocusField::EditorBack
                            | FocusField::EditorHint => {
                                self.state.editor.active = false;
                                self.state.status_msg = "Cancelled card editing".into();
                            }
                            FocusField::NewDeckName => {
                                self.state.adding_deck = false;
                                self.state.clamp_deck_scroll();
                                self.state.status_msg = "Cancelled new deck".into();
                            }
                            FocusField::BrowseSearch => {
                                if !self.state.clear_search() {
                                    self.state.status_msg = "Closed search input".into();
                                }
                            }
                            FocusField::CsvPath => {
                                self.state.status_msg = "Unfocused CSV path".into();
                            }
                            FocusField::None => {}
                        }
                        self.state.focus = FocusField::None;
                        return true;
                    }
                    VK_BACK => return self.state.backspace_char(),
                    VK_TAB => {
                        let shift = mods & MOD_SHIFT != 0;
                        self.state.focus = match self.state.focus {
                            FocusField::EditorFront => {
                                if shift {
                                    FocusField::EditorHint
                                } else {
                                    FocusField::EditorBack
                                }
                            }
                            FocusField::EditorBack => {
                                if shift {
                                    FocusField::EditorFront
                                } else {
                                    FocusField::EditorHint
                                }
                            }
                            FocusField::EditorHint => {
                                if shift {
                                    FocusField::EditorBack
                                } else {
                                    FocusField::EditorFront
                                }
                            }
                            _ => FocusField::None,
                        };
                        return true;
                    }
                    VK_RETURN => {
                        match self.state.focus {
                            FocusField::NewDeckName => {
                                if self.state.create_new_deck() {
                                    self.persist_if_dirty();
                                }
                            }
                            FocusField::EditorFront => {
                                self.state.focus = FocusField::EditorBack;
                            }
                            FocusField::EditorBack | FocusField::EditorHint => {
                                if self.state.save_editor_card() {
                                    self.persist_if_dirty();
                                }
                            }
                            FocusField::BrowseSearch | FocusField::CsvPath => {
                                self.state.focus = FocusField::None;
                            }
                            FocusField::None => {}
                        }
                        return true;
                    }
                    _ => {
                        let ch = key_char(vk, mods, input)
                            .or_else(|| vk_to_ascii(vk, mods).map(|b| b as char))
                            .filter(|c| !c.is_control());
                        if let Some(c) = ch {
                            return self.state.type_char(c);
                        }
                        return false;
                    }
                }
            }

            // Global shortcuts (when no text input is focused)
            match vk {
                VK_ESCAPE => {
                    if self.state.editor.active {
                        self.state.editor.active = false;
                        self.state.status_msg = "Cancelled card editing".into();
                        return true;
                    }
                    if self.state.adding_deck {
                        self.state.adding_deck = false;
                        self.state.clamp_deck_scroll();
                        self.state.status_msg = "Cancelled new deck".into();
                        return true;
                    }
                    if self.state.tab == Tab::Browse && self.state.clear_search() {
                        return true;
                    }
                    if self.state.tab == Tab::Study && self.state.showing_hint {
                        self.state.showing_hint = false;
                        self.state.status_msg = "Hint hidden".into();
                        return true;
                    }
                    return false;
                }
                VK_TAB => {
                    let next = if mods & MOD_SHIFT != 0 {
                        self.state.tab.prev()
                    } else {
                        self.state.tab.next()
                    };
                    self.state.set_tab(next);
                    return true;
                }
                VK_UP => {
                    if self.state.tab == Tab::Browse {
                        if self.state.browse_selected > 0 {
                            self.state.browse_selected -= 1;
                            let total = self.state.filtered_card_indices().len();
                            self.state.clamp_browse_scroll(total);
                            return true;
                        }
                    } else if self.state.selected_deck > 0 {
                        self.state.select_deck(self.state.selected_deck - 1);
                        return true;
                    }
                    return false;
                }
                VK_DOWN => {
                    if self.state.tab == Tab::Browse {
                        let total = self.state.filtered_card_indices().len();
                        if self.state.browse_selected + 1 < total {
                            self.state.browse_selected += 1;
                            self.state.clamp_browse_scroll(total);
                            return true;
                        }
                    } else if self.state.selected_deck + 1 < self.state.decks.len() {
                        self.state.select_deck(self.state.selected_deck + 1);
                        return true;
                    }
                    return false;
                }
                VK_PRIOR if self.state.tab == Tab::Browse => {
                    if self.state.browse_selected > 0 {
                        self.state.browse_selected =
                            self.state.browse_selected.saturating_sub(BROWSE_VISIBLE_ROWS);
                        let total = self.state.filtered_card_indices().len();
                        self.state.clamp_browse_scroll(total);
                        return true;
                    }
                    return false;
                }
                VK_NEXT if self.state.tab == Tab::Browse => {
                    let total = self.state.filtered_card_indices().len();
                    if total > 0 && self.state.browse_selected + 1 < total {
                        self.state.browse_selected =
                            (self.state.browse_selected + BROWSE_VISIBLE_ROWS).min(total - 1);
                        self.state.clamp_browse_scroll(total);
                        return true;
                    }
                    return false;
                }
                VK_SPACE | VK_RETURN if self.state.tab == Tab::Study => {
                    if self.state.current_study_card_index().is_some() {
                        self.state.flip_card();
                        return true;
                    }
                    return false;
                }
                VK_RETURN if self.state.tab == Tab::Browse => {
                    self.state.start_edit_selected_card();
                    return true;
                }
                VK_DELETE if self.state.tab == Tab::Browse => {
                    if self.state.delete_selected_browse_card() {
                        self.persist_if_dirty();
                        return true;
                    }
                    return false;
                }
                _ => {}
            }

            if let Some(ch) = vk_to_ascii(vk, mods) {
                let ts = now_ms();
                match ch {
                    b'1' | b'2' | b'3' | b'4'
                        if self.state.tab == Tab::Study && self.state.showing_answer =>
                    {
                        if let Some(r) = Rating::from_u8(ch - b'0') {
                            if self.state.rate_current(r) {
                                let st = self.state.status_msg.clone();
                                self.state.sem_log.log_human(
                                    ts,
                                    semantic::NODE_BTN_RATE_AGAIN + ((ch - b'1') as u32),
                                    "study.rate",
                                    r.label(),
                                    &st,
                                );
                                self.persist_if_dirty();
                                return true;
                            }
                        }
                    }
                    b'h' | b'H' if self.state.tab == Tab::Study => {
                        self.state.toggle_hint();
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_BTN_HINT,
                            "shortcut",
                            "H",
                            "toggle hint",
                        );
                        return true;
                    }
                    b's' | b'S' if self.state.tab == Tab::Study => {
                        self.state.skip_current_card();
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_BTN_SKIP,
                            "shortcut",
                            "S",
                            "skip card",
                        );
                        return true;
                    }
                    b'z' | b'Z' => {
                        let ok = self.state.undo_last_review();
                        if ok {
                            self.state.sem_log.log_human(
                                ts,
                                semantic::NODE_BTN_UNDO,
                                "shortcut",
                                "Z",
                                "undo review",
                            );
                        }
                        self.persist_if_dirty();
                        return ok;
                    }
                    b'n' | b'N' => {
                        self.state.start_add_card();
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_BTN_QUICK_ADD,
                            "shortcut",
                            "N",
                            "add card",
                        );
                        return true;
                    }
                    b'+' | b'=' if self.state.tab == Tab::Stats => {
                        self.state.advance_day();
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_BTN_STATS_ADVANCE_DAY,
                            "shortcut",
                            "+",
                            &format!("day={}", self.state.current_day),
                        );
                        self.persist_if_dirty();
                        return true;
                    }
                    _ => {}
                }
            }
            false
        }

        fn handle_wheel(&mut self, x: i32, delta: i32) -> bool {
            let ts = now_ms();
            if x < crate::layout::SIDEBAR_RIGHT {
                let max_vis = if self.state.adding_deck { 4 } else { 5 };
                let max_scroll = self.state.decks.len().saturating_sub(max_vis);
                let old = self.state.deck_scroll;
                if delta > 0 {
                    self.state.deck_scroll = self.state.deck_scroll.saturating_sub(1);
                } else if delta < 0 {
                    self.state.deck_scroll = (self.state.deck_scroll + 1).min(max_scroll);
                }
                if self.state.deck_scroll != old {
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_DECK_LIST,
                        "wheel.scroll",
                        "decks",
                        &format!("pos={}", self.state.deck_scroll),
                    );
                    return true;
                }
                return false;
            }
            if self.state.tab == Tab::Browse {
                let total = self.state.filtered_card_indices().len();
                let max_scroll = total.saturating_sub(BROWSE_VISIBLE_ROWS);
                let old = self.state.browse_scroll;
                if delta > 0 {
                    self.state.browse_scroll = self.state.browse_scroll.saturating_sub(1);
                } else if delta < 0 {
                    self.state.browse_scroll = (self.state.browse_scroll + 1).min(max_scroll);
                }
                if self.state.browse_scroll != old {
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_BROWSE_LIST,
                        "wheel.scroll",
                        "browse",
                        &format!("pos={}", self.state.browse_scroll),
                    );
                    return true;
                }
                return false;
            }
            false
        }

        fn draw(&self, client: &mut GuiClient, win: &mut ShmWindow) {
            {
                let mut surf = client.surface_mut(win);
                ui::paint(&mut surf, &self.font, win.active, &self.state, self.pointer);
            }
            let _ = client.commit_full(win);
        }
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
        else {
            return 1;
        };

        let start_ns = userlib::syscall::clock_ns();
        let mut app = CardDeckApp::new();
        // Yield briefly (~2.0s) before mapping the window so rapid launch completes
        // cleanly after terminal command echo and receives initial desktop theme events.
        if start_ns > 0 {
            let target_ns = start_ns.saturating_add(2_000_000_000);
            for _ in 0..80 {
                let now = userlib::syscall::clock_ns();
                if now >= target_ns {
                    break;
                }
                let rem = (target_ns - now).min(100_000_000);
                if client.wait_next(&[], rem).is_err() {
                    break;
                }
                for ev in client.drain_events() {
                    if matches!(ev, UiEvent::Disconnected) {
                        return 0;
                    }
                }
            }
        }

        let Ok(mut win) = client.create_window(
            WIN_X,
            WIN_Y,
            WIN_W,
            WIN_H,
            WS_VISIBLE,
            0,
            "CardDeck FSRS",
        ) else {
            return 2;
        };

        app.draw(&mut client, &mut win);
        app.publish_semantic(&mut client, &win);
        let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);

        loop {
            let mut redraw = false;
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => {
                        app.persist_if_dirty();
                        return 0;
                    }
                    UiEvent::CloseRequest(_) => {
                        app.persist_if_dirty();
                        app.log_exit(&mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            app.pointer = PointerState::default();
                            app.drag = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts = now_ms();
                        let act_id = act.act_id;
                        let pre_tree = build_semantic_tree(&app.state);
                        let mut effect = SemanticEffect::None;
                        let mut log_for_dispatch = core::mem::replace(
                            &mut app.state.sem_log,
                            SemanticLogger::new("carddeck"),
                        );
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                let (outcome, eff) =
                                    handle_semantic_act_with_effect(&mut app.state, nid, action);
                                if outcome == app_semantic::SemanticOutcome::Ok {
                                    effect = eff;
                                }
                                outcome
                            },
                        );
                        let inner_logs =
                            core::mem::replace(&mut app.state.sem_log, log_for_dispatch);
                        for e in inner_logs.entries() {
                            app.state.sem_log.record(
                                e.ts_ms,
                                e.node_id,
                                if e.act_id != 0 { e.act_id } else { act_id },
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
                        app.apply_semantic_effect(effect);
                        let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);
                        if mutated {
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            app.persist_if_dirty();
                            app.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(k.vk, k.modifiers, k.input);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.persist_if_dirty();
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let hit = hit_test(p.x, p.y, app.state.hit_context());
                            app.pointer.hover = hit;
                            app.pointer.pressed = hit;
                            if hit.is_none() && win.is_in_titlebar(p.x, p.y) {
                                app.drag = Some((p.x, p.y));
                            } else if hit.is_none() {
                                app.state.focus = FocusField::None;
                            }
                            redraw = true;
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = app.drag {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            } else {
                                let hover = hit_test(p.x, p.y, app.state.hit_context());
                                if app.pointer.hover != hover {
                                    app.pointer.hover = hover;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = app.pointer.pressed.take() {
                                let now = hit_test(p.x, p.y, app.state.hit_context());
                                app.pointer.hover = now;
                                if now == Some(target) {
                                    app.handle_hit(target);
                                }
                                redraw = true;
                            }
                            app.drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            redraw |= app.handle_wheel(p.x, p.wheel);
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            if redraw {
                app.draw(&mut client, &mut win);
                app.publish_semantic(&mut client, &win);
            } else if (win.x, win.y) != app.last_win_pos {
                app.publish_semantic(&mut client, &win);
            }
            let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                app.persist_if_dirty();
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {}
