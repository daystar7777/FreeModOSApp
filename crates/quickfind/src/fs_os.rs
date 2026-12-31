//! FreeModOS VFS adapter for QuickFind using `userlib::syscall`.
//! Recursively indexes `/home` and `/home/apps`, reads bounded file previews,
//! seeds starter workspace files under `/home/.appdata/quickfind/workspace`,
//! and persists user pins/preferences safely without ever panicking.

use crate::engine::{
    fallback_sample_entries, format_bytes_preview, format_size, join_path, parse_app_manifest,
    starter_file_bytes, starter_workspace_files, EntryKind, IndexedEntry, PreviewContent,
    APPDATA_DIR, STATE_PATH, WORKSPACE_DIR, WORKSPACE_DOCS_DIR,
};
use abi::{DirEntryEx, Errno, FileStat, O_CREAT, O_DIRECTORY, O_RDONLY, O_TRUNC, O_WRONLY};
use alloc::{
    collections::BTreeSet,
    format,
    string::String,
    vec::Vec,
};
use userlib::{io, syscall};

const MAX_SCAN_DEPTH: usize = 6;
const MAX_INDEX_ENTRIES: usize = 1200;
const MAX_DIR_READ: usize = 512;
const PREVIEW_READ_LIMIT: usize = 4096;

pub fn ensure_dir(path: &str) -> bool {
    match syscall::mkdir(path.as_bytes()) {
        Ok(()) | Err(Errno::EEXIST) => true,
        Err(_) => false,
    }
}

fn file_exists(path: &str) -> bool {
    match syscall::open(path.as_bytes(), O_RDONLY) {
        Ok(fd) => {
            let _ = syscall::close(fd);
            true
        }
        Err(_) => false,
    }
}

fn stat_file_size(path: &str) -> Option<(u64, bool)> {
    let fd = syscall::open(path.as_bytes(), O_RDONLY).ok()?;
    let mut st = FileStat::EMPTY;
    let res = syscall::fstat(fd, &mut st);
    let _ = syscall::close(fd);
    res.ok().map(|()| (st.size, st.is_dir != 0))
}

fn write_file_bytes(path: &str, data: &[u8]) -> Result<(), Errno> {
    let fd = syscall::open(path.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC)?;
    let res = io::write_all(fd, data);
    let _ = syscall::close(fd);
    res
}

pub fn read_file_bytes(path: &str, max_bytes: usize) -> Option<Vec<u8>> {
    let fd = syscall::open(path.as_bytes(), O_RDONLY).ok()?;
    let mut out = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        match syscall::read(fd, &mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let take = n.min(max_bytes.saturating_sub(out.len()));
                out.extend_from_slice(&chunk[..take]);
                if out.len() >= max_bytes {
                    break;
                }
            }
            Err(_) => {
                let _ = syscall::close(fd);
                return None;
            }
        }
    }
    let _ = syscall::close(fd);
    Some(out)
}

pub fn read_file_text(path: &str, max_bytes: usize) -> Option<String> {
    let bytes = read_file_bytes(path, max_bytes)?;
    String::from_utf8(bytes).ok()
}

pub fn load_state_text() -> Option<String> {
    read_file_text(STATE_PATH, 16 * 1024)
}

pub fn save_state_text(data: &str) -> bool {
    let _ = ensure_dir("/home/.appdata");
    let _ = ensure_dir(APPDATA_DIR);
    write_file_bytes(STATE_PATH, data.as_bytes()).is_ok()
}

/// Seeds `/home/.appdata/quickfind/workspace` with rich real files if not yet present.
pub fn seed_starter_workspace() -> bool {
    let _ = ensure_dir("/home/.appdata");
    if !ensure_dir(APPDATA_DIR) {
        return false;
    }
    if !ensure_dir(WORKSPACE_DIR) {
        return false;
    }
    let _ = ensure_dir(WORKSPACE_DOCS_DIR);

    let mut ok_any = false;
    for &(rel, bytes) in starter_workspace_files() {
        let full = join_path(WORKSPACE_DIR, rel);
        if file_exists(&full) {
            ok_any = true;
            continue;
        }
        if write_file_bytes(&full, bytes).is_ok() {
            ok_any = true;
        }
    }
    ok_any
}

fn capitalize_id(id: &str) -> String {
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(id.len());
    out.push(first.to_ascii_uppercase());
    out.push_str(chars.as_str());
    out
}

