//! GitDesk Core Workbench Engine (`no_std + alloc`, zero float).
//! Manages multiple repositories, working-tree / index / HEAD snapshots,
//! file & hunk staging/unstaging, commits & amend, branch checkout & merging,
//! stashes, multi-lane commit graph layout, hit-testing, and state persistence.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};

use crate::diff::{
    self, build_split_rows, build_unified_rows, diff_hunks, diff_stats, DiffHunk, DiffStats,
    SplitRow, UnifiedRow,
};
use crate::layout::{self, HitTarget};
use crate::sha1::{sha1_hex, short_sha};

#[cfg(target_os = "none")]
#[inline]
pub fn now_ms() -> u64 {
    userlib::syscall::clock_ns() / 1_000_000
}

#[cfg(not(target_os = "none"))]
#[inline]
pub fn now_ms() -> u64 {
    0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Changes,
    Graph,
    Branches,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffMode {
    Split,
    Unified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilePane {
    Staged,
    Unstaged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    CommitMessage,
    NewBranch,
    GraphFilter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusBadge {
    Modified,
    Added,
    Deleted,
    Untracked,
}

impl StatusBadge {
    pub const fn letter(self) -> &'static str {
        match self {
            Self::Modified => "M",
            Self::Added => "A",
            Self::Deleted => "D",
            Self::Untracked => "?",
        }
    }
}

/// A tracked or untracked file in a repository's three-tree model:
/// HEAD -> Index (staged) -> Worktree (unstaged).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub path: String,
    pub head: Option<String>,
    pub index: Option<String>,
    pub worktree: Option<String>,
}

impl FileEntry {
    pub fn has_staged(&self) -> bool {
        self.head != self.index
    }

    pub fn has_unstaged(&self) -> bool {
        self.index != self.worktree
    }

    pub fn staged_badge(&self) -> Option<StatusBadge> {
        if !self.has_staged() {
            return None;
        }
        match (&self.head, &self.index) {
            (None, Some(_)) => Some(StatusBadge::Added),
            (Some(_), None) => Some(StatusBadge::Deleted),
            (Some(_), Some(_)) => Some(StatusBadge::Modified),
            (None, None) => None,
        }
    }

    pub fn unstaged_badge(&self) -> Option<StatusBadge> {
        if !self.has_unstaged() {
            return None;
        }
        match (&self.index, &self.worktree) {
            (None, Some(_)) => Some(StatusBadge::Untracked),
            (Some(_), None) => Some(StatusBadge::Deleted),
            (Some(_), Some(_)) => Some(StatusBadge::Modified),
            (None, None) => None,
        }
    }

    pub fn staged_stats(&self) -> DiffStats {
        let old = self.head.as_deref().unwrap_or("");
        let new = self.index.as_deref().unwrap_or("");
        diff_stats(old, new)
    }

    pub fn unstaged_stats(&self) -> DiffStats {
        let old = self.index.as_deref().unwrap_or("");
        let new = self.worktree.as_deref().unwrap_or("");
        diff_stats(old, new)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitFileDiff {
    pub path: String,
    pub badge: StatusBadge,
    pub old_text: String,
    pub new_text: String,
}

impl CommitFileDiff {
    pub fn stats(&self) -> DiffStats {
        diff_stats(&self.old_text, &self.new_text)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub sha: String,
    pub parents: Vec<String>,
    pub message: String,
    pub author: String,
    pub time_label: String,
    pub lane_hint: usize,
    pub files: Vec<CommitFileDiff>,
    /// Snapshot of repository files at this commit for checkout/branching.
    pub snapshot: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    pub tip_sha: String,
    pub ahead: u16,
    pub behind: u16,
    pub color_lane: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    pub target_sha: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StashEntry {
    pub label: String,
    pub branch: String,
    pub files: Vec<FileEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    pub name: String,
    pub root_path: String,
    pub current_branch: String,
    pub detached_head: Option<String>,
    pub branches: Vec<Branch>,
    pub tags: Vec<Tag>,
    pub commits: Vec<Commit>, // newest first
    pub files: Vec<FileEntry>,
    pub stashes: Vec<StashEntry>,
    pub commit_seq: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphRowView {
    pub commit_idx: usize,
    pub lane: usize,
    pub active_lanes: Vec<usize>,
    pub parent_lanes: Vec<usize>,
    pub is_merge: bool,
    pub is_head: bool,
    pub branch_refs: Vec<(String, usize)>,
    pub tag_refs: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Workbench {
    pub repos: Vec<Repo>,
    pub active_repo: usize,
    pub tab: Tab,
    pub diff_mode: DiffMode,
    pub focus: FocusField,
    pub selected_pane: FilePane,
    pub selected_path: String,
    pub staged_scroll: usize,
    pub unstaged_scroll: usize,
    pub diff_scroll: usize,
    pub commit_msg: String,
    pub amend_mode: bool,
    pub new_branch_input: String,
    pub graph_filter_branch: bool,
    pub graph_search: String,
    pub graph_scroll: usize,
    pub selected_commit_idx: usize,
    pub selected_commit_file: usize,
    pub commit_diff_scroll: usize,
    pub selected_branch_idx: usize,
    pub status_msg: String,
    pub home_entries: Vec<String>,
    pub last_copied_sha: String,
    pub dirty_persist: bool,
    pub sem_log: SemanticLogger,
}

impl Workbench {
    pub fn new() -> Self {
        let repos = vec![
            build_freemodos_kernel_repo(),
            build_uitk_toolkit_repo(),
            build_home_workspace_repo(),
        ];
        let mut sem_log = SemanticLogger::new("gitdesk");
        sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "gitdesk",
            &format!("repos={} active={}", repos.len(), repos[0].name),
        );
        let mut wb = Self {
            repos,
            active_repo: 0,
            tab: Tab::Changes,
            diff_mode: DiffMode::Split,
            focus: FocusField::None,
            selected_pane: FilePane::Unstaged,
            selected_path: String::new(),
            staged_scroll: 0,
            unstaged_scroll: 0,
            diff_scroll: 0,
            commit_msg: String::new(),
            amend_mode: false,
            new_branch_input: String::new(),
            graph_filter_branch: false,
            graph_search: String::new(),
            graph_scroll: 0,
            selected_commit_idx: 0,
            selected_commit_file: 0,
            commit_diff_scroll: 0,
            selected_branch_idx: 0,
            status_msg: String::from("Ready - 2 staged, 3 unstaged on main"),
            home_entries: vec![
                String::from("/home/.appdata/gitdesk"),
                String::from("/home/apps/gitdesk"),
            ],
            last_copied_sha: String::new(),
            dirty_persist: false,
            sem_log,
        };
        wb.ensure_valid_selection();
        wb
    }

    pub fn repo(&self) -> &Repo {
        let idx = self.active_repo.min(self.repos.len().saturating_sub(1));
        &self.repos[idx]
    }

    pub fn repo_mut(&mut self) -> &mut Repo {
        let idx = self.active_repo.min(self.repos.len().saturating_sub(1));
        &mut self.repos[idx]
    }

    pub fn window_title(&self) -> String {
        let r = self.repo();
        if let Some(d) = &r.detached_head {
            format!("GitDesk - {} (@{})", r.name, short_sha(d))
        } else {
            format!("GitDesk - {} ({})", r.name, r.current_branch)
        }
    }

    pub fn set_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.focus = FocusField::None;
        self.ensure_valid_selection();
        let repo = self.repo();
        self.status_msg = match tab {
            Tab::Changes => format!(
                "Changes - {} staged, {} unstaged on {}",
                self.staged_indices().len(),
                self.unstaged_indices().len(),
                repo.current_branch
            ),
            Tab::Graph => {
                let n = self.compute_graph_rows().len();
                format!("Commit Graph - {} commit(s) in {}", n, repo.name)
            }
            Tab::Branches => format!(
                "Branches - {} branch(es), {} stash(es) on {}",
                repo.branches.len(),
                repo.stashes.len(),
                repo.current_branch
            ),
        };
    }

    pub fn commit_diff_row_count(&self) -> usize {
        let Some(c) = self.repo().commits.get(self.selected_commit_idx) else {
            return 0;
        };
        let Some(cf) = c.files.get(self.selected_commit_file).or_else(|| c.files.first()) else {
            return 0;
        };
        let hunks = diff_hunks(&cf.old_text, &cf.new_text, 2);
        build_unified_rows(&hunks).len()
    }

    pub fn head_sha(&self) -> String {
        let r = self.repo();
        if let Some(d) = &r.detached_head {
            return d.clone();
        }
        r.branches
            .iter()
            .find(|b| b.name == r.current_branch)
            .map(|b| b.tip_sha.clone())
            .or_else(|| r.commits.first().map(|c| c.sha.clone()))
            .unwrap_or_default()
    }

    pub fn staged_indices(&self) -> Vec<usize> {
        self.repo()
            .files
            .iter()
            .enumerate()
            .filter(|(_, f)| f.has_staged())
            .map(|(i, _)| i)
            .collect()
    }

    pub fn unstaged_indices(&self) -> Vec<usize> {
        self.repo()
            .files
            .iter()
            .enumerate()
            .filter(|(_, f)| f.has_unstaged())
            .map(|(i, _)| i)
            .collect()
    }

    pub fn total_dirty_count(&self) -> usize {
        self.staged_indices().len() + self.unstaged_indices().len()
    }

    pub fn staged_totals(&self) -> (usize, DiffStats) {
        let mut count = 0usize;
        let mut total = DiffStats::default();
        for f in &self.repo().files {
            if f.has_staged() {
                count += 1;
                let s = f.staged_stats();
                total.added += s.added;
                total.removed += s.removed;
            }
        }
        (count, total)
    }

    pub fn selected_file(&self) -> Option<&FileEntry> {
        self.repo()
            .files
            .iter()
            .find(|f| f.path == self.selected_path)
    }

    pub fn selected_diff_texts(&self) -> (&str, &str) {
        let Some(f) = self.selected_file() else {
            return ("", "");
        };
        match self.selected_pane {
            FilePane::Staged => (
                f.head.as_deref().unwrap_or(""),
                f.index.as_deref().unwrap_or(""),
            ),
            FilePane::Unstaged => (
                f.index.as_deref().unwrap_or(""),
                f.worktree.as_deref().unwrap_or(""),
            ),
        }
    }

    pub fn selected_hunks(&self) -> Vec<DiffHunk> {
        let (old_t, new_t) = self.selected_diff_texts();
        diff_hunks(old_t, new_t, 3)
    }

    pub fn diff_row_count(&self) -> usize {
        let hunks = self.selected_hunks();
        match self.diff_mode {
            DiffMode::Unified => build_unified_rows(&hunks).len(),
            DiffMode::Split => build_split_rows(&hunks).len(),
        }
    }

    pub fn ensure_valid_selection(&mut self) {
        let staged = self.staged_indices();
        let unstaged = self.unstaged_indices();

        let current_valid = match self.selected_pane {
            FilePane::Staged => staged
                .iter()
                .any(|&i| self.repo().files[i].path == self.selected_path),
            FilePane::Unstaged => unstaged
                .iter()
                .any(|&i| self.repo().files[i].path == self.selected_path),
        };

        if !current_valid {
            if let Some(&idx) = unstaged.first() {
                self.selected_pane = FilePane::Unstaged;
                self.selected_path = self.repo().files[idx].path.clone();
            } else if let Some(&idx) = staged.first() {
                self.selected_pane = FilePane::Staged;
                self.selected_path = self.repo().files[idx].path.clone();
            } else {
                self.selected_path.clear();
            }
            self.diff_scroll = 0;
        }

        let max_s = staged.len().saturating_sub(layout::STAGED_VISIBLE_ROWS);
        if self.staged_scroll > max_s {
            self.staged_scroll = max_s;
        }
        let max_u = unstaged.len().saturating_sub(layout::UNSTAGED_VISIBLE_ROWS);
        if self.unstaged_scroll > max_u {
            self.unstaged_scroll = max_u;
        }
        let max_d = self
            .diff_row_count()
            .saturating_sub(layout::DIFF_VISIBLE_ROWS);
        if self.diff_scroll > max_d {
            self.diff_scroll = max_d;
        }
        let c_len = self.repo().commits.len();
        if c_len == 0 {
            self.selected_commit_idx = 0;
        } else if self.selected_commit_idx >= c_len {
            self.selected_commit_idx = 0;
        }
        let g_rows = self.compute_graph_rows();
        let max_g = g_rows.len().saturating_sub(layout::GRAPH_VISIBLE_ROWS);
        if self.graph_scroll > max_g {
            self.graph_scroll = max_g;
        }
        let max_cd = self
            .commit_diff_row_count()
            .saturating_sub(layout::COMMIT_DIFF_VISIBLE);
        if self.commit_diff_scroll > max_cd {
            self.commit_diff_scroll = max_cd;
        }
        let b_len = self.repo().branches.len();
        if b_len == 0 {
            self.selected_branch_idx = 0;
        } else if self.selected_branch_idx >= b_len {
            self.selected_branch_idx = b_len - 1;
        }
    }

    pub fn switch_repo(&mut self, index: usize) {
        if index < self.repos.len() {
            self.active_repo = index;
            self.staged_scroll = 0;
            self.unstaged_scroll = 0;
            self.diff_scroll = 0;
            self.graph_scroll = 0;
            self.graph_search.clear();
            self.selected_commit_idx = 0;
            self.selected_commit_file = 0;
            self.commit_diff_scroll = 0;
            self.selected_branch_idx = 0;
            self.selected_path.clear();
            self.ensure_valid_selection();
            let name = self.repo().name.clone();
            let branch = self.repo().current_branch.clone();
            self.status_msg = format!("Switched repo -> {} ({})", name, branch);
            self.sem_log
                .log_state(now_ms(), "git.repo", &name, &branch);
        }
    }

    pub fn switch_repo_by_name(&mut self, name: &str) -> bool {
        let needle = name.trim();
        if let Some(idx) = self
            .repos
            .iter()
            .position(|r| r.name.eq_ignore_ascii_case(needle))
        {
            self.switch_repo(idx);
            return true;
        }
        false
    }

    pub fn select_file_by_path(&mut self, path: &str, pane: Option<FilePane>) -> bool {
        let target_pane = match pane {
            Some(p) => p,
            None => {
                let is_unstaged = self
                    .repo()
                    .files
                    .iter()
                    .any(|f| f.path == path && f.has_unstaged());
                if is_unstaged {
                    FilePane::Unstaged
                } else {
                    FilePane::Staged
                }
            }
        };
        let list = match target_pane {
            FilePane::Staged => self.staged_indices(),
            FilePane::Unstaged => self.unstaged_indices(),
        };
        let Some(pos) = list
            .iter()
            .position(|&fi| self.repo().files[fi].path == path)
        else {
            return false;
        };
        self.selected_pane = target_pane;
        self.selected_path = String::from(path);
        self.diff_scroll = 0;
        match target_pane {
            FilePane::Staged => {
                if pos < self.staged_scroll {
                    self.staged_scroll = pos;
                } else if pos >= self.staged_scroll + layout::STAGED_VISIBLE_ROWS {
                    self.staged_scroll = pos + 1 - layout::STAGED_VISIBLE_ROWS;
                }
            }
            FilePane::Unstaged => {
                if pos < self.unstaged_scroll {
                    self.unstaged_scroll = pos;
                } else if pos >= self.unstaged_scroll + layout::UNSTAGED_VISIBLE_ROWS {
                    self.unstaged_scroll = pos + 1 - layout::UNSTAGED_VISIBLE_ROWS;
                }
            }
        }
        self.status_msg = format!(
            "Viewing {} diff: {}",
            if target_pane == FilePane::Staged { "staged" } else { "unstaged" },
            path
        );
        true
    }

    pub fn select_commit_by_sha(&mut self, sha_prefix: &str) -> bool {
        let q = sha_prefix.trim();
        if q.is_empty() {
            return false;
        }
        let rows = self.compute_graph_rows();
        let found = rows.iter().enumerate().find(|(_, gr)| {
            let c = &self.repo().commits[gr.commit_idx];
            c.sha.len() >= q.len() && c.sha[..q.len()].eq_ignore_ascii_case(q)
        });
        if let Some((vis_pos, gr)) = found {
            self.selected_commit_idx = gr.commit_idx;
            self.selected_commit_file = 0;
            self.commit_diff_scroll = 0;
            if vis_pos < self.graph_scroll {
                self.graph_scroll = vis_pos;
            } else if vis_pos >= self.graph_scroll + layout::GRAPH_VISIBLE_ROWS {
                self.graph_scroll = vis_pos + 1 - layout::GRAPH_VISIBLE_ROWS;
            }
            let c = &self.repo().commits[self.selected_commit_idx];
            self.status_msg = format!("Commit {} {}", short_sha(&c.sha), c.message);
            return true;
        }
        // Fallback across full commit list even if filtered
        if let Some(ci) = self.repo().commits.iter().position(|c| {
            c.sha.len() >= q.len() && c.sha[..q.len()].eq_ignore_ascii_case(q)
        }) {
            self.selected_commit_idx = ci;
            self.selected_commit_file = 0;
            self.commit_diff_scroll = 0;
            let c = &self.repo().commits[ci];
            self.status_msg = format!("Commit {} {}", short_sha(&c.sha), c.message);
            return true;
        }
        false
    }

    pub fn checkout_branch_by_name(&mut self, name: &str) -> bool {
        let needle = name.trim();
        let Some(idx) = self
            .repo()
            .branches
            .iter()
            .position(|b| b.name == needle)
        else {
            return false;
        };
        if self.repo().branches[idx].name == self.repo().current_branch
            && self.repo().detached_head.is_none()
        {
            self.status_msg = format!("Already on branch '{}'", needle);
            return true;
        }
        self.checkout_branch(idx)
    }

    pub fn merge_branch_by_name(&mut self, name: &str) -> bool {
        let needle = name.trim();
        let Some(idx) = self
            .repo()
            .branches
            .iter()
            .position(|b| b.name == needle)
        else {
            return false;
        };
        self.merge_branch(idx)
    }

    pub fn cycle_repo(&mut self) {
        let next = (self.active_repo + 1) % self.repos.len().max(1);
        self.switch_repo(next);
    }

    pub fn toggle_diff_mode(&mut self) {
        self.diff_mode = match self.diff_mode {
            DiffMode::Split => DiffMode::Unified,
            DiffMode::Unified => DiffMode::Split,
        };
        self.diff_scroll = 0;
        self.status_msg = match self.diff_mode {
            DiffMode::Split => String::from("Diff view: Side-by-Side (Split)"),
            DiffMode::Unified => String::from("Diff view: Unified"),
        };
    }

    pub fn select_staged_visible(&mut self, vis_idx: usize) {
        let staged = self.staged_indices();
        let abs = self.staged_scroll + vis_idx;
        if let Some(&file_idx) = staged.get(abs) {
            let p = self.repo().files[file_idx].path.clone();
            self.selected_pane = FilePane::Staged;
            self.selected_path = p.clone();
            self.diff_scroll = 0;
            self.focus = FocusField::None;
            self.status_msg = format!("Viewing staged diff: {}", p);
        }
    }

    pub fn select_unstaged_visible(&mut self, vis_idx: usize) {
        let unstaged = self.unstaged_indices();
        let abs = self.unstaged_scroll + vis_idx;
        if let Some(&file_idx) = unstaged.get(abs) {
            let p = self.repo().files[file_idx].path.clone();
            self.selected_pane = FilePane::Unstaged;
            self.selected_path = p.clone();
            self.diff_scroll = 0;
            self.focus = FocusField::None;
            self.status_msg = format!("Viewing unstaged diff: {}", p);
        }
    }

    pub fn set_commit_msg(&mut self, text: &str) {
        let clean: String = text
            .chars()
            .filter(|&c| (c as u32) >= 0x20 && (c as u32) != 0x7F)
            .take(72)
            .collect();
        self.commit_msg = clean;
        self.focus = FocusField::CommitMessage;
        self.status_msg = if self.commit_msg.is_empty() {
            String::from("Commit message cleared")
        } else {
            format!("Commit message set ({} chars)", self.commit_msg.len())
        };
    }

    pub fn set_new_branch_input(&mut self, text: &str) {
        let clean: String = text
            .chars()
            .filter(|&c| (c as u32) >= 0x20 && (c as u32) != 0x7F)
            .take(28)
            .collect();
        self.new_branch_input = clean;
        self.focus = FocusField::NewBranch;
        self.status_msg = if self.new_branch_input.is_empty() {
            String::from("Branch name input cleared")
        } else {
            format!("New branch name: {}", self.new_branch_input)
        };
    }

    pub fn set_graph_search(&mut self, text: &str) {
        let clean: String = text
            .chars()
            .filter(|&c| (c as u32) >= 0x20 && (c as u32) != 0x7F)
            .take(40)
            .collect();
        self.graph_search = clean;
        self.graph_scroll = 0;
        let rows = self.compute_graph_rows();
        if let Some(first) = rows.first() {
            if !rows.iter().any(|r| r.commit_idx == self.selected_commit_idx) {
                self.selected_commit_idx = first.commit_idx;
                self.selected_commit_file = 0;
                self.commit_diff_scroll = 0;
            }
        }
        self.status_msg = if self.graph_search.is_empty() {
            format!("Graph filter cleared ({} commits)", rows.len())
        } else {
            format!(
                "Filter '{}': {} matching commit(s)",
                self.graph_search,
                rows.len()
            )
        };
    }

    pub fn stage_file(&mut self, path: &str) -> bool {
        let Some(f) = self.repo_mut().files.iter_mut().find(|f| f.path == path) else {
            return false;
        };
        if !f.has_unstaged() {
            return false;
        }
        f.index = f.worktree.clone();
        self.status_msg = format!("Staged {}", path);
        self.dirty_persist = true;
        self.ensure_valid_selection();
        self.sem_log.log_state(now_ms(), "git.stage", path, "file");
        true
    }

    pub fn unstage_file(&mut self, path: &str) -> bool {
        let Some(f) = self.repo_mut().files.iter_mut().find(|f| f.path == path) else {
            return false;
        };
        if !f.has_staged() {
            return false;
        }
        f.index = f.head.clone();
        self.status_msg = format!("Unstaged {}", path);
        self.dirty_persist = true;
        self.ensure_valid_selection();
        self.sem_log
            .log_state(now_ms(), "git.unstage", path, "file");
        true
    }

    pub fn stage_all(&mut self) -> usize {
        let mut count = 0usize;
        for f in &mut self.repo_mut().files {
            if f.has_unstaged() {
                f.index = f.worktree.clone();
                count += 1;
            }
        }
        if count > 0 {
            self.status_msg = format!("Staged all {} file(s)", count);
            self.dirty_persist = true;
            self.ensure_valid_selection();
            self.sem_log
                .log_state(now_ms(), "git.stage_all", "index", &format!("{count} files"));
        } else {
            self.status_msg = String::from("Working tree already clean");
        }
        count
    }

    pub fn unstage_all(&mut self) -> usize {
        let mut count = 0usize;
        for f in &mut self.repo_mut().files {
            if f.has_staged() {
                f.index = f.head.clone();
                count += 1;
            }
        }
        if count > 0 {
            self.status_msg = format!("Unstaged all {} file(s)", count);
            self.dirty_persist = true;
            self.ensure_valid_selection();
            self.sem_log.log_state(
                now_ms(),
                "git.unstage_all",
                "index",
                &format!("{count} files"),
            );
        } else {
            self.status_msg = String::from("Index is empty");
        }
        count
    }

    /// Stage a single hunk from working tree into index, OR unstage a single hunk from index toward HEAD.
    pub fn toggle_hunk(&mut self, hunk_index: usize) -> bool {
        let path = self.selected_path.clone();
        let pane = self.selected_pane;
        let Some(f) = self.repo_mut().files.iter_mut().find(|f| f.path == path) else {
            return false;
        };
        match pane {
            FilePane::Unstaged => {
                if f.index.is_none() && f.worktree.is_some() {
                    // Untracked file: staging hunk 0 stages the file content.
                    let new_text = f.worktree.as_deref().unwrap_or("");
                    if let Some(patched) = diff::apply_hunk_forward("", new_text, hunk_index) {
                        f.index = Some(patched);
                    } else {
                        f.index = f.worktree.clone();
                    }
                } else if f.worktree.is_none() && f.index.is_some() {
                    f.index = None;
                } else {
                    let old_t = f.index.as_deref().unwrap_or("");
                    let new_t = f.worktree.as_deref().unwrap_or("");
                    let Some(patched) = diff::apply_hunk_forward(old_t, new_t, hunk_index) else {
                        return false;
                    };
                    f.index = Some(patched);
                }
                self.status_msg = format!("Staged hunk #{} of {}", hunk_index + 1, path);
            }
            FilePane::Staged => {
                if f.head.is_none() && f.index.is_some() {
                    let new_t = f.index.as_deref().unwrap_or("");
                    if let Some(patched) = diff::apply_hunk_reverse("", new_t, hunk_index) {
                        if patched.is_empty() {
                            f.index = None;
                        } else {
                            f.index = Some(patched);
                        }
                    } else {
                        f.index = None;
                    }
                } else if f.index.is_none() && f.head.is_some() {
                    f.index = f.head.clone();
                } else {
                    let old_t = f.head.as_deref().unwrap_or("");
                    let new_t = f.index.as_deref().unwrap_or("");
                    let Some(patched) = diff::apply_hunk_reverse(old_t, new_t, hunk_index) else {
                        return false;
                    };
                    f.index = Some(patched);
                }
                self.status_msg = format!("Unstaged hunk #{} of {}", hunk_index + 1, path);
            }
        }
        self.dirty_persist = true;
        self.ensure_valid_selection();
        true
    }

    pub fn discard_hunk(&mut self, hunk_index: usize) -> bool {
        if self.selected_pane != FilePane::Unstaged {
            return false;
        }
        let path = self.selected_path.clone();
        let Some(f) = self.repo_mut().files.iter_mut().find(|f| f.path == path) else {
            return false;
        };
        if f.index.is_none() {
            // Untracked file discard removes worktree entry.
            f.worktree = None;
        } else if f.worktree.is_none() {
            f.worktree = f.index.clone();
        } else {
            let old_t = f.index.as_deref().unwrap_or("");
            let new_t = f.worktree.as_deref().unwrap_or("");
            let Some(reverted) = diff::apply_hunk_reverse(old_t, new_t, hunk_index) else {
                return false;
            };
            f.worktree = Some(reverted);
        }
        self.repo_mut()
            .files
            .retain(|f| f.head.is_some() || f.index.is_some() || f.worktree.is_some());
        self.status_msg = format!("Discarded hunk #{} of {}", hunk_index + 1, path);
        self.dirty_persist = true;
        self.ensure_valid_selection();
        true
    }

    pub fn discard_selected_file(&mut self) -> bool {
        let path = self.selected_path.clone();
        if path.is_empty() {
            return false;
        }
        let pane = self.selected_pane;
        let Some(f) = self.repo_mut().files.iter_mut().find(|f| f.path == path) else {
            return false;
        };
        if pane == FilePane::Staged {
            f.index = f.head.clone();
            self.status_msg = format!("Unstaged {}", path);
        } else {
            f.worktree = f.index.clone();
            self.status_msg = format!("Discarded working changes in {}", path);
        }
        self.repo_mut()
            .files
            .retain(|f| f.head.is_some() || f.index.is_some() || f.worktree.is_some());
        self.dirty_persist = true;
        self.ensure_valid_selection();
        true
    }

    pub fn toggle_selected_file_stage(&mut self) -> bool {
        let path = self.selected_path.clone();
        if path.is_empty() {
            return false;
        }
        match self.selected_pane {
            FilePane::Staged => self.unstage_file(&path),
            FilePane::Unstaged => self.stage_file(&path),
        }
    }

    pub fn apply_commit_prefix(&mut self, idx: usize) {
        let prefix = match idx {
            0 => "feat: ",
            1 => "fix: ",
            _ => "refactor: ",
        };
        let mut body = self.commit_msg.as_str();
        for p in ["feat: ", "fix: ", "refactor: "] {
            if let Some(rest) = body.strip_prefix(p) {
                body = rest;
                break;
            }
        }
        let combined: String = format!("{}{}", prefix, body).chars().take(72).collect();
        self.commit_msg = combined;
        self.focus = FocusField::CommitMessage;
        self.status_msg = format!("Applied commit prefix '{}'", prefix.trim());
    }

    pub fn commit_staged(&mut self) -> Option<String> {
        let msg = self.commit_msg.trim().to_string();
        if msg.is_empty() {
            self.status_msg = String::from("Enter a commit message first");
            self.focus = FocusField::CommitMessage;
            self.sem_log
                .log_error(now_ms(), 36, "git.commit", "message", "empty commit message");
            return None;
        }

        let staged_files: Vec<CommitFileDiff> = self
            .repo()
            .files
            .iter()
            .filter_map(|f| {
                let badge = f.staged_badge()?;
                Some(CommitFileDiff {
                    path: f.path.clone(),
                    badge,
                    old_text: f.head.clone().unwrap_or_default(),
                    new_text: f.index.clone().unwrap_or_default(),
                })
            })
            .collect();

        if staged_files.is_empty() && !self.amend_mode {
            self.status_msg = String::from("Nothing staged to commit — stage a file or hunk first");
            self.sem_log
                .log_error(now_ms(), 36, "git.commit", "index", "nothing staged");
            return None;
        }

        let parent_sha = self.head_sha();
        let amend = self.amend_mode;

        let new_sha = {
            let repo = self.repo_mut();
            repo.commit_seq = repo.commit_seq.wrapping_add(1);
            let branch_lane = repo
                .branches
                .iter()
                .find(|b| b.name == repo.current_branch)
                .map(|b| b.color_lane)
                .unwrap_or(0);

            let (parents, combined_files) = if amend && !repo.commits.is_empty() {
                let old_head = repo.commits.remove(0);
                let mut merged = old_head.files;
                for sf in staged_files {
                    if let Some(existing) = merged.iter_mut().find(|x| x.path == sf.path) {
                        existing.new_text = sf.new_text;
                        existing.badge = sf.badge;
                    } else {
                        merged.push(sf);
                    }
                }
                (old_head.parents, merged)
            } else {
                let ps = if parent_sha.is_empty() {
                    Vec::new()
                } else {
                    vec![parent_sha.clone()]
                };
                (ps, staged_files)
            };

            // Advance HEAD to match Index.
            for f in &mut repo.files {
                f.head = f.index.clone();
            }
            repo.files
                .retain(|f| f.head.is_some() || f.index.is_some() || f.worktree.is_some());

            let snapshot: Vec<(String, String)> = repo
                .files
                .iter()
                .filter_map(|f| f.head.as_ref().map(|t| (f.path.clone(), t.clone())))
                .collect();

            let mut hash_input = format!(
                "commit:{}:{}:{}:{}",
                repo.name,
                repo.commit_seq,
                msg,
                parents.join(",")
            );
            for (p, t) in &snapshot {
                hash_input.push_str(p);
                hash_input.push(':');
                hash_input.push_str(t);
            }
            let sha = sha1_hex(hash_input.as_bytes());

            let commit = Commit {
                sha: sha.clone(),
                parents,
                message: msg.clone(),
                author: String::from("dev"),
                time_label: String::from("just now"),
                lane_hint: branch_lane,
                files: combined_files,
                snapshot,
            };
            repo.commits.insert(0, commit);

            if repo.detached_head.is_some() {
                repo.detached_head = Some(sha.clone());
            } else if let Some(b) = repo
                .branches
                .iter_mut()
                .find(|b| b.name == repo.current_branch)
            {
                b.tip_sha = sha.clone();
                if !amend {
                    b.ahead = b.ahead.saturating_add(1);
                }
            }
            sha
        };

        self.commit_msg.clear();
        self.amend_mode = false;
        self.focus = FocusField::None;
        self.selected_commit_idx = 0;
        self.selected_commit_file = 0;
        self.dirty_persist = true;
        self.ensure_valid_selection();
        let branch = self.repo().current_branch.clone();
        self.status_msg = format!(
            "{} {} on {}",
            if amend { "Amended" } else { "Committed" },
            short_sha(&new_sha),
            branch
        );
        self.sem_log.log_state(
            now_ms(),
            if amend { "git.amend" } else { "git.commit" },
            short_sha(&new_sha),
            &format!("{branch}: {msg}"),
        );
        Some(new_sha)
    }

    pub fn create_branch(&mut self, raw_name: &str) -> bool {
        let name: String = raw_name
            .trim()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/' | '.'))
            .take(28)
            .collect();
        if name.is_empty() {
            self.status_msg = String::from("Enter a branch name (e.g. feat/nvme)");
            self.focus = FocusField::NewBranch;
            return false;
        }
        if self.repo().branches.iter().any(|b| b.name == name) {
            self.status_msg = format!("Branch '{}' already exists", name);
            return false;
        }
        let tip = self.head_sha();
        let lane = (self.repo().branches.len()) % 4;
        {
            let repo = self.repo_mut();
            repo.branches.push(Branch {
                name: name.clone(),
                tip_sha: tip,
                ahead: 0,
                behind: 0,
                color_lane: lane,
            });
            repo.current_branch = name.clone();
            repo.detached_head = None;
        }
        self.new_branch_input.clear();
        self.focus = FocusField::None;
        self.dirty_persist = true;
        self.status_msg = format!("Created & switched to branch '{}'", name);
        self.sem_log
            .log_state(now_ms(), "git.branch.create", &name, "switched");
        true
    }

    pub fn checkout_branch(&mut self, branch_idx: usize) -> bool {
        let Some(target) = self.repo().branches.get(branch_idx).cloned() else {
            return false;
        };
        if target.name == self.repo().current_branch && self.repo().detached_head.is_none() {
            self.status_msg = format!("Already on branch '{}'", target.name);
            return false;
        }
        self.checkout_commit_sha(&target.tip_sha, Some(&target.name))
    }

    pub fn checkout_commit_sha(&mut self, sha: &str, branch_name: Option<&str>) -> bool {
        let Some(commit) = self.repo().commits.iter().find(|c| c.sha == sha).cloned() else {
            return false;
        };
        {
            let repo = self.repo_mut();
            // Preserve unstaged local edits where possible, update HEAD/Index to target snapshot.
            let mut next_files: Vec<FileEntry> = Vec::new();
            for (path, content) in &commit.snapshot {
                let preserved_wt = repo
                    .files
                    .iter()
                    .find(|f| f.path == *path && f.has_unstaged())
                    .and_then(|f| f.worktree.clone());
                next_files.push(FileEntry {
                    path: path.clone(),
                    head: Some(content.clone()),
                    index: Some(content.clone()),
                    worktree: preserved_wt.or_else(|| Some(content.clone())),
                });
            }
            // Keep untracked files.
            for f in &repo.files {
                if f.head.is_none()
                    && f.index.is_none()
                    && f.worktree.is_some()
                    && !next_files.iter().any(|nf| nf.path == f.path)
                {
                    next_files.push(f.clone());
                }
            }
            repo.files = next_files;
            if let Some(bn) = branch_name {
                repo.current_branch = bn.to_string();
                repo.detached_head = None;
            } else {
                repo.detached_head = Some(commit.sha.clone());
            }
        }
        self.dirty_persist = true;
        self.ensure_valid_selection();
        self.status_msg = match branch_name {
            Some(bn) => format!("Checked out branch '{}' ({})", bn, short_sha(sha)),
            None => format!("Detached HEAD at {}", short_sha(sha)),
        };
        self.sem_log.log_state(
            now_ms(),
            "git.checkout",
            branch_name.unwrap_or("DETACHED"),
            short_sha(sha),
        );
        true
    }

    pub fn merge_branch(&mut self, branch_idx: usize) -> bool {
        let Some(src) = self.repo().branches.get(branch_idx).cloned() else {
            return false;
        };
        let cur_name = self.repo().current_branch.clone();
        if src.name == cur_name {
            self.status_msg = String::from("Cannot merge a branch into itself");
            return false;
        }
        let head_sha = self.head_sha();
        if src.tip_sha == head_sha {
            self.status_msg = format!("Branch '{}' is already up to date", src.name);
            return false;
        }
        let Some(src_commit) = self
            .repo()
            .commits
            .iter()
            .find(|c| c.sha == src.tip_sha)
            .cloned()
        else {
            return false;
        };

        let merge_sha = {
            let repo = self.repo_mut();
            repo.commit_seq = repo.commit_seq.wrapping_add(1);
            let mut diffs = Vec::new();
            for (path, src_content) in &src_commit.snapshot {
                if let Some(existing) = repo.files.iter_mut().find(|f| f.path == *path) {
                    let old_t = existing.head.clone().unwrap_or_default();
                    if old_t != *src_content {
                        diffs.push(CommitFileDiff {
                            path: path.clone(),
                            badge: StatusBadge::Modified,
                            old_text: old_t,
                            new_text: src_content.clone(),
                        });
                        existing.head = Some(src_content.clone());
                        existing.index = Some(src_content.clone());
                        existing.worktree = Some(src_content.clone());
                    }
                } else {
                    diffs.push(CommitFileDiff {
                        path: path.clone(),
                        badge: StatusBadge::Added,
                        old_text: String::new(),
                        new_text: src_content.clone(),
                    });
                    repo.files.push(FileEntry {
                        path: path.clone(),
                        head: Some(src_content.clone()),
                        index: Some(src_content.clone()),
                        worktree: Some(src_content.clone()),
                    });
                }
            }
            let snapshot: Vec<(String, String)> = repo
                .files
                .iter()
                .filter_map(|f| f.head.as_ref().map(|t| (f.path.clone(), t.clone())))
                .collect();
            let msg = format!("Merge branch '{}' into {}", src.name, cur_name);
            let sha = sha1_hex(
                format!("merge:{}:{}:{}:{}", repo.name, repo.commit_seq, head_sha, src.tip_sha)
                    .as_bytes(),
            );
            let cur_lane = repo
                .branches
                .iter()
                .find(|b| b.name == cur_name)
                .map(|b| b.color_lane)
                .unwrap_or(0);
            repo.commits.insert(
                0,
                Commit {
                    sha: sha.clone(),
                    parents: vec![head_sha, src.tip_sha.clone()],
                    message: msg,
                    author: String::from("dev"),
                    time_label: String::from("just now"),
                    lane_hint: cur_lane,
                    files: diffs,
                    snapshot,
                },
            );
            if let Some(b) = repo.branches.iter_mut().find(|b| b.name == cur_name) {
                b.tip_sha = sha.clone();
                b.ahead = b.ahead.saturating_add(1);
            }
            sha
        };

        self.selected_commit_idx = 0;
        self.selected_commit_file = 0;
        self.dirty_persist = true;
        self.ensure_valid_selection();
        self.status_msg = format!(
            "Merged '{}' into {} ({})",
            src.name,
            cur_name,
            short_sha(&merge_sha)
        );
        self.sem_log.log_state(
            now_ms(),
            "git.merge",
            &src.name,
            &format!("into {cur_name} ({})", short_sha(&merge_sha)),
        );
        true
    }

    pub fn cherry_pick_selected_commit(&mut self) -> bool {
        let Some(commit) = self.repo().commits.get(self.selected_commit_idx).cloned() else {
            return false;
        };
        if commit.files.is_empty() {
            self.status_msg = String::from("Commit has no file changes to cherry-pick");
            return false;
        }
        {
            let repo = self.repo_mut();
            for cf in &commit.files {
                if let Some(f) = repo.files.iter_mut().find(|x| x.path == cf.path) {
                    f.worktree = Some(cf.new_text.clone());
                } else {
                    repo.files.push(FileEntry {
                        path: cf.path.clone(),
                        head: None,
                        index: None,
                        worktree: Some(cf.new_text.clone()),
                    });
                }
            }
        }
        self.tab = Tab::Changes;
        self.dirty_persist = true;
        self.ensure_valid_selection();
        self.status_msg = format!(
            "Cherry-picked {} into working tree",
            short_sha(&commit.sha)
        );
        true
    }

    pub fn stash_push(&mut self) -> bool {
        if self.total_dirty_count() == 0 {
            self.status_msg = String::from("No local changes to stash");
            return false;
        }
        let branch = self.repo().current_branch.clone();
        let dirty_count = self.total_dirty_count();
        {
            let repo = self.repo_mut();
            let saved = repo.files.clone();
            for f in &mut repo.files {
                f.index = f.head.clone();
                f.worktree = f.head.clone();
            }
            repo.files.retain(|f| f.head.is_some());
            let label = format!("WIP on {}: {} file(s)", branch, dirty_count);
            repo.stashes.insert(
                0,
                StashEntry {
                    label,
                    branch: branch.clone(),
                    files: saved,
                },
            );
        }
        self.dirty_persist = true;
        self.ensure_valid_selection();
        self.status_msg = format!("Stashed {} dirty file(s) from {}", dirty_count, branch);
        self.sem_log.log_state(
            now_ms(),
            "git.stash.push",
            &branch,
            &format!("{dirty_count} files"),
        );
        true
    }

    pub fn stash_pop(&mut self, idx: usize) -> bool {
        if idx >= self.repo().stashes.len() {
            self.status_msg = String::from("No stash entry to pop");
            return false;
        }
        let stash = self.repo_mut().stashes.remove(idx);
        self.repo_mut().files = stash.files;
        self.dirty_persist = true;
        self.ensure_valid_selection();
        self.status_msg = format!("Popped stash@{{{}}}: {}", idx, stash.label);
        self.sem_log
            .log_state(now_ms(), "git.stash.pop", &format!("stash@{{{idx}}}"), &stash.label);
        true
    }

    pub fn stash_drop(&mut self, idx: usize) -> bool {
        if idx >= self.repo().stashes.len() {
            return false;
        }
        let dropped = self.repo_mut().stashes.remove(idx);
        self.dirty_persist = true;
        self.status_msg = format!("Dropped stash@{{{}}}: {}", idx, dropped.label);
        self.sem_log.log_state(
            now_ms(),
            "git.stash.drop",
            &format!("stash@{{{idx}}}"),
            &dropped.label,
        );
        true
    }

    /// Compute visible commits & multi-lane branch graph geometry.
    pub fn compute_graph_rows(&self) -> Vec<GraphRowView> {
        let repo = self.repo();
        let head = self.head_sha();

        // Filter commits by active branch and/or search query.
        let mut filtered_indices: Vec<usize> = if self.graph_filter_branch {
            let mut allowed = Vec::new();
            let mut cur = head.clone();
            let mut guard = 0usize;
            while !cur.is_empty() && guard < 64 {
                guard += 1;
                if let Some((idx, c)) = repo.commits.iter().enumerate().find(|(_, c)| c.sha == cur)
                {
                    if !allowed.contains(&idx) {
                        allowed.push(idx);
                    }
                    cur = c.parents.first().cloned().unwrap_or_default();
                } else {
                    break;
                }
            }
            allowed
        } else {
            (0..repo.commits.len()).collect()
        };

        let query = self.graph_search.trim();
        if !query.is_empty() {
            filtered_indices.retain(|&idx| {
                let c = &repo.commits[idx];
                contains_ascii_ci(&c.sha, query)
                    || contains_ascii_ci(&c.message, query)
                    || contains_ascii_ci(&c.author, query)
                    || repo
                        .branches
                        .iter()
                        .any(|b| b.tip_sha == c.sha && contains_ascii_ci(&b.name, query))
                    || repo
                        .tags
                        .iter()
                        .any(|t| t.target_sha == c.sha && contains_ascii_ci(&t.name, query))
            });
        }

        let mut rows = Vec::with_capacity(filtered_indices.len());
        let mut live_lanes: Vec<Option<String>> = Vec::new();

        for &ci in &filtered_indices {
            let c = &repo.commits[ci];
            let lane = if let Some(pos) = live_lanes
                .iter()
                .position(|slot| slot.as_deref() == Some(c.sha.as_str()))
            {
                pos
            } else {
                let target = c.lane_hint.min(3);
                while live_lanes.len() <= target {
                    live_lanes.push(None);
                }
                if live_lanes[target].is_none() {
                    target
                } else if let Some(free) = live_lanes.iter().position(|s| s.is_none()) {
                    free
                } else {
                    live_lanes.push(None);
                    live_lanes.len() - 1
                }
            };

            let mut active_lanes = Vec::new();
            for (li, slot) in live_lanes.iter().enumerate() {
                if slot.is_some() || li == lane {
                    active_lanes.push(li);
                }
            }

            // Update live lanes for parents of this commit.
            live_lanes[lane] = c.parents.first().cloned();
            let mut parent_lanes = Vec::new();
            if !c.parents.is_empty() {
                parent_lanes.push(lane);
            }
            for extra_parent in c.parents.iter().skip(1) {
                if let Some(pos) = live_lanes
                    .iter()
                    .position(|s| s.as_deref() == Some(extra_parent.as_str()))
                {
                    parent_lanes.push(pos);
                } else if let Some(free) = live_lanes.iter().position(|s| s.is_none()) {
                    live_lanes[free] = Some(extra_parent.clone());
                    parent_lanes.push(free);
                } else {
                    live_lanes.push(Some(extra_parent.clone()));
                    parent_lanes.push(live_lanes.len() - 1);
                }
            }
            // Deduplicate lanes converging on same parent SHA.
            for i in 0..live_lanes.len() {
                if let Some(ref s) = live_lanes[i] {
                    let s_clone = s.clone();
                    for j in (i + 1)..live_lanes.len() {
                        if live_lanes[j].as_deref() == Some(s_clone.as_str()) {
                            live_lanes[j] = None;
                        }
                    }
                }
            }

            let branch_refs: Vec<(String, usize)> = repo
                .branches
                .iter()
                .filter(|b| b.tip_sha == c.sha)
                .map(|b| (b.name.clone(), b.color_lane))
                .collect();
            let tag_refs: Vec<String> = repo
                .tags
                .iter()
                .filter(|t| t.target_sha == c.sha)
                .map(|t| t.name.clone())
                .collect();

            rows.push(GraphRowView {
                commit_idx: ci,
                lane,
                active_lanes,
                parent_lanes,
                is_merge: c.parents.len() > 1,
                is_head: c.sha == head,
                branch_refs,
                tag_refs,
            });
        }
        rows
    }

    pub fn move_selection(&mut self, delta: i32) {
        match self.tab {
            Tab::Changes => {
                let staged = self.staged_indices();
                let unstaged = self.unstaged_indices();
                let mut combined: Vec<(FilePane, String, usize)> = Vec::new();
                for (pos, &i) in staged.iter().enumerate() {
                    combined.push((FilePane::Staged, self.repo().files[i].path.clone(), pos));
                }
                for (pos, &i) in unstaged.iter().enumerate() {
                    combined.push((FilePane::Unstaged, self.repo().files[i].path.clone(), pos));
                }
                if combined.is_empty() {
                    return;
                }
                let cur = combined
                    .iter()
                    .position(|(p, path, _)| *p == self.selected_pane && *path == self.selected_path)
                    .unwrap_or(0);
                let next = (cur as i32 + delta).clamp(0, combined.len() as i32 - 1) as usize;
                self.selected_pane = combined[next].0;
                self.selected_path = combined[next].1.clone();
                let pos = combined[next].2;
                match self.selected_pane {
                    FilePane::Staged => {
                        if pos < self.staged_scroll {
                            self.staged_scroll = pos;
                        } else if pos >= self.staged_scroll + layout::STAGED_VISIBLE_ROWS {
                            self.staged_scroll = pos + 1 - layout::STAGED_VISIBLE_ROWS;
                        }
                    }
                    FilePane::Unstaged => {
                        if pos < self.unstaged_scroll {
                            self.unstaged_scroll = pos;
                        } else if pos >= self.unstaged_scroll + layout::UNSTAGED_VISIBLE_ROWS {
                            self.unstaged_scroll = pos + 1 - layout::UNSTAGED_VISIBLE_ROWS;
                        }
                    }
                }
                self.diff_scroll = 0;
                let pane_str = match self.selected_pane {
                    FilePane::Staged => "staged",
                    FilePane::Unstaged => "unstaged",
                };
                self.status_msg = format!("Selected {} ({})", self.selected_path, pane_str);
            }
            Tab::Graph => {
                let rows = self.compute_graph_rows();
                if rows.is_empty() {
                    return;
                }
                let cur = rows
                    .iter()
                    .position(|r| r.commit_idx == self.selected_commit_idx)
                    .unwrap_or(0);
                let next = (cur as i32 + delta).clamp(0, rows.len() as i32 - 1) as usize;
                self.selected_commit_idx = rows[next].commit_idx;
                self.selected_commit_file = 0;
                self.commit_diff_scroll = 0;
                if next < self.graph_scroll {
                    self.graph_scroll = next;
                } else if next >= self.graph_scroll + layout::GRAPH_VISIBLE_ROWS {
                    self.graph_scroll = next + 1 - layout::GRAPH_VISIBLE_ROWS;
                }
                if let Some(c) = self.repo().commits.get(self.selected_commit_idx) {
                    self.status_msg = format!("Commit {} {}", short_sha(&c.sha), c.message);
                }
            }
            Tab::Branches => {
                let b_len = self.repo().branches.len();
                if b_len == 0 {
                    return;
                }
                let next = (self.selected_branch_idx as i32 + delta)
                    .clamp(0, b_len as i32 - 1) as usize;
                self.selected_branch_idx = next;
                let b = &self.repo().branches[next];
                self.status_msg = format!(
                    "Selected branch '{}' ({}) — Enter to checkout",
                    b.name,
                    short_sha(&b.tip_sha)
                );
            }
        }
    }

    pub fn switch_pane_horizontal(&mut self, dir: i32) -> bool {
        match self.tab {
            Tab::Changes => {
                let target_pane = if dir < 0 {
                    FilePane::Staged
                } else {
                    FilePane::Unstaged
                };
                let list = match target_pane {
                    FilePane::Staged => self.staged_indices(),
                    FilePane::Unstaged => self.unstaged_indices(),
                };
                if let Some(&fi) = list.first() {
                    let p = self.repo().files[fi].path.clone();
                    self.selected_pane = target_pane;
                    self.selected_path = p.clone();
                    self.diff_scroll = 0;
                    self.status_msg = format!(
                        "Switched to {} pane: {}",
                        if target_pane == FilePane::Staged { "staged" } else { "unstaged" },
                        p
                    );
                    return true;
                }
                false
            }
            Tab::Graph => {
                let (file_count, next_path) = {
                    let Some(c) = self.repo().commits.get(self.selected_commit_idx) else {
                        return false;
                    };
                    let n = c.files.len();
                    if n <= 1 {
                        return false;
                    }
                    let next = (self.selected_commit_file as i32 + dir)
                        .clamp(0, n as i32 - 1) as usize;
                    (next, c.files[next].path.clone())
                };
                if file_count != self.selected_commit_file {
                    self.selected_commit_file = file_count;
                    self.commit_diff_scroll = 0;
                    self.status_msg = format!("Inspecting commit file: {}", next_path);
                    return true;
                }
                false
            }
            Tab::Branches => false,
        }
    }

    pub fn scroll_diff(&mut self, delta: i32) {
        match self.tab {
            Tab::Changes => {
                let max_scroll = self
                    .diff_row_count()
                    .saturating_sub(layout::DIFF_VISIBLE_ROWS);
                self.diff_scroll =
                    (self.diff_scroll as i32 + delta).clamp(0, max_scroll as i32) as usize;
            }
            Tab::Graph => {
                let max_scroll = self
                    .commit_diff_row_count()
                    .saturating_sub(layout::COMMIT_DIFF_VISIBLE);
                self.commit_diff_scroll =
                    (self.commit_diff_scroll as i32 + delta).clamp(0, max_scroll as i32) as usize;
            }
            Tab::Branches => {}
        }
    }

    pub fn scroll_at(&mut self, x: i32, y: i32, delta: i32) {
        match self.tab {
            Tab::Changes => {
                if layout::staged_panel_rect().contains_point(x, y) {
                    let max_s = self
                        .staged_indices()
                        .len()
                        .saturating_sub(layout::STAGED_VISIBLE_ROWS);
                    let step = if delta < 0 { -1 } else { 1 };
                    self.staged_scroll =
                        (self.staged_scroll as i32 + step).clamp(0, max_s as i32) as usize;
                } else if layout::unstaged_panel_rect().contains_point(x, y) {
                    let max_u = self
                        .unstaged_indices()
                        .len()
                        .saturating_sub(layout::UNSTAGED_VISIBLE_ROWS);
                    let step = if delta < 0 { -1 } else { 1 };
                    self.unstaged_scroll =
                        (self.unstaged_scroll as i32 + step).clamp(0, max_u as i32) as usize;
                } else {
                    self.scroll_diff(delta);
                }
            }
            Tab::Graph => {
                if layout::graph_panel_rect().contains_point(x, y) {
                    let max_g = self
                        .compute_graph_rows()
                        .len()
                        .saturating_sub(layout::GRAPH_VISIBLE_ROWS);
                    let step = if delta < 0 { -1 } else { 1 };
                    self.graph_scroll =
                        (self.graph_scroll as i32 + step).clamp(0, max_g as i32) as usize;
                } else {
                    self.scroll_diff(delta);
                }
            }
            Tab::Branches => {}
        }
    }

    pub fn handle_escape(&mut self) -> bool {
        if self.focus != FocusField::None {
            self.focus = FocusField::None;
            self.status_msg = String::from("Input unfocused (Esc)");
            return true;
        }
        if self.tab == Tab::Graph && (!self.graph_search.is_empty() || self.graph_filter_branch) {
            self.graph_search.clear();
            self.graph_filter_branch = false;
            self.graph_scroll = 0;
            self.status_msg = format!(
                "Cleared graph filters ({} commits)",
                self.compute_graph_rows().len()
            );
            return true;
        }
        if self.tab == Tab::Changes && self.amend_mode {
            self.amend_mode = false;
            self.status_msg = String::from("Amend mode OFF");
            return true;
        }
        false
    }

    pub fn handle_tab_key(&mut self, shift: bool, ctrl: bool) -> bool {
        if ctrl {
            let next_tab = match (self.tab, shift) {
                (Tab::Changes, false) | (Tab::Branches, true) => Tab::Graph,
                (Tab::Graph, false) | (Tab::Changes, true) => Tab::Branches,
                (Tab::Branches, false) | (Tab::Graph, true) => Tab::Changes,
            };
            self.set_tab(next_tab);
            return true;
        }
        match self.tab {
            Tab::Changes => {
                if self.focus == FocusField::CommitMessage {
                    self.focus = FocusField::None;
                    self.status_msg = String::from("Focus: File list (Tab switches to Commit input)");
                } else {
                    self.focus = FocusField::CommitMessage;
                    self.status_msg = String::from("Focus: Commit message input (Enter to commit, Esc to exit)");
                }
            }
            Tab::Graph => {
                if self.focus == FocusField::GraphFilter {
                    self.focus = FocusField::None;
                    self.status_msg = String::from("Focus: Commit graph list");
                } else {
                    self.focus = FocusField::GraphFilter;
                    self.status_msg = String::from("Focus: Filter commits input (Esc to clear)");
                }
            }
            Tab::Branches => {
                if self.focus == FocusField::NewBranch {
                    self.focus = FocusField::None;
                    self.status_msg = String::from("Focus: Local branches list (Enter to checkout)");
                } else {
                    self.focus = FocusField::NewBranch;
                    self.status_msg = String::from("Focus: New branch name input (Enter to create)");
                }
            }
        }
        true
    }

    pub fn update_home_scan(&mut self, entries: Vec<(String, String)>) {
        self.home_entries = entries.iter().map(|(p, _)| p.clone()).collect();
        if let Some(repo) = self.repos.get_mut(2) {
            if !entries.is_empty() {
                for (path, content) in entries.into_iter().take(6) {
                    if let Some(existing) = repo.files.iter_mut().find(|f| f.path == path) {
                        existing.worktree = Some(content);
                    } else {
                        repo.files.push(FileEntry {
                            path,
                            head: None,
                            index: None,
                            worktree: Some(content),
                        });
                    }
                }
            }
        }
        self.status_msg = format!("Scanned /home ({} entries)", self.home_entries.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "fs.scan_home",
            "/home",
            &format!("{} entries", self.home_entries.len()),
        );
    }

    /// Hit-test local window coordinates `(x, y)` against the current view.
    pub fn hit_test(&self, x: i32, y: i32) -> Option<HitTarget> {
        if layout::repo_btn_rect().contains_point(x, y) {
            return Some(HitTarget::RepoCycle);
        }
        if layout::branch_badge_rect().contains_point(x, y) {
            return Some(HitTarget::BranchBadge);
        }
        if layout::tab_changes_rect().contains_point(x, y) {
            return Some(HitTarget::TabChanges);
        }
        if layout::tab_graph_rect().contains_point(x, y) {
            return Some(HitTarget::TabGraph);
        }
        if layout::tab_branches_rect().contains_point(x, y) {
            return Some(HitTarget::TabBranches);
        }
        if layout::diff_mode_btn_rect().contains_point(x, y) {
            return Some(HitTarget::DiffModeToggle);
        }
        if layout::quick_stash_btn_rect().contains_point(x, y) {
            return Some(HitTarget::QuickStash);
        }

        match self.tab {
            Tab::Changes => {
                if layout::unstage_all_btn_rect().contains_point(x, y) {
                    return Some(HitTarget::UnstageAll);
                }
                let staged_len = self.staged_indices().len();
                for vis in 0..layout::STAGED_VISIBLE_ROWS {
                    if self.staged_scroll + vis >= staged_len {
                        break;
                    }
                    if layout::staged_quick_btn_rect(vis).contains_point(x, y) {
                        return Some(HitTarget::StagedQuickAction(vis));
                    }
                    if layout::staged_row_rect(vis).contains_point(x, y) {
                        return Some(HitTarget::StagedRow(vis));
                    }
                }
                if layout::stage_all_btn_rect().contains_point(x, y) {
                    return Some(HitTarget::StageAll);
                }
                let unstaged_len = self.unstaged_indices().len();
                for vis in 0..layout::UNSTAGED_VISIBLE_ROWS {
                    if self.unstaged_scroll + vis >= unstaged_len {
                        break;
                    }
                    if layout::unstaged_quick_btn_rect(vis).contains_point(x, y) {
                        return Some(HitTarget::UnstagedQuickAction(vis));
                    }
                    if layout::unstaged_row_rect(vis).contains_point(x, y) {
                        return Some(HitTarget::UnstagedRow(vis));
                    }
                }
                for i in 0..3 {
                    if layout::commit_prefix_rect(i).contains_point(x, y) {
                        return Some(HitTarget::CommitPrefix(i));
                    }
                }
                if layout::amend_btn_rect().contains_point(x, y) {
                    return Some(HitTarget::AmendToggle);
                }
                if layout::commit_input_rect().contains_point(x, y) {
                    return Some(HitTarget::CommitInput);
                }
                if layout::commit_submit_rect().contains_point(x, y) {
                    return Some(HitTarget::CommitSubmit);
                }
                if layout::discard_btn_rect().contains_point(x, y) {
                    return Some(HitTarget::DiscardSelected);
                }
                if layout::diff_stage_toggle_rect().contains_point(x, y) {
                    return Some(HitTarget::DiffStageToggle);
                }
                if layout::diff_view_toggle_rect().contains_point(x, y) {
                    return Some(HitTarget::DiffViewToggle);
                }
                if layout::diff_viewport_rect().contains_point(x, y) {
                    // Check visible hunk header buttons first.
                    let hunks = self.selected_hunks();
                    match self.diff_mode {
                        DiffMode::Unified => {
                            let rows = build_unified_rows(&hunks);
                            for vis in 0..layout::DIFF_VISIBLE_ROWS {
                                let Some(row) = rows.get(self.diff_scroll + vis) else {
                                    break;
                                };
                                if let UnifiedRow::HunkHeader { hunk_index, .. } = row {
                                    if layout::hunk_action_btn_rect(vis).contains_point(x, y) {
                                        return Some(HitTarget::HunkAction(*hunk_index));
                                    }
                                    if self.selected_pane == FilePane::Unstaged
                                        && layout::hunk_discard_btn_rect(vis).contains_point(x, y)
                                    {
                                        return Some(HitTarget::HunkDiscard(*hunk_index));
                                    }
                                }
                            }
                        }
                        DiffMode::Split => {
                            let rows = build_split_rows(&hunks);
                            for vis in 0..layout::DIFF_VISIBLE_ROWS {
                                let Some(row) = rows.get(self.diff_scroll + vis) else {
                                    break;
                                };
                                if let SplitRow::HunkHeader { hunk_index, .. } = row {
                                    if layout::hunk_action_btn_rect(vis).contains_point(x, y) {
                                        return Some(HitTarget::HunkAction(*hunk_index));
                                    }
                                    if self.selected_pane == FilePane::Unstaged
                                        && layout::hunk_discard_btn_rect(vis).contains_point(x, y)
                                    {
                                        return Some(HitTarget::HunkDiscard(*hunk_index));
                                    }
                                }
                            }
                        }
                    }
                    return Some(HitTarget::DiffViewport);
                }
            }
            Tab::Graph => {
                if layout::graph_filter_all_rect().contains_point(x, y) {
                    return Some(HitTarget::GraphFilterAll);
                }
                if layout::graph_filter_branch_rect().contains_point(x, y) {
                    return Some(HitTarget::GraphFilterBranch);
                }
                if layout::graph_search_rect().contains_point(x, y) {
                    return Some(HitTarget::GraphSearch);
                }
                if !self.graph_search.is_empty()
                    && layout::graph_search_clear_rect().contains_point(x, y)
                {
                    return Some(HitTarget::GraphSearchClear);
                }
                if layout::graph_scroll_up_rect().contains_point(x, y) {
                    return Some(HitTarget::GraphScrollUp);
                }
                if layout::graph_scroll_down_rect().contains_point(x, y) {
                    return Some(HitTarget::GraphScrollDown);
                }
                let g_rows = self.compute_graph_rows();
                for vis in 0..layout::GRAPH_VISIBLE_ROWS {
                    if self.graph_scroll + vis >= g_rows.len() {
                        break;
                    }
                    if layout::graph_row_rect(vis).contains_point(x, y) {
                        return Some(HitTarget::GraphRow(vis));
                    }
                }
                if layout::commit_copy_sha_rect().contains_point(x, y) {
                    return Some(HitTarget::CommitCopySha);
                }
                if layout::commit_cherry_rect().contains_point(x, y) {
                    return Some(HitTarget::CommitCherryPick);
                }
                if layout::commit_checkout_rect().contains_point(x, y) {
                    return Some(HitTarget::CommitCheckout);
                }
                if let Some(c) = self.repo().commits.get(self.selected_commit_idx) {
                    for vis in 0..layout::COMMIT_FILES_VISIBLE.min(c.files.len()) {
                        if layout::commit_file_row_rect(vis).contains_point(x, y) {
                            return Some(HitTarget::CommitFileRow(vis));
                        }
                    }
                }
                if layout::commit_diff_pane_rect().contains_point(x, y) {
                    return Some(HitTarget::CommitDiffViewport);
                }
            }
            Tab::Branches => {
                if layout::branch_input_rect().contains_point(x, y) {
                    return Some(HitTarget::BranchInput);
                }
                if layout::branch_create_rect().contains_point(x, y) {
                    return Some(HitTarget::BranchCreate);
                }
                let b_len = self.repo().branches.len();
                for vis in 0..layout::BRANCH_VISIBLE_ROWS.min(b_len) {
                    if layout::branch_checkout_rect(vis).contains_point(x, y) {
                        return Some(HitTarget::BranchCheckout(vis));
                    }
                    if layout::branch_merge_rect(vis).contains_point(x, y) {
                        return Some(HitTarget::BranchMerge(vis));
                    }
                    if layout::branch_row_rect(vis).contains_point(x, y) {
                        return Some(HitTarget::BranchRow(vis));
                    }
                }
                if layout::stash_create_rect().contains_point(x, y) {
                    return Some(HitTarget::StashCreate);
                }
                let st_len = self.repo().stashes.len();
                for vis in 0..layout::STASH_VISIBLE_ROWS.min(st_len) {
                    if layout::stash_pop_rect(vis).contains_point(x, y) {
                        return Some(HitTarget::StashPop(vis));
                    }
                    if layout::stash_drop_rect(vis).contains_point(x, y) {
                        return Some(HitTarget::StashDrop(vis));
                    }
                }
                for idx in 0..self.repos.len().min(3) {
                    if layout::repo_card_rect(idx).contains_point(x, y) {
                        return Some(HitTarget::RepoCard(idx));
                    }
                }
                if layout::scan_home_rect().contains_point(x, y) {
                    return Some(HitTarget::ScanHome);
                }
                if layout::save_state_rect().contains_point(x, y) {
                    return Some(HitTarget::SaveState);
                }
                if layout::reset_demo_rect().contains_point(x, y) {
                    return Some(HitTarget::ResetDemo);
                }
            }
        }
        None
    }

    /// Execute a hit target; returns `(changed, request_scan_home, request_save, copied_sha)`.
    pub fn handle_click(&mut self, target: HitTarget) -> (bool, bool, bool, Option<String>) {
        let mut scan_home = false;
        let mut save_now = false;
        let mut copied_sha = None;

        match target {
            HitTarget::RepoCycle => self.cycle_repo(),
            HitTarget::BranchBadge => {
                self.set_tab(Tab::Branches);
            }
            HitTarget::TabChanges => {
                self.set_tab(Tab::Changes);
            }
            HitTarget::TabGraph => {
                self.set_tab(Tab::Graph);
            }
            HitTarget::TabBranches => {
                self.set_tab(Tab::Branches);
            }
            HitTarget::DiffModeToggle | HitTarget::DiffViewToggle => {
                self.toggle_diff_mode();
            }
            HitTarget::QuickStash => {
                if self.total_dirty_count() > 0 {
                    self.stash_push();
                } else if !self.repo().stashes.is_empty() {
                    self.stash_pop(0);
                } else {
                    self.status_msg = String::from("Nothing to stash or pop");
                }
            }
            HitTarget::UnstageAll => {
                self.unstage_all();
            }
            HitTarget::StagedRow(vis) => self.select_staged_visible(vis),
            HitTarget::StagedQuickAction(vis) => {
                let staged = self.staged_indices();
                if let Some(&fi) = staged.get(self.staged_scroll + vis) {
                    let p = self.repo().files[fi].path.clone();
                    self.unstage_file(&p);
                }
            }
            HitTarget::StageAll => {
                self.stage_all();
            }
            HitTarget::UnstagedRow(vis) => self.select_unstaged_visible(vis),
            HitTarget::UnstagedQuickAction(vis) => {
                let unstaged = self.unstaged_indices();
                if let Some(&fi) = unstaged.get(self.unstaged_scroll + vis) {
                    let p = self.repo().files[fi].path.clone();
                    self.stage_file(&p);
                }
            }
            HitTarget::CommitPrefix(idx) => self.apply_commit_prefix(idx),
            HitTarget::AmendToggle => {
                self.amend_mode = !self.amend_mode;
                if self.amend_mode && self.commit_msg.is_empty() {
                    if let Some(c) = self.repo().commits.first() {
                        self.commit_msg = c.message.clone();
                    }
                }
                self.status_msg = if self.amend_mode {
                    String::from("Amend mode ON — next commit amends HEAD")
                } else {
                    String::from("Amend mode OFF")
                };
            }
            HitTarget::CommitInput => {
                self.focus = FocusField::CommitMessage;
                self.status_msg =
                    String::from("Focus: Commit message input (Enter to commit, Esc to exit)");
            }
            HitTarget::CommitSubmit => {
                self.commit_staged();
            }
            HitTarget::DiscardSelected => {
                self.discard_selected_file();
            }
            HitTarget::DiffStageToggle => {
                self.toggle_selected_file_stage();
            }
            HitTarget::HunkAction(hi) => {
                self.toggle_hunk(hi);
            }
            HitTarget::HunkDiscard(hi) => {
                self.discard_hunk(hi);
            }
            HitTarget::DiffViewport => {
                self.focus = FocusField::None;
            }
            HitTarget::GraphFilterAll => {
                self.graph_filter_branch = false;
                self.graph_scroll = 0;
                self.status_msg = format!(
                    "Graph: showing all branches ({} commits)",
                    self.compute_graph_rows().len()
                );
            }
            HitTarget::GraphFilterBranch => {
                self.graph_filter_branch = true;
                self.graph_scroll = 0;
                let rows = self.compute_graph_rows();
                if let Some(first) = rows.first() {
                    if !rows.iter().any(|r| r.commit_idx == self.selected_commit_idx) {
                        self.selected_commit_idx = first.commit_idx;
                        self.selected_commit_file = 0;
                        self.commit_diff_scroll = 0;
                    }
                }
                self.status_msg = format!(
                    "Graph: filtered to {} ({} commits)",
                    self.repo().current_branch,
                    rows.len()
                );
            }
            HitTarget::GraphSearch => {
                self.focus = FocusField::GraphFilter;
                self.status_msg = String::from("Filter commits — type SHA, message, author, or branch");
            }
            HitTarget::GraphSearchClear => {
                self.set_graph_search("");
                self.focus = FocusField::None;
            }
            HitTarget::GraphScrollUp => {
                self.graph_scroll = self.graph_scroll.saturating_sub(2);
            }
            HitTarget::GraphScrollDown => {
                let max = self
                    .compute_graph_rows()
                    .len()
                    .saturating_sub(layout::GRAPH_VISIBLE_ROWS);
                self.graph_scroll = (self.graph_scroll + 2).min(max);
            }
            HitTarget::GraphRow(vis) => {
                let rows = self.compute_graph_rows();
                if let Some(row) = rows.get(self.graph_scroll + vis) {
                    self.selected_commit_idx = row.commit_idx;
                    self.selected_commit_file = 0;
                    self.commit_diff_scroll = 0;
                    self.focus = FocusField::None;
                    if let Some(c) = self.repo().commits.get(row.commit_idx) {
                        self.status_msg = format!("Commit {} {}", short_sha(&c.sha), c.message);
                    }
                }
            }
            HitTarget::CommitCopySha => {
                if let Some(c) = self.repo().commits.get(self.selected_commit_idx) {
                    let sha = short_sha(&c.sha).to_string();
                    self.last_copied_sha = sha.clone();
                    self.status_msg = format!("Copied commit SHA {}", sha);
                    copied_sha = Some(sha);
                }
            }
            HitTarget::CommitCherryPick => {
                self.cherry_pick_selected_commit();
            }
            HitTarget::CommitCheckout => {
                if let Some(c) = self.repo().commits.get(self.selected_commit_idx) {
                    let sha = c.sha.clone();
                    self.checkout_commit_sha(&sha, None);
                }
            }
            HitTarget::CommitFileRow(vis) => {
                self.selected_commit_file = vis;
                self.commit_diff_scroll = 0;
                if let Some(c) = self.repo().commits.get(self.selected_commit_idx) {
                    if let Some(cf) = c.files.get(vis) {
                        self.status_msg = format!("Inspecting commit file: {}", cf.path);
                    }
                }
            }
            HitTarget::CommitDiffViewport => {
                self.focus = FocusField::None;
            }
            HitTarget::BranchInput => {
                self.focus = FocusField::NewBranch;
                self.status_msg = String::from("Type new branch name and press Enter");
            }
            HitTarget::BranchCreate => {
                let name = self.new_branch_input.clone();
                self.create_branch(&name);
            }
            HitTarget::BranchRow(vis) => {
                if vis < self.repo().branches.len() {
                    self.selected_branch_idx = vis;
                    self.focus = FocusField::None;
                    let b = &self.repo().branches[vis];
                    self.status_msg = format!(
                        "Selected branch '{}' ({}) — Enter to checkout",
                        b.name,
                        short_sha(&b.tip_sha)
                    );
                }
            }
            HitTarget::BranchCheckout(vis) => {
                self.selected_branch_idx = vis;
                self.checkout_branch(vis);
            }
            HitTarget::BranchMerge(vis) => {
                self.merge_branch(vis);
            }
            HitTarget::StashCreate => {
                self.stash_push();
            }
            HitTarget::StashPop(vis) => {
                self.stash_pop(vis);
            }
            HitTarget::StashDrop(vis) => {
                self.stash_drop(vis);
            }
            HitTarget::RepoCard(idx) => {
                self.switch_repo(idx);
            }
            HitTarget::ScanHome => {
                scan_home = true;
            }
            HitTarget::SaveState => {
                save_now = true;
                self.status_msg = String::from("Saved state to /home/.appdata/gitdesk/state.gds");
            }
            HitTarget::ResetDemo => {
                *self = Self::new();
                self.dirty_persist = true;
                self.status_msg = String::from("Reset demo repositories to initial state");
            }
        }
        (true, scan_home, save_now, copied_sha)
    }

    /// Type an ASCII byte when an input field is focused or execute a workbench hotkey.
    pub fn handle_ascii(&mut self, ch: u8, ctrl: bool) -> bool {
        if ctrl {
            if matches!(ch, b'\r' | b'\n') && self.tab == Tab::Changes {
                self.commit_staged();
                return true;
            }
            if matches!(ch, b's' | b'S') {
                self.dirty_persist = true;
                self.status_msg = String::from("Saved state to /home/.appdata/gitdesk/state.gds");
                return true;
            }
            if matches!(ch, b'f' | b'F') {
                self.tab = Tab::Graph;
                self.focus = FocusField::GraphFilter;
                self.status_msg =
                    String::from("Filter commits — type SHA, message, author, or branch (Esc to clear)");
                return true;
            }
            if ch == b'\t' {
                return self.handle_tab_key(false, true);
            }
            return false;
        }

        if ch == b'\t' {
            return self.handle_tab_key(false, false);
        }

        match self.focus {
            FocusField::CommitMessage => {
                match ch {
                    0x7F | 0x08 => {
                        self.commit_msg.pop();
                        return true;
                    }
                    b'\r' | b'\n' => {
                        self.commit_staged();
                        return true;
                    }
                    0x20..=0x7E => {
                        if self.commit_msg.len() < 72 {
                            self.commit_msg.push(ch as char);
                        }
                        return true;
                    }
                    _ => return false,
                }
            }
            FocusField::NewBranch => {
                match ch {
                    0x7F | 0x08 => {
                        self.new_branch_input.pop();
                        return true;
                    }
                    b'\r' | b'\n' => {
                        let name = self.new_branch_input.clone();
                        self.create_branch(&name);
                        return true;
                    }
                    0x20..=0x7E => {
                        if self.new_branch_input.len() < 28 {
                            self.new_branch_input.push(ch as char);
                        }
                        return true;
                    }
                    _ => return false,
                }
            }
            FocusField::GraphFilter => {
                match ch {
                    0x7F | 0x08 => {
                        let mut next = self.graph_search.clone();
                        next.pop();
                        self.set_graph_search(&next);
                        return true;
                    }
                    b'\r' | b'\n' => {
                        self.focus = FocusField::None;
                        self.status_msg = format!(
                            "Showing {} commit(s) matching '{}'",
                            self.compute_graph_rows().len(),
                            self.graph_search
                        );
                        return true;
                    }
                    0x20..=0x7E => {
                        if self.graph_search.len() < 40 {
                            let mut next = self.graph_search.clone();
                            next.push(ch as char);
                            self.set_graph_search(&next);
                        }
                        return true;
                    }
                    _ => return false,
                }
            }
            FocusField::None => match ch {
                b'1' => {
                    self.set_tab(Tab::Changes);
                    true
                }
                b'2' => {
                    self.set_tab(Tab::Graph);
                    true
                }
                b'3' => {
                    self.set_tab(Tab::Branches);
                    true
                }
                b'v' | b'V' => {
                    self.toggle_diff_mode();
                    true
                }
                b' ' if self.tab == Tab::Changes => {
                    self.toggle_selected_file_stage();
                    true
                }
                b'\r' | b'\n' => match self.tab {
                    Tab::Changes => {
                        self.toggle_selected_file_stage();
                        true
                    }
                    Tab::Graph => {
                        if !self.switch_pane_horizontal(1) {
                            let info = self
                                .repo()
                                .commits
                                .get(self.selected_commit_idx)
                                .map(|c| (short_sha(&c.sha).to_string(), c.message.clone()));
                            if let Some((sha, msg)) = info {
                                self.last_copied_sha = sha.clone();
                                self.status_msg = format!("Selected commit {} ({})", sha, msg);
                            }
                        }
                        true
                    }
                    Tab::Branches => {
                        let idx = self.selected_branch_idx;
                        self.checkout_branch(idx);
                        true
                    }
                },
                b'a' if self.tab == Tab::Changes => {
                    self.stage_all();
                    true
                }
                b'u' if self.tab == Tab::Changes => {
                    self.unstage_all();
                    true
                }
                b'c' if self.tab == Tab::Changes => {
                    self.focus = FocusField::CommitMessage;
                    self.status_msg = String::from("Focus: Commit message input (Enter to commit, Esc to exit)");
                    true
                }
                b'/' if self.tab == Tab::Graph => {
                    self.focus = FocusField::GraphFilter;
                    self.status_msg = String::from("Filter commits — type to search, Esc to clear");
                    true
                }
                b'n' if self.tab == Tab::Branches => {
                    self.focus = FocusField::NewBranch;
                    self.status_msg = String::from("Type new branch name and press Enter");
                    true
                }
                b's' => {
                    self.stash_push();
                    true
                }
                b'p' => {
                    self.stash_pop(0);
                    true
                }
                b'j' => {
                    self.move_selection(1);
                    true
                }
                b'k' => {
                    self.move_selection(-1);
                    true
                }
                b'r' => {
                    self.cycle_repo();
                    true
                }
                _ => false,
            },
        }
    }

    /// Serialize compact, safe workbench preferences & active repo state for `/home/.appdata/gitdesk/state.gds`.
    pub fn serialize_state(&self) -> String {
        let mut out = String::new();
        out.push_str("GITDESK_STATE_V1\n");
        out.push_str(&format!("active_repo={}\n", self.active_repo));
        out.push_str(&format!(
            "diff_mode={}\n",
            match self.diff_mode {
                DiffMode::Split => "split",
                DiffMode::Unified => "unified",
            }
        ));
        out.push_str(&format!("commit_msg={}\n", escape_line(&self.commit_msg)));
        let r = self.repo();
        out.push_str(&format!("branch={}\n", escape_line(&r.current_branch)));
        out.push_str(&format!("commit_seq={}\n", r.commit_seq));
        out.push_str(&format!("branches={}\n", r.branches.len()));
        for b in &r.branches {
            out.push_str(&format!(
                "B|{}|{}|{}|{}|{}\n",
                escape_line(&b.name),
                b.tip_sha,
                b.ahead,
                b.behind,
                b.color_lane
            ));
        }
        out.push_str(&format!("files={}\n", r.files.len()));
        for f in &r.files {
            out.push_str(&format!(
                "F|{}|{}|{}|{}\n",
                escape_line(&f.path),
                opt_escape(&f.head),
                opt_escape(&f.index),
                opt_escape(&f.worktree),
            ));
        }
        out.push_str(&format!("commits={}\n", r.commits.len().min(16)));
        for c in r.commits.iter().take(16) {
            out.push_str(&format!(
                "C|{}|{}|{}|{}|{}|{}\n",
                c.sha,
                c.parents.join(","),
                escape_line(&c.message),
                escape_line(&c.author),
                escape_line(&c.time_label),
                c.lane_hint
            ));
        }
        out
    }

    /// Restore persisted state cleanly; ignores corrupted/partial lines and never panics.
    pub fn apply_serialized_state(&mut self, data: &str) -> bool {
        let mut lines = data.lines();
        if lines.next() != Some("GITDESK_STATE_V1") {
            return false;
        }
        let mut loaded_branches: Vec<Branch> = Vec::new();
        let mut loaded_files: Vec<FileEntry> = Vec::new();
        let mut loaded_branch_name: Option<String> = None;
        let mut loaded_seq: Option<u32> = None;

        for line in lines {
            if let Some(v) = line.strip_prefix("active_repo=") {
                if let Ok(idx) = v.parse::<usize>() {
                    if idx < self.repos.len() {
                        self.active_repo = idx;
                    }
                }
            } else if let Some(v) = line.strip_prefix("diff_mode=") {
                self.diff_mode = if v == "unified" {
                    DiffMode::Unified
                } else {
                    DiffMode::Split
                };
            } else if let Some(v) = line.strip_prefix("commit_msg=") {
                self.commit_msg = unescape_line(v);
            } else if let Some(v) = line.strip_prefix("branch=") {
                loaded_branch_name = Some(unescape_line(v));
            } else if let Some(v) = line.strip_prefix("commit_seq=") {
                loaded_seq = v.parse::<u32>().ok();
            } else if let Some(rest) = line.strip_prefix("B|") {
                let parts: Vec<&str> = rest.split('|').collect();
                if parts.len() >= 5 {
                    loaded_branches.push(Branch {
                        name: unescape_line(parts[0]),
                        tip_sha: parts[1].to_string(),
                        ahead: parts[2].parse().unwrap_or(0),
                        behind: parts[3].parse().unwrap_or(0),
                        color_lane: parts[4].parse().unwrap_or(0),
                    });
                }
            } else if let Some(rest) = line.strip_prefix("F|") {
                let parts: Vec<&str> = rest.split('|').collect();
                if parts.len() >= 4 {
                    loaded_files.push(FileEntry {
                        path: unescape_line(parts[0]),
                        head: opt_unescape(parts[1]),
                        index: opt_unescape(parts[2]),
                        worktree: opt_unescape(parts[3]),
                    });
                }
            }
        }

        let repo = self.repo_mut();
        if !loaded_branches.is_empty() {
            repo.branches = loaded_branches;
        }
        if !loaded_files.is_empty() {
            repo.files = loaded_files;
        }
        if let Some(bn) = loaded_branch_name {
            if repo.branches.iter().any(|b| b.name == bn) {
                repo.current_branch = bn;
            }
        }
        if let Some(seq) = loaded_seq {
            repo.commit_seq = seq;
        }
        self.ensure_valid_selection();
        true
    }
}

fn contains_ascii_ci(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    if nb.len() > hb.len() {
        return false;
    }
    for win in hb.windows(nb.len()) {
        if win
            .iter()
            .zip(nb.iter())
            .all(|(a, b)| a.to_ascii_lowercase() == b.to_ascii_lowercase())
        {
            return true;
        }
    }
    false
}

fn escape_line(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            '|' => out.push_str("\\p"),
            _ => out.push(ch),
        }
    }
    out
}

fn unescape_line(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('p') => out.push('|'),
                Some('\\') => out.push('\\'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn opt_escape(opt: &Option<String>) -> String {
    match opt {
        None => String::from("-"),
        Some(s) => format!("+{}", escape_line(s)),
    }
}

fn opt_unescape(s: &str) -> Option<String> {
    s.strip_prefix('+').map(unescape_line)
}

// ============================================================================
// Rich Default Repositories (concise idiomatic Rust lines for crisp Split Diff)
// ============================================================================

fn mk_sha(seed: &str) -> String {
    sha1_hex(seed.as_bytes())
}

fn build_freemodos_kernel_repo() -> Repo {
    let alloc_head = "\
// Physical buddy frame allocator
pub struct FrameAlloc {
    free_frames: usize,
    high_water: usize,
    locked: bool,
}

impl FrameAlloc {
    pub fn alloc(&mut self) -> Option<u64> {
        if self.free_frames == 0 {
            return None;
        }
        self.free_frames -= 1;
        Some(self.next_addr())
    }

    pub fn free(&mut self, addr: u64) {
        let _ = addr;
        self.free_frames += 1;
    }

    pub fn stats(&self) -> usize {
        self.free_frames
    }
}
";

    let alloc_index = "\
// Physical buddy frame allocator
pub struct FrameAlloc {
    free_frames: usize,
    high_water: usize,
    zero_cache: usize,
    locked: bool,
}

impl FrameAlloc {
    pub fn alloc(&mut self) -> Option<u64> {
        if self.free_frames == 0 {
            return None;
        }
        self.free_frames -= 1;
        self.high_water += 1;
        Some(self.next_addr())
    }

    pub fn free(&mut self, addr: u64) {
        let _ = addr;
        self.free_frames += 1;
    }

    pub fn stats(&self) -> usize {
        self.free_frames
    }
}
";

    // Two distinct hunks in page_alloc.rs so hunk staging is immediately demonstrable!
    let alloc_worktree = "\
// Physical buddy frame allocator
pub struct FrameAlloc {
    free_frames: usize,
    high_water: usize,
    zero_cache: usize,
    low_mark: usize,
    locked: bool,
}

impl FrameAlloc {
    pub fn alloc(&mut self) -> Option<u64> {
        if self.free_frames == 0 {
            return None;
        }
        self.free_frames -= 1;
        self.high_water += 1;
        Some(self.next_addr())
    }

    pub fn free(&mut self, addr: u64) {
        debug_assert!(addr & 0xFFF == 0);
        self.free_frames += 1;
        self.zero_cache += 1;
    }

    pub fn stats(&self) -> (usize, usize) {
        (self.free_frames, self.zero_cache)
    }
}
";

    let ipc_head = "\
// Zero-copy IPC message channel
pub const MAX_MSG_BYTES: usize = 256;

pub fn send_msg(ch: u32, buf: &[u8]) -> i32 {
    if buf.len() > MAX_MSG_BYTES {
        return -22; // EINVAL
    }
    raw_send(ch, buf)
}
";

    let ipc_staged = "\
// Zero-copy IPC message channel
pub const MAX_MSG_BYTES: usize = 256;
pub const MAX_INLINE_FDS: usize = 4;

pub fn send_msg(ch: u32, buf: &[u8]) -> i32 {
    if buf.is_empty() {
        return 0;
    }
    if buf.len() > MAX_MSG_BYTES {
        return -22; // EINVAL
    }
    raw_send_fast(ch, buf)
}
";

    let sched_head = "\
// Preemptive CFS-lite task scheduler
pub fn pick_next(ready: &[u32]) -> u32 {
    ready.first().copied().unwrap_or(0)
}
";

    let sched_wt = "\
// Preemptive CFS-lite task scheduler
pub fn pick_next(ready: &[u32]) -> u32 {
    // Prefer interactive GUI threads
    if let Some(&tid) = ready.last() {
        return tid;
    }
    0
}
";

    let vfs_head = "\
// FAT32 directory cache
pub struct DirCache {
    entries: usize,
}

impl DirCache {
    pub fn clear(&mut self) {
        self.entries = 0;
    }
}
";

    let vfs_staged = "\
// FAT32 directory cache with generation
pub struct DirCache {
    entries: usize,
    generation: u64,
}

impl DirCache {
    pub fn clear(&mut self) {
        self.entries = 0;
        self.generation += 1;
    }
}
";

    let new_doc_wt = "\
# FreeModOS GPU Compositor Notes

- SHM double-buffered pixel pools
- Credit-based FRAME_DONE pacing
- Damage rect coalescing (max 8)
- Dark-glass native uitk chrome
";

    let c1 = mk_sha("k:c1:initial");
    let c2 = mk_sha("k:c2:vfs");
    let c3 = mk_sha("k:c3:ipc");
    let c4 = mk_sha("k:c4:gpu_start");
    let c5 = mk_sha("k:c5:gpu_damage");
    let c6 = mk_sha("k:c6:mm_lock");
    let c7 = mk_sha("k:c7:merge_gpu");
    let c8 = mk_sha("k:c8:vfs_fix");
    let c9 = mk_sha("k:c9:head_main");

    let snap_main = vec![
        (String::from("src/mm/page_alloc.rs"), alloc_head.to_string()),
        (String::from("src/ipc/channel.rs"), ipc_head.to_string()),
        (String::from("src/sched/cfs.rs"), sched_head.to_string()),
        (String::from("src/fs/dircache.rs"), vfs_head.to_string()),
    ];

    let gpu_file = "\
// Damage rect coalescer
pub fn merge_damage(a: i32, b: i32) -> i32 {
    a.max(b)
}
";
    let mut snap_gpu = snap_main.clone();
    snap_gpu.push((String::from("src/gpu/damage.rs"), gpu_file.to_string()));

    let commits = vec![
        Commit {
            sha: c9.clone(),
            parents: vec![c7.clone()],
            message: String::from("feat(mm): track buddy high-water mark"),
            author: String::from("dev"),
            time_label: String::from("12m ago"),
            lane_hint: 0,
            files: vec![CommitFileDiff {
                path: String::from("src/mm/page_alloc.rs"),
                badge: StatusBadge::Modified,
                old_text: String::from("pub struct FrameAlloc {\n    free_frames: usize,\n}\n"),
                new_text: alloc_head.to_string(),
            }],
            snapshot: snap_main.clone(),
        },
        Commit {
            sha: c8.clone(),
            parents: vec![c6.clone()],
            message: String::from("fix(vfs): guard FAT32 dir lock race"),
            author: String::from("mira"),
            time_label: String::from("38m ago"),
            lane_hint: 2,
            files: vec![CommitFileDiff {
                path: String::from("src/fs/dircache.rs"),
                badge: StatusBadge::Modified,
                old_text: String::from("pub struct DirCache { entries: usize }\n"),
                new_text: vfs_staged.to_string(),
            }],
            snapshot: {
                let mut s = snap_main.clone();
                s[3].1 = vfs_staged.to_string();
                s
            },
        },
        Commit {
            sha: c7.clone(),
            parents: vec![c6.clone(), c5.clone()],
            message: String::from("Merge branch 'feat/gpu-compositor' into main"),
            author: String::from("dev"),
            time_label: String::from("2h ago"),
            lane_hint: 0,
            files: vec![CommitFileDiff {
                path: String::from("src/gpu/damage.rs"),
                badge: StatusBadge::Added,
                old_text: String::new(),
                new_text: gpu_file.to_string(),
            }],
            snapshot: snap_main.clone(),
        },
        Commit {
            sha: c5.clone(),
            parents: vec![c4.clone()],
            message: String::from("feat(gpu): coalesce SHM damage rects"),
            author: String::from("alex"),
            time_label: String::from("3h ago"),
            lane_hint: 1,
            files: vec![CommitFileDiff {
                path: String::from("src/gpu/damage.rs"),
                badge: StatusBadge::Modified,
                old_text: String::from("pub fn merge_damage(a: i32, b: i32) -> i32 { a }\n"),
                new_text: gpu_file.to_string(),
            }],
            snapshot: snap_gpu.clone(),
        },
        Commit {
            sha: c6.clone(),
            parents: vec![c3.clone()],
            message: String::from("refactor(sched): isolate runqueue spinlock"),
            author: String::from("dev"),
            time_label: String::from("4h ago"),
            lane_hint: 0,
            files: vec![CommitFileDiff {
                path: String::from("src/sched/cfs.rs"),
                badge: StatusBadge::Modified,
                old_text: String::from("pub fn pick_next() -> u32 { 0 }\n"),
                new_text: sched_head.to_string(),
            }],
            snapshot: snap_main.clone(),
        },
        Commit {
            sha: c4.clone(),
            parents: vec![c3.clone()],
            message: String::from("feat(gpu): add persistent surface credits"),
            author: String::from("alex"),
            time_label: String::from("5h ago"),
            lane_hint: 1,
            files: vec![CommitFileDiff {
                path: String::from("src/gpu/surface.rs"),
                badge: StatusBadge::Added,
                old_text: String::new(),
                new_text: String::from("pub const SURFACE_CREDITS: u32 = 1;\n"),
            }],
            snapshot: snap_gpu,
        },
        Commit {
            sha: c3.clone(),
            parents: vec![c2.clone()],
            message: String::from("perf(ipc): inline 256B fast-path message"),
            author: String::from("dev"),
            time_label: String::from("1d ago"),
            lane_hint: 0,
            files: vec![CommitFileDiff {
                path: String::from("src/ipc/channel.rs"),
                badge: StatusBadge::Modified,
                old_text: String::from("pub const MAX_MSG_BYTES: usize = 128;\n"),
                new_text: ipc_head.to_string(),
            }],
            snapshot: snap_main.clone(),
        },
        Commit {
            sha: c2.clone(),
            parents: vec![c1.clone()],
            message: String::from("feat(vfs): mount /home FAT32 partition"),
            author: String::from("mira"),
            time_label: String::from("2d ago"),
            lane_hint: 0,
            files: vec![CommitFileDiff {
                path: String::from("src/fs/dircache.rs"),
                badge: StatusBadge::Added,
                old_text: String::new(),
                new_text: vfs_head.to_string(),
            }],
            snapshot: snap_main.clone(),
        },
        Commit {
            sha: c1.clone(),
            parents: Vec::new(),
            message: String::from("chore: bootstrap FreeModOS x86_64 kernel"),
            author: String::from("dev"),
            time_label: String::from("4d ago"),
            lane_hint: 0,
            files: vec![CommitFileDiff {
                path: String::from("src/mm/page_alloc.rs"),
                badge: StatusBadge::Added,
                old_text: String::new(),
                new_text: alloc_head.to_string(),
            }],
            snapshot: snap_main,
        },
    ];

    let files = vec![
        FileEntry {
            path: String::from("src/mm/page_alloc.rs"),
            head: Some(alloc_head.to_string()),
            index: Some(alloc_index.to_string()),
            worktree: Some(alloc_worktree.to_string()),
        },
        FileEntry {
            path: String::from("src/ipc/channel.rs"),
            head: Some(ipc_head.to_string()),
            index: Some(ipc_staged.to_string()),
            worktree: Some(ipc_staged.to_string()),
        },
        FileEntry {
            path: String::from("src/sched/cfs.rs"),
            head: Some(sched_head.to_string()),
            index: Some(sched_head.to_string()),
            worktree: Some(sched_wt.to_string()),
        },
        FileEntry {
            path: String::from("src/fs/dircache.rs"),
            head: Some(vfs_head.to_string()),
            index: Some(vfs_head.to_string()),
            worktree: Some(vfs_head.to_string()),
        },
        FileEntry {
            path: String::from("docs/compositor.md"),
            head: None,
            index: None,
            worktree: Some(new_doc_wt.to_string()),
        },
    ];

    let stash_files = vec![
        FileEntry {
            path: String::from("src/fs/dircache.rs"),
            head: Some(vfs_head.to_string()),
            index: Some(vfs_head.to_string()),
            worktree: Some(vfs_staged.to_string()),
        },
        FileEntry {
            path: String::from("src/mm/page_alloc.rs"),
            head: Some(alloc_head.to_string()),
            index: Some(alloc_head.to_string()),
            worktree: Some(alloc_head.to_string()),
        },
    ];

    Repo {
        name: String::from("freemodos-kernel"),
        root_path: String::from("/home/src/freemodos-kernel"),
        current_branch: String::from("main"),
        detached_head: None,
        branches: vec![
            Branch {
                name: String::from("main"),
                tip_sha: c9,
                ahead: 2,
                behind: 0,
                color_lane: 0,
            },
            Branch {
                name: String::from("feat/gpu-compositor"),
                tip_sha: c5,
                ahead: 0,
                behind: 1,
                color_lane: 1,
            },
            Branch {
                name: String::from("fix/vfs-lock"),
                tip_sha: c8,
                ahead: 1,
                behind: 2,
                color_lane: 2,
            },
        ],
        tags: vec![
            Tag {
                name: String::from("v0.4.0"),
                target_sha: c7,
            },
            Tag {
                name: String::from("v0.3.0"),
                target_sha: c3,
            },
        ],
        commits,
        files,
        stashes: vec![StashEntry {
            label: String::from("WIP on main: dircache gen counter"),
            branch: String::from("main"),
            files: stash_files,
        }],
        commit_seq: 9,
    }
}

fn build_uitk_toolkit_repo() -> Repo {
    let theme_head = "\
pub const WIN_BG: u32 = 0x131926;
pub const ACCENT: u32 = 0x38BDF8;
pub const RADIUS: i32 = 6;
";
    let theme_wt = "\
pub const WIN_BG: u32 = 0x111827;
pub const ACCENT: u32 = 0x38BDF8;
pub const GLASS_ALPHA: u8 = 224;
pub const RADIUS: i32 = 8;
";
    let c1 = mk_sha("u:c1:init");
    let c2 = mk_sha("u:c2:fonts");
    let snap = vec![(String::from("src/theme.rs"), theme_head.to_string())];

    Repo {
        name: String::from("uitk-toolkit"),
        root_path: String::from("/home/src/uitk-toolkit"),
        current_branch: String::from("main"),
        detached_head: None,
        branches: vec![
            Branch {
                name: String::from("main"),
                tip_sha: c2.clone(),
                ahead: 1,
                behind: 0,
                color_lane: 0,
            },
            Branch {
                name: String::from("feat/glass-blur"),
                tip_sha: c1.clone(),
                ahead: 0,
                behind: 1,
                color_lane: 1,
            },
        ],
        tags: vec![Tag {
            name: String::from("v1.2.0"),
            target_sha: c2.clone(),
        }],
        commits: vec![
            Commit {
                sha: c2,
                parents: vec![c1.clone()],
                message: String::from("feat(fonts): cache MDF glyph strikes"),
                author: String::from("dev"),
                time_label: String::from("50m ago"),
                lane_hint: 0,
                files: vec![CommitFileDiff {
                    path: String::from("src/theme.rs"),
                    badge: StatusBadge::Modified,
                    old_text: String::from("pub const RADIUS: i32 = 4;\n"),
                    new_text: theme_head.to_string(),
                }],
                snapshot: snap.clone(),
            },
            Commit {
                sha: c1,
                parents: Vec::new(),
                message: String::from("chore: initialize native uitk library"),
                author: String::from("dev"),
                time_label: String::from("3d ago"),
                lane_hint: 0,
                files: vec![CommitFileDiff {
                    path: String::from("src/theme.rs"),
                    badge: StatusBadge::Added,
                    old_text: String::new(),
                    new_text: theme_head.to_string(),
                }],
                snapshot: snap,
            },
        ],
        files: vec![FileEntry {
            path: String::from("src/theme.rs"),
            head: Some(theme_head.to_string()),
            index: Some(theme_head.to_string()),
            worktree: Some(theme_wt.to_string()),
        }],
        stashes: Vec::new(),
        commit_seq: 2,
    }
}

fn build_home_workspace_repo() -> Repo {
    let notes_head = "# FreeModOS Workspace\nstatus: initialized\n";
    let notes_wt = "# FreeModOS Workspace\nstatus: active\npath: /home\n";
    let c1 = mk_sha("h:c1:init");
    let snap = vec![(String::from("README.md"), notes_head.to_string())];
    Repo {
        name: String::from("home-workspace"),
        root_path: String::from("/home"),
        current_branch: String::from("main"),
        detached_head: None,
        branches: vec![Branch {
            name: String::from("main"),
            tip_sha: c1.clone(),
            ahead: 0,
            behind: 0,
            color_lane: 0,
        }],
        tags: Vec::new(),
        commits: vec![Commit {
            sha: c1,
            parents: Vec::new(),
            message: String::from("chore: track /home user files"),
            author: String::from("user"),
            time_label: String::from("1d ago"),
            lane_hint: 0,
            files: vec![CommitFileDiff {
                path: String::from("README.md"),
                badge: StatusBadge::Added,
                old_text: String::new(),
                new_text: notes_head.to_string(),
            }],
            snapshot: snap,
        }],
        files: vec![FileEntry {
            path: String::from("README.md"),
            head: Some(notes_head.to_string()),
            index: Some(notes_head.to_string()),
            worktree: Some(notes_wt.to_string()),
        }],
        stashes: Vec::new(),
        commit_seq: 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::{apply_hunk_forward, apply_hunk_reverse, diff_hunks, LineKind};
    use crate::sha1::sha1_hex;

    #[test]
    fn sha1_matches_rfc3174_vectors() {
        assert_eq!(
            sha1_hex(b""),
            "da39a3ee5e6b4b0d3255bfef95601890afd80709"
        );
        assert_eq!(
            sha1_hex(b"abc"),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            sha1_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
    }

    #[test]
    fn diff_engine_computes_multiple_hunks_and_split_rows() {
        let old = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\n";
        let new = "a\nB\nc\nd\ne\nf\ng\nh\ni\nj\nK1\nK2\nl\n";
        let hunks = diff_hunks(old, new, 1);
        assert_eq!(hunks.len(), 2, "separated edits should form 2 distinct hunks");
        assert_eq!(hunks[0].lines.iter().filter(|l| l.kind == LineKind::Added).count(), 1);
        assert_eq!(hunks[1].lines.iter().filter(|l| l.kind == LineKind::Added).count(), 2);

        let split = build_split_rows(&hunks);
        assert!(split.iter().any(|r| matches!(r, SplitRow::HunkHeader { hunk_index: 0, .. })));
        assert!(split.iter().any(|r| matches!(r, SplitRow::HunkHeader { hunk_index: 1, .. })));
    }

    #[test]
    fn hunk_forward_and_reverse_patching_isolates_single_hunk() {
        let base = "l1\nl2\nl3\nl4\nl5\nl6\nl7\nl8\nl9\nl10\nl11\nl12\n";
        let modified = "l1\nEDIT1\nl3\nl4\nl5\nl6\nl7\nl8\nl9\nl10\nEDIT2\nl12\n";
        let hunks = diff_hunks(base, modified, 3);
        assert_eq!(hunks.len(), 2);

        // Stage only hunk 0
        let staged_first = apply_hunk_forward(base, modified, 0).unwrap();
        assert!(staged_first.contains("EDIT1"));
        assert!(!staged_first.contains("EDIT2"));
        assert_eq!(diff_hunks(&staged_first, modified, 3).len(), 1);

        // Unstage hunk 0 back to base
        let reverted = apply_hunk_reverse(base, &staged_first, 0).unwrap();
        assert_eq!(reverted, base);
    }

    #[test]
    fn workbench_starts_with_rich_staged_and_unstaged_files() {
        let wb = Workbench::new();
        assert_eq!(wb.repo().name, "freemodos-kernel");
        assert_eq!(wb.staged_indices().len(), 2);
        assert_eq!(wb.unstaged_indices().len(), 3);
        assert_eq!(wb.repo().commits.len(), 9);
        assert_eq!(wb.repo().branches.len(), 3);
        assert_eq!(wb.repo().stashes.len(), 1);
        assert!(!wb.selected_path.is_empty());
        assert!(!wb.selected_hunks().is_empty());
    }

    #[test]
    fn stage_unstage_file_and_hunk_update_three_tree_state() {
        let mut wb = Workbench::new();
        // Selected initially is unstaged `src/mm/page_alloc.rs` (which has 2 unstaged hunks).
        assert_eq!(wb.selected_path, "src/mm/page_alloc.rs");
        assert_eq!(wb.selected_pane, FilePane::Unstaged);
        let before_hunks = wb.selected_hunks().len();
        assert!(before_hunks >= 2, "page_alloc.rs should have >=2 unstaged hunks");

        // Stage hunk 0 only
        assert!(wb.toggle_hunk(0));
        let after_hunks = wb.selected_hunks().len();
        assert_eq!(after_hunks, before_hunks - 1);

        // Stage whole file `src/sched/cfs.rs`
        assert!(wb.stage_file("src/sched/cfs.rs"));
        assert!(wb
            .repo()
            .files
            .iter()
            .find(|f| f.path == "src/sched/cfs.rs")
            .unwrap()
            .has_staged());
        assert!(!wb
            .repo()
            .files
            .iter()
            .find(|f| f.path == "src/sched/cfs.rs")
            .unwrap()
            .has_unstaged());

        // Unstage it back
        assert!(wb.unstage_file("src/sched/cfs.rs"));
        assert!(!wb
            .repo()
            .files
            .iter()
            .find(|f| f.path == "src/sched/cfs.rs")
            .unwrap()
            .has_staged());
    }

    #[test]
    fn commit_and_amend_advance_branch_tip_and_clear_staged() {
        let mut wb = Workbench::new();
        let old_commits = wb.repo().commits.len();
        let old_head = wb.head_sha();

        // Empty message is rejected cleanly.
        assert!(wb.commit_staged().is_none());

        wb.commit_msg = String::from("feat(mm): add zero frame cache");
        let new_sha = wb.commit_staged().expect("commit should succeed");
        assert_ne!(new_sha, old_head);
        assert_eq!(wb.repo().commits.len(), old_commits + 1);
        assert_eq!(wb.head_sha(), new_sha);
        assert_eq!(wb.staged_indices().len(), 0);
        assert_eq!(wb.repo().commits[0].parents, vec![old_head]);

        // Amend the commit we just created.
        wb.amend_mode = true;
        wb.commit_msg = String::from("feat(mm): add zero frame cache and stats");
        let amended_sha = wb.commit_staged().expect("amend should succeed");
        assert_ne!(amended_sha, new_sha);
        assert_eq!(wb.repo().commits.len(), old_commits + 1);
        assert_eq!(wb.head_sha(), amended_sha);
    }

    #[test]
    fn branch_create_checkout_and_merge_produce_merge_commit() {
        let mut wb = Workbench::new();
        assert!(wb.create_branch("feat/nvme-dma"));
        assert_eq!(wb.repo().current_branch, "feat/nvme-dma");
        assert_eq!(wb.repo().branches.len(), 4);

        // Checkout back to main (index 0) and merge fix/vfs-lock (index 2).
        assert!(wb.checkout_branch(0));
        assert_eq!(wb.repo().current_branch, "main");
        let before = wb.repo().commits.len();
        assert!(wb.merge_branch(2));
        assert_eq!(wb.repo().commits.len(), before + 1);
        assert_eq!(wb.repo().commits[0].parents.len(), 2);
        assert!(wb.repo().commits[0].message.contains("Merge branch 'fix/vfs-lock'"));
    }

    #[test]
    fn stash_push_cleans_worktree_and_pop_restores_it() {
        let mut wb = Workbench::new();
        let dirty_before = wb.total_dirty_count();
        assert!(dirty_before > 0);

        assert!(wb.stash_push());
        assert_eq!(wb.total_dirty_count(), 0);
        assert_eq!(wb.repo().stashes.len(), 2);

        assert!(wb.stash_pop(0));
        assert_eq!(wb.total_dirty_count(), dirty_before);
        assert_eq!(wb.repo().stashes.len(), 1);
    }

    #[test]
    fn graph_layout_computes_multi_lane_topology_and_refs() {
        let wb = Workbench::new();
        let rows = wb.compute_graph_rows();
        assert_eq!(rows.len(), 9);
        assert!(rows[0].is_head);
        assert!(rows.iter().any(|r| r.is_merge), "graph must include a merge commit");
        assert!(rows.iter().any(|r| r.lane > 0), "graph must use multiple lanes");
        assert!(rows.iter().any(|r| !r.tag_refs.is_empty()), "graph must display tags");

        // Branch filter narrows to first-parent history of active branch.
        let mut filtered_wb = wb.clone();
        filtered_wb.graph_filter_branch = true;
        let f_rows = filtered_wb.compute_graph_rows();
        assert!(f_rows.len() < rows.len());
        assert!(f_rows[0].is_head);
    }

    #[test]
    fn persistence_round_trips_cleanly_and_ignores_corrupt_input() {
        let mut wb = Workbench::new();
        wb.toggle_diff_mode();
        wb.commit_msg = String::from("fix: handle | pipe and \\ slash");
        wb.stage_file("src/sched/cfs.rs");

        let saved = wb.serialize_state();
        let mut restored = Workbench::new();
        assert!(restored.apply_serialized_state(&saved));
        assert_eq!(restored.diff_mode, DiffMode::Unified);
        assert_eq!(restored.commit_msg, "fix: handle | pipe and \\ slash");
        assert_eq!(restored.staged_indices().len(), wb.staged_indices().len());

        // Corrupt/garbage data must return false and never panic.
        assert!(!restored.apply_serialized_state("GARBAGE\nF|broken\n"));
    }

    #[test]
    fn layout_hit_testing_matches_tabs_and_controls() {
        let mut wb = Workbench::new();
        // Graph tab center: x = 432 + 48 = 480, y = 38 + 12 = 50
        assert_eq!(wb.hit_test(480, 50), Some(HitTarget::TabGraph));
        let (changed, _, _, _) = wb.handle_click(HitTarget::TabGraph);
        assert!(changed);
        assert_eq!(wb.tab, Tab::Graph);

        // Clicking row 1 in Graph selects second commit.
        let r1 = layout::graph_row_rect(1);
        assert_eq!(
            wb.hit_test(r1.left + 20, r1.top + 10),
            Some(HitTarget::GraphRow(1))
        );
        wb.handle_click(HitTarget::GraphRow(1));
        assert_eq!(wb.selected_commit_idx, 1);

        // Switching via keyboard 'j' moves to commit 2.
        assert!(wb.handle_ascii(b'j', false));
        assert_eq!(wb.selected_commit_idx, 2);

        // Switching to Changes tab and toggling Split/Unified via diff mode button.
        assert_eq!(wb.hit_test(360, 50), Some(HitTarget::TabChanges));
        wb.handle_click(HitTarget::TabChanges);
        assert_eq!(wb.tab, Tab::Changes);
        assert_eq!(wb.diff_mode, DiffMode::Split);
        assert_eq!(wb.hit_test(690, 50), Some(HitTarget::DiffModeToggle));
        wb.handle_click(HitTarget::DiffModeToggle);
        assert_eq!(wb.diff_mode, DiffMode::Unified);
    }

    #[test]
    fn toolbar_and_panel_rects_fit_window_without_overlap() {
        let win = gui_core::Rect::from_xywh(0, 0, layout::WIDTH as i32, layout::HEIGHT as i32);
        let toolbar_items = [
            layout::repo_btn_rect(),
            layout::branch_badge_rect(),
            layout::tab_changes_rect(),
            layout::tab_graph_rect(),
            layout::tab_branches_rect(),
            layout::diff_mode_btn_rect(),
            layout::quick_stash_btn_rect(),
        ];
        for i in 0..toolbar_items.len() {
            assert_eq!(toolbar_items[i].intersect(win), toolbar_items[i]);
            for j in (i + 1)..toolbar_items.len() {
                assert!(
                    toolbar_items[i].intersect(toolbar_items[j]).is_empty(),
                    "toolbar controls {} and {} overlap",
                    i,
                    j
                );
            }
        }
        // Verify Graph tab screen coordinate stays cleanly inside 1024x768.
        let g = layout::tab_graph_rect();
        let sx = layout::WIN_X + (g.left + g.right) / 2;
        let sy = layout::WIN_Y + (g.top + g.bottom) / 2;
        assert_eq!((sx, sy), (570, 105));
    }
}
