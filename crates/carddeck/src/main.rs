//! CardDeck FSRS — Native FreeModOS `uitk` spaced-repetition flashcard trainer.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

mod engine;
mod layout;
#[cfg(target_os = "none")]
mod storage;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use gui_core::Font8x16;
    use uitk::{key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DOWN, VK_ESCAPE,
        VK_RETURN, VK_SPACE, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{AppState, FocusField, Rating};
    use crate::layout::{hit_test, Hit, Tab, BROWSE_VISIBLE_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y};
    use crate::storage::{
        clipboard_get_text, clipboard_set_text, read_text_file, write_text_file, STATE_PATH,
    };
    use crate::ui::{self, PointerState};

    const VK_F4: u16 = 0x73;

    struct CardDeckApp {
        state: AppState,
        pointer: PointerState,
        drag: Option<(i32, i32)>,
        font: Font8x16<'static>,
    }

    impl CardDeckApp {
        fn new() -> Self {
            let state = match read_text_file(STATE_PATH) {
                Ok(raw) => AppState::deserialize_state(&raw).unwrap_or_else(AppState::new_default),
                Err(_) => AppState::new_default(),
            };
            Self {
                state,
                pointer: PointerState::default(),
                drag: None,
                font: Font8x16::embedded(),
            }
        }

        fn persist_if_dirty(&mut self) {
            if !self.state.dirty {
                return;
            }
            let data = self.state.serialize_state();
            if write_text_file(STATE_PATH, &data).is_ok() {
                self.state.dirty = false;
            }
        }

        fn persist_explicit(&mut self) {
            let data = self.state.serialize_state();
            match write_text_file(STATE_PATH, &data) {
                Ok(()) => {
                    self.state.dirty = false;
                    self.state.status_msg = format!(
                        "Saved {} cards across {} decks to {}",
                        self.state.total_cards_all_decks(),
                        self.state.decks.len(),
                        STATE_PATH
                    );
                }
                Err(_) => {
                    self.state.status_msg =
                        format!("Could not write {} (progress kept in memory)", STATE_PATH);
                }
            }
        }

        fn handle_hit(&mut self, hit: Hit) {
            match hit {
                Hit::Tab(t) => {
                    self.state.tab = t;
                    self.state.focus = FocusField::None;
                    self.state.status_msg = format!("Switched to {} view", t.label());
                }
                Hit::Undo => {
                    self.state.undo_last_review();
                    self.persist_if_dirty();
                }
                Hit::QuickAddCard => {
                    self.state.start_add_card();
                }
                Hit::NewDeckToggle => {
                    self.state.adding_deck = !self.state.adding_deck;
                    if self.state.adding_deck {
                        self.state.new_deck_buf.clear();
                        self.state.focus = FocusField::NewDeckName;
                    } else {
                        self.state.focus = FocusField::None;
                    }
                }
                Hit::NewDeckInput => {
                    self.state.focus = FocusField::NewDeckName;
                }
                Hit::NewDeckConfirm => {
                    if self.state.create_new_deck() {
                        self.persist_if_dirty();
                    }
                }
                Hit::DeckRow(idx) => {
                    self.state.focus = FocusField::None;
                    self.state.select_deck(idx);
                }
                Hit::CardSurface | Hit::ShowAnswer => {
                    self.state.focus = FocusField::None;
                    self.state.flip_card();
                }
                Hit::ToggleHint => {
                    self.state.toggle_hint();
                }
                Hit::SkipCard => {
                    self.state.skip_current_card();
                }
                Hit::Rate(r) => {
                    if let Some(rating) = Rating::from_u8(r) {
                        if self.state.rate_current(rating) {
                            self.persist_if_dirty();
                        }
                    }
                }
                Hit::AdvanceDay => {
                    self.state.advance_day();
                    self.persist_if_dirty();
                }
                Hit::CramDeck => {
                    self.state.cram_active_deck();
                    self.persist_if_dirty();
                }
                Hit::ResetDeck => {
                    self.state.reset_active_deck();
                    self.persist_if_dirty();
                }
                Hit::SearchInput => {
                    self.state.focus = FocusField::BrowseSearch;
                }
                Hit::BrowseAddBtn => {
                    self.state.start_add_card();
                }
                Hit::BrowseEditBtn => {
                    self.state.start_edit_selected_card();
                }
                Hit::BrowseResetBtn => {
                    if self.state.reset_selected_browse_card() {
                        self.persist_if_dirty();
                    }
                }
                Hit::BrowseDeleteBtn => {
                    if self.state.delete_selected_browse_card() {
                        self.persist_if_dirty();
                    }
                }
                Hit::BrowseRow(idx) => {
                    self.state.browse_selected = idx;
                    self.state.focus = FocusField::None;
                    self.state.editor.active = false;
                }
                Hit::EditorFrontInput => {
                    self.state.focus = FocusField::EditorFront;
                }
                Hit::EditorBackInput => {
                    self.state.focus = FocusField::EditorBack;
                }
                Hit::EditorHintInput => {
                    self.state.focus = FocusField::EditorHint;
                }
                Hit::EditorSave => {
                    if self.state.save_editor_card() {
                        self.persist_if_dirty();
                    }
                }
                Hit::EditorCancel => {
                    self.state.editor.active = false;
                    self.state.focus = FocusField::None;
                    self.state.status_msg = "Cancelled card editing".into();
                }
                Hit::RetentionOption(pct) => {
                    self.state.set_retention_pct(pct);
                    self.persist_if_dirty();
                }
                Hit::CsvPathInput => {
                    self.state.focus = FocusField::CsvPath;
                }
                Hit::CsvExportFile => {
                    let csv = self.state.export_active_deck_csv();
                    let path = self.state.csv_path.trim();
                    if path.is_empty() {
                        self.state.status_msg = "Enter a CSV destination path first".into();
                    } else {
                        match write_text_file(path, &csv) {
                            Ok(()) => {
                                let n = self.state.active_deck().map(|d| d.cards.len()).unwrap_or(0);
                                self.state.status_msg =
                                    format!("Exported {} cards to {}", n, path);
                            }
                            Err(_) => {
                                self.state.status_msg =
                                    format!("Export failed for {} (check directory)", path);
                            }
                        }
                    }
                }
                Hit::CsvImportFile => {
                    let path = self.state.csv_path.trim().into();
                    let p: alloc::string::String = path;
                    match read_text_file(&p) {
                        Ok(txt) => {
                            let n = self.state.import_csv_into_active_deck(&txt);
                            if n > 0 {
                                self.persist_if_dirty();
                            }
                        }
                        Err(_) => {
                            self.state.status_msg =
                                format!("Could not open {} — try Export first or Load Demo CSV", p);
                        }
                    }
                }
                Hit::CsvLoadDemo => {
                    let n = self.state.import_demo_csv();
                    if n > 0 {
                        self.persist_if_dirty();
                    }
                }
                Hit::CsvSaveState => {
                    self.persist_explicit();
                }
                Hit::CsvCopyClip => {
                    let csv = self.state.export_active_deck_csv();
                    if clipboard_set_text(&csv) {
                        self.state.status_msg = "Copied active deck CSV to clipboard".into();
                    } else {
                        self.state.status_msg = "Clipboard unavailable".into();
                    }
                }
                Hit::CsvPasteClip => {
                    if let Some(txt) = clipboard_get_text() {
                        let n = self.state.import_csv_into_active_deck(&txt);
                        if n > 0 {
                            self.persist_if_dirty();
                        }
                    } else {
                        self.state.status_msg = "Clipboard is empty".into();
                    }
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
                    self.state.tab = t;
                    self.state.focus = FocusField::None;
                    return true;
                }
            }

            // Ctrl+Z: undo last review (when not typing)
            if mods & MOD_CTRL != 0 {
                if vk == 0x5A && self.state.focus == FocusField::None {
                    let ok = self.state.undo_last_review();
                    self.persist_if_dirty();
                    return ok;
                }
                if vk == 0x53 {
                    // Ctrl+S saves state immediately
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
                        if matches!(
                            self.state.focus,
                            FocusField::EditorFront | FocusField::EditorBack | FocusField::EditorHint
                        ) {
                            self.state.editor.active = false;
                        }
                        if self.state.focus == FocusField::NewDeckName {
                            self.state.adding_deck = false;
                        }
                        self.state.focus = FocusField::None;
                        return true;
                    }
                    VK_BACK => return self.state.backspace_char(),
                    VK_TAB => {
                        self.state.focus = match self.state.focus {
                            FocusField::EditorFront => FocusField::EditorBack,
                            FocusField::EditorBack => FocusField::EditorHint,
                            FocusField::EditorHint => FocusField::EditorFront,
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
                VK_TAB => {
                    self.state.tab = self.state.tab.next();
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
                VK_SPACE | VK_RETURN if self.state.tab == Tab::Study => {
                    if self.state.current_study_card_index().is_some() {
                        self.state.flip_card();
                        return true;
                    }
                    return false;
                }
                _ => {}
            }

            if let Some(ch) = vk_to_ascii(vk, mods) {
                match ch {
                    b'1' | b'2' | b'3' | b'4'
                        if self.state.tab == Tab::Study && self.state.showing_answer =>
                    {
                        if let Some(r) = Rating::from_u8(ch - b'0') {
                            if self.state.rate_current(r) {
                                self.persist_if_dirty();
                                return true;
                            }
                        }
                    }
                    b'h' | b'H' if self.state.tab == Tab::Study => {
                        self.state.toggle_hint();
                        return true;
                    }
                    b's' | b'S' if self.state.tab == Tab::Study => {
                        self.state.skip_current_card();
                        return true;
                    }
                    b'z' | b'Z' => {
                        let ok = self.state.undo_last_review();
                        self.persist_if_dirty();
                        return ok;
                    }
                    b'n' | b'N' => {
                        self.state.start_add_card();
                        return true;
                    }
                    b'+' | b'=' if self.state.tab == Tab::Stats => {
                        self.state.advance_day();
                        self.persist_if_dirty();
                        return true;
                    }
                    _ => {}
                }
            }
            false
        }

        fn handle_wheel(&mut self, x: i32, delta: i32) -> bool {
            if x < crate::layout::SIDEBAR_RIGHT {
                let max_vis = if self.state.adding_deck { 4 } else { 5 };
                let max_scroll = self.state.decks.len().saturating_sub(max_vis);
                let old = self.state.deck_scroll;
                if delta > 0 {
                    self.state.deck_scroll = self.state.deck_scroll.saturating_sub(1);
                } else if delta < 0 {
                    self.state.deck_scroll = (self.state.deck_scroll + 1).min(max_scroll);
                }
                return self.state.deck_scroll != old;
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
                return self.state.browse_scroll != old;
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
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if k.modifiers & MOD_ALT != 0 && k.vk == VK_F4 {
                            app.persist_if_dirty();
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(k.vk, k.modifiers, k.input);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.persist_if_dirty();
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
            }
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