fn scan_installed_apps(entries: &mut Vec<IndexedEntry>, seen_paths: &mut BTreeSet<String>) {
    let Ok(fd) = syscall::open(b"/home/apps", O_RDONLY | O_DIRECTORY) else {
        return;
    };
    let mut app_ids = Vec::new();
    let mut ent = DirEntryEx::EMPTY;
    let mut guard = 0usize;
    while guard < MAX_DIR_READ {
        guard += 1;
        match syscall::readdir_ex(fd, &mut ent) {
            Ok(true) => {
                if ent.is_dir == 0 {
                    continue;
                }
                let Ok(name) = core::str::from_utf8(ent.name_bytes()) else {
                    continue;
                };
                if name.is_empty() || name.starts_with('.') {
                    continue;
                }
                app_ids.push(String::from(name));
            }
            Ok(false) | Err(_) => break,
        }
    }
    let _ = syscall::close(fd);

    for app_id in app_ids {
        let app_dir = join_path("/home/apps", &app_id);
        let manifest_path = join_path(&app_dir, ".manifest");
        let manifest = read_file_text(&manifest_path, 4096)
            .map(|t| parse_app_manifest(&t))
            .unwrap_or_default();

        let display_name = if !manifest.name.is_empty() {
            manifest.name
        } else {
            capitalize_id(&app_id)
        };
        let version = if !manifest.version.is_empty() {
            manifest.version
        } else {
            String::from("installed")
        };
        let summary = if !manifest.summary.is_empty() {
            manifest.summary
        } else {
            format!("FreeModOS App Store package ({app_id})")
        };
        let exec_rel = if !manifest.entry.is_empty() {
            manifest.entry
        } else {
            format!("bin/{app_id}.elf")
        };
        let exec_path = join_path(&app_dir, &exec_rel);
        let size = stat_file_size(&exec_path).map(|(s, _)| s).unwrap_or(0);

        if seen_paths.insert(exec_path.clone()) {
            entries.push(IndexedEntry::from_app(
                app_id,
                display_name,
                version,
                summary,
                app_dir,
                exec_path,
                size,
            ));
        }
    }
}

/// Probe core FreeModOS built-in desktop apps only if readable under the active sandbox.
fn scan_builtin_system_apps(entries: &mut Vec<IndexedEntry>, seen_paths: &mut BTreeSet<String>) {
    const BUILTINS: [(&str, &str, &str, &str); 6] = [
        (
            "explorer",
            "Files Explorer",
            "Browse folders and manage files",
            "/bin/explorer.elf",
        ),
        (
            "notepad",
            "Notepad",
            "Fast native text editor",
            "/bin/notepad.elf",
        ),
        (
            "calc",
            "Calculator",
            "Standard & scientific desktop calculator",
            "/bin/calc.elf",
        ),
        (
            "term",
            "Terminal",
            "Interactive FreeModOS command shell",
            "/bin/term.elf",
        ),
        (
            "settings",
            "Settings",
            "System display, theme, and account preferences",
            "/bin/settings.elf",
        ),
        (
            "store",
            "App Store",
            "Browse and install verified FreeModOS packages",
            "/bin/store.elf",
        ),
    ];

    for &(id, name, summary, path) in &BUILTINS {
        if let Some((size, is_dir)) = stat_file_size(path) {
            if !is_dir && seen_paths.insert(String::from(path)) {
                entries.push(IndexedEntry::from_app(
                    String::from(id),
                    String::from(name),
                    String::from("system"),
                    String::from(summary),
                    String::from("/bin"),
                    String::from(path),
                    size,
                ));
            }
        }
    }
}

fn should_skip_dir_name(parent: &str, name: &str) -> bool {
    if name.is_empty() || name == "." || name == ".." {
        return true;
    }
    if matches!(
        name,
        ".pkgd" | ".clip" | ".trash" | ".cache" | ".manifest" | ".pkginfo"
    ) {
        return true;
    }
    if parent == APPDATA_DIR && name.eq_ignore_ascii_case("state.txt") {
        return true;
    }
    if parent == "/home/apps" && name.starts_with('.') {
        return true;
    }
    false
}

