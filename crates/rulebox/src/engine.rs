//! Hazel-style rule matching engine, rename token expansion, conflict resolution,
//! dry-run planner, safe executor with rollback journal, deterministic `900x600` layout,
//! and interactive `RuleBoxState` (`no_std + alloc`, zero floating-point arithmetic).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::SemanticLogger;
use gui_core::Rect;

use crate::io_formats::{
    export_audit_csv, export_audit_markdown, parse_rules_json, serialize_rules_json,
};
use crate::model::{
    default_curated_rules, file_name, join_path, parent_dir, validate_safe_filename,
    validate_safe_home_path, ConflictKind, ConflictPolicy, DiskEntry, FilterMode, FolderRule,
    FsBackend, MatchMode, MemoryFs, PlanEntry, PlanStatus, RightTab, RollbackEntry, RollbackKind,
    RuleAction, SourceMode, ThemeMode, APPDATA_DIR, EXPORT_CSV_PATH, EXPORT_JSON_PATH,
    EXPORT_MD_PATH, MAX_COPY_BYTES, MAX_OVERWRITE_BACKUP_BYTES, RULES_SAVE_PATH,
};

pub const WIN_W: u32 = 900;
pub const WIN_H: u32 = 600;
pub const WIN_X: i32 = 60;
pub const WIN_Y: i32 = 44;

pub const MAX_VIS_RULES: usize = 7;
pub const MAX_VIS_ROWS: usize = 7;

pub const WATCH_PRESETS: &[&str] = &["/home", "/home/Downloads", "/home/Inbox"];

// ===========================================================================
// Pure Matching, Rename Expansion, Conflict Resolution & Safe Execution
// ===========================================================================

fn ascii_eq_fold(a: char, b: char) -> bool {
    a.to_ascii_lowercase() == b.to_ascii_lowercase()
}

/// Iterative case-insensitive wildcard glob matching supporting `*` and `?`
/// (zero recursion, stack-safe).
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti: usize = 0;

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || ascii_eq_fold(p[pi], t[ti])) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Splits filename into `(stem, ext)` without leading dot on `ext`.
pub fn split_stem_ext(filename: &str) -> (&str, &str) {
    if let Some(dot) = filename.rfind('.') {
        if dot > 0 && dot + 1 < filename.len() {
            return (&filename[..dot], &filename[dot + 1..]);
        }
    }
    (filename, "")
}

/// Checks if `entry` matches `rule`'s condition and size thresholds.
pub fn rule_matches_entry(rule: &FolderRule, entry: &DiskEntry) -> bool {
    if !rule.enabled || entry.is_dir {
        return false;
    }
    // Skip hidden dotfiles (e.g., .appdata, .profile) so system/user config is safe.
    if entry.name.starts_with('.') {
        return false;
    }
    // Size thresholds (min_size_kib > 0 means strictly > N KiB; max_size_kib > 0 means <= M KiB).
    if rule.min_size_kib > 0 {
        let min_bytes = rule.min_size_kib.saturating_mul(1024);
        if entry.size <= min_bytes {
            return false;
        }
    }
    if rule.max_size_kib > 0 {
        let max_bytes = rule.max_size_kib.saturating_mul(1024);
        if entry.size > max_bytes {
            return false;
        }
    }

    let pat = rule.match_pattern.trim();
    if pat.is_empty() {
        return false;
    }

    match rule.match_mode {
        MatchMode::Extensions => {
            let (_, ext) = split_stem_ext(&entry.name);
            if ext.is_empty() {
                return false;
            }
            let ext_low = ext.to_ascii_lowercase();
            for tok in pat.split(|c| c == ',' || c == ';' || c == ' ') {
                let cleaned = tok.trim().trim_start_matches('*').trim_start_matches('.');
                if !cleaned.is_empty() && cleaned.to_ascii_lowercase() == ext_low {
                    return true;
                }
            }
            false
        }
        MatchMode::Prefix => {
            let name_low = entry.name.to_ascii_lowercase();
            for tok in pat.split(|c| c == ',' || c == ';') {
                let t = tok.trim().to_ascii_lowercase();
                if !t.is_empty() && name_low.starts_with(&t) {
                    return true;
                }
            }
            false
        }
        MatchMode::Contains => {
            let name_low = entry.name.to_ascii_lowercase();
            for tok in pat.split(|c| c == ',' || c == ';') {
                let t = tok.trim().to_ascii_lowercase();
                if !t.is_empty() && name_low.contains(&t) {
                    return true;
                }
            }
            false
        }
        MatchMode::Glob => {
            for tok in pat.split(|c| c == ',' || c == ';') {
                let t = tok.trim();
                if !t.is_empty() && glob_match(t, &entry.name) {
                    return true;
                }
            }
            false
        }
    }
}

/// Expands rename pattern tokens `{stem}`, `{ext}`, `{idx}` and validates filename safety.
pub fn expand_rename_pattern(
    pattern: &str,
    original_name: &str,
    idx: usize,
) -> Result<String, String> {
    let trimmed = pattern.trim();
    if trimmed.is_empty() {
        return validate_safe_filename(original_name);
    }
    let (stem, ext) = split_stem_ext(original_name);
    let idx_str = format!("{idx}");
    let mut out = String::new();
    let bytes = trimmed.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if trimmed[i..].starts_with("{stem}") {
            out.push_str(stem);
            i += 6;
        } else if trimmed[i..].starts_with("{ext}") {
            out.push_str(ext);
            i += 5;
        } else if trimmed[i..].starts_with("{idx}") {
            out.push_str(&idx_str);
            i += 5;
        } else {
            let rest = &trimmed[i..];
            if let Some(ch) = rest.chars().next() {
                out.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
        }
    }
    if ext.is_empty() && out.ends_with('.') && !original_name.ends_with('.') {
        out.pop();
    }
    validate_safe_filename(&out)
}

/// Resolves target path conflicts against existing filesystem paths and intra-batch targets.
pub fn resolve_target_conflict(
    fs: &dyn FsBackend,
    claimed_targets: &[String],
    source_path: &str,
    dest_dir: &str,
    desired_name: &str,
    policy: ConflictPolicy,
) -> (String, ConflictKind, PlanStatus, String) {
    let base_target = join_path(dest_dir, desired_name);
    if base_target == source_path {
        return (
            base_target,
            ConflictKind::Skipped,
            PlanStatus::SkippedConflict,
            String::from("Already at target path"),
        );
    }

    let taken = |cand: &str| fs.exists(cand) || claimed_targets.iter().any(|c| c == cand);
    if !taken(&base_target) {
        return (
            base_target,
            ConflictKind::None,
            PlanStatus::Planned,
            String::from("Ready"),
        );
    }

    match policy {
        ConflictPolicy::Skip => (
            base_target,
            ConflictKind::Skipped,
            PlanStatus::SkippedConflict,
            String::from("Target exists (policy: Skip)"),
        ),
        ConflictPolicy::Overwrite => (
            base_target,
            ConflictKind::Overwritten,
            PlanStatus::Planned,
            String::from("Will overwrite existing target"),
        ),
        ConflictPolicy::NumberSuffix => {
            let (stem, ext) = split_stem_ext(desired_name);
            for n in 1usize..=999 {
                let suffixed = if ext.is_empty() {
                    format!("{stem}_{n}")
                } else {
                    format!("{stem}_{n}.{ext}")
                };
                let cand = join_path(dest_dir, &suffixed);
                if !taken(&cand) {
                    return (
                        cand,
                        ConflictKind::Numbered,
                        PlanStatus::Planned,
                        format!("Conflict resolved with _{n} suffix"),
                    );
                }
            }
            (
                base_target,
                ConflictKind::Skipped,
                PlanStatus::SkippedConflict,
                String::from("Exceeded 999 suffix limit"),
            )
        }
    }
}

