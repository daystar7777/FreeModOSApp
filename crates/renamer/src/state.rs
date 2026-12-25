//! Cross-target application state, Semantic UI tree builder, and `OP_SEMANTIC_ACT` dispatcher.
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use crate::{
    engine::{
        compute_preview, default_sample_items, execute_two_phase_rename, format_size, invert_batch,
        join_path, parent_home_dir, sanitize_home_dir, sort_items, ApplyScope, CaseMode, FileItem,
        FileSystemOps, NumberPos, PersistedState, PresetKind, PreviewRow, PreviewStatus,
        PreviewSummary, RenameBatch, RenameRule, MAX_UNDO_BATCHES, SAMPLES_DIR,
    },
    layout::{Hit, InputField, Layout, VISIBLE_ROWS},
};
use alloc::{format, string::String, vec::Vec};
use app_semantic::{
    sanitize_utf8, Role, SemanticAction, SemanticOutcome, SemanticTree, ST_CHECKED, ST_ENABLED,
    ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};

// Stable OS-native Semantic UI node IDs (<= 58 active nodes, well within MAX_NODES = 96).
// 10..29: Navigation, presets, filter tabs, sort
pub const NID_NAV_SAMPLES: u32 = 10;
pub const NID_NAV_HOME: u32 = 11;
pub const NID_NAV_UP: u32 = 12;
pub const NID_BTN_REFRESH: u32 = 13;
pub const NID_BTN_RESET_LAB: u32 = 14;
pub const NID_PRESET_PHOTO_WEB: u32 = 20;
pub const NID_PRESET_NUMBERED: u32 = 21;
pub const NID_PRESET_DRAFT_FINAL: u32 = 22;
pub const NID_PRESET_CLEAR: u32 = 23;
pub const NID_FILTER_ALL: u32 = 24;
pub const NID_FILTER_CHANGED: u32 = 25;
pub const NID_BTN_SORT: u32 = 26;

// 30..59: Checkboxes, rule mode buttons, steppers, primary action buttons
pub const NID_CHK_MATCH_CASE: u32 = 30;
pub const NID_CHK_WILDCARDS: u32 = 31;
pub const NID_CHK_INCLUDE_DIRS: u32 = 32;
pub const NID_CHK_SELECT_ALL: u32 = 33;
pub const NID_CASE_KEEP: u32 = 34;
pub const NID_CASE_LOWER: u32 = 35;
pub const NID_CASE_UPPER: u32 = 36;
pub const NID_CASE_TITLE: u32 = 37;
pub const NID_CASE_SNAKE: u32 = 38;
pub const NID_CASE_KEBAB: u32 = 39;
pub const NID_SCOPE_STEM: u32 = 40;
pub const NID_SCOPE_FULL: u32 = 41;
pub const NID_SCOPE_EXT: u32 = 42;
pub const NID_NUM_OFF: u32 = 43;
pub const NID_NUM_PREFIX: u32 = 44;
pub const NID_NUM_SUFFIX: u32 = 45;
pub const NID_NUM_START_DEC: u32 = 46;
pub const NID_NUM_START_INC: u32 = 47;
pub const NID_NUM_PAD_DEC: u32 = 48;
pub const NID_NUM_PAD_INC: u32 = 49;
pub const NID_BTN_UNDO: u32 = 50;
pub const NID_BTN_APPLY: u32 = 51;

// 60..79: Textboxes / inputs
pub const NID_INPUT_PATH: u32 = 60;
pub const NID_INPUT_FIND: u32 = 61;
pub const NID_INPUT_REPLACE: u32 = 62;
pub const NID_INPUT_PREFIX: u32 = 63;
pub const NID_INPUT_SUFFIX: u32 = 64;

// 80..91: Visible preview table rows (VISIBLE_ROWS = 12 slots)
pub const NID_ROW_BASE: u32 = 80;
pub const NID_ROW_END: u32 = NID_ROW_BASE + VISIBLE_ROWS as u32 - 1;

