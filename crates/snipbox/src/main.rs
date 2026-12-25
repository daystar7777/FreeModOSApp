//! SnipBox — Espanso-style prompt and text snippet manager with live `{{variable}}`
//! expansion and one-click FreeModOS clipboard copy.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

mod engine;
mod layout;
#[cfg(target_os = "none")]
mod render;
mod semantic;
#[cfg(target_os = "none")]
mod storage;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use alloc::string::String;
    use app_semantic::{dispatch_semantic_act, is_alt_f4, SemanticOutcome};
    use gui_core::Font8x16;
    use uitk::{key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DOWN, VK_ESCAPE,
        VK_RETURN, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{AppState, FocusTarget, StatusKind};
    use crate::layout::{self, Hit, HEIGHT, SIDEBAR_ROWS, WIDTH, WIN_X, WIN_Y};
    use crate::semantic::{self, SemanticSideEffect};
    use crate::{render, storage};

    const VK_PRIOR: u16 = 0x21;
    const VK_NEXT: u16 = 0x22;

    struct Ui {
        state: AppState,
        hover: Option<Hit>,
        pressed: Option<Hit>,
        drag: Option<(i32, i32)>,
        clipboard_cache: Option<String>,
    }

    impl Ui {
        fn new() -> Self {
            let loaded = storage::load_snippets();
            Self {
                state: AppState::new(loaded),
                hover: None,
                pressed: None,
                drag: None,
                clipboard_cache: None,
            }
        }

        fn flush_storage(&mut self) {
            if !self.state.dirty {
                return;
            }
            if storage::save_snippets(&self.state.snippets).is_ok() {
                self.state.dirty = false;
            }
        }

        fn copy_to_clipboard(&mut self, client: &mut GuiClient, raw_mode: bool) {
            let text = if raw_mode {
                self.state
                    .selected_snippet()
                    .map(|s| s.body.clone())
                    .unwrap_or_default()
            } else {
                let (expanded, _, _) = self.state.expand_selected(self.clipboard_cache.as_deref());
                expanded
            };
            if text.is_empty() {
                self.state
                    .set_status(StatusKind::Warning, String::from("Nothing to copy"));
                return;
            }
            let ok = client
                .clipboard_set_text(&text)
                .or_else(|_| uitk::clipboard::fs_set_text(&text))
                .is_ok();
            if ok {
                self.clipboard_cache = Some(text.clone());
                self.state.record_copy(text.chars().count(), raw_mode);
                self.flush_storage();
            } else {
                self.state.set_status(
                    StatusKind::Warning,
                    String::from("Clipboard write failed — try again"),
                );
            }
        }

        fn read_clipboard(&mut self, client: &mut GuiClient) -> Option<String> {
            let text = client
                .clipboard_get_text()
                .or_else(uitk::clipboard::fs_get_text);
            if text.is_some() {
                self.clipboard_cache = text.clone();
            }
            text
        }

        fn export_expanded_txt(&mut self) {
            let (expanded, _, _) =
                self.state.expand_selected(self.clipboard_cache.as_deref());
            match storage::export_expanded_text(&expanded) {
                Ok(path) => {
                    self.state.set_status(
                        StatusKind::Success,
                        format!("Saved expanded text ({} chars) to {}", expanded.len(), path),
                    );
                }
                Err(_) => {
                    self.state.set_status(
                        StatusKind::Warning,
                        String::from("Could not write export file under /home/.appdata/snipbox"),
                    );
                }
            }
        }

        fn handle_click(&mut self, hit: Hit, client: &mut GuiClient) {
            match hit {
                Hit::SearchBox => {
                    self.state.focus = FocusTarget::Search;
                    self.state.set_status(
                        StatusKind::Info,
                        String::from("Search focused · Type :trigger, title, or #tag (Esc to clear)"),
                    );
                }
                Hit::SearchClear => {
                    self.state.set_search("");
                }
                Hit::FilterTab(tab) => {
                    self.state.set_filter(tab);
                }
                Hit::BtnNew => {
                    self.state.start_new_editor();
                }
                Hit::BtnEditToggle => {
                    if self.state.editor.is_some() {
                        self.state.cancel_editor();
                    } else {
                        self.state.start_edit_selected();
                    }
                }
                Hit::SortToggle => {
                    self.state.cycle_sort();
                }
                Hit::SnippetRow(slot) => {
                    let ids = self.state.filtered_ids();
                    if let Some(&id) = ids.get(self.state.list_scroll + slot) {
                        self.state.select_snippet(id, true);
                    }
                }
                Hit::PagePrev => {
                    self.state.scroll_list(-(SIDEBAR_ROWS as i32), SIDEBAR_ROWS);
                }
                Hit::PageNext => {
                    self.state.scroll_list(SIDEBAR_ROWS as i32, SIDEBAR_ROWS);
                }
                Hit::BtnPin => {
                    self.state.toggle_favorite_selected();
                    self.flush_storage();
                }
                Hit::BtnDuplicate => {
                    self.state.duplicate_selected();
                    self.flush_storage();
                }
                Hit::BtnDelete => {
                    self.state.delete_selected();
                    self.flush_storage();
                }
                Hit::BtnCopyExpanded => {
                    self.copy_to_clipboard(client, false);
                }
                Hit::BtnCopyRaw => {
                    self.copy_to_clipboard(client, true);
                }
                Hit::BtnPasteClip => {
                    if let Some(clip) = self.read_clipboard(client) {
                        self.state.paste_into_focused(&clip);
                    } else {
                        self.state.set_status(
                            StatusKind::Warning,
                            String::from("FreeModOS clipboard is empty"),
                        );
                    }
                }
                Hit::BtnResetVars => {
                    self.state.reset_variables();
                }
                Hit::VarField(idx) => {
                    if idx < self.state.var_values.len() {
                        self.state.focus = FocusTarget::VarInput(idx);
                        if let Some(spec) = self.state.var_specs.get(idx) {
                            let name = spec.name.clone();
                            self.state.set_status(
                                StatusKind::Info,
                                format!("Editing variable {{{{{}}}}} · Type to live-update preview", name),
                            );
                        }
                    }
                }
                Hit::TemplateArea => {
                    self.state.start_edit_selected();
                }
                Hit::BtnExportTxt => {
                    self.export_expanded_txt();
                }
                Hit::EditSave => {
                    if self.state.save_editor() {
                        self.flush_storage();
                    }
                }
                Hit::EditCancel => {
                    self.state.cancel_editor();
                }
                Hit::EditTitleField => {
                    self.state.focus = FocusTarget::EditTitle;
                    self.state
                        .set_status(StatusKind::Info, String::from("Editing snippet title"));
                }
                Hit::EditTriggerField => {
                    self.state.focus = FocusTarget::EditTrigger;
                    self.state.set_status(
                        StatusKind::Info,
                        String::from("Editing trigger keyword (e.g. :deploy)"),
                    );
                }
                Hit::EditCat(cat) => {
                    if let Some(ed) = self.state.editor.as_mut() {
                        ed.category = cat;
                    }
                    self.state.set_status(
                        StatusKind::Info,
                        format!("Editor category set to {}", cat.label()),
                    );
                }
                Hit::EditTagsField => {
                    self.state.focus = FocusTarget::EditTags;
                    self.state.set_status(
                        StatusKind::Info,
                        String::from("Editing comma-separated tags"),
                    );
                }
                Hit::EditInsertVar => {
                    self.state.insert_var_placeholder_in_editor();
                }
                Hit::EditBodyField => {
                    self.state.focus = FocusTarget::EditBody;
                    self.state.set_status(
                        StatusKind::Info,
                        String::from("Editing template body · Use {{name=default}}"),
                    );
                }
            }
        }

        fn handle_key(
            &mut self,
            vk: u16,
            mods: u32,
            input: u32,
            client: &mut GuiClient,
        ) -> (bool, bool) {
            // Alt+F4 exits cleanly.
            if is_alt_f4(vk, mods) {
                return (false, true);
            }

            if (mods & MOD_CTRL) != 0 {
                match vk {
                    0x43 => {
                        // Ctrl+C -> Copy expanded result in expand mode
                        if self.state.editor.is_none() {
                            self.copy_to_clipboard(client, false);
                            return (true, false);
                        }
                        return (false, false);
                    }
                    0x46 => {
                        // Ctrl+F -> Search
                        self.state.focus = FocusTarget::Search;
                        self.state.set_status(
                            StatusKind::Info,
                            String::from("Search focused · Type :trigger, title, or #tag (Esc to clear)"),
                        );
                        return (true, false);
                    }
                    0x4E => {
                        // Ctrl+N -> New snippet
                        self.state.start_new_editor();
                        return (true, false);
                    }
                    0x45 => {
                        // Ctrl+E -> Toggle editor
                        if self.state.editor.is_some() {
                            self.state.cancel_editor();
                        } else {
                            self.state.start_edit_selected();
                        }
                        return (true, false);
                    }
                    0x52 => {
                        // Ctrl+R -> Reset variables in expand mode
                        if self.state.editor.is_none() && !self.state.var_specs.is_empty() {
                            self.state.reset_variables();
                            return (true, false);
                        }
                        return (false, false);
                    }
                    0x53 => {
                        // Ctrl+S -> Save
                        if self.state.editor.is_some() {
                            if self.state.save_editor() {
                                self.flush_storage();
                            }
                        } else {
                            self.state.dirty = true;
                            self.flush_storage();
                            self.state.set_status(
                                StatusKind::Success,
                                format!("Saved library to {}", storage::snippets_path()),
                            );
                        }
                        return (true, false);
                    }
                    0x44 => {
                        // Ctrl+D -> Duplicate
                        if self.state.editor.is_none() {
                            self.state.duplicate_selected();
                            self.flush_storage();
                            return (true, false);
                        }
                    }
                    0x56 => {
                        // Ctrl+V -> Paste clipboard
                        if let Some(clip) = self.read_clipboard(client) {
                            return (self.state.paste_into_focused(&clip), false);
                        }
                        return (false, false);
                    }
                    VK_RETURN => {
                        if self.state.editor.is_some() {
                            if self.state.save_editor() {
                                self.flush_storage();
                            }
                        } else {
                            self.copy_to_clipboard(client, false);
                        }
                        return (true, false);
                    }
                    _ => return (false, false),
                }
            }

            match vk {
                VK_ESCAPE => {
                    if self.state.editor.is_some() {
                        self.state.cancel_editor();
                        return (true, false);
                    }
                    if !self.state.search.is_empty() && self.state.focus == FocusTarget::Search {
                        self.state.set_search("");
                        return (true, false);
                    }
                    if self.state.focus != FocusTarget::None {
                        self.state.focus = FocusTarget::None;
                        self.state
                            .set_status(StatusKind::Info, String::from("Cleared input focus"));
                        return (true, false);
                    }
                    if !self.state.search.is_empty() {
                        self.state.set_search("");
                        return (true, false);
                    }
                    return (false, false);
                }
                VK_TAB => {
                    if (mods & MOD_SHIFT) != 0 {
                        self.state.focus_prev_var();
                    } else {
                        self.state.focus_next_var();
                    }
                    return (true, false);
                }
                VK_UP if self.state.editor.is_none() => {
                    self.state.step_selection(-1, SIDEBAR_ROWS);
                    return (true, false);
                }
                VK_DOWN if self.state.editor.is_none() => {
                    self.state.step_selection(1, SIDEBAR_ROWS);
                    return (true, false);
                }
                VK_PRIOR if self.state.editor.is_none() => {
                    return (
                        self.state.scroll_list(-(SIDEBAR_ROWS as i32), SIDEBAR_ROWS),
                        false,
                    );
                }
                VK_NEXT if self.state.editor.is_none() => {
                    return (
                        self.state.scroll_list(SIDEBAR_ROWS as i32, SIDEBAR_ROWS),
                        false,
                    );
                }
                VK_BACK => {
                    return (self.state.backspace(), false);
                }
                VK_RETURN => {
                    if self.state.focus == FocusTarget::EditBody {
                        return (self.state.type_char('\n'), false);
                    }
                    if self.state.editor.is_none() {
                        if self.state.focus == FocusTarget::Search
                            && self.state.filtered_ids().is_empty()
                        {
                            self.state.set_status(
                                StatusKind::Warning,
                                String::from("No matching snippets to copy"),
                            );
                            return (true, false);
                        }
                        self.copy_to_clipboard(client, false);
                        return (true, false);
                    }
                    self.state.focus_next_var();
                    return (true, false);
                }
                _ => {}
            }

            let ch = key_char(vk, mods, input)
                .or_else(|| vk_to_ascii(vk, mods).map(|b| b as char));
            if let Some(c) = ch {
                if !c.is_control() {
                    return (self.state.type_char(c), false);
                }
            }
            (false, false)
        }

        fn draw(&self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let mut surf = client.surface_mut(win);
            render::paint(
                &mut surf,
                font,
                &self.state,
                win.active,
                self.hover,
                self.clipboard_cache.as_deref(),
            );
            drop(surf);
            let _ = client.commit_full(win);
        }

        fn publish_semantic(
            &self,
            client: &mut GuiClient,
            win: &ShmWindow,
            semantic_hash: &mut u64,
        ) {
            semantic::build_semantic_tree(&self.state, self.clipboard_cache.as_deref())
                .commit_if_changed(client, win, semantic_hash);
        }
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIDTH * HEIGHT * 4) as usize + 8192)
        else {
            return 1;
        };
        let Ok(mut win) = client.create_window(
            WIN_X,
            WIN_Y,
            WIDTH,
            HEIGHT,
            WS_VISIBLE,
            0,
            "SnipBox — Prompt & Snippet Manager",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let mut ui = Ui::new();
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);
        ui.draw(&mut client, &mut win, &font);
        ui.publish_semantic(&mut client, &win, &mut semantic_hash);

        loop {
            let mut redraw = false;
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => {
                        ui.flush_storage();
                        return 0;
                    }
                    UiEvent::CloseRequest(_) => {
                        ui.flush_storage();
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::SemanticAct(act) => {
                        let mut pending_effect = SemanticSideEffect::None;
                        if dispatch_semantic_act(act, &win, &mut client, |nid, action| {
                            let (outcome, effect) =
                                semantic::handle_semantic_act_with_effect(&mut ui.state, nid, action);
                            if outcome == SemanticOutcome::Ok {
                                pending_effect = effect;
                            }
                            outcome
                        }) {
                            match pending_effect {
                                SemanticSideEffect::None => {}
                                SemanticSideEffect::Persist => ui.flush_storage(),
                                SemanticSideEffect::CopyExpanded => {
                                    ui.copy_to_clipboard(&mut client, false);
                                }
                                SemanticSideEffect::CopyRaw => {
                                    ui.copy_to_clipboard(&mut client, true);
                                }
                                SemanticSideEffect::PasteClipboard => {
                                    if let Some(clip) = ui.read_clipboard(&mut client) {
                                        ui.state.paste_into_focused(&clip);
                                    } else {
                                        ui.state.set_status(
                                            StatusKind::Warning,
                                            String::from("FreeModOS clipboard is empty"),
                                        );
                                    }
                                }
                                SemanticSideEffect::ExportTxt => ui.export_expanded_txt(),
                            }
                            ui.flush_storage();
                            redraw = true;
                        }
                    }
                    UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            ui.pressed = None;
                            ui.drag = None;
                        }
                        redraw = true;
                    }
                    UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                        let (changed, should_close) =
                            ui.handle_key(k.vk, k.modifiers, k.input, &mut client);
                        if should_close {
                            ui.flush_storage();
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= changed;
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if (p.buttons & MK_LBUTTON) != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                ui.flush_storage();
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let hit = layout::hit_test(&ui.state, p.x, p.y);
                            ui.hover = hit;
                            ui.pressed = hit;
                            if hit.is_none() && win.is_in_titlebar(p.x, p.y) {
                                ui.drag = Some((p.x, p.y));
                            }
                            redraw = true;
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = ui.drag {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            } else {
                                let nh = layout::hit_test(&ui.state, p.x, p.y);
                                if ui.hover != nh {
                                    ui.hover = nh;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = ui.pressed.take() {
                                let cur = layout::hit_test(&ui.state, p.x, p.y);
                                ui.hover = cur;
                                if cur == Some(target) {
                                    ui.handle_click(target, &mut client);
                                }
                                redraw = true;
                            }
                            ui.drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            if layout::sidebar_panel_rect().contains_point(p.x, p.y) {
                                let delta = if p.wheel > 0 { -1 } else { 1 };
                                if ui.state.scroll_list(delta, SIDEBAR_ROWS) {
                                    redraw = true;
                                }
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            if redraw {
                ui.draw(&mut client, &mut win, &font);
            }
            let win_pos = (win.x, win.y);
            if redraw || win_pos != last_win_pos {
                last_win_pos = win_pos;
                ui.publish_semantic(&mut client, &win, &mut semantic_hash);
            }
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                ui.flush_storage();
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {}