/// Evaluates all enabled rules in priority order against `fs` without modifying ANY files.
pub fn build_dry_run_plan(rules: &[FolderRule], fs: &dyn FsBackend) -> Vec<PlanEntry> {
    let mut plan: Vec<PlanEntry> = Vec::new();
    let mut seq: usize = 1;
    let mut watch_dirs: Vec<String> = Vec::new();

    // Step 1: Validate every enabled rule's watch_folder and dest_dir for path security.
    for rule in rules.iter().filter(|r| r.enabled) {
        if let Err(err) = validate_safe_home_path(&rule.watch_folder) {
            plan.push(PlanEntry {
                seq,
                rule_id: rule.id,
                rule_name: rule.name.clone(),
                action: rule.action,
                source_path: rule.watch_folder.clone(),
                target_path: rule.dest_dir.clone(),
                size_bytes: 0,
                conflict: ConflictKind::None,
                status: PlanStatus::BlockedSecurity,
                note: err,
                tag: rule.tag.clone(),
            });
            seq += 1;
            continue;
        }
        let watch_norm = validate_safe_home_path(&rule.watch_folder).unwrap_or_default();
        if rule.action != RuleAction::AuditOnly {
            let dest_to_check = if rule.dest_dir.trim().is_empty() {
                watch_norm.as_str()
            } else {
                rule.dest_dir.as_str()
            };
            if let Err(err) = validate_safe_home_path(dest_to_check) {
                plan.push(PlanEntry {
                    seq,
                    rule_id: rule.id,
                    rule_name: rule.name.clone(),
                    action: rule.action,
                    source_path: watch_norm,
                    target_path: rule.dest_dir.clone(),
                    size_bytes: 0,
                    conflict: ConflictKind::None,
                    status: PlanStatus::BlockedSecurity,
                    note: err,
                    tag: rule.tag.clone(),
                });
                seq += 1;
                continue;
            }
        }
        if !watch_dirs.iter().any(|d| d == &watch_norm) {
            watch_dirs.push(watch_norm);
        }
    }

    // Per-rule match counters for `{idx}` token expansion.
    let mut rule_match_counts: Vec<(u32, usize)> = rules.iter().map(|r| (r.id, 0usize)).collect();
    let mut claimed_targets: Vec<String> = Vec::new();

    // Step 2: Scan each unique safe watch directory.
    for watch_dir in &watch_dirs {
        let Ok(entries) = fs.list_dir(watch_dir) else {
            continue;
        };
        for entry in entries {
            if entry.is_dir || entry.name.starts_with('.') {
                continue;
            }
            let src_path = join_path(watch_dir, &entry.name);
            // First matching enabled rule watching this directory wins.
            for rule in rules.iter().filter(|r| r.enabled) {
                let Ok(r_watch) = validate_safe_home_path(&rule.watch_folder) else {
                    continue;
                };
                if r_watch != *watch_dir {
                    continue;
                }
                if !rule_matches_entry(rule, &entry) {
                    continue;
                }

                // Increment per-rule index counter.
                let idx = if let Some((_, cnt)) =
                    rule_match_counts.iter_mut().find(|(id, _)| *id == rule.id)
                {
                    *cnt += 1;
                    *cnt
                } else {
                    1
                };

                if rule.action == RuleAction::AuditOnly {
                    plan.push(PlanEntry {
                        seq,
                        rule_id: rule.id,
                        rule_name: rule.name.clone(),
                        action: rule.action,
                        source_path: src_path.clone(),
                        target_path: src_path.clone(),
                        size_bytes: entry.size,
                        conflict: ConflictKind::None,
                        status: PlanStatus::AuditOnly,
                        note: String::from("Audit only — no file changes"),
                        tag: rule.tag.clone(),
                    });
                    seq += 1;
                    break;
                }

                let dest_raw = if rule.dest_dir.trim().is_empty() {
                    watch_dir.as_str()
                } else {
                    rule.dest_dir.as_str()
                };
                let dest_norm = match validate_safe_home_path(dest_raw) {
                    Ok(d) => d,
                    Err(err) => {
                        plan.push(PlanEntry {
                            seq,
                            rule_id: rule.id,
                            rule_name: rule.name.clone(),
                            action: rule.action,
                            source_path: src_path.clone(),
                            target_path: String::from(dest_raw),
                            size_bytes: entry.size,
                            conflict: ConflictKind::None,
                            status: PlanStatus::BlockedSecurity,
                            note: err,
                            tag: rule.tag.clone(),
                        });
                        seq += 1;
                        break;
                    }
                };

                let desired_name = match expand_rename_pattern(&rule.rename_pattern, &entry.name, idx)
                {
                    Ok(n) => n,
                    Err(err) => {
                        plan.push(PlanEntry {
                            seq,
                            rule_id: rule.id,
                            rule_name: rule.name.clone(),
                            action: rule.action,
                            source_path: src_path.clone(),
                            target_path: join_path(&dest_norm, &rule.rename_pattern),
                            size_bytes: entry.size,
                            conflict: ConflictKind::None,
                            status: PlanStatus::BlockedSecurity,
                            note: err,
                            tag: rule.tag.clone(),
                        });
                        seq += 1;
                        break;
                    }
                };

                let candidate_target = join_path(&dest_norm, &desired_name);
                if let Err(err) = validate_safe_home_path(&candidate_target) {
                    plan.push(PlanEntry {
                        seq,
                        rule_id: rule.id,
                        rule_name: rule.name.clone(),
                        action: rule.action,
                        source_path: src_path.clone(),
                        target_path: candidate_target,
                        size_bytes: entry.size,
                        conflict: ConflictKind::None,
                        status: PlanStatus::BlockedSecurity,
                        note: err,
                        tag: rule.tag.clone(),
                    });
                    seq += 1;
                    break;
                }

                let (final_target, conflict, status, mut note) = resolve_target_conflict(
                    fs,
                    &claimed_targets,
                    &src_path,
                    &dest_norm,
                    &desired_name,
                    rule.conflict_policy,
                );
                if status == PlanStatus::Planned {
                    claimed_targets.push(final_target.clone());
                    if !rule.tag.is_empty() && conflict == ConflictKind::None {
                        note = format!("Ready (#{})", rule.tag);
                    }
                }
                plan.push(PlanEntry {
                    seq,
                    rule_id: rule.id,
                    rule_name: rule.name.clone(),
                    action: rule.action,
                    source_path: src_path.clone(),
                    target_path: final_target,
                    size_bytes: entry.size,
                    conflict,
                    status,
                    note,
                    tag: rule.tag.clone(),
                });
                seq += 1;
                break;
            }
        }
    }

    plan
}

#[derive(Debug, Clone, Default)]
pub struct ApplySummary {
    pub applied: usize,
    pub skipped: usize,
    pub audit_only: usize,
    pub blocked: usize,
    pub failed: usize,
}

