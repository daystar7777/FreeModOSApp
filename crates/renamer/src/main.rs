//! Batch Renamer — PowerRename-style native FreeModOS `uitk` Rust file utility.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod layout;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod semantic;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod state;
#[cfg(target_os = "none")]
mod fs_os;

#[cfg(target_os = "none")]
mod app {
    use crate::{
        engine::{
            deserialize_state, serialize_state, ApplyScope, CaseMode, NumberPos, PresetKind,
            PreviewStatus, SAMPLES_DIR, STATE_PATH,
        },
        fs_os,
        layout::{Hit, InputField, ROW_H, VISIBLE_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y},
        semantic::{self, NID_APP_CTL, NID_BTN_APPLY, NID_BTN_REFRESH, NID_BTN_UNDO, NID_CHK_SELECT_ALL, NID_INPUT_FIND, NID_INPUT_PATH, NID_LIST_PREVIEW},
        state::{now_ms, AppState, StatusTone},
    };
    use alloc::{format, string::String};
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
    use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
    use uitk::{
        desktop_theme, fonts, fonts::Weight, key_char, theme, vk_to_ascii, widgets, GuiClient,
        ShmWindow, UiEvent,
    };
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN,
        VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SPACE,
        VK_TAB, VK_UP, WS_VISIBLE,
    };

    const VK_F5: u16 = 0x74;
    const VK_A: u16 = 0x41;
    const VK_F: u16 = 0x46;
    const VK_L: u16 = 0x4C;
    const VK_U: u16 = 0x55;
    const VK_Z: u16 = 0x5A;

    struct App {
        state: AppState,
        backend: fs_os::OsBackend,
        hover: Option<Hit>,
        pressed: Option<Hit>,
        drag: Option<(i32, i32)>,
        semantic_hash: u64,
    }

    impl App {
        fn new() -> Self {
            let mut backend = fs_os::OsBackend;
            let raw_saved = fs_os::load_state_text();
            let had_saved_file = raw_saved.is_some();
            let saved = raw_saved.and_then(|txt| deserialize_state(&txt));
            let saved_ok = saved.is_some();
            let mut state = AppState::new(&mut backend, saved, syscall::ticks().max(1));
            let ts = now_ms();
            if saved_ok {
                state.sem_log.log_file(
                    ts,
                    LogActor::App,
                    "state.load",
                    STATE_PATH,
                    "restored rules & undo stack",
                );
            } else if had_saved_file {
                state.sem_log.log_error(
                    ts,
                    0,
                    "state.load",
                    STATE_PATH,
                    "corrupt saved state",
                );
            }
            Self {
                state,
                backend,
                hover: None,
                pressed: None,
                drag: None,
                semantic_hash: 0,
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
                "renamer",
                reason,
            );
            let _ = self.state.sem_log.flush_to_os(client, wid);
        }

        fn flush_persist(&mut self) {
            if self.state.persist_dirty {
                self.state.persist_dirty = false;
                let snap = self.state.persisted_snapshot();
                let data = serialize_state(&snap);
                let ts = now_ms();
                if fs_os::save_state_text(&data) {
                    self.state.sem_log.log_file(
                        ts,
                        LogActor::App,
                        "state.save",
                        STATE_PATH,
                        &format!("{}B", data.len()),
                    );
                } else {
                    self.state.sem_log.log_error(
                        ts,
                        0,
                        "state.save",
                        STATE_PATH,
                        "write failed",
                    );
                }
            }
        }

        fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            semantic::build_semantic_tree(&self.state)
                .commit_if_changed(client, win, &mut self.semantic_hash);
        }

        fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let shift = (mods & MOD_SHIFT) != 0;
            let ts = now_ms();

            if ctrl && vk == VK_Z {
                self.state.undo_last(&mut self.backend);
                self.state.sem_log.log_human(ts, NID_BTN_UNDO, "shortcut", "Ctrl+Z", "undo");
                return true;
            }
            if ctrl && vk == VK_RETURN {
                self.state.apply_rename(&mut self.backend);
                self.state.sem_log.log_human(ts, NID_BTN_APPLY, "shortcut", "Ctrl+Enter", "apply");
                return true;
            }
            if ctrl && vk == VK_F {
                self.state.focus_input(InputField::Find);
                self.state.sem_log.log_human(ts, NID_INPUT_FIND, "shortcut", "Ctrl+F", "focus find");
                return true;
            }
            if ctrl && vk == VK_L {
                self.state.focus_input(InputField::Path);
                self.state.sem_log.log_human(ts, NID_INPUT_PATH, "shortcut", "Ctrl+L", "focus path");
                return true;
            }
            if vk == VK_F5 {
                self.state.load_current_dir(&mut self.backend, true);
                self.state.sem_log.log_human(ts, NID_BTN_REFRESH, "shortcut", "F5", "refresh");
                return true;
            }
            if vk == VK_TAB {
                let next = match (self.state.focused_input, shift) {
                    (Some(f), false) => f.next(),
                    (Some(f), true) => f.prev(),
                    (None, false) => InputField::Find,
                    (None, true) => InputField::Suffix,
                };
                self.state.focus_input(next);
                let (nid, lbl) = semantic::hit_node_info(Hit::Input(next));
                self.state.sem_log.log_human(ts, nid, "key.focus", lbl, "tab");
                return true;
            }
            if vk == VK_ESCAPE {
                if let Some(field) = self.state.focused_input {
                    if field == InputField::Path && self.state.path_edit != self.state.dir {
                        self.state.path_edit = self.state.dir.clone();
                        self.state.set_status(StatusTone::Info, "Path edit cancelled.");
                    }
                    self.state.focused_input = None;
                    let (nid, lbl) = semantic::hit_node_info(Hit::Input(field));
                    self.state.sem_log.log_human(ts, nid, "key.blur", lbl, "esc");
                    return true;
                }
                if self.state.filter_changed_only {
                    self.state.filter_changed_only = false;
                    self.state.scroll = 0;
                    self.state.recompute();
                    self.state.set_status(
                        StatusTone::Info,
                        format!("Filter cleared: showing all {} items.", self.state.summary.total),
                    );
                    self.state.sem_log.log_human(ts, semantic::NID_FILTER_ALL, "key.filter", "Filter: All", "esc");
                    return true;
                }
                return false;
            }

            if let Some(field) = self.state.focused_input {
                return self.handle_input_key(field, vk, mods, input);
            }

            if ctrl && vk == VK_A {
                self.state.toggle_select_all();
                self.state.sem_log.log_human(
                    ts,
                    NID_CHK_SELECT_ALL,
                    "shortcut",
                    "Ctrl+A",
                    &format!("{} selected", self.state.summary.selected),
                );
                return true;
            }

            let vis_len = self.state.visible_indices().len();
            match vk {
                VK_UP => {
                    if vis_len > 0 {
                        let cur = self.state.focused_row.unwrap_or(0);
                        let next = cur.saturating_sub(1);
                        self.state.focused_row = Some(next);
                        if next < self.state.scroll {
                            self.state.scroll = next;
                        }
                        self.state.sem_log.log_human(
                            ts,
                            NID_LIST_PREVIEW,
                            "key.nav",
                            "Live Preview Table",
                            &format!("row={next}"),
                        );
                        return true;
                    }
                }
                VK_DOWN => {
                    if vis_len > 0 {
                        let cur = self.state.focused_row.unwrap_or(0);
                        let next = (cur + 1).min(vis_len - 1);
                        self.state.focused_row = Some(next);
                        if next >= self.state.scroll + VISIBLE_ROWS {
                            self.state.scroll = next + 1 - VISIBLE_ROWS;
                        }
                        self.state.sem_log.log_human(
                            ts,
                            NID_LIST_PREVIEW,
                            "key.nav",
                            "Live Preview Table",
                            &format!("row={next}"),
                        );
                        return true;
                    }
                }
                VK_HOME => {
                    if vis_len > 0 {
                        self.state.focused_row = Some(0);
                        self.state.scroll = 0;
                        self.state.sem_log.log_human(ts, NID_LIST_PREVIEW, "key.nav", "Live Preview Table", "home");
                        return true;
                    }
                }
                VK_END => {
                    if vis_len > 0 {
                        let last = vis_len - 1;
                        self.state.focused_row = Some(last);
                        self.state.scroll = vis_len.saturating_sub(VISIBLE_ROWS);
                        self.state.sem_log.log_human(ts, NID_LIST_PREVIEW, "key.nav", "Live Preview Table", "end");
                        return true;
                    }
                }
                VK_PRIOR => {
                    if vis_len > 0 {
                        self.state.scroll = self.state.scroll.saturating_sub(VISIBLE_ROWS);
                        self.state.focused_row = Some(self.state.scroll);
                        self.state.sem_log.log_human(ts, NID_LIST_PREVIEW, "key.scroll", "Live Preview Table", "pgup");
                        return true;
                    }
                }
                VK_NEXT => {
                    if vis_len > 0 {
                        let max_s = vis_len.saturating_sub(VISIBLE_ROWS);
                        self.state.scroll = (self.state.scroll + VISIBLE_ROWS).min(max_s);
                        self.state.focused_row = Some(self.state.scroll.min(vis_len - 1));
                        self.state.sem_log.log_human(ts, NID_LIST_PREVIEW, "key.scroll", "Live Preview Table", "pgdn");
                        return true;
                    }
                }
                VK_SPACE => {
                    if let Some(row_pos) = self.state.focused_row {
                        let _ = self.state.toggle_row_at_visible_pos(row_pos);
                        self.state.sem_log.log_human(
                            ts,
                            NID_LIST_PREVIEW,
                            "key.toggle",
                            "Live Preview Table",
                            &format!("row={row_pos}"),
                        );
                        return true;
                    }
                }
                VK_RETURN => {
                    if let Some(row_pos) = self.state.focused_row {
                        let ok = self
                            .state
                            .activate_row_at_visible_pos(&mut self.backend, row_pos);
                        if ok {
                            self.state.sem_log.log_human(
                                ts,
                                NID_LIST_PREVIEW,
                                "key.activate",
                                "Live Preview Table",
                                &format!("row={row_pos}"),
                            );
                        }
                        return ok;
                    }
                }
                _ => {}
            }
            false
        }

        fn handle_input_key(&mut self, field: InputField, vk: u16, mods: u32, input: u32) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let max_len = if field == InputField::Path { 180 } else { 80 };
            let (nid, lbl) = semantic::hit_node_info(Hit::Input(field));
            let ts = now_ms();
            let mut changed = false;

            if ctrl && vk == VK_U {
                let s = self.state.active_text_mut(field);
                if !s.is_empty() {
                    s.clear();
                    self.state.caret = 0;
                    changed = true;
                }
                if changed {
                    if field != InputField::Path {
                        self.state.active_preset = None;
                        self.state.recompute();
                        self.state.refresh_default_status();
                        self.state.persist_dirty = true;
                    }
                    self.state.sem_log.log_human(ts, nid, "text.clear", lbl, "");
                }
                return changed;
            }

            match vk {
                VK_RETURN => {
                    if field == InputField::Path {
                        let target = self.state.path_edit.clone();
                        self.state.focused_input = None;
                        self.state.navigate_to(&mut self.backend, &target);
                        self.state.sem_log.log_human(ts, nid, "text.commit", lbl, &target);
                    } else {
                        let cur = String::from(self.state.active_text_ref(field));
                        self.state.focused_input = None;
                        self.state.sem_log.log_human(ts, nid, "text.commit", lbl, &cur);
                    }
                    return true;
                }
                VK_LEFT => {
                    let s = self.state.active_text_ref(field);
                    if self.state.caret > 0 {
                        let mut c = self.state.caret.min(s.len()) - 1;
                        while c > 0 && !s.is_char_boundary(c) {
                            c -= 1;
                        }
                        self.state.caret = c;
                    }
                    return true;
                }
                VK_RIGHT => {
                    let s = self.state.active_text_ref(field);
                    if self.state.caret < s.len() {
                        let mut c = self.state.caret + 1;
                        while c < s.len() && !s.is_char_boundary(c) {
                            c += 1;
                        }
                        self.state.caret = c;
                    }
                    return true;
                }
                VK_HOME => {
                    self.state.caret = 0;
                    return true;
                }
                VK_END => {
                    self.state.caret = self.state.active_text_ref(field).len();
                    return true;
                }
                VK_BACK => {
                    let caret = self.state.caret;
                    let s = self.state.active_text_mut(field);
                    let pos = caret.min(s.len());
                    if pos > 0 {
                        let mut start = pos - 1;
                        while start > 0 && !s.is_char_boundary(start) {
                            start -= 1;
                        }
                        s.drain(start..pos);
                        self.state.caret = start;
                        changed = true;
                    }
                }
                VK_DELETE => {
                    let caret = self.state.caret;
                    let s = self.state.active_text_mut(field);
                    let pos = caret.min(s.len());
                    if pos < s.len() {
                        let mut end = pos + 1;
                        while end < s.len() && !s.is_char_boundary(end) {
                            end += 1;
                        }
                        s.drain(pos..end);
                        changed = true;
                    }
                }
                _ => {
                    let ch = key_char(vk, mods, input).or_else(|| {
                        vk_to_ascii(vk, mods)
                            .filter(|&b| (0x20..=0x7E).contains(&b))
                            .map(|b| b as char)
                    });
                    if let Some(c) = ch {
                        let caret = self.state.caret;
                        let s = self.state.active_text_mut(field);
                        if s.len() + c.len_utf8() <= max_len {
                            let pos = caret.min(s.len());
                            s.insert(pos, c);
                            self.state.caret = pos + c.len_utf8();
                            changed = true;
                        }
                    }
                }
            }

            if changed {
                if field != InputField::Path {
                    self.state.active_preset = None;
                    self.state.recompute();
                    self.state.refresh_default_status();
                    self.state.persist_dirty = true;
                }
                let cur = String::from(self.state.active_text_ref(field));
                self.state.sem_log.log_human(ts, nid, "text.edit", lbl, &cur);
            }
            changed
        }

        fn draw(&self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let mut surf = client.surface_mut(win);
            let appearance = desktop_theme();
            let p = appearance.palette();
            let c = Color::from_xrgb_u32;

            let bg_bar = c(p.bar);
            let bg_surface = c(p.surface);
            let bg_raised = c(p.raised);
            let bg_inset = c(p.inset);
            let line = c(p.line);
            let text = c(p.text);
            let muted = c(p.muted);
            let accent = c(p.accent);
            let selection = c(p.selection);
            let on_sel = c(p.on_selection);
            let danger = c(p.danger);
            let emerald = theme::SUCCESS;
            let amber = theme::AMBER;
            let sky = theme::ACCENT;
            let st = &self.state;
            let l = &st.layout;

            widgets::draw_window_frame_themed(
                &mut surf,
                font,
                "Batch Renamer",
                win.active,
                true,
                appearance,
            );

            // 1. Top Navigation & Path Bar
            surf.fill_rect(l.topbar, bg_bar);
            surf.fill_rect(
                Rect::new(l.topbar.left, l.topbar.bottom - 1, l.topbar.right, l.topbar.bottom),
                line,
            );

            let in_samples = st.dir.eq_ignore_ascii_case(SAMPLES_DIR);
            let in_home = st.dir.eq_ignore_ascii_case("/home");
            self.draw_pill(
                &mut surf,
                font,
                l.nav_samples,
                "Samples",
                in_samples,
                self.hover == Some(Hit::NavSamples),
                14,
            );
            self.draw_pill(
                &mut surf,
                font,
                l.nav_home,
                "/home",
                in_home,
                self.hover == Some(Hit::NavHome),
                14,
            );
            if in_home {
                surf.fill_rounded_rect(l.nav_up, 5, bg_inset);
                surf.draw_rounded_outline(l.nav_up, 5, line);
                draw_centered_text(&mut surf, font, Weight::Regular, 14, l.nav_up, "Up", muted);
            } else {
                self.draw_pill(
                    &mut surf,
                    font,
                    l.nav_up,
                    "Up",
                    false,
                    self.hover == Some(Hit::NavUp),
                    14,
                );
            }
            self.draw_input_box(
                &mut surf,
                font,
                l.input_path,
                &st.path_edit,
                "/home/...",
                st.focused_input == Some(InputField::Path),
            );
            self.draw_pill(
                &mut surf,
                font,
                l.btn_refresh,
                "Refresh",
                false,
                self.hover == Some(Hit::BtnRefresh),
                14,
            );
            self.draw_pill(
                &mut surf,
                font,
                l.btn_reset_lab,
                "Reset Lab",
                false,
                self.hover == Some(Hit::BtnResetLab),
                14,
            );

            // 2. Left Panel — Rules & Presets Card
            surf.fill_rounded_rect(l.left_panel, 8, bg_raised);
            surf.draw_rounded_outline(l.left_panel, 8, line);

            let lclip = l.left_panel;
            fonts::draw_text(&mut surf, font, Weight::Bold, 12, 22, 84, "PRESETS", muted, lclip);
            for (i, preset) in PresetKind::ALL.iter().enumerate() {
                let active = st.active_preset == Some(*preset);
                let hov = self.hover == Some(Hit::Preset(*preset));
                self.draw_pill(&mut surf, font, l.presets[i], preset.label(), active, hov, 12);
            }

            // Divider 1
            surf.fill_rect(Rect::new(20, 154, 276, 155), line);

            // Find & Replace
            fonts::draw_text(&mut surf, font, Weight::Bold, 12, 22, 157, "FIND", muted, lclip);
            self.draw_input_box(
                &mut surf,
                font,
                l.input_find,
                &st.rule.find,
                if st.rule.use_wildcards {
                    "e.g. IMG_*_*"
                } else {
                    "Text to find..."
                },
                st.focused_input == Some(InputField::Find),
            );
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Bold,
                12,
                22,
                201,
                "REPLACE WITH",
                muted,
                lclip,
            );
            self.draw_input_box(
                &mut surf,
                font,
                l.input_replace,
                &st.rule.replace,
                if st.rule.use_wildcards {
                    "e.g. trip_$2_$1"
                } else {
                    "Replacement text..."
                },
                st.focused_input == Some(InputField::Replace),
            );

            self.draw_checkbox(
                &mut surf,
                font,
                l.toggle_match_case,
                "Match case",
                st.rule.case_sensitive,
                self.hover == Some(Hit::ToggleMatchCase),
            );
            self.draw_checkbox(
                &mut surf,
                font,
                l.toggle_wildcards,
                "Wildcard * ?",
                st.rule.use_wildcards,
                self.hover == Some(Hit::ToggleWildcards),
            );

            // Divider 2
            surf.fill_rect(Rect::new(20, 272, 276, 273), line);

            // Prefix & Suffix
            fonts::draw_text(&mut surf, font, Weight::Bold, 12, 22, 275, "PREFIX", muted, lclip);
            fonts::draw_text(&mut surf, font, Weight::Bold, 12, 152, 275, "SUFFIX", muted, lclip);
            self.draw_input_box(
                &mut surf,
                font,
                l.input_prefix,
                &st.rule.prefix,
                "Before stem",
                st.focused_input == Some(InputField::Prefix),
            );
            self.draw_input_box(
                &mut surf,
                font,
                l.input_suffix,
                &st.rule.suffix,
                "After stem",
                st.focused_input == Some(InputField::Suffix),
            );

            // Divider 3
            surf.fill_rect(Rect::new(20, 321, 276, 322), line);

            // Case & Scope
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Bold,
                12,
                22,
                325,
                "CASE TRANSFORM",
                muted,
                lclip,
            );
            for (i, mode) in CaseMode::ALL.iter().enumerate() {
                self.draw_pill(
                    &mut surf,
                    font,
                    l.case_btns[i],
                    mode.label(),
                    st.rule.case_mode == *mode,
                    self.hover == Some(Hit::Case(*mode)),
                    12,
                );
            }
            fonts::draw_text(&mut surf, font, Weight::Bold, 12, 22, 395, "SCOPE", muted, lclip);
            for (i, scope) in ApplyScope::ALL.iter().enumerate() {
                self.draw_pill(
                    &mut surf,
                    font,
                    l.scope_btns[i],
                    scope.label(),
                    st.rule.scope == *scope,
                    self.hover == Some(Hit::Scope(*scope)),
                    12,
                );
            }

            // Divider 4
            surf.fill_rect(Rect::new(20, 419, 276, 420), line);

            // Numbering
            fonts::draw_text(&mut surf, font, Weight::Bold, 12, 22, 428, "INDEX", muted, lclip);
            for (i, pos) in NumberPos::ALL.iter().enumerate() {
                self.draw_pill(
                    &mut surf,
                    font,
                    l.num_pos_btns[i],
                    pos.label(),
                    st.rule.num_pos == *pos,
                    self.hover == Some(Hit::NumPos(*pos)),
                    12,
                );
            }

            // Start & Pad steppers (subtle dimming when Index is Off)
            let num_active = st.rule.num_pos != NumberPos::Off;
            let val_ink = if num_active { text } else { muted };
            fonts::draw_text(&mut surf, font, Weight::Regular, 12, 22, 455, "Start", muted, lclip);
            self.draw_pill(
                &mut surf,
                font,
                l.num_start_dec,
                "-",
                false,
                self.hover == Some(Hit::NumStartDec),
                14,
            );
            surf.fill_rounded_rect(l.num_start_val, 4, bg_inset);
            surf.draw_rounded_outline(l.num_start_val, 4, if num_active { accent } else { line });
            let start_str = format!("{}", st.rule.num_start);
            draw_centered_text(
                &mut surf,
                font,
                if num_active { Weight::Bold } else { Weight::Regular },
                12,
                l.num_start_val,
                &start_str,
                val_ink,
            );
            self.draw_pill(
                &mut surf,
                font,
                l.num_start_inc,
                "+",
                false,
                self.hover == Some(Hit::NumStartInc),
                14,
            );

            fonts::draw_text(&mut surf, font, Weight::Regular, 12, 158, 455, "Pad", muted, lclip);
            self.draw_pill(
                &mut surf,
                font,
                l.num_pad_dec,
                "-",
                false,
                self.hover == Some(Hit::NumPadDec),
                14,
            );
            surf.fill_rounded_rect(l.num_pad_val, 4, bg_inset);
            surf.draw_rounded_outline(l.num_pad_val, 4, if num_active { accent } else { line });
            let pad_str = format!("{}", st.rule.num_pad);
            draw_centered_text(
                &mut surf,
                font,
                if num_active { Weight::Bold } else { Weight::Regular },
                12,
                l.num_pad_val,
                &pad_str,
                val_ink,
            );
            self.draw_pill(
                &mut surf,
                font,
                l.num_pad_inc,
                "+",
                false,
                self.hover == Some(Hit::NumPadInc),
                14,
            );

            self.draw_checkbox(
                &mut surf,
                font,
                l.toggle_include_dirs,
                "Include folders in rename",
                st.rule.include_dirs,
                self.hover == Some(Hit::ToggleIncludeDirs),
            );

            // 3. Right Panel — Live Preview Table
            surf.fill_rounded_rect(l.right_panel, 8, bg_inset);
            surf.draw_rounded_outline(l.right_panel, 8, line);

            // Preview header strip
            surf.fill_rect(l.preview_header, bg_raised);
            surf.fill_rect(
                Rect::new(
                    l.preview_header.left,
                    l.preview_header.bottom - 1,
                    l.preview_header.right,
                    l.preview_header.bottom,
                ),
                line,
            );

            // Select-all checkbox (16x16 visual centered inside 24x24 hit target)
            let all_sel = st.all_selectable_selected();
            let sel_visual =
                Rect::from_xywh(l.select_all_box.left + 4, l.select_all_box.top + 4, 16, 16);
            draw_box_check(
                &mut surf,
                sel_visual,
                all_sel,
                self.hover == Some(Hit::ToggleSelectAll),
                bg_inset,
                line,
                selection,
                on_sel,
                accent,
            );

            // Summary badges
            let hdr_clip = l.summary_badge_area;
            let mut bx = 334;
            let items_lbl = format!("{} items", st.summary.total);
            bx = fonts::draw_text(
                &mut surf,
                font,
                Weight::Bold,
                14,
                bx,
                89,
                &items_lbl,
                text,
                hdr_clip,
            ) + 10;

            let ready_lbl = format!("{} ready", st.summary.ready);
            let ready_w = fonts::text_width(Weight::Bold, 12, &ready_lbl) + 14;
            let ready_rect = Rect::from_xywh(bx, 87, ready_w, 20);
            if st.summary.ready > 0 {
                surf.fill_rounded_rect_alpha(ready_rect, 10, emerald, 40);
                surf.draw_rounded_outline(ready_rect, 10, emerald);
                draw_centered_text(&mut surf, font, Weight::Bold, 12, ready_rect, &ready_lbl, emerald);
            } else {
                surf.fill_rounded_rect(ready_rect, 10, bg_surface);
                surf.draw_rounded_outline(ready_rect, 10, line);
                draw_centered_text(&mut surf, font, Weight::Regular, 12, ready_rect, &ready_lbl, muted);
            }
            bx += ready_w + 8;

            if st.summary.collisions > 0 {
                let err_lbl = format!("{} conflict", st.summary.collisions);
                let ew = fonts::text_width(Weight::Bold, 12, &err_lbl) + 14;
                let er = Rect::from_xywh(bx, 87, ew, 20);
                surf.fill_rounded_rect_alpha(er, 10, danger, 45);
                surf.draw_rounded_outline(er, 10, danger);
                draw_centered_text(&mut surf, font, Weight::Bold, 12, er, &err_lbl, danger);
            } else if st.summary.invalid > 0 {
                let err_lbl = format!("{} invalid", st.summary.invalid);
                let ew = fonts::text_width(Weight::Bold, 12, &err_lbl) + 14;
                let er = Rect::from_xywh(bx, 87, ew, 20);
                surf.fill_rounded_rect_alpha(er, 10, amber, 45);
                surf.draw_rounded_outline(er, 10, amber);
                draw_centered_text(&mut surf, font, Weight::Bold, 12, er, &err_lbl, amber);
            }

            // Filter & sort pills
            self.draw_pill(
                &mut surf,
                font,
                l.filter_all,
                "All",
                !st.filter_changed_only,
                self.hover == Some(Hit::FilterAll),
                12,
            );
            self.draw_pill(
                &mut surf,
                font,
                l.filter_changed,
                "Changed",
                st.filter_changed_only,
                self.hover == Some(Hit::FilterChanged),
                12,
            );
            self.draw_pill(
                &mut surf,
                font,
                l.sort_btn,
                if st.sort_asc { "A-Z" } else { "Z-A" },
                false,
                self.hover == Some(Hit::ToggleSort),
                12,
            );

            // Table column headers
            surf.fill_rect(l.table_cols, bg_surface);
            surf.fill_rect(
                Rect::new(
                    l.table_cols.left,
                    l.table_cols.bottom - 1,
                    l.table_cols.right,
                    l.table_cols.bottom,
                ),
                line,
            );
            let col_y = l.table_cols.top + (l.table_cols.height() - FONT_H) / 2;
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Bold,
                12,
                334,
                col_y,
                "CURRENT NAME",
                muted,
                l.table_cols,
            );
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Bold,
                12,
                526,
                col_y,
                "NEW NAME (LIVE PREVIEW)",
                accent,
                l.table_cols,
            );
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Bold,
                12,
                740,
                col_y,
                "STATUS",
                muted,
                l.table_cols,
            );

            // Table rows
            let vis = st.visible_indices();
            if vis.is_empty() {
                let msg = if st.filter_changed_only {
                    "No items match the current rename rule."
                } else {
                    "This folder is empty."
                };
                draw_centered_text(&mut surf, font, Weight::Regular, 14, l.table_body, msg, muted);
            } else {
                let list_has_focus = st.focused_input.is_none();
                for slot in 0..VISIBLE_ROWS {
                    let Some(&pidx) = vis.get(st.scroll + slot) else {
                        break;
                    };
                    let Some(row) = st.preview.get(pidx) else {
                        break;
                    };
                    let rrect = l.row_rect(slot);
                    let is_hovered = matches!(
                        self.hover,
                        Some(Hit::RowCheck(i) | Hit::RowBody(i)) if i == slot
                    );
                    let is_focused = st.focused_row == Some(st.scroll + slot);

                    let row_bg = if is_focused {
                        if list_has_focus {
                            Color::rgb(
                                ((bg_raised.r as u16 * 3 + selection.r as u16) / 4) as u8,
                                ((bg_raised.g as u16 * 3 + selection.g as u16) / 4) as u8,
                                ((bg_raised.b as u16 * 3 + selection.b as u16) / 4) as u8,
                            )
                        } else {
                            bg_raised
                        }
                    } else if is_hovered {
                        bg_raised
                    } else if slot % 2 == 1 {
                        bg_surface
                    } else {
                        bg_inset
                    };
                    surf.fill_rect(rrect, row_bg);

                    // Left status accent stripe for ready / error rows
                    let stripe = match row.status {
                        PreviewStatus::Ready => Some(emerald),
                        PreviewStatus::Collision => Some(danger),
                        PreviewStatus::InvalidName => Some(amber),
                        _ => None,
                    };
                    if let Some(sc) = stripe {
                        surf.fill_rect(
                            Rect::from_xywh(rrect.left, rrect.top + 3, 3, ROW_H - 6),
                            sc,
                        );
                    }

                    // Row checkbox
                    let can_check = !row.protected && (!row.is_dir || st.rule.include_dirs);
                    if can_check {
                        draw_box_check(
                            &mut surf,
                            l.row_check_rect(slot),
                            row.selected,
                            self.hover == Some(Hit::RowCheck(slot)),
                            bg_inset,
                            line,
                            selection,
                            on_sel,
                            accent,
                        );
                    } else if row.is_dir {
                        let fc = if row.protected { muted } else { amber };
                        let cr = l.row_check_rect(slot);
                        surf.fill_rounded_rect(Rect::from_xywh(cr.left + 1, cr.top + 2, 7, 4), 1, fc);
                        surf.fill_rounded_rect(
                            Rect::from_xywh(cr.left + 1, cr.top + 4, 14, 10),
                            2,
                            fc,
                        );
                    }

                    let ty = rrect.top + (ROW_H - FONT_H) / 2;
                    let old_clip = Rect::new(334, rrect.top, 506, rrect.bottom);
                    let old_ink = if row.protected || (!row.selected && !row.is_dir) {
                        muted
                    } else {
                        text
                    };
                    let old_disp = truncate_text(&row.old_name, Weight::Regular, 14, 168);
                    fonts::draw_text(
                        &mut surf,
                        font,
                        Weight::Regular,
                        14,
                        334,
                        ty,
                        &old_disp,
                        old_ink,
                        old_clip,
                    );

                    // Arrow glyph
                    let arrow_col = match row.status {
                        PreviewStatus::Ready => emerald,
                        PreviewStatus::Collision => danger,
                        PreviewStatus::InvalidName => amber,
                        _ => muted,
                    };
                    fonts::draw_text(
                        &mut surf,
                        font,
                        Weight::Bold,
                        12,
                        508,
                        ty,
                        "->",
                        arrow_col,
                        Rect::new(506, rrect.top, 524, rrect.bottom),
                    );

                    // New preview name (widened by +9px for longer numbered names)
                    let new_clip = Rect::new(526, rrect.top, 725, rrect.bottom);
                    let (new_ink, new_weight) = match row.status {
                        PreviewStatus::Ready => (emerald, Weight::Bold),
                        PreviewStatus::Collision => (danger, Weight::Bold),
                        PreviewStatus::InvalidName => (amber, Weight::Bold),
                        _ => (muted, Weight::Regular),
                    };
                    let new_disp = truncate_text(&row.new_name, new_weight, 14, 195);
                    fonts::draw_text(
                        &mut surf,
                        font,
                        new_weight,
                        14,
                        526,
                        ty,
                        &new_disp,
                        new_ink,
                        new_clip,
                    );

                    // Status pill
                    let pill_r = Rect::from_xywh(727, rrect.top + 5, 70, 18);
                    let (p_fg, p_alpha) = match row.status {
                        PreviewStatus::Ready => (emerald, 36u8),
                        PreviewStatus::Collision => (danger, 44u8),
                        PreviewStatus::InvalidName => (amber, 44u8),
                        PreviewStatus::SkippedDir => (sky, 32u8),
                        _ => (muted, 0u8),
                    };
                    if p_alpha > 0 {
                        surf.fill_rounded_rect_alpha(pill_r, 9, p_fg, p_alpha);
                        surf.draw_rounded_outline(pill_r, 9, p_fg);
                    }
                    draw_centered_text(
                        &mut surf,
                        font,
                        Weight::Bold,
                        12,
                        pill_r,
                        row.status.badge(),
                        p_fg,
                    );

                    // Row bottom hairline
                    surf.fill_rect(
                        Rect::new(rrect.left, rrect.bottom - 1, rrect.right, rrect.bottom),
                        bg_bar,
                    );
                }
            }

            // Scrollbar (if needed)
            if vis.len() > VISIBLE_ROWS {
                let tr = l.scrollbar_track;
                surf.fill_rounded_rect(tr, 3, bg_bar);
                let th = tr.height();
                let thumb_h = ((th as usize * VISIBLE_ROWS) / vis.len()).max(24) as i32;
                let max_s = (vis.len() - VISIBLE_ROWS).max(1);
                let thumb_y = tr.top + (((th - thumb_h) as usize * st.scroll) / max_s) as i32;
                surf.fill_rounded_rect(
                    Rect::from_xywh(tr.left, thumb_y, tr.width(), thumb_h),
                    3,
                    line,
                );
            }

            // Preview footer detail strip (identical text mirrored into semantic NID_LBL_INSPECTOR)
            surf.fill_rect(l.preview_footer, bg_surface);
            surf.fill_rect(
                Rect::new(
                    l.preview_footer.left,
                    l.preview_footer.top,
                    l.preview_footer.right,
                    l.preview_footer.top + 1,
                ),
                line,
            );
            let ft_clip = Rect::new(
                l.preview_footer.left + 10,
                l.preview_footer.top + 2,
                l.preview_footer.right - 10,
                l.preview_footer.bottom - 2,
            );
            let footer_text = truncate_text(&st.footer_text(), Weight::Regular, 12, ft_clip.width());
            let ft_y = l.preview_footer.top + (l.preview_footer.height() - FONT_H) / 2;
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Regular,
                12,
                ft_clip.left,
                ft_y,
                &footer_text,
                muted,
                ft_clip,
            );

            // 4. Bottom Action & Status Bar
            surf.fill_rect(l.bottom_bar, bg_bar);
            surf.fill_rect(
                Rect::new(
                    l.bottom_bar.left,
                    l.bottom_bar.top,
                    l.bottom_bar.right,
                    l.bottom_bar.top + 1,
                ),
                line,
            );

            let dot_color = match st.status_tone {
                StatusTone::Ok => emerald,
                StatusTone::Info => sky,
                StatusTone::Warn => amber,
                StatusTone::Error => danger,
            };
            surf.fill_circle(24, 535, 5, dot_color, l.bottom_bar);
            let st_clip = l.status_area;
            let st_y = 535 - FONT_H / 2;
            let st_disp = truncate_text(&st.status_msg, Weight::Regular, 14, st_clip.width());
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Regular,
                14,
                st_clip.left,
                st_y,
                &st_disp,
                text,
                st_clip,
            );

            // Undo button
            let has_undo = !st.undo_stack.is_empty();
            let undo_lbl = st.undo_button_label();
            let undo_bg = if has_undo {
                if self.hover == Some(Hit::BtnUndo) {
                    Color::rgb(
                        bg_raised.r.saturating_add(16),
                        bg_raised.g.saturating_add(16),
                        bg_raised.b.saturating_add(16),
                    )
                } else {
                    bg_raised
                }
            } else {
                bg_inset
            };
            surf.fill_rounded_rect(l.btn_undo, 6, undo_bg);
            surf.draw_rounded_outline(l.btn_undo, 6, if has_undo { accent } else { line });
            draw_centered_text(
                &mut surf,
                font,
                if has_undo { Weight::Bold } else { Weight::Regular },
                14,
                l.btn_undo,
                &undo_lbl,
                if has_undo { text } else { muted },
            );

            // Primary Apply button
            let can_apply = st.summary.can_apply();
            let apply_lbl = st.apply_button_label();
            if can_apply {
                let fill = if self.hover == Some(Hit::BtnApply) {
                    accent
                } else {
                    selection
                };
                surf.fill_rounded_rect(l.btn_apply, 6, fill);
                surf.draw_rounded_outline(l.btn_apply, 6, accent);
                draw_centered_text(&mut surf, font, Weight::Bold, 14, l.btn_apply, &apply_lbl, on_sel);
            } else {
                let (border_c, text_c, weight) = if st.summary.collisions > 0 {
                    (danger, danger, Weight::Bold)
                } else if st.summary.invalid > 0 {
                    (amber, amber, Weight::Bold)
                } else {
                    (line, muted, Weight::Regular)
                };
                surf.fill_rounded_rect(l.btn_apply, 6, bg_inset);
                surf.draw_rounded_outline(l.btn_apply, 6, border_c);
                draw_centered_text(&mut surf, font, weight, 14, l.btn_apply, &apply_lbl, text_c);
            }

            drop(surf);
            let _ = client.commit_full(win);
        }

        fn draw_pill(
            &self,
            surf: &mut SurfaceMut<'_>,
            font: &Font8x16<'_>,
            rect: Rect,
            label: &str,
            active: bool,
            hovered: bool,
            px: u16,
        ) {
            let appearance = desktop_theme();
            let p = appearance.palette();
            let c = Color::from_xrgb_u32;
            let (bg, border, fg) = if active {
                (c(p.selection), c(p.accent), c(p.on_selection))
            } else if hovered {
                let r = c(p.raised);
                (
                    Color::rgb(
                        r.r.saturating_add(16),
                        r.g.saturating_add(18),
                        r.b.saturating_add(22),
                    ),
                    c(p.accent),
                    c(p.text),
                )
            } else {
                (c(p.surface), c(p.line), c(p.text))
            };
            surf.fill_rounded_rect(rect, 5, bg);
            surf.draw_rounded_outline(rect, 5, border);
            let weight = if active { Weight::Bold } else { Weight::Regular };
            draw_centered_text(surf, font, weight, px, rect, label, fg);
        }

        fn draw_input_box(
            &self,
            surf: &mut SurfaceMut<'_>,
            font: &Font8x16<'_>,
            rect: Rect,
            value: &str,
            placeholder: &str,
            focused: bool,
        ) {
            let appearance = desktop_theme();
            let p = appearance.palette();
            let c = Color::from_xrgb_u32;
            surf.fill_rounded_rect(rect, 5, c(p.inset));
            surf.draw_rounded_outline(rect, 5, c(if focused { p.accent } else { p.line }));
            if focused {
                // Crisp 2px accent focus ring for clear visual keyboard focus indication
                let inner_ring = Rect::new(
                    rect.left + 1,
                    rect.top + 1,
                    rect.right - 1,
                    rect.bottom - 1,
                );
                surf.draw_rounded_outline(inner_ring, 4, c(p.accent));
            }
            let inner = Rect::new(rect.left + 7, rect.top + 2, rect.right - 7, rect.bottom - 2);
            let ty = rect.top + (rect.height() - FONT_H) / 2;

            if value.is_empty() && !focused {
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Regular,
                    14,
                    inner.left,
                    ty,
                    placeholder,
                    c(p.muted),
                    inner,
                );
                return;
            }

            let caret_byte = self.state.caret.min(value.len());
            let caret_px = if focused {
                fonts::text_width(Weight::Regular, 14, &value[..caret_byte])
            } else {
                0
            };
            let max_w = inner.width().max(8);
            let scroll_x = if focused && caret_px > max_w - 6 {
                caret_px - (max_w - 6)
            } else {
                0
            };

            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                14,
                inner.left - scroll_x,
                ty,
                value,
                c(p.text),
                inner,
            );

            if focused {
                let cx = (inner.left + caret_px - scroll_x).clamp(inner.left, inner.right - 2);
                surf.fill_rect(
                    Rect::from_xywh(cx, rect.top + 4, 2, rect.height() - 8),
                    c(p.accent),
                );
            }
        }

        fn draw_checkbox(
            &self,
            surf: &mut SurfaceMut<'_>,
            font: &Font8x16<'_>,
            rect: Rect,
            label: &str,
            checked: bool,
            hovered: bool,
        ) {
            let appearance = desktop_theme();
            let p = appearance.palette();
            let c = Color::from_xrgb_u32;
            let box_r = Rect::from_xywh(rect.left, rect.top + 2, 16, 16);
            draw_box_check(
                surf,
                box_r,
                checked,
                hovered,
                c(p.inset),
                c(p.muted),
                c(p.selection),
                c(p.on_selection),
                c(p.accent),
            );
            let ty = rect.top + (rect.height() - FONT_H) / 2;
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                box_r.right + 6,
                ty,
                label,
                if checked || hovered {
                    c(p.text)
                } else {
                    c(p.muted)
                },
                rect,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_box_check(
        surf: &mut SurfaceMut<'_>,
        r: Rect,
        checked: bool,
        hovered: bool,
        bg_unchecked: Color,
        border: Color,
        bg_checked: Color,
        mark: Color,
        accent: Color,
    ) {
        surf.fill_rounded_rect(r, 4, if checked { bg_checked } else { bg_unchecked });
        surf.draw_rounded_outline(r, 4, if checked || hovered { accent } else { border });
        if checked {
            let x0 = r.left + (r.width() - 10) / 2;
            let y0 = r.top + r.height() / 2;
            for i in 0..3 {
                surf.fill_rect(Rect::from_xywh(x0 + i, y0 + i, 2, 2), mark);
            }
            for i in 0..6 {
                surf.fill_rect(Rect::from_xywh(x0 + 2 + i, y0 + 2 - i, 2, 2), mark);
            }
        }
    }

    fn draw_centered_text(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        weight: Weight,
        px: u16,
        rect: Rect,
        text: &str,
        color: Color,
    ) {
        let w = fonts::text_width(weight, px, text);
        let x = rect.left + ((rect.width() - w) / 2).max(2);
        let y = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, font, weight, px, x, y, text, color, rect);
    }

    fn truncate_text(s: &str, weight: Weight, px: u16, max_w: i32) -> String {
        if fonts::text_width(weight, px, s) <= max_w {
            return String::from(s);
        }
        let ell_w = fonts::text_width(weight, px, "...");
        let budget = (max_w - ell_w).max(8);
        let mut out = String::new();
        for ch in s.chars() {
            out.push(ch);
            if fonts::text_width(weight, px, &out) > budget {
                out.pop();
                break;
            }
        }
        out.push_str("...");
        out
    }

    fn wait_startup_settle() {
        let start = syscall::clock_ns();
        for _ in 0..20 {
            if start != 0 && syscall::clock_ns().saturating_sub(start) >= 1_250_000_000 {
                break;
            }
            let _ = syscall::sleep_ticks(10);
        }
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
        else {
            return 1;
        };
        let mut app = App::new();
        wait_startup_settle();
        let Ok(mut win) =
            client.create_window(WIN_X, WIN_Y, WIN_W, WIN_H, WS_VISIBLE, 0, "Batch Renamer")
        else {
            return 2;
        };
        let font = Font8x16::embedded();
        app.draw(&mut client, &mut win, &font);
        app.publish_semantic(&mut client, &win);
        let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);

        loop {
            let mut redraw = false;
            let prev_pos = (win.x, win.y);
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => return 0,
                    UiEvent::CloseRequest(_) => {
                        app.log_exit(&mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::SemanticAct(act) => {
                        let pre_tree = semantic::build_semantic_tree(&app.state);
                        let ts = now_ms();
                        let mut log_for_dispatch = core::mem::replace(
                            &mut app.state.sem_log,
                            SemanticLogger::new("renamer"),
                        );
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                semantic::handle_semantic_act(
                                    &mut app.state,
                                    &mut app.backend,
                                    nid,
                                    action,
                                )
                            },
                        );
                        let inner_logs =
                            core::mem::replace(&mut app.state.sem_log, log_for_dispatch);
                        semantic::merge_semantic_log(&mut app.state.sem_log, &inner_logs);
                        let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);
                        if mutated {
                            app.flush_persist();
                            redraw = true;
                        }
                    }
                    UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            app.hover = None;
                            app.pressed = None;
                            app.drag = None;
                        }
                        redraw = true;
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            app.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        if app.handle_key(k.vk, k.modifiers, k.input) {
                            app.flush_persist();
                            redraw = true;
                        }
                    }
                    UiEvent::Pointer(p) => {
                        let vis_count = app
                            .state
                            .visible_indices()
                            .len()
                            .saturating_sub(app.state.scroll);
                        match p.kind {
                            POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                                if win.close_btn_rect().contains_point(p.x, p.y) {
                                    app.log_exit(&mut client, win.wid, "close_button");
                                    let _ = client.destroy_window(win.wid);
                                    return 0;
                                }
                                let hit = app.state.layout.hit_test(p.x, p.y, vis_count);
                                app.hover = hit;
                                app.pressed = hit;
                                if hit.is_none() {
                                    if app.state.focused_input.is_some() {
                                        app.state.focused_input = None;
                                        redraw = true;
                                    }
                                    if win.is_in_titlebar(p.x, p.y) {
                                        app.drag = Some((p.x, p.y));
                                    }
                                } else {
                                    redraw = true;
                                }
                            }
                            POINTER_KIND_MOVE => {
                                if let Some((dx, dy)) = app.drag {
                                    let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                    if (nx, ny) != (win.x, win.y) {
                                        let _ = client.move_window(&mut win, nx, ny);
                                    }
                                } else {
                                    let h = app.state.layout.hit_test(p.x, p.y, vis_count);
                                    if h != app.hover {
                                        app.hover = h;
                                        redraw = true;
                                    }
                                }
                            }
                            POINTER_KIND_UP => {
                                if let Some(target) = app.pressed.take() {
                                    let h = app.state.layout.hit_test(p.x, p.y, vis_count);
                                    app.hover = h;
                                    if h == Some(target) {
                                        app.state.handle_click(&mut app.backend, target);
                                        let (nid, lbl) = semantic::hit_node_info(target);
                                        let detail = app.state.status_msg.clone();
                                        app.state.sem_log.log_human(
                                            now_ms(),
                                            nid,
                                            "click",
                                            lbl,
                                            &detail,
                                        );
                                        app.flush_persist();
                                    }
                                    redraw = true;
                                }
                                app.drag = None;
                            }
                            POINTER_KIND_WHEEL => {
                                if app.state.layout.right_panel.contains_point(p.x, p.y) {
                                    if app.state.handle_wheel(p.wheel) {
                                        let off = app.state.scroll;
                                        app.state.sem_log.log_human(
                                            now_ms(),
                                            NID_LIST_PREVIEW,
                                            "wheel.scroll",
                                            "Live Preview Table",
                                            &format!("offset={off}"),
                                        );
                                        redraw = true;
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            if redraw {
                app.draw(&mut client, &mut win, &font);
            }
            if redraw || (win.x, win.y) != prev_pos {
                app.publish_semantic(&mut client, &win);
            }
            let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        struct SchemaBackend;
        impl state::RenamerBackend for SchemaBackend {
            fn list_dir(
                &mut self,
                _dir: &str,
                ascending: bool,
            ) -> Result<alloc::vec::Vec<engine::FileItem>, alloc::string::String> {
                let mut items = engine::default_sample_items();
                engine::sort_items(&mut items, ascending);
                Ok(items)
            }
            fn seed_samples(&mut self, _reset: bool) -> bool {
                true
            }
            fn rename_batch(
                &mut self,
                _dir: &str,
                _ops: &[(alloc::string::String, alloc::string::String)],
                _nonce: u64,
            ) -> Result<usize, alloc::string::String> {
                Ok(0)
            }
        }
        let mut backend = SchemaBackend;
        let st = state::AppState::new(&mut backend, None, 1);
        println!("{}", semantic::schema_json(&st));
    }
}