// 120..139: Output, summary, inspector, and status readouts
pub const NID_LBL_SUMMARY: u32 = 120;
pub const NID_LBL_NUM_START: u32 = 121;
pub const NID_LBL_NUM_PAD: u32 = 122;
pub const NID_LIST_PREVIEW: u32 = 123;
pub const NID_LBL_INSPECTOR: u32 = 124;
pub const NID_LBL_STATUS: u32 = 125;
pub const NID_PANEL_RULES: u32 = 126;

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
}

impl AppState {
    pub fn new<B: RenamerBackend>(
        backend: &mut B,
        saved: Option<PersistedState>,
        initial_nonce: u64,
    ) -> Self {
        let seeded = backend.seed_samples(false);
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
        };
        app.load_current_dir(backend, false);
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

    pub fn navigate_to<B: RenamerBackend>(&mut self, backend: &mut B, target: &str) {
        let Some(clean) = sanitize_home_dir(target) else {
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
                self.persist_dirty = true;
            }
            Err(err) => {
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
                self.persist_dirty = true;
            }
            Err(err) => {
                self.undo_stack.push(batch);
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

    /// Builds the complete, deterministic OS-native Semantic UI tree from the exact painted layout.
    pub fn build_semantic_tree(&self) -> SemanticTree {
        let mut tree = SemanticTree::new();
        let l = &self.layout;

        let in_samples = self.dir.eq_ignore_ascii_case(SAMPLES_DIR);
        let in_home = self.dir.eq_ignore_ascii_case("/home");

        // 1. Navigation & top bar actions (10..14)
        tree.button(NID_NAV_SAMPLES, l.nav_samples, "Samples", true, in_samples);
        tree.button(NID_NAV_HOME, l.nav_home, "/home", true, in_home);
        tree.button(NID_NAV_UP, l.nav_up, "Up Directory", !in_home, false);
        tree.button(NID_BTN_REFRESH, l.btn_refresh, "Refresh", true, false);
        tree.button(NID_BTN_RESET_LAB, l.btn_reset_lab, "Reset Lab", true, false);

        // 2. Presets (20..23)
        let preset_ids = [
            NID_PRESET_PHOTO_WEB,
            NID_PRESET_NUMBERED,
            NID_PRESET_DRAFT_FINAL,
            NID_PRESET_CLEAR,
        ];
        for (i, preset) in PresetKind::ALL.iter().enumerate() {
            let lbl = format!("Preset: {}", preset.label());
            tree.button(
                preset_ids[i],
                l.presets[i],
                &lbl,
                true,
                self.active_preset == Some(*preset),
            );
        }

        // 3. Filter tabs & sort toggle (24..26)
        tree.tab(
            NID_FILTER_ALL,
            l.filter_all,
            "Filter: All",
            !self.filter_changed_only,
            false,
        );
        tree.tab(
            NID_FILTER_CHANGED,
            l.filter_changed,
            "Filter: Changed",
            self.filter_changed_only,
            false,
        );
        tree.button(
            NID_BTN_SORT,
            l.sort_btn,
            if self.sort_asc {
                "Sort A-Z"
            } else {
                "Sort Z-A"
            },
            true,
            false,
        );

        // 4. Checkboxes (30..33)
        tree.checkbox(
            NID_CHK_MATCH_CASE,
            l.toggle_match_case,
            "Match case",
            self.rule.case_sensitive,
            true,
        );
        tree.checkbox(
            NID_CHK_WILDCARDS,
            l.toggle_wildcards,
            "Wildcard * ?",
            self.rule.use_wildcards,
            true,
        );
        tree.checkbox(
            NID_CHK_INCLUDE_DIRS,
            l.toggle_include_dirs,
            "Include folders in rename",
            self.rule.include_dirs,
            true,
        );
        tree.checkbox(
            NID_CHK_SELECT_ALL,
            l.select_all_box,
            "Select all items",
            self.all_selectable_selected(),
            !self.items.is_empty(),
        );

        // 5. Case transform buttons (34..39)
        let case_ids = [
            NID_CASE_KEEP,
            NID_CASE_LOWER,
            NID_CASE_UPPER,
            NID_CASE_TITLE,
            NID_CASE_SNAKE,
            NID_CASE_KEBAB,
        ];
        for (i, mode) in CaseMode::ALL.iter().enumerate() {
            let lbl = format!("Case: {}", mode.label());
            tree.button(
                case_ids[i],
                l.case_btns[i],
                &lbl,
                true,
                self.rule.case_mode == *mode,
            );
        }

        // 6. Scope buttons (40..42)
        let scope_ids = [NID_SCOPE_STEM, NID_SCOPE_FULL, NID_SCOPE_EXT];
        for (i, scope) in ApplyScope::ALL.iter().enumerate() {
            let lbl = format!("Scope: {}", scope.label());
            tree.button(
                scope_ids[i],
                l.scope_btns[i],
                &lbl,
                true,
                self.rule.scope == *scope,
            );
        }

        // 7. Numbering mode & steppers (43..49)
        let num_ids = [NID_NUM_OFF, NID_NUM_PREFIX, NID_NUM_SUFFIX];
        for (i, pos) in NumberPos::ALL.iter().enumerate() {
            let lbl = format!("Index: {}", pos.label());
            tree.button(
                num_ids[i],
                l.num_pos_btns[i],
                &lbl,
                true,
                self.rule.num_pos == *pos,
            );
        }
        tree.button(
            NID_NUM_START_DEC,
            l.num_start_dec,
            "Decrease Start Index",
            self.rule.num_start > 0,
            false,
        );
        tree.button(
            NID_NUM_START_INC,
            l.num_start_inc,
            "Increase Start Index",
            self.rule.num_start < 9999,
            false,
        );
        tree.button(
            NID_NUM_PAD_DEC,
            l.num_pad_dec,
            "Decrease Zero Padding",
            self.rule.num_pad > 1,
            false,
        );
        tree.button(
            NID_NUM_PAD_INC,
            l.num_pad_inc,
            "Increase Zero Padding",
            self.rule.num_pad < 6,
            false,
        );

        // 8. Bottom primary action buttons (50..51)
        let undo_lbl = self.undo_button_label();
        let apply_lbl = self.apply_button_label();
        tree.button(
            NID_BTN_UNDO,
            l.btn_undo,
            &undo_lbl,
            !self.undo_stack.is_empty(),
            false,
        );
        tree.button(
            NID_BTN_APPLY,
            l.btn_apply,
            &apply_lbl,
            self.summary.can_apply(),
            false,
        );

        // 9. Textboxes (60..64)
        tree.textbox(
            NID_INPUT_PATH,
            l.input_path,
            "Directory Path",
            &self.path_edit,
            self.focused_input == Some(InputField::Path),
        );
        tree.textbox(
            NID_INPUT_FIND,
            l.input_find,
            "Find",
            &self.rule.find,
            self.focused_input == Some(InputField::Find),
        );
        tree.textbox(
            NID_INPUT_REPLACE,
            l.input_replace,
            "Replace With",
            &self.rule.replace,
            self.focused_input == Some(InputField::Replace),
        );
        tree.textbox(
            NID_INPUT_PREFIX,
            l.input_prefix,
            "Prefix",
            &self.rule.prefix,
            self.focused_input == Some(InputField::Prefix),
        );
        tree.textbox(
            NID_INPUT_SUFFIX,
            l.input_suffix,
            "Suffix",
            &self.rule.suffix,
            self.focused_input == Some(InputField::Suffix),
        );

        // 10. Visible preview table rows (80..91)
        let vis = self.visible_indices();
        for slot in 0..VISIBLE_ROWS {
            let abs_pos = self.scroll + slot;
            let Some(&pidx) = vis.get(abs_pos) else {
                break;
            };
            let Some(row) = self.preview.get(pidx) else {
                break;
            };
            let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
            if self.focused_row == Some(abs_pos) {
                st |= ST_SELECTED;
            }
            if row.selected {
                st |= ST_CHECKED;
            }
            let raw_lbl = if row.old_name.len() > 56 {
                format!("#{} {}", abs_pos + 1, row.old_name)
            } else {
                row.old_name.clone()
            };
            let lbl = {
                let s = sanitize_utf8(&raw_lbl, 64);
                if s.trim().is_empty() {
                    format!("Item {}", abs_pos + 1)
                } else {
                    s
                }
            };
            let val = format!(
                "-> {} [{}]{}",
                row.new_name,
                row.status.badge(),
                if row.selected { " (checked)" } else { "" }
            );
            tree.push(
                NID_ROW_BASE + slot as u32,
                Role::ListItem,
                st,
                l.row_rect(slot),
                &lbl,
                &val,
            );
        }

        // 11. Output, summary, inspector, and status readouts (120..126)
        let summary_val = format!(
            "{} items, {} ready, {} conflicts, {} invalid, {} selected",
            self.summary.total,
            self.summary.ready,
            self.summary.collisions,
            self.summary.invalid,
            self.summary.selected
        );
        tree.label_val(
            NID_LBL_SUMMARY,
            l.summary_badge_area,
            "Rename Summary",
            &summary_val,
        );

        let start_val = format!("{}", self.rule.num_start);
        tree.label_val(NID_LBL_NUM_START, l.num_start_val, "Index Start", &start_val);

        let pad_val = format!("{}", self.rule.num_pad);
        tree.label_val(NID_LBL_NUM_PAD, l.num_pad_val, "Index Pad", &pad_val);

        let list_val = if vis.is_empty() {
            if self.filter_changed_only {
                format!("0 changed items | {}", self.dir)
            } else {
                format!("Empty folder | {}", self.dir)
            }
        } else {
            let first = self.scroll + 1;
            let last = (self.scroll + VISIBLE_ROWS).min(vis.len());
            format!("Showing {first}-{last} of {} | {}", vis.len(), self.dir)
        };
        tree.list(NID_LIST_PREVIEW, l.table_body, "Live Preview Table", &list_val);

        let footer = self.footer_text();
        tree.label_val(
            NID_LBL_INSPECTOR,
            l.preview_footer,
            "Selected Item Detail",
            &footer,
        );

        tree.label_val(NID_LBL_STATUS, l.status_area, "Status", &self.status_msg);

        let rules_val = self.rules_summary();
        tree.panel(NID_PANEL_RULES, l.left_panel, "Active Rules", &rules_val);

        tree
    }

    /// Direct zero-coordinate `OP_SEMANTIC_ACT` handler (shared by host tests & FreeModOS bare-metal).
    pub fn handle_semantic_act<B: RenamerBackend>(
        &mut self,
        backend: &mut B,
        node_id: u32,
        action: SemanticAction<'_>,
    ) -> SemanticOutcome {
        match node_id {
            // Navigation buttons
            NID_NAV_SAMPLES => match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    self.handle_click(backend, Hit::NavSamples);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            },
            NID_NAV_HOME => match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    self.handle_click(backend, Hit::NavHome);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            },
            NID_NAV_UP => match action {
                SemanticAction::Invoke => {
                    self.handle_click(backend, Hit::NavUp);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            },
            NID_BTN_REFRESH => match action {
                SemanticAction::Invoke => {
                    self.handle_click(backend, Hit::BtnRefresh);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            },
            NID_BTN_RESET_LAB => match action {
                SemanticAction::Invoke => {
                    self.handle_click(backend, Hit::BtnResetLab);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            },

            // Presets
            NID_PRESET_PHOTO_WEB
            | NID_PRESET_NUMBERED
            | NID_PRESET_DRAFT_FINAL
            | NID_PRESET_CLEAR => match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let preset = match node_id {
                        NID_PRESET_PHOTO_WEB => PresetKind::PhotoWeb,
                        NID_PRESET_NUMBERED => PresetKind::Numbered,
                        NID_PRESET_DRAFT_FINAL => PresetKind::DraftFinal,
                        _ => PresetKind::Clear,
                    };
                    self.handle_click(backend, Hit::Preset(preset));
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            },

            // Filter tabs
            NID_FILTER_ALL => match action {
                SemanticAction::Select | SemanticAction::Invoke => {
                    self.handle_click(backend, Hit::FilterAll);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            },
            NID_FILTER_CHANGED => match action {
                SemanticAction::Select | SemanticAction::Invoke => {
                    self.handle_click(backend, Hit::FilterChanged);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            },

            // Sort toggle button
            NID_BTN_SORT => match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    self.handle_click(backend, Hit::ToggleSort);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            },

            // Checkboxes
            NID_CHK_MATCH_CASE => match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    self.handle_click(backend, Hit::ToggleMatchCase);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            },
            NID_CHK_WILDCARDS => match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    self.handle_click(backend, Hit::ToggleWildcards);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            },
            NID_CHK_INCLUDE_DIRS => match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    self.handle_click(backend, Hit::ToggleIncludeDirs);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            },
            NID_CHK_SELECT_ALL => match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    self.handle_click(backend, Hit::ToggleSelectAll);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            },

            // Case transform buttons
            NID_CASE_KEEP..=NID_CASE_KEBAB => match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let idx = (node_id - NID_CASE_KEEP) as usize;
                    if let Some(&mode) = CaseMode::ALL.get(idx) {
                        self.handle_click(backend, Hit::Case(mode));
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                _ => SemanticOutcome::Unsupported,
            },

            // Scope buttons
            NID_SCOPE_STEM..=NID_SCOPE_EXT => match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let idx = (node_id - NID_SCOPE_STEM) as usize;
                    if let Some(&scope) = ApplyScope::ALL.get(idx) {
                        self.handle_click(backend, Hit::Scope(scope));
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                _ => SemanticOutcome::Unsupported,
            },

            // Index / numbering buttons
            NID_NUM_OFF..=NID_NUM_SUFFIX => match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let idx = (node_id - NID_NUM_OFF) as usize;
                    if let Some(&pos) = NumberPos::ALL.get(idx) {
                        self.handle_click(backend, Hit::NumPos(pos));
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                _ => SemanticOutcome::Unsupported,
            },

            // Start & Pad steppers
            NID_NUM_START_DEC => match action {
                SemanticAction::Invoke => {
                    self.handle_click(backend, Hit::NumStartDec);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            },
            NID_NUM_START_INC => match action {
                SemanticAction::Invoke => {
                    self.handle_click(backend, Hit::NumStartInc);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            },
            NID_NUM_PAD_DEC => match action {
                SemanticAction::Invoke => {
                    self.handle_click(backend, Hit::NumPadDec);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            },
            NID_NUM_PAD_INC => match action {
                SemanticAction::Invoke => {
                    self.handle_click(backend, Hit::NumPadInc);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            },

            // Bottom primary actions
            NID_BTN_UNDO => match action {
                SemanticAction::Invoke => {
                    self.handle_click(backend, Hit::BtnUndo);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            },
            NID_BTN_APPLY => match action {
                SemanticAction::Invoke => {
                    self.handle_click(backend, Hit::BtnApply);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            },

            // Textboxes
            NID_INPUT_PATH | NID_INPUT_FIND | NID_INPUT_REPLACE | NID_INPUT_PREFIX
            | NID_INPUT_SUFFIX => {
                let field = match node_id {
                    NID_INPUT_PATH => InputField::Path,
                    NID_INPUT_FIND => InputField::Find,
                    NID_INPUT_REPLACE => InputField::Replace,
                    NID_INPUT_PREFIX => InputField::Prefix,
                    _ => InputField::Suffix,
                };
                match action {
                    SemanticAction::SetValue(text) => {
                        self.set_input_value(backend, field, text);
                        SemanticOutcome::Ok
                    }
                    SemanticAction::Focus | SemanticAction::Invoke => {
                        self.focus_input(field);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                }
            }

            // Visible preview table rows
            NID_ROW_BASE..=NID_ROW_END => {
                let slot = (node_id - NID_ROW_BASE) as usize;
                let vis = self.visible_indices();
                let abs_pos = self.scroll + slot;
                if abs_pos >= vis.len() {
                    return SemanticOutcome::NotFound;
                }
                match action {
                    SemanticAction::Select | SemanticAction::Focus => {
                        self.focused_input = None;
                        self.focused_row = Some(abs_pos);
                        SemanticOutcome::Ok
                    }
                    SemanticAction::Toggle => {
                        self.focused_input = None;
                        let _ = self.toggle_row_at_visible_pos(abs_pos);
                        SemanticOutcome::Ok
                    }
                    SemanticAction::Invoke => {
                        let _ = self.activate_row_at_visible_pos(backend, abs_pos);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                }
            }

            // Read-only labels/panels/list container
            NID_LBL_SUMMARY
            | NID_LBL_NUM_START
            | NID_LBL_NUM_PAD
            | NID_LIST_PREVIEW
            | NID_LBL_INSPECTOR
            | NID_LBL_STATUS
            | NID_PANEL_RULES => SemanticOutcome::Unsupported,

            _ => SemanticOutcome::NotFound,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{WIN_H, WIN_W};
    use alloc::{collections::BTreeMap, vec};
    use app_semantic::{ST_FOCUSED, ST_SECRET};

    struct MockBackend {
        dirs: BTreeMap<String, Vec<FileItem>>,
    }

    impl MockBackend {
        fn new() -> Self {
            let mut dirs = BTreeMap::new();
            dirs.insert(
                String::from("/home"),
                vec![
                    FileItem::dir("apps", true),
                    FileItem::dir("photos", false),
                    FileItem::file("notes.txt", 42),
                ],
            );
            dirs.insert(
                String::from("/home/photos"),
                vec![
                    FileItem::file("A.JPG", 100),
                    FileItem::file("B.JPG", 200),
                ],
            );
            Self { dirs }
        }
    }

    impl RenamerBackend for MockBackend {
        fn list_dir(&mut self, dir: &str, ascending: bool) -> Result<Vec<FileItem>, String> {
            let mut items = self
                .dirs
                .get(dir)
                .cloned()
                .ok_or_else(|| format!("Cannot open {dir} (ENOENT)"))?;
            sort_items(&mut items, ascending);
            Ok(items)
        }

        fn seed_samples(&mut self, reset: bool) -> bool {
            if reset || !self.dirs.contains_key(SAMPLES_DIR) {
                self.dirs
                    .insert(String::from(SAMPLES_DIR), default_sample_items());
            }
            true
        }

        fn rename_batch(
            &mut self,
            dir: &str,
            ops: &[(String, String)],
            nonce: u64,
        ) -> Result<usize, String> {
            let Some(items) = self.dirs.get_mut(dir) else {
                return Err(String::from("ENOENT"));
            };
            let mut vfs = VirtualFs { items };
            execute_two_phase_rename(&mut vfs, dir, ops, nonce)
        }
    }

    #[test]
    fn semantic_tree_valid_in_default_and_alternate_states() {
        let mut backend = MockBackend::new();
        let mut state = AppState::new(&mut backend, None, 1);

        // Default state (Photo & Web preset on 10 sample items)
        let t0 = state.build_semantic_tree();
        t0.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(t0.len() <= app_semantic::MAX_NODES);
        assert!(t0.find(NID_LBL_SUMMARY).unwrap().value.contains("8 ready"));
        assert!(t0.find(NID_LBL_STATUS).unwrap().value.contains("8 of 10"));
        assert_eq!(t0.find(NID_INPUT_FIND).unwrap().value, "IMG_2026_");
        assert_eq!(t0.find(NID_INPUT_REPLACE).unwrap().value, "trip_");
        assert!(t0
            .find(NID_ROW_BASE)
            .unwrap()
            .value
            .contains("capture_raw_01.png"));
        // Verify zero secret nodes leaked
        for n in t0.nodes() {
            assert_eq!(n.states & ST_SECRET, 0);
        }

        // Alternate state 1: Numbered 001 preset
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_PRESET_NUMBERED, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        let t1 = state.build_semantic_tree();
        t1.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_ne!(t0.fingerprint(), t1.fingerprint());
        assert!(t1.find(NID_LBL_SUMMARY).unwrap().value.contains("10 ready"));
        assert!(t1
            .find(NID_ROW_BASE)
            .unwrap()
            .value
            .contains("001_Capture_Raw_01.PNG"));

        // Alternate state 2: Clear rules + Changed filter (empty visible list!)
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_PRESET_CLEAR, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_FILTER_CHANGED, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        let t2 = state.build_semantic_tree();
        t2.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(t2.find(NID_ROW_BASE).is_none());
        assert!(t2
            .find(NID_LIST_PREVIEW)
            .unwrap()
            .value
            .contains("0 changed items"));

        // Alternate state 3: Navigate to /home (has protected dir + normal dir + file)
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_FILTER_ALL, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_NAV_HOME, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        let t3 = state.build_semantic_tree();
        t3.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(t3.find(NID_INPUT_PATH).unwrap().value, "/home");
    }

    #[test]
    fn semantic_actions_cover_invoke_select_toggle_set_value_focus_and_errors() {
        let mut backend = MockBackend::new();
        let mut state = AppState::new(&mut backend, None, 10);

        // Unknown ID -> NotFound
        assert_eq!(
            state.handle_semantic_act(&mut backend, 999999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        // Out-of-bounds visible row slot (10 items -> slots 0..10; slot 11 does not exist)
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_ROW_BASE + 11, SemanticAction::Select),
            SemanticOutcome::NotFound
        );
        // Unsupported action on read-only status label and on button
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_LBL_STATUS, SemanticAction::Invoke),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            state.handle_semantic_act(
                &mut backend,
                NID_BTN_APPLY,
                SemanticAction::SetValue("nope")
            ),
            SemanticOutcome::Unsupported
        );

        // Focus textbox
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_INPUT_FIND, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        let tf = state.build_semantic_tree();
        assert_ne!(tf.find(NID_INPUT_FIND).unwrap().states & ST_FOCUSED, 0);

        // SetValue on Find & Replace + Prefix
        assert_eq!(
            state.handle_semantic_act(
                &mut backend,
                NID_INPUT_FIND,
                SemanticAction::SetValue("Draft")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            state.handle_semantic_act(
                &mut backend,
                NID_INPUT_REPLACE,
                SemanticAction::SetValue("Final")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            state.handle_semantic_act(
                &mut backend,
                NID_INPUT_PREFIX,
                SemanticAction::SetValue("2026_")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.rule.find, "Draft");
        assert_eq!(state.rule.replace, "Final");
        assert_eq!(state.rule.prefix, "2026_");
        assert!(state.persist_dirty);

        // Toggle checkboxes
        assert!(!state.rule.case_sensitive);
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_CHK_MATCH_CASE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(state.rule.case_sensitive);
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_CHK_WILDCARDS, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(state.rule.use_wildcards);

        // Select case & scope & row
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_CASE_KEBAB, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(state.rule.case_mode, CaseMode::Kebab);
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_SCOPE_STEM, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(state.rule.scope, ApplyScope::NameOnly);
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_ROW_BASE + 2, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(state.focused_row, Some(2));

        // Toggle row checked state
        let was_checked = state.preview[2].selected;
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_ROW_BASE + 2, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_ne!(state.preview[2].selected, was_checked);

        // SetValue on Directory Path navigates directly
        assert_eq!(
            state.handle_semantic_act(
                &mut backend,
                NID_INPUT_PATH,
                SemanticAction::SetValue("/home/photos")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.dir, "/home/photos");
        assert_eq!(state.items.len(), 2);

        // Invalid path outside /home produces warning status without escaping /home
        assert_eq!(
            state.handle_semantic_act(
                &mut backend,
                NID_INPUT_PATH,
                SemanticAction::SetValue("/etc/passwd")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.dir, "/home/photos");
        assert_eq!(state.status_tone, StatusTone::Warn);
    }

    #[test]
    fn full_llm_semantic_rename_and_undo_workflow() {
        let mut backend = MockBackend::new();
        let mut state = AppState::new(&mut backend, None, 100);

        // Apply Numbered 001 preset via Invoke
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_PRESET_NUMBERED, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_NUM_START_INC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(state.rule.num_start, 2);

        // Execute Apply Rename via semantic Invoke
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_BTN_APPLY, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        let after_apply = state.build_semantic_tree();
        after_apply.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(after_apply.find(NID_BTN_UNDO).unwrap().label, "Undo (1)");
        assert!(after_apply
            .find(NID_LBL_STATUS)
            .unwrap()
            .value
            .contains("Renamed 10 item(s)"));
        assert!(state.items.iter().any(|it| it.name == "002_Capture_Raw_01.PNG"));

        // Execute Undo via semantic Invoke and verify full restoration
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_BTN_UNDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        let after_undo = state.build_semantic_tree();
        after_undo.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(after_undo.find(NID_BTN_UNDO).unwrap().label, "Undo");
        assert!(state.items.iter().any(|it| it.name == "Capture_Raw_01.PNG"));
    }

    #[test]
    fn interactive_labels_are_unique_and_conflict_invalid_states_report_cleanly() {
        use alloc::collections::BTreeSet;
        let mut backend = MockBackend::new();
        let mut state = AppState::new(&mut backend, None, 200);

        // Verify EVERY interactive node has a unique non-empty label <= 64 bytes
        let t = state.build_semantic_tree();
        t.assert_valid(WIN_W as i32, WIN_H as i32);
        let mut labels = BTreeSet::new();
        for n in t.nodes() {
            if (n.states & ST_INTERACTIVE) != 0 {
                assert!(n.label.len() <= app_semantic::LABEL_MAX);
                assert!(
                    labels.insert(n.label.clone()),
                    "duplicate interactive label '{}' (id={})",
                    n.label,
                    n.id
                );
            }
        }
        assert_eq!(t.len(), 56); // 46 static/readout + 10 sample rows (max 58 with 12 rows)

        // Stepper hint when Index is Off
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_NUM_START_INC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(state.status_msg.contains("Start index = 2"));
        assert!(state.status_msg.contains("Prefix or Suffix"));

        // Invalid filename state disables Apply button & updates semantic summary + label
        assert_eq!(
            state.handle_semantic_act(
                &mut backend,
                NID_INPUT_PREFIX,
                SemanticAction::SetValue("bad:prefix/")
            ),
            SemanticOutcome::Ok
        );
        let t_inv = state.build_semantic_tree();
        t_inv.assert_valid(WIN_W as i32, WIN_H as i32);
        let apply_node = t_inv.find(NID_BTN_APPLY).unwrap();
        assert_eq!(apply_node.label, "Fix Invalid Names");
        assert_eq!(apply_node.states & ST_ENABLED, 0);
        assert!(t_inv.find(NID_LBL_SUMMARY).unwrap().value.contains("10 invalid"));

        // Reset Lab restores clean Photo & Web state
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_BTN_RESET_LAB, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(state.rule, PresetKind::PhotoWeb.rule());
        assert_eq!(state.summary.ready, 8);

        // Sort toggle + Select All toggle + folder navigation via Invoke on ListItem
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_BTN_SORT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(!state.sort_asc);
        assert_eq!(
            state.build_semantic_tree().find(NID_BTN_SORT).unwrap().label,
            "Sort Z-A"
        );

        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_CHK_SELECT_ALL, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(state.summary.selected, 0);
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_CHK_SELECT_ALL, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(state.summary.selected, 10);

        // Navigate to /home, invoke 'photos' folder row to enter /home/photos, then Up back to /home
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_NAV_HOME, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        let photos_row = state
            .preview
            .iter()
            .position(|r| r.old_name == "photos")
            .expect("photos folder present");
        assert_eq!(
            state.handle_semantic_act(
                &mut backend,
                NID_ROW_BASE + photos_row as u32,
                SemanticAction::Invoke
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.dir, "/home/photos");
        assert_eq!(
            state.handle_semantic_act(&mut backend, NID_NAV_UP, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(state.dir, "/home");
    }
}