/// Executes a dry-run plan against `fs` with strict `/home` security enforcement
/// and records a complete Rollback Journal so `rollback_last_run` can undo cleanly.
pub fn execute_plan_with_rollback(
    plan: &[PlanEntry],
    fs: &mut dyn FsBackend,
) -> (Vec<PlanEntry>, Vec<RollbackEntry>, ApplySummary) {
    let mut results: Vec<PlanEntry> = Vec::with_capacity(plan.len());
    let mut journal: Vec<RollbackEntry> = Vec::new();
    let mut summary = ApplySummary::default();

    for item in plan {
        let mut out = item.clone();
        match item.status {
            PlanStatus::BlockedSecurity => {
                summary.blocked += 1;
                results.push(out);
                continue;
            }
            PlanStatus::AuditOnly => {
                summary.audit_only += 1;
                results.push(out);
                continue;
            }
            PlanStatus::SkippedConflict => {
                summary.skipped += 1;
                results.push(out);
                continue;
            }
            PlanStatus::Applied | PlanStatus::Failed => {
                results.push(out);
                continue;
            }
            PlanStatus::Planned => {}
        }

        // Defense-in-depth: re-validate source and target paths before ANY mutation.
        let src = match validate_safe_home_path(&item.source_path) {
            Ok(p) => p,
            Err(err) => {
                out.status = PlanStatus::BlockedSecurity;
                out.note = err;
                summary.blocked += 1;
                results.push(out);
                continue;
            }
        };
        let dst = match validate_safe_home_path(&item.target_path) {
            Ok(p) => p,
            Err(err) => {
                out.status = PlanStatus::BlockedSecurity;
                out.note = err;
                summary.blocked += 1;
                results.push(out);
                continue;
            }
        };

        if let Some(parent) = parent_dir(&dst) {
            if let Err(err) = fs.ensure_dir_tree(&parent) {
                out.status = PlanStatus::Failed;
                out.note = format!("mkdir failed: {err}");
                summary.failed += 1;
                results.push(out);
                continue;
            }
        }

        // Backup overwritten destination if present & within safe size cap.
        let overwritten_backup = if fs.exists(&dst) {
            fs.read_file(&dst, MAX_OVERWRITE_BACKUP_BYTES).ok()
        } else {
            None
        };

        match item.action {
            RuleAction::Move | RuleAction::RenamePattern => {
                let mut move_res = fs.rename(&src, &dst);
                if move_res.is_err() {
                    // Fallback copy + unlink when cross-directory rename is unavailable.
                    if let Ok(bytes) = fs.read_file(&src, MAX_COPY_BYTES) {
                        if fs.write_file(&dst, &bytes).is_ok() {
                            move_res = fs.unlink(&src);
                        }
                    }
                }
                match move_res {
                    Ok(()) => {
                        out.status = PlanStatus::Applied;
                        out.note = if item.action == RuleAction::RenamePattern {
                            String::from("Renamed & moved")
                        } else {
                            String::from("Moved")
                        };
                        summary.applied += 1;
                        journal.push(RollbackEntry {
                            rule_name: item.rule_name.clone(),
                            summary: format!("Restore {} -> {}", file_name(&dst), src),
                            kind: RollbackKind::MoveBack {
                                current_path: dst,
                                original_path: src,
                                overwritten_backup,
                            },
                        });
                    }
                    Err(err) => {
                        out.status = PlanStatus::Failed;
                        out.note = format!("Move failed: {err}");
                        summary.failed += 1;
                    }
                }
            }
            RuleAction::Copy => match fs.read_file(&src, MAX_COPY_BYTES) {
                Ok(bytes) => match fs.write_file(&dst, &bytes) {
                    Ok(()) => {
                        out.status = PlanStatus::Applied;
                        out.note = if item.tag.is_empty() {
                            String::from("Copied")
                        } else {
                            format!("Copied (#{})", item.tag)
                        };
                        summary.applied += 1;
                        journal.push(RollbackEntry {
                            rule_name: item.rule_name.clone(),
                            summary: format!("Remove copy {}", dst),
                            kind: RollbackKind::RemoveCopied {
                                created_path: dst,
                                overwritten_backup,
                            },
                        });
                    }
                    Err(err) => {
                        out.status = PlanStatus::Failed;
                        out.note = format!("Write copy failed: {err}");
                        summary.failed += 1;
                    }
                },
                Err(err) => {
                    out.status = PlanStatus::Failed;
                    out.note = format!("Read source failed: {err}");
                    summary.failed += 1;
                }
            },
            RuleAction::AuditOnly => {
                out.status = PlanStatus::AuditOnly;
                summary.audit_only += 1;
            }
        }

        results.push(out);
    }

    (results, journal, summary)
}

/// Replays a Rollback Journal in LIFO order to cleanly undo the last Apply run.
pub fn rollback_journal_ops(
    journal: &[RollbackEntry],
    fs: &mut dyn FsBackend,
) -> (usize, usize, Vec<RollbackEntry>) {
    let mut restored = 0usize;
    let mut failed = 0usize;
    let mut leftover: Vec<RollbackEntry> = Vec::new();

    for entry in journal.iter().rev() {
        let ok = match &entry.kind {
            RollbackKind::MoveBack {
                current_path,
                original_path,
                overwritten_backup,
            } => {
                let valid = validate_safe_home_path(current_path).is_ok()
                    && validate_safe_home_path(original_path).is_ok();
                if !valid {
                    false
                } else {
                    if let Some(parent) = parent_dir(original_path) {
                        let _ = fs.ensure_dir_tree(&parent);
                    }
                    let mut mv = fs.rename(current_path, original_path);
                    if mv.is_err() {
                        if let Ok(bytes) = fs.read_file(current_path, MAX_COPY_BYTES) {
                            if fs.write_file(original_path, &bytes).is_ok() {
                                mv = fs.unlink(current_path);
                            }
                        }
                    }
                    if mv.is_ok() {
                        if let Some(bak) = overwritten_backup {
                            let _ = fs.write_file(current_path, bak);
                        }
                        true
                    } else {
                        false
                    }
                }
            }
            RollbackKind::RemoveCopied {
                created_path,
                overwritten_backup,
            } => {
                if validate_safe_home_path(created_path).is_err() {
                    false
                } else if let Some(bak) = overwritten_backup {
                    fs.write_file(created_path, bak).is_ok()
                } else {
                    fs.unlink(created_path).is_ok()
                }
            }
        };

        if ok {
            restored += 1;
        } else {
            failed += 1;
            leftover.push(entry.clone());
        }
    }

    leftover.reverse();
    (restored, failed, leftover)
}

// ===========================================================================
// UI Layout Geometry (`900x600`, strictly within bounds, zero overlaps)
// ===========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarBtn {
    DryRun,
    Apply,
    UndoRun,
    ToggleSource,
    SaveRules,
    LoadRules,
    ExportJson,
    ExportMd,
    ExportCsv,
    CycleFilter,
    ResetPresets,
    ToggleTheme,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleCrudBtn {
    Add,
    Duplicate,
    MoveUp,
    MoveDown,
    Delete,
    EnableAll,
    ScrollUp,
    ScrollDown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    RuleName,
    WatchFolder,
    MatchPattern,
    MinSizeKib,
    MaxSizeKib,
    DestDir,
    RenamePattern,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    Toolbar(ToolbarBtn),
    RuleCrud(RuleCrudBtn),
    RuleToggle(usize),
    RuleSelect(usize),
    EditorEnabledToggle,
    EditorField(FocusField),
    WatchPreset(usize),
    MatchModeBtn(MatchMode),
    ActionModeBtn(RuleAction),
    ConflictPolicyBtn(ConflictPolicy),
    TabBtn(RightTab),
    TableScrollUp,
    TableScrollDown,
    TableRow(usize),
}

pub struct Layout;

impl Layout {
    pub fn app_control_rect() -> Rect {
        Rect::from_xywh(0, 0, WIN_W as i32, 32)
    }

