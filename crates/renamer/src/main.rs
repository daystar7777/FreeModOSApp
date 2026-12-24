//! Batch Renamer — PowerRename-style native FreeModOS `uitk` Rust file utility.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod layout;
#[cfg(target_os = "none")]
mod fs_os;

#[cfg(target_os = "none")]
mod app {
    use crate::{
        engine::{
            compute_preview, default_sample_items, deserialize_state, execute_two_phase_rename,
            format_size, invert_batch, join_path, parent_home_dir, sanitize_home_dir,
            serialize_state, sort_items, ApplyScope, CaseMode, FileItem, FileSystemOps, NumberPos,
            PersistedState, PresetKind, PreviewRow, PreviewStatus, PreviewSummary, RenameBatch,
            RenameRule, MAX_UNDO_BATCHES, SAMPLES_DIR,
        },
        fs_os,
        layout::{Hit, InputField, Layout, ROW_H, VISIBLE_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y},
    };
    use alloc::{
        format,
        string::String,
        vec::Vec,
    };
    use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
    use uitk::{
        desktop_theme, fonts, fonts::Weight, key_char, theme, vk_to_ascii, widgets, GuiClient,
        ShmWindow, UiEvent,
    };
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN,
        VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SPACE,
        VK_TAB, VK_UP, WS_VISIBLE,
    };

    const VK_F5: u16 = 0x74;
    const VK_A: u16 = 0x41;
    const VK_Z: u16 = 0x5A;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum StatusTone {
        Ok,
        Info,
        Warn,
        Error,
    }

    struct App {
        layout: Layout,
        dir: String,
        path_edit: String,
        items: Vec<FileItem>,
        rule: RenameRule,
        active_preset: Option<PresetKind>,
        preview: Vec<PreviewRow>,
        summary: PreviewSummary,
        filter_changed_only: bool,
        sort_asc: bool,
        scroll: usize,
        focused_row: Option<usize>,
        focused_input: Option<InputField>,
        caret: usize,
        hover: Option<Hit>,
        pressed: Option<Hit>,
        drag: Option<(i32, i32)>,
        undo_stack: Vec<RenameBatch>,
        status_msg: String,
        status_tone: StatusTone,
        virtual_mode: bool,
        batch_counter: u64,
    }

    struct VirtualFs<'a> {
        items: &'a mut Vec<FileItem>,
    }

    impl<'a> FileSystemOps for VirtualFs<'a> {
        fn rename(&mut self, old_path: &str, new_path: &str) -> Result<(), String> {
            let old_name = old_path.rsplit('/').next().unwrap_or(old_path);
            let new_name = new_path.rsplit('/').next().unwrap_or(new_path);
            let new_low = new_name.to_ascii_lowercase();
            if self
                .items
                .iter()
                .any(|it| it.name.to_ascii_lowercase() == new_low)
            {
                return Err(String::from("EEXIST"));
            }
            if let Some(it) = self
                .items
                .iter_mut()
                .find(|it| it.name.eq_ignore_ascii_case(old_name))
            {
                it.name = String::from(new_name);
                Ok(())
            } else {
                Err(String::from("ENOENT"))
            }
        }
    }

    impl App {
        fn new() -> Self {
            let seeded = fs_os::seed_samples(false);
            let saved = fs_os::load_state_text().and_then(|txt| deserialize_state(&txt));

            let (dir, rule, active_preset, undo_stack) = if let Some(st) = saved {
                let preset = PresetKind::ALL.into_iter().find(|p| p.rule() == st.rule);
                (st.dir, st.rule, preset, st.undo_stack)
            } else {
                (
                    String::from(SAMPLES_DIR),
                    PresetKind::PhotoWeb.rule(),
                    Some(PresetKind::PhotoWeb),
                    Vec::new(),
                )
            };

            let mut app = Self {
                layout: Layout::compute(),
                dir: dir.clone(),
                path_edit: dir,
                items: Vec::new(),
                rule,
                active_preset,
                preview: Vec::new(),
                summary: PreviewSummary::default(),
                filter_changed_only: false,
                sort_asc: true,
                scroll: 0,
                focused_row: Some(0),
                focused_input: None,
                caret: 0,
                hover: None,
                pressed: None,
                drag: None,
                undo_stack,
                status_msg: String::new(),
                status_tone: StatusTone::Ok,
                virtual_mode: !seeded,
                batch_counter: syscall::ticks().max(1),
            };
            app.load_current_dir(false);
            app
        }

        fn load_current_dir(&mut self, notify: bool) {
            if self.virtual_mode && self.dir.eq_ignore_ascii_case(SAMPLES_DIR) {
                if self.items.is_empty() {
                    self.items = default_sample_items();
                    sort_items(&mut self.items, self.sort_asc);
                }
                self.recompute();
                if notify {
                    self.set_status(StatusTone::Info, "Refreshed in-memory sample workspace.");
                } else {
                    self.refresh_default_status();
                }
                return;
            }

            match fs_os::list_directory(&self.dir, self.sort_asc) {
                Ok(entries) => {
                    self.virtual_mode = false;
                    self.items = entries;
                    self.path_edit = self.dir.clone();
                    self.scroll = 0;
                    self.focused_row = if self.items.is_empty() { None } else { Some(0) };
                    self.recompute();
                    if notify {
                        self.set_status(
                            StatusTone::Info,
                            format!("Loaded {} items from {}", self.items.len(), self.dir),
                        );
                    } else {
                        self.refresh_default_status();
                    }
                }
                Err(err) => {
                    if self.dir.eq_ignore_ascii_case(SAMPLES_DIR) {
                        self.virtual_mode = true;
                        self.items = default_sample_items();
                        sort_items(&mut self.items, self.sort_asc);
                        self.scroll = 0;
                        self.focused_row = Some(0);
                        self.recompute();
                        self.set_status(
                            StatusTone::Info,
                            "Sample Lab ready (in-memory sandbox).",
                        );
                    } else {
                        self.set_status(StatusTone::Error, err);
                    }
                }
            }
        }

        fn navigate_to(&mut self, target: &str) {
            let Some(clean) = sanitize_home_dir(target) else {
                self.set_status(
                    StatusTone::Warn,
                    "Only directories inside /home can be browsed.",
                );
                return;
            };
            self.dir = clean.clone();
            self.path_edit = clean;
            self.load_current_dir(true);
            self.persist_state();
        }

        fn recompute(&mut self) {
            let (rows, summary) = compute_preview(&self.items, &self.rule);
            self.preview = rows;
            self.summary = summary;
            let vis_len = self.visible_indices().len();
            let max_scroll = vis_len.saturating_sub(VISIBLE_ROWS);
            if self.scroll > max_scroll {
                self.scroll = max_scroll;
            }
            if let Some(r) = self.focused_row {
                if r >= vis_len {
                    self.focused_row = vis_len.checked_sub(1);
                }
            }
        }

        fn visible_indices(&self) -> Vec<usize> {
            let mut out = Vec::with_capacity(self.preview.len());
            for (i, row) in self.preview.iter().enumerate() {
                if !self.filter_changed_only
                    || matches!(
                        row.status,
                        PreviewStatus::Ready
                            | PreviewStatus::Collision
                            | PreviewStatus::InvalidName
                    )
                {
                    out.push(i);
                }
            }
            out
        }

        fn set_status(&mut self, tone: StatusTone, msg: impl Into<String>) {
            self.status_tone = tone;
            self.status_msg = msg.into();
        }

        fn refresh_default_status(&mut self) {
            if self.summary.collisions > 0 {
                self.set_status(
                    StatusTone::Error,
                    format!(
                        "{} name conflict(s) detected — adjust rules before applying.",
                        self.summary.collisions
                    ),
                );
            } else if self.summary.invalid > 0 {
                self.set_status(
                    StatusTone::Error,
                    format!(
                        "{} invalid filename(s) — remove forbidden characters.",
                        self.summary.invalid
                    ),
                );
            } else if self.summary.ready > 0 {
                self.set_status(
                    StatusTone::Ok,
                    format!(
                        "Ready: {} of {} items will be renamed.",
                        self.summary.ready, self.summary.total
                    ),
                );
            } else {
                self.set_status(
                    StatusTone::Info,
                    format!(
                        "Viewing {} ({} items). Edit rules or choose a preset.",
                        self.dir, self.summary.total
                    ),
                );
            }
        }

        fn persist_state(&self) {
            let state = PersistedState {
                dir: self.dir.clone(),
                rule: self.rule.clone(),
                undo_stack: self.undo_stack.clone(),
            };
            fs_os::save_state_text(&serialize_state(&state));
        }

        fn active_text_ref(&self, field: InputField) -> &str {
            match field {
                InputField::Path => &self.path_edit,
                InputField::Find => &self.rule.find,
                InputField::Replace => &self.rule.replace,
                InputField::Prefix => &self.rule.prefix,
                InputField::Suffix => &self.rule.suffix,
            }
        }

        fn active_text_mut(&mut self, field: InputField) -> &mut String {
            match field {
                InputField::Path => &mut self.path_edit,
                InputField::Find => &mut self.rule.find,
                InputField::Replace => &mut self.rule.replace,
                InputField::Prefix => &mut self.rule.prefix,
                InputField::Suffix => &mut self.rule.suffix,
            }
        }

        fn focus_input(&mut self, field: InputField) {
            self.focused_input = Some(field);
            self.caret = self.active_text_ref(field).len();
        }

        fn apply_preset(&mut self, preset: PresetKind) {
            self.rule = preset.rule();
            self.active_preset = Some(preset);
            self.focused_input = None;
            self.recompute();
            match preset {
                PresetKind::Clear => {
                    self.set_status(StatusTone::Info, "Cleared all rename rules.");
                }
                _ => {
                    self.set_status(
                        StatusTone::Ok,
                        format!(
                            "Preset '{}' active: {} of {} items ready.",
                            preset.label(),
                            self.summary.ready,
                            self.summary.total
                        ),
                    );
                }
            }
            self.persist_state();
        }

        fn apply_rename(&mut self) {
            if !self.summary.can_apply() {
                self.refresh_default_status();
                return;
            }
            let ops: Vec<(String, String)> = self
                .preview
                .iter()
                .filter(|r| r.status == PreviewStatus::Ready)
                .map(|r| (r.old_name.clone(), r.new_name.clone()))
                .collect();
            if ops.is_empty() {
                return;
            }

            self.batch_counter = self.batch_counter.wrapping_add(1);
            let nonce = self.batch_counter;
            let dir = self.dir.clone();
            let res = if self.virtual_mode {
                let mut vfs = VirtualFs {
                    items: &mut self.items,
                };
                execute_two_phase_rename(&mut vfs, &dir, &ops, nonce)
            } else {
                let mut osfs = fs_os::OsFs;
                execute_two_phase_rename(&mut osfs, &dir, &ops, nonce)
            };

            match res {
                Ok(n) => {
                    self.undo_stack.push(RenameBatch { dir, ops });
                    if self.undo_stack.len() > MAX_UNDO_BATCHES {
                        self.undo_stack.remove(0);
                    }
                    if self.virtual_mode {
                        sort_items(&mut self.items, self.sort_asc);
                        self.recompute();
                    } else {
                        self.load_current_dir(false);
                    }
                    self.set_status(
                        StatusTone::Ok,
                        format!("Renamed {n} item(s). Press Ctrl+Z or Undo to revert."),
                    );
                    self.persist_state();
                }
                Err(err) => {
                    self.set_status(StatusTone::Error, format!("Rename rolled back: {err}"));
                }
            }
        }

        fn undo_last(&mut self) {
            let Some(batch) = self.undo_stack.pop() else {
                self.set_status(StatusTone::Info, "Nothing to undo.");
                return;
            };
            let rev_ops = invert_batch(&batch);
            self.batch_counter = self.batch_counter.wrapping_add(1);
            let nonce = self.batch_counter;
            let res = if self.virtual_mode && batch.dir.eq_ignore_ascii_case(&self.dir) {
                let mut vfs = VirtualFs {
                    items: &mut self.items,
                };
                execute_two_phase_rename(&mut vfs, &batch.dir, &rev_ops, nonce)
            } else {
                let mut osfs = fs_os::OsFs;
                execute_two_phase_rename(&mut osfs, &batch.dir, &rev_ops, nonce)
            };

            match res {
                Ok(n) => {
                    if self.dir != batch.dir {
                        self.dir = batch.dir.clone();
                        self.path_edit = batch.dir;
                    }
                    if self.virtual_mode {
                        sort_items(&mut self.items, self.sort_asc);
                        self.recompute();
                    } else {
                        self.load_current_dir(false);
                    }
                    self.set_status(
                        StatusTone::Ok,
                        format!("Undid last batch ({n} item(s) restored)."),
                    );
                    self.persist_state();
                }
                Err(err) => {
                    self.undo_stack.push(batch);
                    self.set_status(StatusTone::Error, format!("Undo failed: {err}"));
                }
            }
        }

        fn toggle_select_all(&mut self) {
            let any_unselected = self
                .items
                .iter()
                .any(|it| !it.protected && (!it.is_dir || self.rule.include_dirs) && !it.selected);
            for it in &mut self.items {
                if !it.protected && (!it.is_dir || self.rule.include_dirs) {
                    it.selected = any_unselected;
                }
            }
            self.recompute();
            self.refresh_default_status();
        }

        fn handle_click(&mut self, hit: Hit) {
            match hit {
                Hit::NavSamples => {
                    let _ = fs_os::seed_samples(false);
                    self.navigate_to(SAMPLES_DIR);
                }
                Hit::NavHome => self.navigate_to("/home"),
                Hit::NavUp => {
                    let parent = parent_home_dir(&self.dir);
                    self.navigate_to(&parent);
                }
                Hit::Input(field) => self.focus_input(field),
                Hit::BtnRefresh => self.load_current_dir(true),
                Hit::BtnResetLab => {
                    let ok = fs_os::seed_samples(true);
                    self.dir = String::from(SAMPLES_DIR);
                    self.path_edit = String::from(SAMPLES_DIR);
                    if !ok {
                        self.virtual_mode = true;
                        self.items = default_sample_items();
                        sort_items(&mut self.items, self.sort_asc);
                        self.recompute();
                    } else {
                        self.virtual_mode = false;
                        self.load_current_dir(false);
                    }
                    self.undo_stack.clear();
                    self.apply_preset(PresetKind::PhotoWeb);
                    self.set_status(
                        StatusTone::Ok,
                        "Sample Lab restored with 10 fresh demo files.",
                    );
                }
                Hit::Preset(p) => self.apply_preset(p),
                Hit::ToggleMatchCase => {
                    self.rule.case_sensitive = !self.rule.case_sensitive;
                    self.active_preset = None;
                    self.recompute();
                    self.refresh_default_status();
                    self.persist_state();
                }
                Hit::ToggleWildcards => {
                    self.rule.use_wildcards = !self.rule.use_wildcards;
                    self.active_preset = None;
                    self.recompute();
                    self.refresh_default_status();
                    self.persist_state();
                }
                Hit::Case(mode) => {
                    self.rule.case_mode = mode;
                    self.active_preset = None;
                    self.recompute();
                    self.refresh_default_status();
                    self.persist_state();
                }
                Hit::Scope(scope) => {
                    self.rule.scope = scope;
                    self.active_preset = None;
                    self.recompute();
                    self.refresh_default_status();
                    self.persist_state();
                }
                Hit::NumPos(pos) => {
                    self.rule.num_pos = pos;
                    self.active_preset = None;
                    self.recompute();
                    self.refresh_default_status();
                    self.persist_state();
                }
                Hit::NumStartDec => {
                    self.rule.num_start = self.rule.num_start.saturating_sub(1);
                    self.active_preset = None;
                    self.recompute();
                    self.refresh_default_status();
                }
                Hit::NumStartInc => {
                    self.rule.num_start = (self.rule.num_start + 1).min(9999);
                    self.active_preset = None;
                    self.recompute();
                    self.refresh_default_status();
                }
                Hit::NumPadDec => {
                    self.rule.num_pad = self.rule.num_pad.saturating_sub(1).max(1);
                    self.active_preset = None;
                    self.recompute();
                    self.refresh_default_status();
                }
                Hit::NumPadInc => {
                    self.rule.num_pad = (self.rule.num_pad + 1).min(6);
                    self.active_preset = None;
                    self.recompute();
                    self.refresh_default_status();
                }
                Hit::ToggleIncludeDirs => {
                    self.rule.include_dirs = !self.rule.include_dirs;
                    self.active_preset = None;
                    for it in &mut self.items {
                        if it.is_dir && !it.protected {
                            it.selected = self.rule.include_dirs;
                        }
                    }
                    self.recompute();
                    self.refresh_default_status();
                    self.persist_state();
                }
                Hit::ToggleSelectAll => self.toggle_select_all(),
                Hit::FilterAll => {
                    self.filter_changed_only = false;
                    self.scroll = 0;
                    self.recompute();
                }
                Hit::FilterChanged => {
                    self.filter_changed_only = true;
                    self.scroll = 0;
                    self.recompute();
                }
                Hit::ToggleSort => {
                    self.sort_asc = !self.sort_asc;
                    sort_items(&mut self.items, self.sort_asc);
                    self.recompute();
                }
                Hit::RowCheck(vis_idx) => {
                    self.focused_input = None;
                    let vis = self.visible_indices();
                    if let Some(&preview_idx) = vis.get(self.scroll + vis_idx) {
                        let item_idx = self.preview[preview_idx].item_index;
                        let it = &mut self.items[item_idx];
                        if !it.protected && (!it.is_dir || self.rule.include_dirs) {
                            it.selected = !it.selected;
                            self.focused_row = Some(self.scroll + vis_idx);
                            self.recompute();
                            self.refresh_default_status();
                        }
                    }
                }
                Hit::RowBody(vis_idx) => {
                    self.focused_input = None;
                    let vis = self.visible_indices();
                    if let Some(&preview_idx) = vis.get(self.scroll + vis_idx) {
                        let row = self.preview[preview_idx].clone();
                        self.focused_row = Some(self.scroll + vis_idx);
                        if row.is_dir {
                            if row.protected {
                                self.set_status(
                                    StatusTone::Warn,
                                    format!("'{}' is a protected system folder.", row.old_name),
                                );
                            } else {
                                let next = join_path(&self.dir, &row.old_name);
                                self.navigate_to(&next);
                            }
                        } else if !row.protected {
                            let item_idx = row.item_index;
                            self.items[item_idx].selected = !self.items[item_idx].selected;
                            self.recompute();
                            self.refresh_default_status();
                        }
                    }
                }
                Hit::BtnUndo => self.undo_last(),
                Hit::BtnApply => self.apply_rename(),
            }
        }

        fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;

            if ctrl && vk == VK_Z {
                self.undo_last();
                return true;
            }
            if ctrl && vk == VK_RETURN {
                self.apply_rename();
                return true;
            }
            if vk == VK_F5 {
                self.load_current_dir(true);
                return true;
            }
            if vk == VK_TAB {
                let next = match self.focused_input {
                    Some(f) => f.next(),
                    None => InputField::Find,
                };
                self.focus_input(next);
                return true;
            }
            if vk == VK_ESCAPE {
                if self.focused_input.is_some() {
                    self.focused_input = None;
                    return true;
                }
                return false;
            }

            if let Some(field) = self.focused_input {
                return self.handle_input_key(field, vk, mods, input);
            }

            if ctrl && vk == VK_A {
                self.toggle_select_all();
                return true;
            }

            let vis_len = self.visible_indices().len();
            match vk {
                VK_UP => {
                    if vis_len > 0 {
                        let cur = self.focused_row.unwrap_or(0);
                        let next = cur.saturating_sub(1);
                        self.focused_row = Some(next);
                        if next < self.scroll {
                            self.scroll = next;
                        }
                        return true;
                    }
                }
                VK_DOWN => {
                    if vis_len > 0 {
                        let cur = self.focused_row.unwrap_or(0);
                        let next = (cur + 1).min(vis_len - 1);
                        self.focused_row = Some(next);
                        if next >= self.scroll + VISIBLE_ROWS {
                            self.scroll = next + 1 - VISIBLE_ROWS;
                        }
                        return true;
                    }
                }
                VK_PRIOR => {
                    self.scroll = self.scroll.saturating_sub(VISIBLE_ROWS);
                    return true;
                }
                VK_NEXT => {
                    let max_s = vis_len.saturating_sub(VISIBLE_ROWS);
                    self.scroll = (self.scroll + VISIBLE_ROWS).min(max_s);
                    return true;
                }
                VK_SPACE => {
                    if let Some(row_pos) = self.focused_row {
                        let vis = self.visible_indices();
                        if let Some(&pidx) = vis.get(row_pos) {
                            let idx = self.preview[pidx].item_index;
                            let it = &mut self.items[idx];
                            if !it.protected && (!it.is_dir || self.rule.include_dirs) {
                                it.selected = !it.selected;
                                self.recompute();
                                self.refresh_default_status();
                                return true;
                            }
                        }
                    }
                }
                VK_RETURN => {
                    if let Some(row_pos) = self.focused_row {
                        let vis = self.visible_indices();
                        if let Some(&pidx) = vis.get(row_pos) {
                            let row = self.preview[pidx].clone();
                            if row.is_dir && !row.protected {
                                let next = join_path(&self.dir, &row.old_name);
                                self.navigate_to(&next);
                                return true;
                            }
                        }
                    }
                }
                _ => {}
            }
            false
        }

        fn handle_input_key(&mut self, field: InputField, vk: u16, mods: u32, input: u32) -> bool {
            let max_len = if field == InputField::Path { 180 } else { 80 };
            let mut changed = false;

            match vk {
                VK_RETURN => {
                    if field == InputField::Path {
                        let target = self.path_edit.clone();
                        self.focused_input = None;
                        self.navigate_to(&target);
                    } else {
                        self.focused_input = None;
                    }
                    return true;
                }
                VK_LEFT => {
                    let s = self.active_text_ref(field);
                    if self.caret > 0 {
                        let mut c = self.caret.min(s.len()) - 1;
                        while c > 0 && !s.is_char_boundary(c) {
                            c -= 1;
                        }
                        self.caret = c;
                    }
                    return true;
                }
                VK_RIGHT => {
                    let s = self.active_text_ref(field);
                    if self.caret < s.len() {
                        let mut c = self.caret + 1;
                        while c < s.len() && !s.is_char_boundary(c) {
                            c += 1;
                        }
                        self.caret = c;
                    }
                    return true;
                }
                VK_HOME => {
                    self.caret = 0;
                    return true;
                }
                VK_END => {
                    self.caret = self.active_text_ref(field).len();
                    return true;
                }
                VK_BACK => {
                    let caret = self.caret;
                    let s = self.active_text_mut(field);
                    let pos = caret.min(s.len());
                    if pos > 0 {
                        let mut start = pos - 1;
                        while start > 0 && !s.is_char_boundary(start) {
                            start -= 1;
                        }
                        s.drain(start..pos);
                        self.caret = start;
                        changed = true;
                    }
                }
                VK_DELETE => {
                    let caret = self.caret;
                    let s = self.active_text_mut(field);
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
                        let caret = self.caret;
                        let s = self.active_text_mut(field);
                        if s.len() + c.len_utf8() <= max_len {
                            let pos = caret.min(s.len());
                            s.insert(pos, c);
                            self.caret = pos + c.len_utf8();
                            changed = true;
                        }
                    }
                }
            }

            if changed && field != InputField::Path {
                self.active_preset = None;
                self.recompute();
                self.refresh_default_status();
                self.persist_state();
            }
            changed
        }

        fn handle_wheel(&mut self, delta: i32) -> bool {
            let vis_len = self.visible_indices().len();
            let max_s = vis_len.saturating_sub(VISIBLE_ROWS);
            let old = self.scroll;
            if delta > 0 {
                self.scroll = self.scroll.saturating_sub(2);
            } else if delta < 0 {
                self.scroll = (self.scroll + 2).min(max_s);
            }
            self.scroll != old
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

            widgets::draw_window_frame_themed(
                &mut surf,
                font,
                "Batch Renamer",
                win.active,
                true,
                appearance,
            );

            // 1. Top Navigation & Path Bar
            surf.fill_rect(self.layout.topbar, bg_bar);
            surf.fill_rect(
                Rect::new(
                    self.layout.topbar.left,
                    self.layout.topbar.bottom - 1,
                    self.layout.topbar.right,
                    self.layout.topbar.bottom,
                ),
                line,
            );

            let in_samples = self.dir.eq_ignore_ascii_case(SAMPLES_DIR);
            let in_home = self.dir.eq_ignore_ascii_case("/home");
            self.draw_pill(
                &mut surf,
                font,
                self.layout.nav_samples,
                "Samples",
                in_samples,
                self.hover == Some(Hit::NavSamples),
                14,
            );
            self.draw_pill(
                &mut surf,
                font,
                self.layout.nav_home,
                "/home",
                in_home,
                self.hover == Some(Hit::NavHome),
                14,
            );
            self.draw_pill(
                &mut surf,
                font,
                self.layout.nav_up,
                "Up",
                false,
                self.hover == Some(Hit::NavUp),
                14,
            );
            self.draw_input_box(
                &mut surf,
                font,
                self.layout.input_path,
                &self.path_edit,
                "/home/...",
                self.focused_input == Some(InputField::Path),
            );
            self.draw_pill(
                &mut surf,
                font,
                self.layout.btn_refresh,
                "Refresh",
                false,
                self.hover == Some(Hit::BtnRefresh),
                14,
            );
            self.draw_pill(
                &mut surf,
                font,
                self.layout.btn_reset_lab,
                "Reset Lab",
                false,
                self.hover == Some(Hit::BtnResetLab),
                14,
            );

            // 2. Left Panel — Rules & Presets Card
            surf.fill_rounded_rect(self.layout.left_panel, 8, bg_raised);
            surf.draw_rounded_outline(self.layout.left_panel, 8, line);

            let lclip = self.layout.left_panel;
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Bold,
                12,
                22,
                84,
                "PRESETS",
                muted,
                lclip,
            );
            for (i, preset) in PresetKind::ALL.iter().enumerate() {
                let active = self.active_preset == Some(*preset);
                let hov = self.hover == Some(Hit::Preset(*preset));
                self.draw_pill(&mut surf, font, self.layout.presets[i], preset.label(), active, hov, 12);
            }

            // Divider 1
            surf.fill_rect(Rect::new(20, 154, 276, 155), line);

            // Find & Replace
            fonts::draw_text(&mut surf, font, Weight::Bold, 12, 22, 157, "FIND", muted, lclip);
            self.draw_input_box(
                &mut surf,
                font,
                self.layout.input_find,
                &self.rule.find,
                if self.rule.use_wildcards {
                    "e.g. IMG_*_*"
                } else {
                    "Text to find..."
                },
                self.focused_input == Some(InputField::Find),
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
                self.layout.input_replace,
                &self.rule.replace,
                if self.rule.use_wildcards {
                    "e.g. trip_$2_$1"
                } else {
                    "Replacement text..."
                },
                self.focused_input == Some(InputField::Replace),
            );

            self.draw_checkbox(
                &mut surf,
                font,
                self.layout.toggle_match_case,
                "Match case",
                self.rule.case_sensitive,
                self.hover == Some(Hit::ToggleMatchCase),
            );
            self.draw_checkbox(
                &mut surf,
                font,
                self.layout.toggle_wildcards,
                "Wildcard * ?",
                self.rule.use_wildcards,
                self.hover == Some(Hit::ToggleWildcards),
            );

            // Divider 2
            surf.fill_rect(Rect::new(20, 272, 276, 273), line);

            // Prefix & Suffix
            fonts::draw_text(&mut surf, font, Weight::Bold, 12, 22, 275, "PREFIX", muted, lclip);
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Bold,
                12,
                152,
                275,
                "SUFFIX",
                muted,
                lclip,
            );
            self.draw_input_box(
                &mut surf,
                font,
                self.layout.input_prefix,
                &self.rule.prefix,
                "Before stem",
                self.focused_input == Some(InputField::Prefix),
            );
            self.draw_input_box(
                &mut surf,
                font,
                self.layout.input_suffix,
                &self.rule.suffix,
                "After stem",
                self.focused_input == Some(InputField::Suffix),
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
                    self.layout.case_btns[i],
                    mode.label(),
                    self.rule.case_mode == *mode,
                    self.hover == Some(Hit::Case(*mode)),
                    12,
                );
            }
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Bold,
                12,
                22,
                395,
                "SCOPE",
                muted,
                lclip,
            );
            for (i, scope) in ApplyScope::ALL.iter().enumerate() {
                self.draw_pill(
                    &mut surf,
                    font,
                    self.layout.scope_btns[i],
                    scope.label(),
                    self.rule.scope == *scope,
                    self.hover == Some(Hit::Scope(*scope)),
                    12,
                );
            }

            // Divider 4
            surf.fill_rect(Rect::new(20, 419, 276, 420), line);

            // Numbering
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Bold,
                12,
                22,
                428,
                "INDEX",
                muted,
                lclip,
            );
            for (i, pos) in NumberPos::ALL.iter().enumerate() {
                self.draw_pill(
                    &mut surf,
                    font,
                    self.layout.num_pos_btns[i],
                    pos.label(),
                    self.rule.num_pos == *pos,
                    self.hover == Some(Hit::NumPos(*pos)),
                    12,
                );
            }

            // Start & Pad steppers
            fonts::draw_text(&mut surf, font, Weight::Regular, 12, 22, 455, "Start", muted, lclip);
            self.draw_pill(
                &mut surf,
                font,
                self.layout.num_start_dec,
                "-",
                false,
                self.hover == Some(Hit::NumStartDec),
                14,
            );
            surf.fill_rounded_rect(self.layout.num_start_val, 4, bg_inset);
            surf.draw_rounded_outline(self.layout.num_start_val, 4, line);
            let start_str = format!("{}", self.rule.num_start);
            draw_centered_text(
                &mut surf,
                font,
                Weight::Bold,
                12,
                self.layout.num_start_val,
                &start_str,
                text,
            );
            self.draw_pill(
                &mut surf,
                font,
                self.layout.num_start_inc,
                "+",
                false,
                self.hover == Some(Hit::NumStartInc),
                14,
            );

            fonts::draw_text(&mut surf, font, Weight::Regular, 12, 158, 455, "Pad", muted, lclip);
            self.draw_pill(
                &mut surf,
                font,
                self.layout.num_pad_dec,
                "-",
                false,
                self.hover == Some(Hit::NumPadDec),
                14,
            );
            surf.fill_rounded_rect(self.layout.num_pad_val, 4, bg_inset);
            surf.draw_rounded_outline(self.layout.num_pad_val, 4, line);
            let pad_str = format!("{}", self.rule.num_pad);
            draw_centered_text(
                &mut surf,
                font,
                Weight::Bold,
                12,
                self.layout.num_pad_val,
                &pad_str,
                text,
            );
            self.draw_pill(
                &mut surf,
                font,
                self.layout.num_pad_inc,
                "+",
                false,
                self.hover == Some(Hit::NumPadInc),
                14,
            );

            self.draw_checkbox(
                &mut surf,
                font,
                self.layout.toggle_include_dirs,
                "Include folders in rename",
                self.rule.include_dirs,
                self.hover == Some(Hit::ToggleIncludeDirs),
            );

            // 3. Right Panel — Live Preview Table
            surf.fill_rounded_rect(self.layout.right_panel, 8, bg_inset);
            surf.draw_rounded_outline(self.layout.right_panel, 8, line);

            // Preview header strip
            surf.fill_rect(self.layout.preview_header, bg_raised);
            surf.fill_rect(
                Rect::new(
                    self.layout.preview_header.left,
                    self.layout.preview_header.bottom - 1,
                    self.layout.preview_header.right,
                    self.layout.preview_header.bottom,
                ),
                line,
            );

            // Select-all checkbox
            let all_sel = self.summary.selected > 0
                && self
                    .items
                    .iter()
                    .all(|it| it.protected || (it.is_dir && !self.rule.include_dirs) || it.selected);
            draw_box_check(
                &mut surf,
                self.layout.select_all_box,
                all_sel,
                self.hover == Some(Hit::ToggleSelectAll),
                bg_inset,
                line,
                selection,
                on_sel,
                accent,
            );

            // Summary badges
            let hdr_clip = Rect::new(332, 81, 644, 113);
            let mut bx = 334;
            let items_lbl = format!("{} items", self.summary.total);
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

            let ready_lbl = format!("{} ready", self.summary.ready);
            let ready_w = fonts::text_width(Weight::Bold, 12, &ready_lbl) + 14;
            let ready_rect = Rect::from_xywh(bx, 87, ready_w, 20);
            if self.summary.ready > 0 {
                surf.fill_rounded_rect_alpha(ready_rect, 10, emerald, 40);
                surf.draw_rounded_outline(ready_rect, 10, emerald);
                draw_centered_text(&mut surf, font, Weight::Bold, 12, ready_rect, &ready_lbl, emerald);
            } else {
                surf.fill_rounded_rect(ready_rect, 10, bg_surface);
                surf.draw_rounded_outline(ready_rect, 10, line);
                draw_centered_text(&mut surf, font, Weight::Regular, 12, ready_rect, &ready_lbl, muted);
            }
            bx += ready_w + 8;

            if self.summary.collisions > 0 {
                let err_lbl = format!("{} conflict", self.summary.collisions);
                let ew = fonts::text_width(Weight::Bold, 12, &err_lbl) + 14;
                let er = Rect::from_xywh(bx, 87, ew, 20);
                surf.fill_rounded_rect_alpha(er, 10, danger, 45);
                surf.draw_rounded_outline(er, 10, danger);
                draw_centered_text(&mut surf, font, Weight::Bold, 12, er, &err_lbl, danger);
            } else if self.summary.invalid > 0 {
                let err_lbl = format!("{} invalid", self.summary.invalid);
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
                self.layout.filter_all,
                "All",
                !self.filter_changed_only,
                self.hover == Some(Hit::FilterAll),
                12,
            );
            self.draw_pill(
                &mut surf,
                font,
                self.layout.filter_changed,
                "Changed",
                self.filter_changed_only,
                self.hover == Some(Hit::FilterChanged),
                12,
            );
            self.draw_pill(
                &mut surf,
                font,
                self.layout.sort_btn,
                if self.sort_asc { "A-Z" } else { "Z-A" },
                false,
                self.hover == Some(Hit::ToggleSort),
                12,
            );

            // Table column headers
            surf.fill_rect(self.layout.table_cols, bg_surface);
            surf.fill_rect(
                Rect::new(
                    self.layout.table_cols.left,
                    self.layout.table_cols.bottom - 1,
                    self.layout.table_cols.right,
                    self.layout.table_cols.bottom,
                ),
                line,
            );
            let col_y = self.layout.table_cols.top + (self.layout.table_cols.height() - FONT_H) / 2;
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Bold,
                12,
                334,
                col_y,
                "CURRENT NAME",
                muted,
                self.layout.table_cols,
            );
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Bold,
                12,
                536,
                col_y,
                "NEW NAME (LIVE PREVIEW)",
                accent,
                self.layout.table_cols,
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
                self.layout.table_cols,
            );

            // Table rows
            let vis = self.visible_indices();
            if vis.is_empty() {
                let msg = if self.filter_changed_only {
                    "No items match the current rename rule."
                } else {
                    "This folder is empty."
                };
                draw_centered_text(
                    &mut surf,
                    font,
                    Weight::Regular,
                    14,
                    self.layout.table_body,
                    msg,
                    muted,
                );
            } else {
                for slot in 0..VISIBLE_ROWS {
                    let Some(&pidx) = vis.get(self.scroll + slot) else {
                        break;
                    };
                    let row = &self.preview[pidx];
                    let rrect = self.layout.row_rect(slot);
                    let is_hovered = matches!(
                        self.hover,
                        Some(Hit::RowCheck(i) | Hit::RowBody(i)) if i == slot
                    );
                    let is_focused = self.focused_row == Some(self.scroll + slot);

                    let row_bg = if is_focused {
                        Color::rgb(
                            ((bg_raised.r as u16 * 3 + selection.r as u16) / 4) as u8,
                            ((bg_raised.g as u16 * 3 + selection.g as u16) / 4) as u8,
                            ((bg_raised.b as u16 * 3 + selection.b as u16) / 4) as u8,
                        )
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
                    let can_check = !row.protected && (!row.is_dir || self.rule.include_dirs);
                    if can_check {
                        draw_box_check(
                            &mut surf,
                            self.layout.row_check_rect(slot),
                            row.selected,
                            self.hover == Some(Hit::RowCheck(slot)),
                            bg_inset,
                            line,
                            selection,
                            on_sel,
                            accent,
                        );
                    } else if row.is_dir {
                        // Mini folder icon
                        let fc = if row.protected { muted } else { amber };
                        let cr = self.layout.row_check_rect(slot);
                        surf.fill_rounded_rect(
                            Rect::from_xywh(cr.left + 1, cr.top + 2, 7, 4),
                            1,
                            fc,
                        );
                        surf.fill_rounded_rect(
                            Rect::from_xywh(cr.left + 1, cr.top + 4, 14, 10),
                            2,
                            fc,
                        );
                    }

                    let ty = rrect.top + (ROW_H - FONT_H) / 2;
                    let old_clip = Rect::new(334, rrect.top, 514, rrect.bottom);
                    let old_ink = if row.protected || !row.selected && !row.is_dir {
                        muted
                    } else {
                        text
                    };
                    let old_disp = truncate_text(&row.old_name, Weight::Regular, 14, 176);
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
                        516,
                        ty,
                        "->",
                        arrow_col,
                        Rect::new(514, rrect.top, 534, rrect.bottom),
                    );

                    // New preview name
                    let new_clip = Rect::new(536, rrect.top, 726, rrect.bottom);
                    let (new_ink, new_weight) = match row.status {
                        PreviewStatus::Ready => (emerald, Weight::Bold),
                        PreviewStatus::Collision => (danger, Weight::Bold),
                        PreviewStatus::InvalidName => (amber, Weight::Bold),
                        _ => (muted, Weight::Regular),
                    };
                    let new_disp = truncate_text(&row.new_name, new_weight, 14, 186);
                    fonts::draw_text(
                        &mut surf,
                        font,
                        new_weight,
                        14,
                        536,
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
                let tr = self.layout.scrollbar_track;
                surf.fill_rounded_rect(tr, 3, bg_bar);
                let th = tr.height();
                let thumb_h = ((th as usize * VISIBLE_ROWS) / vis.len()).max(24) as i32;
                let max_s = (vis.len() - VISIBLE_ROWS).max(1);
                let thumb_y =
                    tr.top + (((th - thumb_h) as usize * self.scroll) / max_s) as i32;
                surf.fill_rounded_rect(
                    Rect::from_xywh(tr.left, thumb_y, tr.width(), thumb_h),
                    3,
                    line,
                );
            }

            // Preview footer detail strip
            surf.fill_rect(self.layout.preview_footer, bg_surface);
            surf.fill_rect(
                Rect::new(
                    self.layout.preview_footer.left,
                    self.layout.preview_footer.top,
                    self.layout.preview_footer.right,
                    self.layout.preview_footer.top + 1,
                ),
                line,
            );
            let footer_text = if let Some(fpos) = self.focused_row {
                if let Some(&pidx) = vis.get(fpos) {
                    let r = &self.preview[pidx];
                    if r.is_dir {
                        format!(
                            "Folder '{}' — click row to open folder.",
                            r.old_name
                        )
                    } else if r.status == PreviewStatus::Ready {
                        format!(
                            "{}  ->  {}   ({})",
                            r.old_name,
                            r.new_name,
                            format_size(r.size)
                        )
                    } else if r.status == PreviewStatus::Collision {
                        format!(
                            "Conflict: '{}' already exists or collides with another item.",
                            r.new_name
                        )
                    } else if r.status == PreviewStatus::InvalidName {
                        format!("Invalid FAT filename: '{}'", r.new_name)
                    } else {
                        format!("{}   ({}) — unchanged", r.old_name, format_size(r.size))
                    }
                } else {
                    String::from("Tab: switch input  |  Space: toggle item  |  Ctrl+Z: Undo  |  Ctrl+Enter: Apply")
                }
            } else {
                String::from("Tab: switch input  |  Space: toggle item  |  Ctrl+Z: Undo  |  Ctrl+Enter: Apply")
            };
            let ft_clip = Rect::new(
                self.layout.preview_footer.left + 10,
                self.layout.preview_footer.top + 2,
                self.layout.preview_footer.right - 10,
                self.layout.preview_footer.bottom - 2,
            );
            let ft_y = self.layout.preview_footer.top
                + (self.layout.preview_footer.height() - FONT_H) / 2;
            fonts::draw_text(&mut surf, font, Weight::Regular, 12, ft_clip.left, ft_y, &footer_text, muted, ft_clip);

            // 4. Bottom Action & Status Bar
            surf.fill_rect(self.layout.bottom_bar, bg_bar);
            surf.fill_rect(
                Rect::new(
                    self.layout.bottom_bar.left,
                    self.layout.bottom_bar.top,
                    self.layout.bottom_bar.right,
                    self.layout.bottom_bar.top + 1,
                ),
                line,
            );

            let dot_color = match self.status_tone {
                StatusTone::Ok => emerald,
                StatusTone::Info => sky,
                StatusTone::Warn => amber,
                StatusTone::Error => danger,
            };
            surf.fill_circle(24, 535, 5, dot_color, self.layout.bottom_bar);
            let st_clip = self.layout.status_area;
            let st_y = 535 - FONT_H / 2;
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Regular,
                14,
                st_clip.left,
                st_y,
                &self.status_msg,
                text,
                st_clip,
            );

            // Undo button
            let has_undo = !self.undo_stack.is_empty();
            let undo_lbl = if has_undo {
                format!("Undo ({})", self.undo_stack.len())
            } else {
                String::from("Undo")
            };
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
            surf.fill_rounded_rect(self.layout.btn_undo, 6, undo_bg);
            surf.draw_rounded_outline(
                self.layout.btn_undo,
                6,
                if has_undo { accent } else { line },
            );
            draw_centered_text(
                &mut surf,
                font,
                Weight::Bold,
                14,
                self.layout.btn_undo,
                &undo_lbl,
                if has_undo { text } else { muted },
            );

            // Primary Apply button
            let can_apply = self.summary.can_apply();
            let apply_lbl = if can_apply {
                format!("Apply Rename ({})", self.summary.ready)
            } else if self.summary.collisions > 0 {
                String::from("Resolve Conflicts")
            } else {
                String::from("Apply Rename")
            };
            if can_apply {
                let fill = if self.hover == Some(Hit::BtnApply) {
                    accent
                } else {
                    selection
                };
                surf.fill_rounded_rect(self.layout.btn_apply, 6, fill);
                surf.draw_rounded_outline(self.layout.btn_apply, 6, accent);
                draw_centered_text(
                    &mut surf,
                    font,
                    Weight::Bold,
                    14,
                    self.layout.btn_apply,
                    &apply_lbl,
                    on_sel,
                );
            } else {
                surf.fill_rounded_rect(self.layout.btn_apply, 6, bg_inset);
                surf.draw_rounded_outline(
                    self.layout.btn_apply,
                    6,
                    if self.summary.collisions > 0 {
                        danger
                    } else {
                        line
                    },
                );
                draw_centered_text(
                    &mut surf,
                    font,
                    Weight::Bold,
                    14,
                    self.layout.btn_apply,
                    &apply_lbl,
                    if self.summary.collisions > 0 {
                        danger
                    } else {
                        muted
                    },
                );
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

            let caret_byte = self.caret.min(value.len());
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
                if checked || hovered { c(p.text) } else { c(p.muted) },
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
            // Crisp 2px check mark centered inside box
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

        loop {
            let mut redraw = false;
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => return 0,
                    UiEvent::CloseRequest(_) => {
                        let _ = client.destroy_window(win.wid);
                        return 0;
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
                        redraw |= app.handle_key(k.vk, k.modifiers, k.input);
                    }
                    UiEvent::Pointer(p) => {
                        let vis_count = app.visible_indices().len().saturating_sub(app.scroll);
                        match p.kind {
                            POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                                if win.close_btn_rect().contains_point(p.x, p.y) {
                                    let _ = client.destroy_window(win.wid);
                                    return 0;
                                }
                                let hit = app.layout.hit_test(p.x, p.y, vis_count);
                                app.hover = hit;
                                app.pressed = hit;
                                if hit.is_none() {
                                    if app.focused_input.is_some() {
                                        app.focused_input = None;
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
                                    let h = app.layout.hit_test(p.x, p.y, vis_count);
                                    if h != app.hover {
                                        app.hover = h;
                                        redraw = true;
                                    }
                                }
                            }
                            POINTER_KIND_UP => {
                                if let Some(target) = app.pressed.take() {
                                    let h = app.layout.hit_test(p.x, p.y, vis_count);
                                    app.hover = h;
                                    if h == Some(target) {
                                        app.handle_click(target);
                                    }
                                    redraw = true;
                                }
                                app.drag = None;
                            }
                            POINTER_KIND_WHEEL => {
                                if app.layout.right_panel.contains_point(p.x, p.y) {
                                    redraw |= app.handle_wheel(p.wheel);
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
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {}
