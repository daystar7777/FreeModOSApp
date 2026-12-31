//! SnipBox — Espanso-style prompt and text snippet manager with live `{{variable}}`
//! expansion and one-click FreeModOS clipboard copy.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod layout;
#[cfg(target_os = "none")]
mod render;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod semantic;
#[cfg(target_os = "none")]
mod storage;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use alloc::string::String;
    use app_semantic::{
        dispatch_semantic_act_logged, is_alt_f4, LogActor, LogKind, LogLevel, SemanticLogger,
        SemanticOutcome, NID_APP_CTL,
    };
    use gui_core::Font8x16;
    use uitk::{key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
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

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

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
                "snipbox",
                reason,
            );
            let _ = self.state.sem_log.flush_to_os(client, wid);
        }

        fn flush_storage(&mut self, actor: LogActor) {
            if !self.state.dirty {
                return;
            }
            let ts = now_ms();
            let path = storage::snippets_path();
            match storage::save_snippets(&self.state.snippets) {
                Ok(()) => {
                    self.state.dirty = false;
                    self.state.sem_log.log_file(
                        ts,
                        actor,
                        "snippets.save",
                        &path,
                        &format!("{} snippets", self.state.snippets.len()),
                    );
                }
                Err(_) => {
                    self.state.sem_log.log_error(
                        ts,
                        semantic::NID_BTN_EDIT_SAVE,
                        "snippets.save",
                        &path,
                        "write failed",
                    );
                }
            }
        }

        fn copy_to_clipboard(&mut self, client: &mut GuiClient, raw_mode: bool, actor: LogActor) {
            let ts = now_ms();
            let nid = if raw_mode {
                semantic::NID_BTN_COPY_RAW
            } else {
                semantic::NID_BTN_COPY_EXPANDED
            };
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
                self.state
                    .sem_log
                    .log_error(ts, nid, "clipboard.copy", "snippet", "empty text");
                return;
            }
            let ok = client
                .clipboard_set_text(&text)
                .or_else(|_| uitk::clipboard::fs_set_text(&text))
                .is_ok();
            if ok {
                self.clipboard_cache = Some(text.clone());
                let chars = text.chars().count();
                self.state.record_copy(chars, raw_mode);
                if actor == LogActor::Human {
                    self.state.sem_log.log_human(
                        ts,
                        nid,
                        if raw_mode { "copy.raw" } else { "copy.expanded" },
                        "Clipboard",
                        &format!("{} chars", chars),
                    );
                }
                self.flush_storage(actor);
            } else {
                self.state.set_status(
                    StatusKind::Warning,
                    String::from("Clipboard write failed — try again"),
                );
                self.state.sem_log.log_error(
                    ts,
                    nid,
                    "clipboard.copy",
                    "Clipboard",
                    "write failed",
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

        fn export_expanded_txt(&mut self, actor: LogActor) {
            let ts = now_ms();
            let (expanded, _, _) = self.state.expand_selected(self.clipboard_cache.as_deref());
            match storage::export_expanded_text(&expanded) {
                Ok(path) => {
                    self.state.set_status(
                        StatusKind::Success,
                        format!("Saved expanded text ({} chars) to {}", expanded.len(), path),
                    );
                    self.state.sem_log.log_file(
                        ts,
                        actor,
                        "export.txt",
                        path,
                        &format!("{} chars", expanded.len()),
                    );
                }
                Err(_) => {
                    self.state.set_status(
                        StatusKind::Warning,
                        String::from("Could not write export file under /home/.appdata/snipbox"),
                    );
                    self.state.sem_log.log_error(
                        ts,
                        semantic::NID_BTN_EXPORT_TXT,
                        "export.txt",
                        "/home/.appdata/snipbox/expanded.txt",
                        "write failed",
                    );
                }
            }
        }

        fn handle_click(&mut self, hit: Hit, client: &mut GuiClient) {
            let ts = now_ms();
            match hit {
                Hit::SearchBox => {
                    self.state.focus = FocusTarget::Search;
                    self.state.set_status(
                        StatusKind::Info,
                        String::from("Search focused · Type :trigger, title, or #tag (Esc to clear)"),
                    );
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NID_INPUT_SEARCH,
                        "focus",
                        "Search Snippets",
                        "click",
                    );
                }
                Hit::SearchClear => {
                    self.state.set_search("");
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NID_BTN_SEARCH_CLEAR,
                        "search.clear",
                        "Search Snippets",
                        "cleared",
                    );
                }
                Hit::FilterTab(tab) => {
                    self.state.set_filter(tab);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NID_TAB_ALL,
                        "filter.select",
                        tab.label(),
                        &format!("{} matches", self.state.filtered_ids().len()),
                    );
                }
                Hit::BtnNew => {
                    self.state.start_new_editor();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NID_BTN_NEW,
                        "editor.new",
                        "+ New Snippet",
                        "opened",
                    );
                }
                Hit::BtnEditToggle => {
                    if self.state.editor.is_some() {
                        self.state.cancel_editor();
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NID_BTN_EDIT_TOGGLE,
                            "editor.cancel",
                            "Preview Mode",
                            "toggle",
                        );
                    } else {
                        self.state.start_edit_selected();
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NID_BTN_EDIT_TOGGLE,
                            "editor.open",
                            "Edit Snippet",
                            "toggle",
                        );
                    }
                }
                Hit::SortToggle => {
                    self.state.cycle_sort();
                    let lbl = self.state.sort.label();
                    self.state
                        .sem_log
                        .log_human(ts, semantic::NID_BTN_SORT, "sort.cycle", "Sort", lbl);
                }
                Hit::SnippetRow(slot) => {
                    let ids = self.state.filtered_ids();
                    if let Some(&id) = ids.get(self.state.list_scroll + slot) {
                        self.state.select_snippet(id, true);
                        let trig = self
                            .state
                            .selected_snippet()
                            .map(|s| s.trigger.clone())
                            .unwrap_or_default();
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NID_SNIPPET_ROW_BASE + (slot as u32),
                            "snippet.select",
                            &trig,
                            &format!("id={}", id),
                        );
                    }
                }
                Hit::PagePrev => {
                    self.state.scroll_list(-(SIDEBAR_ROWS as i32), SIDEBAR_ROWS);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NID_BTN_PAGE_PREV,
                        "list.scroll",
                        "Snippets List",
                        &format!("offset={}", self.state.list_scroll),
                    );
                }
                Hit::PageNext => {
                    self.state.scroll_list(SIDEBAR_ROWS as i32, SIDEBAR_ROWS);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NID_BTN_PAGE_NEXT,
                        "list.scroll",
                        "Snippets List",
                        &format!("offset={}", self.state.list_scroll),
                    );
                }
                Hit::BtnPin => {
                    self.state.toggle_favorite_selected();
                    let fav = self
                        .state
                        .selected_snippet()
                        .map(|s| s.favorite)
                        .unwrap_or(false);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NID_CHK_PIN,
                        "snippet.pin",
                        "Pin Snippet",
                        if fav { "pinned" } else { "unpinned" },
                    );
                    self.flush_storage(LogActor::Human);
                }
                Hit::BtnDuplicate => {
                    self.state.duplicate_selected();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NID_BTN_DUPLICATE,
                        "snippet.duplicate",
                        "Duplicate Snippet",
                        &format!("total={}", self.state.snippets.len()),
                    );
                    self.flush_storage(LogActor::Human);
                }
                Hit::BtnDelete => {
                    self.state.delete_selected();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NID_BTN_DELETE,
                        "snippet.delete",
                        "Delete Snippet",
                        &format!("total={}", self.state.snippets.len()),
                    );
                    self.flush_storage(LogActor::Human);
                }
                Hit::BtnCopyExpanded => {
                    self.copy_to_clipboard(client, false, LogActor::Human);
                }
                Hit::BtnCopyRaw => {
                    self.copy_to_clipboard(client, true, LogActor::Human);
                }
                Hit::BtnPasteClip => {
                    if let Some(clip) = self.read_clipboard(client) {
                        self.state.paste_into_focused(&clip);
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NID_BTN_PASTE_CLIP,
                            "clipboard.paste",
                            "Paste Clipboard",
                            &format!("{} chars", clip.len()),
                        );
                    } else {
                        self.state.set_status(
                            StatusKind::Warning,
                            String::from("FreeModOS clipboard is empty"),
                        );
                        self.state.sem_log.log_error(
                            ts,
                            semantic::NID_BTN_PASTE_CLIP,
                            "clipboard.paste",
                            "Clipboard",
                            "empty",
                        );
                    }
                }
                Hit::BtnResetVars => {
                    self.state.reset_variables();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NID_BTN_RESET_VARS,
                        "vars.reset",
                        "Reset Variables",
                        "defaults",
                    );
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
                            self.state.sem_log.log_human(
                                ts,
                                semantic::NID_INPUT_VAR_BASE + (idx as u32),
                                "var.focus",
                                &name,
                                "click",
                            );
                        }
                    }
                }
                Hit::TemplateArea => {
                    self.state.start_edit_selected();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NID_TEMPLATE_SOURCE,
                        "editor.open",
                        "Template Source",
                        "click",
                    );
                }
                Hit::BtnExportTxt => {
                    self.export_expanded_txt(LogActor::Human);
                }
                Hit::EditSave => {
                    if self.state.save_editor() {
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NID_BTN_EDIT_SAVE,
                            "editor.save",
                            "Save Snippet",
                            "saved",
                        );
                        self.flush_storage(LogActor::Human);
                    }
                }
                Hit::EditCancel => {
                    self.state.cancel_editor();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NID_BTN_EDIT_CANCEL,
                        "editor.cancel",
                        "Cancel Edit",
                        "cancelled",
                    );
                }
                Hit::EditTitleField => {
                    self.state.focus = FocusTarget::EditTitle;
                    self.state
                        .set_status(StatusKind::Info, String::from("Editing snippet title"));
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NID_EDIT_TITLE,
                        "focus",
                        "Snippet Title",
                        "click",
                    );
                }
                Hit::EditTriggerField => {
                    self.state.focus = FocusTarget::EditTrigger;
                    self.state.set_status(
                        StatusKind::Info,
                        String::from("Editing trigger keyword (e.g. :deploy)"),
                    );
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NID_EDIT_TRIGGER,
                        "focus",
                        "Trigger Keyword",
                        "click",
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
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NID_EDIT_CAT_BASE,
                        "editor.category",
                        cat.label(),
                        "click",
                    );
                }
                Hit::EditTagsField => {
                    self.state.focus = FocusTarget::EditTags;
                    self.state.set_status(
                        StatusKind::Info,
                        String::from("Editing comma-separated tags"),
                    );
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NID_EDIT_TAGS,
                        "focus",
                        "Snippet Tags",
                        "click",
                    );
                }
                Hit::EditInsertVar => {
                    self.state.insert_var_placeholder_in_editor();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NID_BTN_EDIT_INSERT_VAR,
                        "editor.insert_var",
                        "Insert Variable",
                        "inserted",
                    );
                }
                Hit::EditBodyField => {
                    self.state.focus = FocusTarget::EditBody;
                    self.state.set_status(
                        StatusKind::Info,
                        String::from("Editing template body · Use {{name=default}}"),
                    );
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NID_EDIT_BODY,
                        "focus",
                        "Template Body",
                        "click",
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
            if is_alt_f4(vk, mods) {
                return (false, true);
            }
            let ts = now_ms();

            if (mods & MOD_CTRL) != 0 {
                match vk {
                    0x43 => {
                        if self.state.editor.is_none() {
                            self.copy_to_clipboard(client, false, LogActor::Human);
                            return (true, false);
                        }
                        return (false, false);
                    }
                    0x46 => {
                        self.state.focus = FocusTarget::Search;
                        self.state.set_status(
                            StatusKind::Info,
                            String::from("Search focused · Type :trigger, title, or #tag (Esc to clear)"),
                        );
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NID_INPUT_SEARCH,
                            "shortcut",
                            "Search Snippets",
                            "Ctrl+F",
                        );
                        return (true, false);
                    }
                    0x4E => {
                        self.state.start_new_editor();
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NID_BTN_NEW,
                            "shortcut",
                            "+ New Snippet",
                            "Ctrl+N",
                        );
                        return (true, false);
                    }
                    0x45 => {
                        if self.state.editor.is_some() {
                            self.state.cancel_editor();
                        } else {
                            self.state.start_edit_selected();
                        }
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NID_BTN_EDIT_TOGGLE,
                            "shortcut",
                            "Edit Toggle",
                            "Ctrl+E",
                        );
                        return (true, false);
                    }
                    0x52 => {
                        if self.state.editor.is_none() && !self.state.var_specs.is_empty() {
                            self.state.reset_variables();
                            self.state.sem_log.log_human(
                                ts,
                                semantic::NID_BTN_RESET_VARS,
                                "shortcut",
                                "Reset Variables",
                                "Ctrl+R",
                            );
                            return (true, false);
                        }
                        return (false, false);
                    }
                    0x53 => {
                        if self.state.editor.is_some() {
                            if self.state.save_editor() {
                                self.flush_storage(LogActor::Human);
                            }
                        } else {
                            self.state.dirty = true;
                            self.flush_storage(LogActor::Human);
                            self.state.set_status(
                                StatusKind::Success,
                                format!("Saved library to {}", storage::snippets_path()),
                            );
                        }
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NID_BTN_EDIT_SAVE,
                            "shortcut",
                            "Save",
                            "Ctrl+S",
                        );
                        return (true, false);
                    }
                    0x44 => {
                        if self.state.editor.is_none() {
                            self.state.duplicate_selected();
                            self.flush_storage(LogActor::Human);
                            self.state.sem_log.log_human(
                                ts,
                                semantic::NID_BTN_DUPLICATE,
                                "shortcut",
                                "Duplicate Snippet",
                                "Ctrl+D",
                            );
                            return (true, false);
                        }
                    }
                    0x56 => {
                        if let Some(clip) = self.read_clipboard(client) {
                            let ok = self.state.paste_into_focused(&clip);
                            if ok {
                                self.state.sem_log.log_human(
                                    ts,
                                    semantic::NID_BTN_PASTE_CLIP,
                                    "shortcut",
                                    "Paste Clipboard",
                                    "Ctrl+V",
                                );
                            }
                            return (ok, false);
                        }
                        return (false, false);
                    }
                    VK_RETURN => {
                        if self.state.editor.is_some() {
                            if self.state.save_editor() {
                                self.flush_storage(LogActor::Human);
                            }
                        } else {
                            self.copy_to_clipboard(client, false, LogActor::Human);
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
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NID_BTN_EDIT_CANCEL,
                            "key.esc",
                            "Editor",
                            "cancel",
                        );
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
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NID_LIST_SNIPPETS,
                        "key.nav",
                        "Snippets List",
                        "up",
                    );
                    return (true, false);
                }
                VK_DOWN if self.state.editor.is_none() => {
                    self.state.step_selection(1, SIDEBAR_ROWS);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NID_LIST_SNIPPETS,
                        "key.nav",
                        "Snippets List",
                        "down",
                    );
                    return (true, false);
                }
                VK_PRIOR if self.state.editor.is_none() => {
                    let moved = self.state.scroll_list(-(SIDEBAR_ROWS as i32), SIDEBAR_ROWS);
                    if moved {
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NID_LIST_SNIPPETS,
                            "key.scroll",
                            "Snippets List",
                            "page_up",
                        );
                    }
                    return (moved, false);
                }
                VK_NEXT if self.state.editor.is_none() => {
                    let moved = self.state.scroll_list(SIDEBAR_ROWS as i32, SIDEBAR_ROWS);
                    if moved {
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NID_LIST_SNIPPETS,
                            "key.scroll",
                            "Snippets List",
                            "page_down",
                        );
                    }
                    return (moved, false);
                }
                VK_BACK => {
                    let changed = self.state.backspace();
                    if changed {
                        self.state.sem_log.log_human(
                            ts,
                            NID_APP_CTL,
                            "key.edit",
                            "Input",
                            "backspace",
                        );
                    }
                    return (changed, false);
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
                        self.copy_to_clipboard(client, false, LogActor::Human);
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
                    let changed = self.state.type_char(c);
                    if changed {
                        self.state.sem_log.log_human(
                            ts,
                            NID_APP_CTL,
                            "key.edit",
                            "Input",
                            "type",
                        );
                    }
                    return (changed, false);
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
        let _ = ui.state.sem_log.flush_to_os(&mut client, win.wid);

        loop {
            let mut redraw = false;
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => {
                        ui.flush_storage(LogActor::App);
                        return 0;
                    }
                    UiEvent::CloseRequest(_) => {
                        ui.flush_storage(LogActor::Human);
                        ui.log_exit(&mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::SemanticAct(act) => {
                        let pre_tree = semantic::build_semantic_tree(
                            &ui.state,
                            ui.clipboard_cache.as_deref(),
                        );
                        let mut pending_effect = SemanticSideEffect::None;
                        let mut outer_log = core::mem::replace(
                            &mut ui.state.sem_log,
                            SemanticLogger::new("snipbox"),
                        );
                        let mutated = dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut outer_log,
                            now_ms(),
                            Some(&pre_tree),
                            |nid, action| {
                                let (outcome, effect) = semantic::handle_semantic_act_with_effect(
                                    &mut ui.state,
                                    nid,
                                    action,
                                );
                                if outcome == SemanticOutcome::Ok {
                                    pending_effect = effect;
                                }
                                outcome
                            },
                        );
                        semantic::merge_semantic_log(&mut outer_log, &ui.state.sem_log);
                        ui.state.sem_log = outer_log;

                        if mutated {
                            match pending_effect {
                                SemanticSideEffect::None => {}
                                SemanticSideEffect::Persist => ui.flush_storage(LogActor::Agent),
                                SemanticSideEffect::CopyExpanded => {
                                    ui.copy_to_clipboard(&mut client, false, LogActor::Agent);
                                }
                                SemanticSideEffect::CopyRaw => {
                                    ui.copy_to_clipboard(&mut client, true, LogActor::Agent);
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
                                SemanticSideEffect::ExportTxt => {
                                    ui.export_expanded_txt(LogActor::Agent);
                                }
                            }
                            ui.flush_storage(LogActor::Agent);
                            redraw = true;
                        }
                        let _ = ui.state.sem_log.flush_to_os(&mut client, win.wid);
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
                            ui.flush_storage(LogActor::Human);
                            ui.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= changed;
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if (p.buttons & MK_LBUTTON) != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                ui.flush_storage(LogActor::Human);
                                ui.log_exit(&mut client, win.wid, "close_button");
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
                                    ui.state.sem_log.log_human(
                                        now_ms(),
                                        semantic::NID_LIST_SNIPPETS,
                                        "wheel.scroll",
                                        "Snippets List",
                                        &format!("offset={}", ui.state.list_scroll),
                                    );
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
            let _ = ui.state.sem_log.flush_to_os(&mut client, win.wid);
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                ui.flush_storage(LogActor::App);
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let st = engine::AppState::new(None);
        println!("{}", semantic::schema_json(&st, None));
    }
}