    pub fn toolbar_bar() -> Rect {
        Rect::from_xywh(1, 32, 898, 41)
    }

    pub fn toolbar_btn(btn: ToolbarBtn) -> Rect {
        let y = 39;
        let h = 28;
        match btn {
            ToolbarBtn::DryRun => Rect::from_xywh(10, y, 96, h),
            ToolbarBtn::Apply => Rect::from_xywh(112, y, 88, h),
            ToolbarBtn::UndoRun => Rect::from_xywh(206, y, 78, h),
            ToolbarBtn::ToggleSource => Rect::from_xywh(290, y, 108, h),
            ToolbarBtn::SaveRules => Rect::from_xywh(410, y, 52, h),
            ToolbarBtn::LoadRules => Rect::from_xywh(466, y, 52, h),
            ToolbarBtn::ExportJson => Rect::from_xywh(524, y, 54, h),
            ToolbarBtn::ExportMd => Rect::from_xywh(582, y, 44, h),
            ToolbarBtn::ExportCsv => Rect::from_xywh(630, y, 48, h),
            ToolbarBtn::CycleFilter => Rect::from_xywh(684, y, 74, h),
            ToolbarBtn::ResetPresets => Rect::from_xywh(762, y, 64, h),
            ToolbarBtn::ToggleTheme => Rect::from_xywh(830, y, 60, h),
        }
    }

    // Left Sidebar: Smart Rules
    pub fn sidebar_panel() -> Rect {
        Rect::from_xywh(8, 76, 270, 494)
    }

    pub fn sidebar_header() -> Rect {
        Rect::from_xywh(8, 76, 270, 26)
    }

    pub fn rule_crud_btn(btn: RuleCrudBtn) -> Rect {
        match btn {
            RuleCrudBtn::Add => Rect::from_xywh(14, 106, 42, 24),
            RuleCrudBtn::Duplicate => Rect::from_xywh(59, 106, 38, 24),
            RuleCrudBtn::MoveUp => Rect::from_xywh(100, 106, 34, 24),
            RuleCrudBtn::MoveDown => Rect::from_xywh(137, 106, 34, 24),
            RuleCrudBtn::Delete => Rect::from_xywh(174, 106, 38, 24),
            RuleCrudBtn::EnableAll => Rect::from_xywh(215, 106, 57, 24),
            RuleCrudBtn::ScrollUp => Rect::from_xywh(14, 538, 124, 24),
            RuleCrudBtn::ScrollDown => Rect::from_xywh(144, 538, 128, 24),
        }
    }

    pub fn rule_card_rect(slot: usize) -> Rect {
        let y = 138 + (slot as i32) * 56;
        Rect::from_xywh(14, y, 258, 52)
    }

    pub fn rule_checkbox_rect(slot: usize) -> Rect {
        let card = Self::rule_card_rect(slot);
        Rect::from_xywh(card.left + 6, card.top + 16, 20, 20)
    }

    pub fn rule_select_rect(slot: usize) -> Rect {
        let card = Self::rule_card_rect(slot);
        Rect::from_xywh(card.left + 30, card.top + 2, card.width() - 32, card.height() - 4)
    }

    // Top-Right Panel: Custom Rule Editor
    pub fn editor_panel() -> Rect {
        Rect::from_xywh(286, 76, 606, 236)
    }

    pub fn editor_header() -> Rect {
        Rect::from_xywh(286, 76, 606, 26)
    }

    pub fn editor_enabled_checkbox() -> Rect {
        Rect::from_xywh(774, 79, 110, 20)
    }

    pub fn editor_field_rect(field: FocusField) -> Rect {
        match field {
            FocusField::RuleName => Rect::from_xywh(358, 108, 186, 26),
            FocusField::WatchFolder => Rect::from_xywh(596, 108, 150, 26),
            FocusField::MatchPattern => Rect::from_xywh(642, 140, 244, 26),
            FocusField::MinSizeKib => Rect::from_xywh(352, 172, 66, 26),
            FocusField::MaxSizeKib => Rect::from_xywh(484, 172, 66, 26),
            FocusField::DestDir => Rect::from_xywh(358, 204, 248, 26),
            FocusField::RenamePattern => Rect::from_xywh(674, 204, 212, 26),
            FocusField::None => Rect::from_xywh(0, 0, 0, 0),
        }
    }

    pub fn watch_preset_btn(idx: usize) -> Rect {
        match idx {
            0 => Rect::from_xywh(752, 108, 42, 26),
            1 => Rect::from_xywh(798, 108, 42, 26),
            _ => Rect::from_xywh(844, 108, 42, 26),
        }
    }

    pub fn match_mode_btn(mode: MatchMode) -> Rect {
        match mode {
            MatchMode::Extensions => Rect::from_xywh(344, 140, 44, 26),
            MatchMode::Prefix => Rect::from_xywh(392, 140, 52, 26),
            MatchMode::Contains => Rect::from_xywh(448, 140, 68, 26),
            MatchMode::Glob => Rect::from_xywh(520, 140, 62, 26),
        }
    }

    pub fn action_mode_btn(action: RuleAction) -> Rect {
        match action {
            RuleAction::Move => Rect::from_xywh(606, 172, 58, 26),
            RuleAction::Copy => Rect::from_xywh(668, 172, 56, 26),
            RuleAction::RenamePattern => Rect::from_xywh(728, 172, 76, 26),
            RuleAction::AuditOnly => Rect::from_xywh(808, 172, 78, 26),
        }
    }

    pub fn conflict_policy_btn(policy: ConflictPolicy) -> Rect {
        match policy {
            ConflictPolicy::Skip => Rect::from_xywh(358, 236, 68, 26),
            ConflictPolicy::NumberSuffix => Rect::from_xywh(430, 236, 114, 26),
            ConflictPolicy::Overwrite => Rect::from_xywh(548, 236, 88, 26),
        }
    }

    pub fn editor_summary_strip() -> Rect {
        Rect::from_xywh(294, 268, 592, 36)
    }

    // Bottom-Right Panel: Diff / Log / Rollback Table
    pub fn table_panel() -> Rect {
        Rect::from_xywh(286, 318, 606, 252)
    }

    pub fn tab_btn(tab: RightTab) -> Rect {
        match tab {
            RightTab::DryRunDiff => Rect::from_xywh(292, 322, 132, 24),
            RightTab::ExecutionLog => Rect::from_xywh(428, 322, 134, 24),
            RightTab::RollbackJournal => Rect::from_xywh(566, 322, 118, 24),
        }
    }

    pub fn table_scroll_up() -> Rect {
        Rect::from_xywh(812, 322, 36, 24)
    }

    pub fn table_scroll_down() -> Rect {
        Rect::from_xywh(852, 322, 36, 24)
    }

    pub fn table_col_header() -> Rect {
        Rect::from_xywh(292, 350, 594, 20)
    }

    pub fn table_row_rect(slot: usize) -> Rect {
        let y = 372 + (slot as i32) * 28;
        Rect::from_xywh(292, y, 594, 26)
    }

    // Bottom Status Bar
    pub fn status_bar() -> Rect {
        Rect::from_xywh(1, 572, 898, 27)
    }

    pub fn status_left_rect() -> Rect {
        Rect::from_xywh(10, 575, 610, 20)
    }

    pub fn status_right_rect() -> Rect {
        Rect::from_xywh(626, 575, 264, 20)
    }
}

// ===========================================================================
// Interactive RuleBox Application State
// ===========================================================================