/// Walk `/home` (BFS) and `/home/apps` (app manifests) and return `(entries, elapsed_ms)`.
pub fn index_home_and_apps() -> (Vec<IndexedEntry>, u64) {
    let t0 = syscall::clock_ns();
    let mut entries = Vec::new();
    let mut seen_paths = BTreeSet::new();

    // 1. Discover installed apps in `/home/apps` and any readable system desktop apps
    scan_installed_apps(&mut entries, &mut seen_paths);
    scan_builtin_system_apps(&mut entries, &mut seen_paths);

    // 2. BFS walk of `/home` bounded by depth and entry count
    let mut queue: Vec<(String, usize)> = Vec::new();
    queue.push((String::from("/home"), 0));
    let mut head = 0usize;

    while head < queue.len() && entries.len() < MAX_INDEX_ENTRIES {
        let (dir, depth) = queue[head].clone();
        head += 1;

        let Ok(fd) = syscall::open(dir.as_bytes(), O_RDONLY | O_DIRECTORY) else {
            continue;
        };

        let mut ent = DirEntryEx::EMPTY;
        let mut guard = 0usize;
        while guard < MAX_DIR_READ && entries.len() < MAX_INDEX_ENTRIES {
            guard += 1;
            match syscall::readdir_ex(fd, &mut ent) {
                Ok(true) => {
                    let Ok(name) = core::str::from_utf8(ent.name_bytes()) else {
                        continue;
                    };
                    if should_skip_dir_name(&dir, name) {
                        continue;
                    }
                    let is_dir = ent.is_dir != 0;
                    let full = join_path(&dir, name);

                    // Avoid flooding results with hundreds of internal files inside Track A app payloads
                    let inside_apps = full.starts_with("/home/apps/");
                    let max_d = if inside_apps { 3 } else { MAX_SCAN_DEPTH };

                    if seen_paths.insert(full.clone()) {
                        entries.push(IndexedEntry::from_file(
                            full.clone(),
                            String::from(name),
                            dir.clone(),
                            ent.size,
                            is_dir,
                        ));
                    }

                    if is_dir && depth + 1 < max_d {
                        queue.push((full, depth + 1));
                    }
                }
                Ok(false) | Err(_) => break,
            }
        }
        let _ = syscall::close(fd);
    }

    // Ensure at least QuickFind & starter entries are present even in a minimal sandbox
    if entries.len() < 3 {
        for sample in fallback_sample_entries() {
            if seen_paths.insert(sample.path.clone()) {
                entries.push(sample);
            }
        }
    }

    let elapsed_ms = syscall::clock_ns().saturating_sub(t0) / 1_000_000;
    (entries, elapsed_ms)
}

/// Load a safe, bounded preview for the currently selected item.
pub fn load_preview(entry: &IndexedEntry, all_entries: &[IndexedEntry]) -> PreviewContent {
    if entry.kind == EntryKind::App {
        let manifest_path = join_path(&entry.dir, ".manifest");
        let caps_hint = read_file_text(&manifest_path, 2048)
            .map(|t| parse_app_manifest(&t).caps)
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| String::from("standard"));
        return PreviewContent::App {
            app_id: entry.app_id.clone(),
            version: entry.version.clone(),
            summary: entry.summary.clone(),
            exec_path: entry.entry_exec.clone(),
            caps_hint,
        };
    }

    if entry.is_dir {
        let mut children = Vec::new();
        let mut total_children = 0usize;

        if let Ok(fd) = syscall::open(entry.path.as_bytes(), O_RDONLY | O_DIRECTORY) {
            let mut ent = DirEntryEx::EMPTY;
            let mut guard = 0usize;
            while guard < 128 {
                guard += 1;
                match syscall::readdir_ex(fd, &mut ent) {
                    Ok(true) => {
                        let Ok(name) = core::str::from_utf8(ent.name_bytes()) else {
                            continue;
                        };
                        if name.is_empty() || name == "." || name == ".." {
                            continue;
                        }
                        total_children += 1;
                        if children.len() < 9 {
                            if ent.is_dir != 0 {
                                children.push(format!("[DIR] {name}"));
                            } else {
                                children.push(format!("{name}  ({})", format_size(ent.size)));
                            }
                        }
                    }
                    Ok(false) | Err(_) => break,
                }
            }
            let _ = syscall::close(fd);
        } else {
            // Fallback to index children if directory open is restricted
            for item in all_entries {
                if item.dir == entry.path {
                    total_children += 1;
                    if children.len() < 9 {
                        if item.is_dir {
                            children.push(format!("[DIR] {}", item.name));
                        } else {
                            children.push(format!("{}  ({})", item.name, format_size(item.size)));
                        }
                    }
                }
            }
        }

        return PreviewContent::Directory {
            child_count: total_children,
            children,
        };
    }

    // Regular file preview (bounded 4 KiB read, fallback to embedded starter bytes if virtual)
    if let Some(bytes) = read_file_bytes(&entry.path, PREVIEW_READ_LIMIT) {
        return format_bytes_preview(&bytes, entry.size, 9, 30);
    }
    if let Some(bytes) = starter_file_bytes(&entry.path) {
        return format_bytes_preview(bytes, bytes.len() as u64, 9, 30);
    }
    PreviewContent::Text {
        encoding: "N/A",
        lines: alloc::vec![
            String::from("(File content not readable)"),
            format!("Path: {}", entry.path),
        ],
        total_lines: 0,
        truncated: false,
    }
}
