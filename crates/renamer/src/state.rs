//! Cross-target application state and Bounded Semantic Log v1 integration for Batch Renamer.
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use crate::{
    engine::{
        compute_preview, default_sample_items, execute_two_phase_rename, format_size, invert_batch,
        join_path, parent_home_dir, sanitize_home_dir, sort_items, FileItem, FileSystemOps,
        NumberPos, PersistedState, PresetKind, PreviewRow, PreviewStatus, PreviewSummary,
        RenameBatch, RenameRule, MAX_UNDO_BATCHES, SAMPLES_DIR,
    },
    layout::{Hit, InputField, Layout, VISIBLE_ROWS},
    semantic::{NID_APP_CTL, NID_BTN_APPLY, NID_BTN_UNDO, NID_INPUT_PATH},
};
use alloc::{format, string::String, vec::Vec};
use app_semantic::{sanitize_utf8, LogActor, LogKind, LogLevel, SemanticLogger};

pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusTone {
    Ok,
    Info,
    Warn,
    Error,
}

/// Abstract filesystem backend implemented by `OsBackend` on FreeModOS and `MockBackend` in host tests.
pub trait RenamerBackend {
    fn list_dir(&mut self, dir: &str, ascending: bool) -> Result<Vec<FileItem>, String>;
    fn seed_samples(&mut self, reset: bool) -> bool;
    fn rename_batch(
        &mut self,
        dir: &str,
        ops: &[(String, String)],
        nonce: u64,
    ) -> Result<usize, String>;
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

pub struct AppState {
    pub layout: Layout,
    pub dir: String,
    pub path_edit: String,
    pub items: Vec<FileItem>,
    pub rule: RenameRule,
    pub active_preset: Option<PresetKind>,
    pub preview: Vec<PreviewRow>,
    pub summary: PreviewSummary,
    pub filter_changed_only: bool,
    pub sort_asc: bool,
    pub scroll: usize,
    pub focused_row: Option<usize>,
    pub focused_input: Option<InputField>,
    pub caret: usize,
    pub undo_stack: Vec<RenameBatch>,
    pub status_msg: String,
    pub status_tone: StatusTone,
    pub virtual_mode: bool,
    pub batch_counter: u64,
    pub persist_dirty: bool,
    pub sem_log: SemanticLogger,
}

impl AppState {
    pub fn new<B: RenamerBackend>(
        backend: &mut B,
        saved: Option<PersistedState>,
        initial_nonce: u64,
    ) -> Self {
        let seeded = backend.seed_samples(false);
        let restored = saved.is_some();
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
            undo_stack,
            status_msg: String::new(),
            status_tone: StatusTone::Ok,
            virtual_mode: !seeded,
            batch_counter: initial_nonce.max(1),
            persist_dirty: false,
            sem_log: SemanticLogger::new("renamer"),
        };
        app.load_current_dir(backend, false);
        let preset_name = app
            .active_preset
            .map(|p| p.label())
            .unwrap_or("Custom");
        app.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "renamer",
            &format!(
                "dir={} items={} preset={} restored={}",
                app.dir,
                app.items.len(),
                preset_name,
                restored
            ),
        );
        app
    }

    pub fn persisted_snapshot(&self) -> PersistedState {
        PersistedState {
            dir: self.dir.clone(),
            rule: self.rule.clone(),
            undo_stack: self.undo_stack.clone(),
        }
    }

    pub fn load_current_dir<B: RenamerBackend>(&mut self, backend: &mut B, notify: bool) {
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

        match backend.list_dir(&self.dir, self.sort_asc) {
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
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "dir.load",
                    &self.dir,
                    &format!("{} items", self.items.len()),
                );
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
                    self.sem_log.log_file(
                        now_ms(),
                        LogActor::App,
                        "dir.sandbox",
                        SAMPLES_DIR,
                        &format!("{} virtual items", self.items.len()),
                    );
                } else {
                    self.sem_log
                        .log_error(now_ms(), NID_INPUT_PATH, "dir.load", &self.dir, &err);
                    self.set_status(StatusTone::Error, err);
                }
            }
        }
    }

    pub fn navigate_to<B: RenamerBackend>(&mut self, backend: &mut B, target: &str) {
        let Some(clean) = sanitize_home_dir(target) else {
            self.sem_log.log_error(
                now_ms(),
                NID_INPUT_PATH,
                "dir.blocked",
                target,
                "outside /home",
            );
            self.set_status(
                StatusTone::Warn,
                "Only directories inside /home can be browsed.",
            );
            return;
        };
        self.dir = clean.clone();
        self.path_edit = clean;
        self.load_current_dir(backend, true);
        self.persist_dirty = true;
    }

    pub fn recompute(&mut self) {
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
        } else if vis_len > 0 {
            self.focused_row = Some(0);
        }
    }

    pub fn visible_indices(&self) -> Vec<usize> {
        let mut out = Vec::with_capacity(self.preview.len());
        for (i, row) in self.preview.iter().enumerate() {
            if !self.filter_changed_only
                || matches!(
                    row.status,
                    PreviewStatus::Ready | PreviewStatus::Collision | PreviewStatus::InvalidName
                )
            {
                out.push(i);
            }
        }
        out
    }

    pub fn set_status(&mut self, tone: StatusTone, msg: impl Into<String>) {
        self.status_tone = tone;
        self.status_msg = msg.into();
    }

    pub fn refresh_default_status(&mut self) {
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

    pub fn active_text_ref(&self, field: InputField) -> &str {
        match field {
            InputField::Path => &self.path_edit,
            InputField::Find => &self.rule.find,
            InputField::Replace => &self.rule.replace,
            InputField::Prefix => &self.rule.prefix,
            InputField::Suffix => &self.rule.suffix,
        }
    }

    pub fn active_text_mut(&mut self, field: InputField) -> &mut String {
        match field {
            InputField::Path => &mut self.path_edit,
            InputField::Find => &mut self.rule.find,
            InputField::Replace => &mut self.rule.replace,
            InputField::Prefix => &mut self.rule.prefix,
            InputField::Suffix => &mut self.rule.suffix,
        }
    }

    pub fn focus_input(&mut self, field: InputField) {
        self.focused_input = Some(field);
        self.caret = self.active_text_ref(field).len();
    }

    pub fn set_input_value<B: RenamerBackend>(
        &mut self,
        backend: &mut B,
        field: InputField,
        raw: &str,
    ) {
        let max_len = if field == InputField::Path { 180 } else { 80 };
        let clean = sanitize_utf8(raw, max_len);
        *self.active_text_mut(field) = clean.clone();
        self.caret = clean.len();
        if field == InputField::Path {
            self.focused_input = None;
            self.navigate_to(backend, &clean);
        } else {
            self.focused_input = Some(field);
            self.active_preset = None;
            self.recompute();
            self.refresh_default_status();
            self.persist_dirty = true;
        }
    }

    pub fn apply_preset(&mut self, preset: PresetKind) {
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
        self.persist_dirty = true;
    }

    pub fn apply_rename<B: RenamerBackend>(&mut self, backend: &mut B) {
        if !self.summary.can_apply() {
            self.refresh_default_status();
            if self.summary.collisions > 0 || self.summary.invalid > 0 {
                self.sem_log.log_error(
                    now_ms(),
                    NID_BTN_APPLY,
                    "rename.blocked",
                    &self.dir,
                    &format!(
                        "conflicts={} invalid={}",
                        self.summary.collisions, self.summary.invalid
                    ),
                );
            }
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
            backend.rename_batch(&dir, &ops, nonce)
        };

        match res {
            Ok(n) => {
                let log_dir = dir.clone();
                self.undo_stack.push(RenameBatch { dir, ops });
                if self.undo_stack.len() > MAX_UNDO_BATCHES {
                    self.undo_stack.remove(0);
                }
                if self.virtual_mode {
                    sort_items(&mut self.items, self.sort_asc);
                    self.recompute();
                } else {
                    self.load_current_dir(backend, false);
                }
                self.set_status(
                    StatusTone::Ok,
                    format!("Renamed {n} item(s). Press Ctrl+Z or Undo to revert."),
                );
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "rename.apply",
                    &log_dir,
                    &format!("{n} renamed, undo={}", self.undo_stack.len()),
                );
                self.persist_dirty = true;
            }
            Err(err) => {
                self.sem_log
                    .log_error(now_ms(), NID_BTN_APPLY, "rename.apply", &dir, &err);
                self.set_status(StatusTone::Error, format!("Rename rolled back: {err}"));
            }
        }
    }

    pub fn undo_last<B: RenamerBackend>(&mut self, backend: &mut B) {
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
            backend.rename_batch(&batch.dir, &rev_ops, nonce)
        };

        match res {
            Ok(n) => {
                let batch_dir = batch.dir.clone();
                if self.dir != batch.dir {
                    self.dir = batch.dir.clone();
                    self.path_edit = batch.dir;
                }
                if self.virtual_mode {
                    sort_items(&mut self.items, self.sort_asc);
                    self.recompute();
                } else {
                    self.load_current_dir(backend, false);
                }
                self.set_status(
                    StatusTone::Ok,
                    format!("Undid last batch ({n} item(s) restored)."),
                );
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "rename.undo",
                    &batch_dir,
                    &format!("{n} restored, undo={}", self.undo_stack.len()),
                );
                self.persist_dirty = true;
            }
            Err(err) => {
                let batch_dir = batch.dir.clone();
                self.undo_stack.push(batch);
                self.sem_log
                    .log_error(now_ms(), NID_BTN_UNDO, "rename.undo", &batch_dir, &err);
                self.set_status(StatusTone::Error, format!("Undo failed: {err}"));
            }
        }
    }

    pub fn toggle_select_all(&mut self) {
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

    pub fn all_selectable_selected(&self) -> bool {
        self.summary.selected > 0
            && self
                .items
                .iter()
                .all(|it| it.protected || (it.is_dir && !self.rule.include_dirs) || it.selected)
    }

    pub fn toggle_row_at_visible_pos(&mut self, abs_vis_pos: usize) -> bool {
        let vis = self.visible_indices();
        let Some(&preview_idx) = vis.get(abs_vis_pos) else {
            return false;
        };
        let Some(row) = self.preview.get(preview_idx) else {
            return false;
        };
        let item_idx = row.item_index;
        let Some(it) = self.items.get_mut(item_idx) else {
            return false;
        };
        if !it.protected && (!it.is_dir || self.rule.include_dirs) {
            it.selected = !it.selected;
            self.focused_row = Some(abs_vis_pos);
            self.recompute();
            self.refresh_default_status();
            true
        } else {
            let name = it.name.clone();
            let is_dir = it.is_dir;
            let protected = it.protected;
            self.focused_row = Some(abs_vis_pos);
            if protected {
                self.set_status(
                    StatusTone::Warn,
                    format!("'{name}' is a protected system item."),
                );
            } else if is_dir {
                self.set_status(
                    StatusTone::Info,
                    format!("Enable 'Include folders in rename' to select folder '{name}'."),
                );
            }
            false
        }
    }

    pub fn activate_row_at_visible_pos<B: RenamerBackend>(
        &mut self,
        backend: &mut B,
        abs_vis_pos: usize,
    ) -> bool {
        let vis = self.visible_indices();
        let Some(&preview_idx) = vis.get(abs_vis_pos) else {
            return false;
        };
        let Some(row) = self.preview.get(preview_idx).cloned() else {
            return false;
        };
        self.focused_input = None;
        self.focused_row = Some(abs_vis_pos);
        if row.is_dir {
            if row.protected {
                self.set_status(
                    StatusTone::Warn,
                    format!("'{}' is a protected system folder.", row.old_name),
                );
            } else {
                let next = join_path(&self.dir, &row.old_name);
                self.navigate_to(backend, &next);
            }
            true
        } else if !row.protected {
            if let Some(it) = self.items.get_mut(row.item_index) {
                it.selected = !it.selected;
                self.recompute();
                self.refresh_default_status();
                true
            } else {
                false
            }
        } else {
            self.set_status(
                StatusTone::Warn,
                format!("'{}' is a protected item.", row.old_name),
            );
            true
        }
    }

    pub fn handle_click<B: RenamerBackend>(&mut self, backend: &mut B, hit: Hit) {
        match hit {
            Hit::NavSamples => {
                let _ = backend.seed_samples(false);
                self.navigate_to(backend, SAMPLES_DIR);
            }
            Hit::NavHome => self.navigate_to(backend, "/home"),
            Hit::NavUp => {
                if self.dir.eq_ignore_ascii_case("/home") {
                    self.set_status(StatusTone::Info, "Already at /home root.");
                } else {
                    let parent = parent_home_dir(&self.dir);
                    self.navigate_to(backend, &parent);
                }
            }
            Hit::Input(field) => self.focus_input(field),
            Hit::BtnRefresh => self.load_current_dir(backend, true),
            Hit::BtnResetLab => {
                let ok = backend.seed_samples(true);
                self.dir = String::from(SAMPLES_DIR);
                self.path_edit = String::from(SAMPLES_DIR);
                if !ok {
                    self.virtual_mode = true;
                    self.items = default_sample_items();
                    sort_items(&mut self.items, self.sort_asc);
                    self.scroll = 0;
                    self.focused_row = Some(0);
                    self.recompute();
                } else {
                    self.virtual_mode = false;
                    self.load_current_dir(backend, false);
                }
                self.undo_stack.clear();
                self.apply_preset(PresetKind::PhotoWeb);
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "samples.reset",
                    SAMPLES_DIR,
                    "10 demo files",
                );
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
                self.persist_dirty = true;
            }
            Hit::ToggleWildcards => {
                self.rule.use_wildcards = !self.rule.use_wildcards;
                self.active_preset = None;
                self.recompute();
                self.refresh_default_status();
                self.persist_dirty = true;
            }
            Hit::Case(mode) => {
                self.rule.case_mode = mode;
                self.active_preset = None;
                self.recompute();
                self.refresh_default_status();
                self.persist_dirty = true;
            }
            Hit::Scope(scope) => {
                self.rule.scope = scope;
                self.active_preset = None;
                self.recompute();
                self.refresh_default_status();
                self.persist_dirty = true;
            }
            Hit::NumPos(pos) => {
                self.rule.num_pos = pos;
                self.active_preset = None;
                self.recompute();
                self.refresh_default_status();
                self.persist_dirty = true;
            }
            Hit::NumStartDec => {
                self.rule.num_start = self.rule.num_start.saturating_sub(1);
                self.active_preset = None;
                self.recompute();
                if self.rule.num_pos == NumberPos::Off {
                    self.set_status(
                        StatusTone::Info,
                        format!(
                            "Start index = {} (set Index to Prefix or Suffix to number files).",
                            self.rule.num_start
                        ),
                    );
                } else {
                    self.refresh_default_status();
                }
                self.persist_dirty = true;
            }
            Hit::NumStartInc => {
                self.rule.num_start = (self.rule.num_start + 1).min(9999);
                self.active_preset = None;
                self.recompute();
                if self.rule.num_pos == NumberPos::Off {
                    self.set_status(
                        StatusTone::Info,
                        format!(
                            "Start index = {} (set Index to Prefix or Suffix to number files).",
                            self.rule.num_start
                        ),
                    );
                } else {
                    self.refresh_default_status();
                }
                self.persist_dirty = true;
            }
            Hit::NumPadDec => {
                self.rule.num_pad = self.rule.num_pad.saturating_sub(1).max(1);
                self.active_preset = None;
                self.recompute();
                if self.rule.num_pos == NumberPos::Off {
                    self.set_status(
                        StatusTone::Info,
                        format!(
                            "Zero padding = {} digits (set Index to Prefix or Suffix to apply).",
                            self.rule.num_pad
                        ),
                    );
                } else {
                    self.refresh_default_status();
                }
                self.persist_dirty = true;
            }
            Hit::NumPadInc => {
                self.rule.num_pad = (self.rule.num_pad + 1).min(6);
                self.active_preset = None;
                self.recompute();
                if self.rule.num_pos == NumberPos::Off {
                    self.set_status(
                        StatusTone::Info,
                        format!(
                            "Zero padding = {} digits (set Index to Prefix or Suffix to apply).",
                            self.rule.num_pad
                        ),
                    );
                } else {
                    self.refresh_default_status();
                }
                self.persist_dirty = true;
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
                self.persist_dirty = true;
            }
            Hit::ToggleSelectAll => self.toggle_select_all(),
            Hit::FilterAll => {
                self.filter_changed_only = false;
                self.scroll = 0;
                self.recompute();
                self.set_status(
                    StatusTone::Info,
                    format!("Filter: showing all {} items.", self.summary.total),
                );
            }
            Hit::FilterChanged => {
                self.filter_changed_only = true;
                self.scroll = 0;
                self.recompute();
                let vis_len = self.visible_indices().len();
                self.set_status(
                    StatusTone::Info,
                    format!("Filter: showing {vis_len} changed item(s)."),
                );
            }
            Hit::ToggleSort => {
                self.sort_asc = !self.sort_asc;
                sort_items(&mut self.items, self.sort_asc);
                self.recompute();
                self.set_status(
                    StatusTone::Info,
                    if self.sort_asc {
                        "Sorted A-Z (ascending)."
                    } else {
                        "Sorted Z-A (descending)."
                    },
                );
            }
            Hit::RowCheck(vis_idx) => {
                self.focused_input = None;
                let _ = self.toggle_row_at_visible_pos(self.scroll + vis_idx);
            }
            Hit::RowBody(vis_idx) => {
                let _ = self.activate_row_at_visible_pos(backend, self.scroll + vis_idx);
            }
            Hit::BtnUndo => self.undo_last(backend),
            Hit::BtnApply => self.apply_rename(backend),
        }
    }

    pub fn handle_wheel(&mut self, delta: i32) -> bool {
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

    pub fn set_num_start(&mut self, val: u32) {
        self.rule.num_start = val.min(9999);
        self.active_preset = None;
        self.recompute();
        if self.rule.num_pos == NumberPos::Off {
            self.set_status(
                StatusTone::Info,
                format!(
                    "Start index = {} (set Index to Prefix or Suffix to number files).",
                    self.rule.num_start
                ),
            );
        } else {
            self.refresh_default_status();
        }
        self.persist_dirty = true;
    }

    pub fn set_num_pad(&mut self, val: u8) {
        self.rule.num_pad = val.clamp(1, 6);
        self.active_preset = None;
        self.recompute();
        if self.rule.num_pos == NumberPos::Off {
            self.set_status(
                StatusTone::Info,
                format!(
                    "Zero padding = {} digits (set Index to Prefix or Suffix to apply).",
                    self.rule.num_pad
                ),
            );
        } else {
            self.refresh_default_status();
        }
        self.persist_dirty = true;
    }

    pub fn set_num_step(&mut self, val: u32) {
        self.rule.num_step = val.clamp(1, 1000);
        self.active_preset = None;
        self.recompute();
        self.refresh_default_status();
        self.persist_dirty = true;
    }

    pub fn set_num_sep(&mut self, sep: &str) {
        self.rule.num_sep = sanitize_utf8(sep, 16);
        self.active_preset = None;
        self.recompute();
        self.refresh_default_status();
        self.persist_dirty = true;
    }

    pub fn scroll_preview(&mut self, arg: &str) -> bool {
        let s = arg.trim();
        if s.is_empty() {
            return false;
        }
        let vis_len = self.visible_indices().len();
        let max_s = vis_len.saturating_sub(VISIBLE_ROWS);
        let new_scroll = if s.eq_ignore_ascii_case("up") {
            self.scroll.saturating_sub(1)
        } else if s.eq_ignore_ascii_case("down") {
            (self.scroll + 1).min(max_s)
        } else if s.eq_ignore_ascii_case("page_up") || s.eq_ignore_ascii_case("pgup") {
            self.scroll.saturating_sub(VISIBLE_ROWS)
        } else if s.eq_ignore_ascii_case("page_down") || s.eq_ignore_ascii_case("pgdn") {
            (self.scroll + VISIBLE_ROWS).min(max_s)
        } else if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("home") {
            0
        } else if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") {
            max_s
        } else if let Some(rest) = s.strip_prefix('+') {
            let Ok(d) = rest.parse::<usize>() else {
                return false;
            };
            self.scroll.saturating_add(d).min(max_s)
        } else if let Some(rest) = s.strip_prefix('-') {
            let Ok(d) = rest.parse::<usize>() else {
                return false;
            };
            self.scroll.saturating_sub(d)
        } else if let Some(rest) = s.strip_prefix('=') {
            let Ok(v) = rest.trim().parse::<usize>() else {
                return false;
            };
            v.min(max_s)
        } else if let Ok(v) = s.parse::<usize>() {
            v.min(max_s)
        } else {
            return false;
        };
        self.scroll = new_scroll;
        if vis_len > 0 {
            if let Some(r) = self.focused_row {
                if r < self.scroll {
                    self.focused_row = Some(self.scroll);
                } else if r >= self.scroll + VISIBLE_ROWS {
                    self.focused_row = Some((self.scroll + VISIBLE_ROWS - 1).min(vis_len - 1));
                }
            }
        }
        true
    }

    pub fn set_all_selected(&mut self, select: bool) {
        for it in &mut self.items {
            if !it.protected && (!it.is_dir || self.rule.include_dirs) {
                it.selected = select;
            }
        }
        self.recompute();
        self.refresh_default_status();
    }

    /// Exact inspector string rendered in `preview_footer` and mirrored into semantic `NID_LBL_INSPECTOR`.
    pub fn footer_text(&self) -> String {
        let vis = self.visible_indices();
        if let Some(fpos) = self.focused_row {
            if let Some(&pidx) = vis.get(fpos) {
                if let Some(r) = self.preview.get(pidx) {
                    return if r.is_dir {
                        if r.protected {
                            format!("Protected folder '{}' (cannot be renamed).", r.old_name)
                        } else if r.status == PreviewStatus::Ready {
                            format!("Folder {} -> {} (click row to open)", r.old_name, r.new_name)
                        } else {
                            format!("Folder '{}' — click row or press Enter to open.", r.old_name)
                        }
                    } else if r.status == PreviewStatus::Ready {
                        format!(
                            "{} -> {} ({})",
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
                    } else if r.status == PreviewStatus::Unchecked {
                        format!("{} ({}) — unchecked (skipped)", r.old_name, format_size(r.size))
                    } else {
                        format!("{} ({}) — unchanged", r.old_name, format_size(r.size))
                    };
                }
            }
        }
        String::from(
            "Ctrl+F: Find | Tab: Next input | Space: Toggle | Ctrl+Z: Undo | Ctrl+Enter: Apply",
        )
    }

    /// Concise active-rules readout for semantic `NID_PANEL_RULES`.
    pub fn rules_summary(&self) -> String {
        let preset = match self.active_preset {
            Some(p) => p.label(),
            None => "Custom",
        };
        let num = match self.rule.num_pos {
            NumberPos::Off => String::from("Off"),
            pos => format!(
                "{}(start={},pad={})",
                pos.label(),
                self.rule.num_start,
                self.rule.num_pad
            ),
        };
        format!(
            "{} | Case:{}({}) | Index:{}",
            preset,
            self.rule.case_mode.label(),
            self.rule.scope.label(),
            num
        )
    }

    pub fn undo_button_label(&self) -> String {
        if self.undo_stack.is_empty() {
            String::from("Undo")
        } else {
            format!("Undo ({})", self.undo_stack.len())
        }
    }

    pub fn apply_button_label(&self) -> String {
        if self.summary.can_apply() {
            format!("Apply Rename ({})", self.summary.ready)
        } else if self.summary.collisions > 0 {
            String::from("Resolve Conflicts")
        } else if self.summary.invalid > 0 {
            String::from("Fix Invalid Names")
        } else {
            String::from("Apply Rename")
        }
    }
}