pub struct RuleBoxState {
    pub rules: Vec<FolderRule>,
    pub next_rule_id: u32,
    pub selected_rule: usize,
    pub rule_scroll: usize,

    pub focus: FocusField,
    pub min_size_buf: String,
    pub max_size_buf: String,

    pub source_mode: SourceMode,
    pub active_scan_is_sandbox: bool,
    pub sandbox_fs: MemoryFs,

    pub dry_run_plan: Vec<PlanEntry>,
    pub exec_log: Vec<PlanEntry>,
    pub rollback_journal: Vec<RollbackEntry>,

    pub right_tab: RightTab,
    pub filter_mode: FilterMode,
    pub table_scroll: usize,
    pub selected_row: Option<usize>,

    pub theme: ThemeMode,
    pub status_msg: String,
    pub status_is_err: bool,
    pub dirty_rules: bool,
    pub sem_log: SemanticLogger,
}

impl RuleBoxState {
    pub fn new() -> Self {
        let rules = default_curated_rules();
        let next_rule_id = rules.iter().map(|r| r.id).max().unwrap_or(0) + 1;
        let sandbox_fs = MemoryFs::new_sandbox_sample();
        let mut st = Self {
            rules,
            next_rule_id,
            selected_rule: 0,
            rule_scroll: 0,
            focus: FocusField::None,
            min_size_buf: String::from("0"),
            max_size_buf: String::from("0"),
            source_mode: SourceMode::LiveHome,
            active_scan_is_sandbox: true,
            sandbox_fs,
            dry_run_plan: Vec::new(),
            exec_log: Vec::new(),
            rollback_journal: Vec::new(),
            right_tab: RightTab::DryRunDiff,
            filter_mode: FilterMode::All,
            table_scroll: 0,
            selected_row: None,
            theme: ThemeMode::DarkSlate,
            status_msg: String::from("Ready — Click Dry-Run Scan to preview rules safely"),
            status_is_err: false,
            dirty_rules: false,
            sem_log: SemanticLogger::new("rulebox"),
        };
        st.sync_size_buffers_from_selected();
        // Run initial read-only dry-run against Sandbox sample so the UI opens immediately rich.
        st.dry_run_plan = build_dry_run_plan(&st.rules, &st.sandbox_fs);
        let matched = st
            .dry_run_plan
            .iter()
            .filter(|e| e.status == PlanStatus::Planned)
            .count();
        st.set_status(
            format!("Dry-Run ready (Sandbox 10-file demo): {matched} actions previewed, 0 files touched"),
            false,
        );
        st
    }

    pub fn set_status(&mut self, msg: impl Into<String>, is_err: bool) {
        self.status_msg = msg.into();
        self.status_is_err = is_err;
    }

    pub fn selected_rule_ref(&self) -> Option<&FolderRule> {
        self.rules.get(self.selected_rule)
    }

    pub fn selected_rule_mut(&mut self) -> Option<&mut FolderRule> {
        self.rules.get_mut(self.selected_rule)
    }

    pub fn sync_size_buffers_from_selected(&mut self) {
        if let Some(r) = self.rules.get(self.selected_rule) {
            self.min_size_buf = format!("{}", r.min_size_kib);
            self.max_size_buf = format!("{}", r.max_size_kib);
        } else {
            self.min_size_buf = String::from("0");
            self.max_size_buf = String::from("0");
        }
    }

    pub fn select_rule(&mut self, idx: usize) {
        if idx < self.rules.len() {
            self.selected_rule = idx;
            if idx < self.rule_scroll {
                self.rule_scroll = idx;
            } else if idx >= self.rule_scroll + MAX_VIS_RULES {
                self.rule_scroll = idx + 1 - MAX_VIS_RULES;
            }
            self.sync_size_buffers_from_selected();
        }
    }

    pub fn toggle_rule_enabled(&mut self, idx: usize) -> bool {
        if let Some(r) = self.rules.get_mut(idx) {
            r.enabled = !r.enabled;
            let nm = r.name.clone();
            let on = r.enabled;
            self.dirty_rules = true;
            self.set_status(
                format!("Rule '{}' {}", nm, if on { "enabled" } else { "disabled" }),
                false,
            );
            true
        } else {
            false
        }
    }

    pub fn enable_all_rules(&mut self) {
        let all_on = self.rules.iter().all(|r| r.enabled);
        let next = !all_on;
        for r in &mut self.rules {
            r.enabled = next;
        }
        self.dirty_rules = true;
        self.set_status(
            if next {
                "All rules enabled"
            } else {
                "All rules paused"
            },
            false,
        );
    }

    pub fn add_new_rule(&mut self) {
        let id = self.next_rule_id;
        self.next_rule_id = self.next_rule_id.saturating_add(1);
        let rule = FolderRule {
            id,
            name: format!("Custom Rule {id}"),
            enabled: true,
            watch_folder: String::from("/home"),
            match_mode: MatchMode::Glob,
            match_pattern: String::from("*.txt"),
            min_size_kib: 0,
            max_size_kib: 0,
            action: RuleAction::Move,
            dest_dir: String::from("/home/Sorted"),
            rename_pattern: String::new(),
            conflict_policy: ConflictPolicy::NumberSuffix,
            tag: String::from("custom"),
        };
        self.rules.push(rule);
        let new_idx = self.rules.len() - 1;
        self.select_rule(new_idx);
        self.focus = FocusField::RuleName;
        self.dirty_rules = true;
        self.set_status(format!("Added Custom Rule {id}"), false);
    }

    pub fn duplicate_selected_rule(&mut self) {
        let Some(orig) = self.rules.get(self.selected_rule).cloned() else {
            return;
        };
        let id = self.next_rule_id;
        self.next_rule_id = self.next_rule_id.saturating_add(1);
        let mut copy = orig;
        copy.id = id;
        copy.name = format!("{} Copy", copy.name);
        let insert_at = (self.selected_rule + 1).min(self.rules.len());
        self.rules.insert(insert_at, copy);
        self.select_rule(insert_at);
        self.dirty_rules = true;
        self.set_status(format!("Duplicated rule -> #{}", insert_at + 1), false);
    }

    pub fn move_selected_rule_up(&mut self) -> bool {
        if self.selected_rule > 0 && self.selected_rule < self.rules.len() {
            self.rules.swap(self.selected_rule, self.selected_rule - 1);
            self.select_rule(self.selected_rule - 1);
            self.dirty_rules = true;
            self.set_status(
                format!("Moved rule up to priority #{}", self.selected_rule + 1),
                false,
            );
            true
        } else {
            false
        }
    }

    pub fn move_selected_rule_down(&mut self) -> bool {
        if self.selected_rule + 1 < self.rules.len() {
            self.rules.swap(self.selected_rule, self.selected_rule + 1);
            self.select_rule(self.selected_rule + 1);
            self.dirty_rules = true;
            self.set_status(
                format!("Moved rule down to priority #{}", self.selected_rule + 1),
                false,
            );
            true
        } else {
            false
        }
    }

    /// Move selected rule to an explicit 0-based priority index.
    pub fn move_selected_rule_to(&mut self, target_idx: usize) -> bool {
        if self.rules.is_empty() || self.selected_rule >= self.rules.len() {
            return false;
        }
        let dest = target_idx.min(self.rules.len() - 1);
        if dest == self.selected_rule {
            return true;
        }
        let rule = self.rules.remove(self.selected_rule);
        self.rules.insert(dest, rule);
        self.select_rule(dest);
        self.dirty_rules = true;
        self.set_status(format!("Moved rule to priority #{}", dest + 1), false);
        true
    }

    /// Resolve a rule by 1-based index, rule ID, or case-insensitive name substring.
    pub fn resolve_rule_index(&self, arg: &str) -> Option<usize> {
        let s = arg.trim();
        if s.is_empty() {
            return None;
        }
        let cleaned = s.strip_prefix('#').unwrap_or(s);
        if let Ok(n) = cleaned.parse::<usize>() {
            if n >= 1 && n <= self.rules.len() {
                return Some(n - 1);
            }
            if let Some(pos) = self.rules.iter().position(|r| r.id == n as u32) {
                return Some(pos);
            }
        }
        let low = s.to_ascii_lowercase();
        self.rules
            .iter()
            .position(|r| r.name.to_ascii_lowercase().contains(&low))
    }

    pub fn delete_selected_rule(&mut self) -> bool {
        if self.rules.len() <= 1 {
            self.set_status("Keep at least 1 rule (disable it instead)", true);
            return false;
        }
        if self.selected_rule < self.rules.len() {
            let removed = self.rules.remove(self.selected_rule);
            let next_idx = self.selected_rule.min(self.rules.len() - 1);
            self.select_rule(next_idx);
            self.dirty_rules = true;
            self.set_status(format!("Deleted rule '{}'", removed.name), false);
            true
        } else {
            false
        }
    }

    pub fn reset_curated_presets(&mut self) {
        self.rules = default_curated_rules();
        self.next_rule_id = 6;
        self.rule_scroll = 0;
        self.select_rule(0);
        self.sandbox_fs = MemoryFs::new_sandbox_sample();
        self.rollback_journal.clear();
        self.exec_log.clear();
        self.dirty_rules = true;
        self.dry_run_plan = build_dry_run_plan(&self.rules, &self.sandbox_fs);
        self.table_scroll = 0;
        self.set_status("Restored 5 curated Smart Folder Rules & 10-file Sandbox", false);
    }

    pub fn set_field_value(&mut self, field: FocusField, value: &str) -> bool {
        let Some(r) = self.rules.get_mut(self.selected_rule) else {
            return false;
        };
        match field {
            FocusField::None => return false,
            FocusField::RuleName => r.name = String::from(value),
            FocusField::WatchFolder => r.watch_folder = String::from(value),
            FocusField::MatchPattern => r.match_pattern = String::from(value),
            FocusField::MinSizeKib => {
                let digits: String = value.chars().filter(|c| c.is_ascii_digit()).collect();
                let n = digits.parse::<u64>().unwrap_or(0);
                r.min_size_kib = n;
                self.min_size_buf = if digits.is_empty() {
                    String::from("0")
                } else {
                    digits
                };
            }
            FocusField::MaxSizeKib => {
                let digits: String = value.chars().filter(|c| c.is_ascii_digit()).collect();
                let n = digits.parse::<u64>().unwrap_or(0);
                r.max_size_kib = n;
                self.max_size_buf = if digits.is_empty() {
                    String::from("0")
                } else {
                    digits
                };
            }
            FocusField::DestDir => r.dest_dir = String::from(value),
            FocusField::RenamePattern => r.rename_pattern = String::from(value),
        }
        self.dirty_rules = true;
        true
    }

    pub fn field_value_text(&self, field: FocusField) -> &str {
        let Some(r) = self.rules.get(self.selected_rule) else {
            return "";
        };
        match field {
            FocusField::None => "",
            FocusField::RuleName => &r.name,
            FocusField::WatchFolder => &r.watch_folder,
            FocusField::MatchPattern => &r.match_pattern,
            FocusField::MinSizeKib => &self.min_size_buf,
            FocusField::MaxSizeKib => &self.max_size_buf,
            FocusField::DestDir => &r.dest_dir,
            FocusField::RenamePattern => &r.rename_pattern,
        }
    }

    pub fn insert_char(&mut self, ch: char) -> bool {
        if self.focus == FocusField::None {
            return false;
        }
        let max_len = match self.focus {
            FocusField::MinSizeKib | FocusField::MaxSizeKib => 8,
            FocusField::RuleName => 48,
            _ => 96,
        };
        if matches!(self.focus, FocusField::MinSizeKib | FocusField::MaxSizeKib)
            && !ch.is_ascii_digit()
        {
            return false;
        }
        let mut cur = String::from(self.field_value_text(self.focus));
        if matches!(self.focus, FocusField::MinSizeKib | FocusField::MaxSizeKib) && cur == "0" {
            cur.clear();
        }
        if cur.len() >= max_len {
            return false;
        }
        cur.push(ch);
        self.set_field_value(self.focus, &cur)
    }

    pub fn backspace(&mut self) -> bool {
        if self.focus == FocusField::None {
            return false;
        }
        let mut cur = String::from(self.field_value_text(self.focus));
        if cur.pop().is_none() {
            return false;
        }
        self.set_field_value(self.focus, &cur)
    }

    pub fn cycle_focus(&mut self) {
        self.focus = match self.focus {
            FocusField::None | FocusField::RenamePattern => FocusField::RuleName,
            FocusField::RuleName => FocusField::WatchFolder,
            FocusField::WatchFolder => FocusField::MatchPattern,
            FocusField::MatchPattern => FocusField::MinSizeKib,
            FocusField::MinSizeKib => FocusField::MaxSizeKib,
            FocusField::MaxSizeKib => FocusField::DestDir,
            FocusField::DestDir => FocusField::RenamePattern,
        };
    }

    /// Checks if any valid enabled watch folder in `fs` contains at least one non-hidden file.
    fn fs_has_scannable_files(&self, fs: &dyn FsBackend) -> bool {
        for r in self.rules.iter().filter(|r| r.enabled) {
            if let Ok(watch) = validate_safe_home_path(&r.watch_folder) {
                if let Ok(entries) = fs.list_dir(&watch) {
                    if entries
                        .iter()
                        .any(|e| !e.is_dir && !e.name.starts_with('.'))
                    {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Runs a 100% read-only Dry-Run Scan (auto-falling back to the 10-file Sandbox
    /// when `LiveHome` has no scannable files so users can test immediately).
    pub fn run_dry_run(&mut self, live_fs: &dyn FsBackend) {
        self.right_tab = RightTab::DryRunDiff;
        self.table_scroll = 0;
        self.selected_row = None;

        let use_sandbox = match self.source_mode {
            SourceMode::SandboxDemo => true,
            SourceMode::LiveHome => !self.fs_has_scannable_files(live_fs),
        };
        self.active_scan_is_sandbox = use_sandbox;

        self.dry_run_plan = if use_sandbox {
            build_dry_run_plan(&self.rules, &self.sandbox_fs)
        } else {
            build_dry_run_plan(&self.rules, live_fs)
        };

        let planned = self
            .dry_run_plan
            .iter()
            .filter(|e| e.status == PlanStatus::Planned)
            .count();
        let blocked = self
            .dry_run_plan
            .iter()
            .filter(|e| e.status == PlanStatus::BlockedSecurity)
            .count();
        let skipped = self
            .dry_run_plan
            .iter()
            .filter(|e| e.status == PlanStatus::SkippedConflict)
            .count();

        let src_tag = if use_sandbox {
            if self.source_mode == SourceMode::LiveHome {
                "Sandbox 10-file fallback (/home empty)"
            } else {
                "Sandbox 10-file mode"
            }
        } else {
            "Live /home"
        };

        self.set_status(
            format!(
                "Dry-Run [{src_tag}]: {planned} planned, {skipped} skip, {blocked} blocked (0 modified)"
            ),
            blocked > 0,
        );
    }

    /// Applies rules directly against the active target (`live_fs` or `sandbox_fs`).
    pub fn apply_rules(&mut self, live_fs: &mut dyn FsBackend) -> ApplySummary {
        // Recompute fresh dry-run plan right before execution.
        let use_sandbox = match self.source_mode {
            SourceMode::SandboxDemo => true,
            SourceMode::LiveHome => !self.fs_has_scannable_files(live_fs),
        };
        self.active_scan_is_sandbox = use_sandbox;

        let (results, journal, summary) = if use_sandbox {
            let plan = build_dry_run_plan(&self.rules, &self.sandbox_fs);
            self.dry_run_plan = plan.clone();
            execute_plan_with_rollback(&plan, &mut self.sandbox_fs)
        } else {
            let plan = build_dry_run_plan(&self.rules, live_fs);
            self.dry_run_plan = plan.clone();
            execute_plan_with_rollback(&plan, live_fs)
        };

        self.exec_log = results;
        if !journal.is_empty() {
            self.rollback_journal = journal;
        }
        self.right_tab = RightTab::ExecutionLog;
        self.table_scroll = 0;
        self.selected_row = None;

        let where_lbl = if use_sandbox { "Sandbox" } else { "/home" };
        self.set_status(
            format!(
                "Applied on {where_lbl}: {} ok, {} skip, {} blocked, {} err | Rollback: {} ops",
                summary.applied,
                summary.skipped,
                summary.blocked,
                summary.failed,
                self.rollback_journal.len()
            ),
            summary.failed > 0 || summary.blocked > 0,
        );
        summary
    }

    /// Undoes the most recent Apply run via the recorded Rollback Journal.
    pub fn undo_last_run(&mut self, live_fs: &mut dyn FsBackend) -> (usize, usize) {
        if self.rollback_journal.is_empty() {
            self.set_status("Nothing to roll back — apply rules first", true);
            return (0, 0);
        }
        let journal = self.rollback_journal.clone();
        let (restored, failed, leftover) = if self.active_scan_is_sandbox {
            rollback_journal_ops(&journal, &mut self.sandbox_fs)
        } else {
            rollback_journal_ops(&journal, live_fs)
        };
        self.rollback_journal = leftover;
        // Refresh dry-run preview to show restored state!
        self.dry_run_plan = if self.active_scan_is_sandbox {
            build_dry_run_plan(&self.rules, &self.sandbox_fs)
        } else {
            build_dry_run_plan(&self.rules, live_fs)
        };
        self.right_tab = RightTab::DryRunDiff;
        self.table_scroll = 0;
        self.set_status(
            format!("Rollback complete: {restored} restored, {failed} failed"),
            failed > 0,
        );
        (restored, failed)
    }

    pub fn save_rules(&mut self, fs: &mut dyn FsBackend) -> bool {
        let _ = fs.ensure_dir_tree(APPDATA_DIR);
        let json = serialize_rules_json(&self.rules);
        match fs.write_file(RULES_SAVE_PATH, json.as_bytes()) {
            Ok(()) => {
                self.dirty_rules = false;
                self.set_status(
                    format!("Saved {} rules to {}", self.rules.len(), RULES_SAVE_PATH),
                    false,
                );
                true
            }
            Err(err) => {
                self.set_status(format!("Save failed: {err}"), true);
                false
            }
        }
    }

    pub fn load_rules(&mut self, fs: &dyn FsBackend) -> bool {
        let Ok(raw) = fs.read_file(RULES_SAVE_PATH, 256 * 1024) else {
            self.set_status(format!("No saved rules at {}", RULES_SAVE_PATH), true);
            return false;
        };
        let Ok(text) = core::str::from_utf8(&raw) else {
            self.set_status("Saved rules.json is not valid UTF-8", true);
            return false;
        };
        match parse_rules_json(text) {
            Ok(loaded) if !loaded.is_empty() => {
                self.next_rule_id = loaded.iter().map(|r| r.id).max().unwrap_or(0) + 1;
                self.rules = loaded;
                self.rule_scroll = 0;
                self.select_rule(0);
                self.dirty_rules = false;
                self.set_status(
                    format!("Loaded {} rules from {}", self.rules.len(), RULES_SAVE_PATH),
                    false,
                );
                true
            }
            Ok(_) => {
                self.set_status("Saved rules.json had 0 rules; keeping current set", true);
                false
            }
            Err(err) => {
                self.set_status(format!("Load parse error: {err}"), true);
                false
            }
        }
    }

    pub fn export_rules_json_file(&mut self, fs: &mut dyn FsBackend) -> bool {
        let json = serialize_rules_json(&self.rules);
        match fs.write_file(EXPORT_JSON_PATH, json.as_bytes()) {
            Ok(()) => {
                self.set_status(format!("Exported JSON ruleset -> {}", EXPORT_JSON_PATH), false);
                true
            }
            Err(err) => {
                self.set_status(format!("JSON export failed: {err}"), true);
                false
            }
        }
    }

    pub fn active_audit_entries(&self) -> &[PlanEntry] {
        if !self.exec_log.is_empty() {
            &self.exec_log
        } else {
            &self.dry_run_plan
        }
    }

    pub fn export_audit_md_file(&mut self, fs: &mut dyn FsBackend) -> bool {
        let mode_lbl = if self.active_scan_is_sandbox {
            "Sandbox 10-file Demo"
        } else {
            "Live /home"
        };
        let md = export_audit_markdown(
            &self.rules,
            self.active_audit_entries(),
            mode_lbl,
            self.rollback_journal.len(),
        );
        match fs.write_file(EXPORT_MD_PATH, md.as_bytes()) {
            Ok(()) => {
                self.set_status(format!("Exported Markdown audit -> {}", EXPORT_MD_PATH), false);
                true
            }
            Err(err) => {
                self.set_status(format!("MD export failed: {err}"), true);
                false
            }
        }
    }

    pub fn export_audit_csv_file(&mut self, fs: &mut dyn FsBackend) -> bool {
        let csv = export_audit_csv(self.active_audit_entries());
        match fs.write_file(EXPORT_CSV_PATH, csv.as_bytes()) {
            Ok(()) => {
                self.set_status(format!("Exported CSV log -> {}", EXPORT_CSV_PATH), false);
                true
            }
            Err(err) => {
                self.set_status(format!("CSV export failed: {err}"), true);
                false
            }
        }
    }

    /// Returns filtered indices into the active plan/log table (`DryRunDiff` or `ExecutionLog`).
    pub fn filtered_plan_indices(&self) -> Vec<usize> {
        let src = match self.right_tab {
            RightTab::DryRunDiff => &self.dry_run_plan,
            RightTab::ExecutionLog => &self.exec_log,
            RightTab::RollbackJournal => return Vec::new(),
        };
        let mut out = Vec::new();
        for (i, e) in src.iter().enumerate() {
            let keep = match self.filter_mode {
                FilterMode::All => true,
                FilterMode::Actionable => matches!(
                    e.status,
                    PlanStatus::Planned | PlanStatus::Applied | PlanStatus::AuditOnly
                ),
                FilterMode::BlockedOrConflict => {
                    matches!(
                        e.status,
                        PlanStatus::BlockedSecurity
                            | PlanStatus::SkippedConflict
                            | PlanStatus::Failed
                    ) || e.conflict != ConflictKind::None
                }
            };
            if keep {
                out.push(i);
            }
        }
        out
    }

    pub fn active_table_len(&self) -> usize {
        match self.right_tab {
            RightTab::RollbackJournal => self.rollback_journal.len(),
            _ => self.filtered_plan_indices().len(),
        }
    }

    pub fn scroll_table(&mut self, delta: i32) {
        let total = self.active_table_len();
        if delta < 0 {
            self.table_scroll = self.table_scroll.saturating_sub((-delta) as usize);
        } else if total > MAX_VIS_ROWS {
            let max_s = total - MAX_VIS_ROWS;
            self.table_scroll = (self.table_scroll + delta as usize).min(max_s);
        }
    }

    pub fn scroll_rules(&mut self, delta: i32) {
        let total = self.rules.len();
        if delta < 0 {
            self.rule_scroll = self.rule_scroll.saturating_sub((-delta) as usize);
        } else if total > MAX_VIS_RULES {
            let max_s = total - MAX_VIS_RULES;
            self.rule_scroll = (self.rule_scroll + delta as usize).min(max_s);
        }
    }

    /// Formats a human-readable summary & safety status for the selected rule.
    pub fn selected_rule_summary(&self) -> (String, bool) {
        let Some(r) = self.selected_rule_ref() else {
            return (String::from("No rule selected"), false);
        };
        let watch_ok = validate_safe_home_path(&r.watch_folder);
        let dest_ok = if r.action == RuleAction::AuditOnly {
            Ok(r.watch_folder.clone())
        } else {
            let d = if r.dest_dir.trim().is_empty() {
                r.watch_folder.as_str()
            } else {
                r.dest_dir.as_str()
            };
            validate_safe_home_path(d)
        };

        if let Err(err) = watch_ok {
            return (format!("BLOCKED: {err}"), false);
        }
        if let Err(err) = dest_ok {
            return (format!("BLOCKED: {err}"), false);
        }
        if !r.rename_pattern.trim().is_empty()
            && expand_rename_pattern(&r.rename_pattern, "sample.txt", 1).is_err()
        {
            return (
                format!("BLOCKED: Unsafe rename pattern '{}'", r.rename_pattern),
                false,
            );
        }

        let size_clause = if r.min_size_kib > 0 && r.max_size_kib > 0 {
            format!(" & {}..{} KiB", r.min_size_kib, r.max_size_kib)
        } else if r.min_size_kib > 0 {
            format!(" & >{} KiB", r.min_size_kib)
        } else if r.max_size_kib > 0 {
            format!(" & <={} KiB", r.max_size_kib)
        } else {
            String::new()
        };

        let target_desc = match r.action {
            RuleAction::AuditOnly => String::from("Audit Only"),
            RuleAction::RenamePattern => {
                let pat = if r.rename_pattern.is_empty() {
                    "{stem}.{ext}"
                } else {
                    r.rename_pattern.as_str()
                };
                format!("Rename '{}' -> {}", pat, r.dest_dir)
            }
            RuleAction::Move => format!("Move -> {}", r.dest_dir),
            RuleAction::Copy => format!("Copy -> {}", r.dest_dir),
        };

        (
            format!(
                "IF {} '{}'{} => {} [{}]",
                r.match_mode.label(),
                r.match_pattern,
                size_clause,
                target_desc,
                r.conflict_policy.label()
            ),
            true,
        )
    }

    pub fn hit_test(&self, x: i32, y: i32) -> Option<HitTarget> {
        let toolbar_btns = [
            ToolbarBtn::DryRun,
            ToolbarBtn::Apply,
            ToolbarBtn::UndoRun,
            ToolbarBtn::ToggleSource,
            ToolbarBtn::SaveRules,
            ToolbarBtn::LoadRules,
            ToolbarBtn::ExportJson,
            ToolbarBtn::ExportMd,
            ToolbarBtn::ExportCsv,
            ToolbarBtn::CycleFilter,
            ToolbarBtn::ResetPresets,
            ToolbarBtn::ToggleTheme,
        ];
        for b in toolbar_btns {
            if Layout::toolbar_btn(b).contains_point(x, y) {
                return Some(HitTarget::Toolbar(b));
            }
        }

        let crud_btns = [
            RuleCrudBtn::Add,
            RuleCrudBtn::Duplicate,
            RuleCrudBtn::MoveUp,
            RuleCrudBtn::MoveDown,
            RuleCrudBtn::Delete,
            RuleCrudBtn::EnableAll,
            RuleCrudBtn::ScrollUp,
            RuleCrudBtn::ScrollDown,
        ];
        for b in crud_btns {
            if Layout::rule_crud_btn(b).contains_point(x, y) {
                return Some(HitTarget::RuleCrud(b));
            }
        }

        let vis_rules = self.rules.len().saturating_sub(self.rule_scroll).min(MAX_VIS_RULES);
        for slot in 0..vis_rules {
            let idx = self.rule_scroll + slot;
            if Layout::rule_checkbox_rect(slot).contains_point(x, y) {
                return Some(HitTarget::RuleToggle(idx));
            }
            if Layout::rule_select_rect(slot).contains_point(x, y) {
                return Some(HitTarget::RuleSelect(idx));
            }
        }

        if Layout::editor_enabled_checkbox().contains_point(x, y) {
            return Some(HitTarget::EditorEnabledToggle);
        }

        let fields = [
            FocusField::RuleName,
            FocusField::WatchFolder,
            FocusField::MatchPattern,
            FocusField::MinSizeKib,
            FocusField::MaxSizeKib,
            FocusField::DestDir,
            FocusField::RenamePattern,
        ];
        for f in fields {
            if Layout::editor_field_rect(f).contains_point(x, y) {
                return Some(HitTarget::EditorField(f));
            }
        }

        for i in 0..WATCH_PRESETS.len() {
            if Layout::watch_preset_btn(i).contains_point(x, y) {
                return Some(HitTarget::WatchPreset(i));
            }
        }

        for m in [
            MatchMode::Extensions,
            MatchMode::Prefix,
            MatchMode::Contains,
            MatchMode::Glob,
        ] {
            if Layout::match_mode_btn(m).contains_point(x, y) {
                return Some(HitTarget::MatchModeBtn(m));
            }
        }

        for a in [
            RuleAction::Move,
            RuleAction::Copy,
            RuleAction::RenamePattern,
            RuleAction::AuditOnly,
        ] {
            if Layout::action_mode_btn(a).contains_point(x, y) {
                return Some(HitTarget::ActionModeBtn(a));
            }
        }

        for c in [
            ConflictPolicy::Skip,
            ConflictPolicy::NumberSuffix,
            ConflictPolicy::Overwrite,
        ] {
            if Layout::conflict_policy_btn(c).contains_point(x, y) {
                return Some(HitTarget::ConflictPolicyBtn(c));
            }
        }

        for t in [
            RightTab::DryRunDiff,
            RightTab::ExecutionLog,
            RightTab::RollbackJournal,
        ] {
            if Layout::tab_btn(t).contains_point(x, y) {
                return Some(HitTarget::TabBtn(t));
            }
        }

        if Layout::table_scroll_up().contains_point(x, y) {
            return Some(HitTarget::TableScrollUp);
        }
        if Layout::table_scroll_down().contains_point(x, y) {
            return Some(HitTarget::TableScrollDown);
        }

        let vis_rows = self
            .active_table_len()
            .saturating_sub(self.table_scroll)
            .min(MAX_VIS_ROWS);
        for slot in 0..vis_rows {
            if Layout::table_row_rect(slot).contains_point(x, y) {
                return Some(HitTarget::TableRow(self.table_scroll + slot));
            }
        }

        None
    }
}
