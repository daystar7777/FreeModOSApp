//! Directory scanner, hierarchical disk usage tree, extension statistics, and formatting.
//! Pure `no_std + alloc` integer arithmetic (compiles on host tests and bare-metal FreeModOS).

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use gui_core::Color;

pub const MAX_SCAN_DEPTH: u8 = 6;
pub const MAX_SCAN_ENTRIES: usize = 1024;

/// Minimum threshold below which a live `/home` scan is enriched with a sample workspace
/// subtree while preserving all real `/home` files and directories.
pub const TINY_HOME_MIN_FILES: u32 = 12;
pub const TINY_HOME_MIN_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanSource {
    /// Pure live FreeModOS `/home` scan.
    LiveHome,
    /// Real `/home` entries merged with a sample workspace because `/home` had very few files.
    LivePlusSample,
    /// Deterministic sample dataset (used in host unit tests or if `/home` is unavailable).
    Sample,
}

impl ScanSource {
    pub const fn badge(self) -> &'static str {
        match self {
            ScanSource::LiveHome => "Live /home",
            ScanSource::LivePlusSample => "Live /home + Sample",
            ScanSource::Sample => "Sample Workspace",
        }
    }
}

/// A single node (directory or file) in the arena-allocated disk tree.
#[derive(Debug, Clone)]
pub struct FsNode {
    pub parent: Option<usize>,
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub own_size: u64,
    pub total_size: u64,
    pub file_count: u32,
    pub dir_count: u32,
    pub depth: u8,
    pub ext: String,
    pub children: Vec<usize>,
    pub is_real: bool,
}

/// Extension distribution summary row for a chosen subtree root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtStat {
    pub ext: String,
    pub description: &'static str,
    pub file_count: u32,
    pub total_size: u64,
    pub permille: u32, // 0..=1000 (tenths of a percent)
    pub color: Color,
}

/// Input record for constructing a `DiskTree` programmatically or in tests.
#[cfg(test)]
#[derive(Debug, Clone)]
pub struct RawEntry {
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub is_real: bool,
}

/// Arena-allocated hierarchical disk usage tree.
#[derive(Debug, Clone)]
pub struct DiskTree {
    pub nodes: Vec<FsNode>,
    pub source: ScanSource,
    pub real_files: u32,
    pub real_dirs: u32,
    pub real_bytes: u64,
    pub truncated: bool,
}

impl DiskTree {
    pub fn empty(root_path: &str, source: ScanSource) -> Self {
        let root_name = root_path
            .rsplit('/')
            .find(|s| !s.is_empty())
            .unwrap_or("/");
        let root = FsNode {
            parent: None,
            name: String::from(root_name),
            path: String::from(root_path),
            is_dir: true,
            own_size: 0,
            total_size: 0,
            file_count: 0,
            dir_count: 0,
            depth: 0,
            ext: String::new(),
            children: Vec::new(),
            is_real: source != ScanSource::Sample,
        };
        Self {
            nodes: vec![root],
            source,
            real_files: 0,
            real_dirs: 0,
            real_bytes: 0,
            truncated: false,
        }
    }

    #[inline]
    pub fn get(&self, id: usize) -> Option<&FsNode> {
        self.nodes.get(id)
    }

    #[inline]
    pub fn root(&self) -> &FsNode {
        &self.nodes[0]
    }

    /// Add a direct child to `parent_id`, returning its new `NodeId` or `None` if limit reached.
    pub fn add_child(
        &mut self,
        parent_id: usize,
        name: &str,
        is_dir: bool,
        size: u64,
        is_real: bool,
    ) -> Option<usize> {
        if self.nodes.len() >= MAX_SCAN_ENTRIES + 128 {
            return None;
        }
        let (parent_path, parent_depth) = {
            let p = self.nodes.get(parent_id)?;
            if !p.is_dir {
                return None;
            }
            (p.path.clone(), p.depth)
        };
        if name.is_empty() || name == "." || name == ".." {
            return None;
        }
        // Avoid duplicate direct child names under the same parent.
        if let Some(&existing) = self.nodes[parent_id]
            .children
            .iter()
            .find(|&&cid| self.nodes[cid].name == name)
        {
            return Some(existing);
        }
        let path = if parent_path == "/" {
            format!("/{}", name)
        } else {
            format!("{}/{}", parent_path, name)
        };
        let ext = if is_dir {
            String::new()
        } else {
            extract_ext(name)
        };
        let id = self.nodes.len();
        self.nodes.push(FsNode {
            parent: Some(parent_id),
            name: String::from(name),
            path,
            is_dir,
            own_size: if is_dir { 0 } else { size },
            total_size: if is_dir { 0 } else { size },
            file_count: if is_dir { 0 } else { 1 },
            dir_count: 0,
            depth: parent_depth.saturating_add(1),
            ext,
            children: Vec::new(),
            is_real,
        });
        self.nodes[parent_id].children.push(id);
        Some(id)
    }

    /// Insert a path relative to `/home` (creating intermediate directories as needed).
    pub fn insert_relative_path(&mut self, rel_path: &str, is_dir: bool, size: u64, is_real: bool) {
        let trimmed = rel_path.trim_matches('/');
        if trimmed.is_empty() {
            return;
        }
        let parts: Vec<&str> = trimmed.split('/').filter(|s| !s.is_empty()).collect();
        if parts.is_empty() {
            return;
        }
        let mut cur = 0usize;
        for (idx, part) in parts.iter().enumerate() {
            let last = idx + 1 == parts.len();
            let entry_is_dir = if last { is_dir } else { true };
            let entry_size = if last && !is_dir { size } else { 0 };
            if let Some(next) = self.find_child_by_name(cur, part) {
                cur = next;
            } else if let Some(next) = self.add_child(cur, part, entry_is_dir, entry_size, is_real)
            {
                cur = next;
            } else {
                return;
            }
        }
    }

    pub fn find_child_by_name(&self, parent_id: usize, name: &str) -> Option<usize> {
        let parent = self.nodes.get(parent_id)?;
        parent
            .children
            .iter()
            .copied()
            .find(|&cid| self.nodes.get(cid).map(|n| n.name.as_str()) == Some(name))
    }

    /// Build a tree from flat path entries under `/home`.
    #[cfg(test)]
    pub fn from_entries(entries: &[RawEntry], source: ScanSource) -> Self {
        let mut tree = Self::empty("/home", source);
        for e in entries {
            let rel = e
                .path
                .strip_prefix("/home/")
                .or_else(|| e.path.strip_prefix("/home"))
                .unwrap_or(e.path.as_str());
            tree.insert_relative_path(rel, e.is_dir, e.size, e.is_real);
        }
        tree.finalize();
        tree
    }

    /// Recompute hierarchical totals, file/dir counts, real stats, and sort all children
    /// descending by `total_size` (then ascending by `name`).
    pub fn finalize(&mut self) {
        // Compute bottom-up using reverse BFS order (no stack recursion limit issues).
        let mut order = Vec::with_capacity(self.nodes.len());
        let mut stack = vec![0usize];
        while let Some(id) = stack.pop() {
            order.push(id);
            if let Some(node) = self.nodes.get(id) {
                for &cid in &node.children {
                    stack.push(cid);
                }
            }
        }

        for &id in order.iter().rev() {
            let is_dir = self.nodes[id].is_dir;
            if is_dir {
                let mut sum_bytes: u64 = 0;
                let mut files: u32 = 0;
                let mut dirs: u32 = 0;
                let children = self.nodes[id].children.clone();
                for &cid in &children {
                    let child = &self.nodes[cid];
                    sum_bytes = sum_bytes.saturating_add(child.total_size);
                    files = files.saturating_add(child.file_count);
                    if child.is_dir {
                        dirs = dirs.saturating_add(1).saturating_add(child.dir_count);
                    }
                }
                self.nodes[id].total_size = sum_bytes;
                self.nodes[id].file_count = files;
                self.nodes[id].dir_count = dirs;

                // Sort children by total_size desc, dirs before 0-byte files, then name asc.
                let mut sorted = children;
                sorted.sort_by(|&a, &b| {
                    let na = &self.nodes[a];
                    let nb = &self.nodes[b];
                    nb.total_size
                        .cmp(&na.total_size)
                        .then_with(|| nb.is_dir.cmp(&na.is_dir))
                        .then_with(|| na.name.cmp(&nb.name))
                });
                self.nodes[id].children = sorted;
            } else {
                self.nodes[id].total_size = self.nodes[id].own_size;
                self.nodes[id].file_count = 1;
                self.nodes[id].dir_count = 0;
            }
        }

        // Tally live/real entries (excluding root node 0).
        let mut real_files = 0u32;
        let mut real_dirs = 0u32;
        let mut real_bytes = 0u64;
        for n in self.nodes.iter().skip(1) {
            if n.is_real {
                if n.is_dir {
                    real_dirs = real_dirs.saturating_add(1);
                } else {
                    real_files = real_files.saturating_add(1);
                    real_bytes = real_bytes.saturating_add(n.own_size);
                }
            }
        }
        self.real_files = real_files;
        self.real_dirs = real_dirs;
        self.real_bytes = real_bytes;
    }

    /// Check whether `node_id` is `ancestor_id` or inside its subtree.
    pub fn is_descendant_of(&self, node_id: usize, ancestor_id: usize) -> bool {
        let mut cur = Some(node_id);
        let mut hops = 0usize;
        while let Some(id) = cur {
            if id == ancestor_id {
                return true;
            }
            if hops > 64 {
                break;
            }
            hops += 1;
            cur = self.nodes.get(id).and_then(|n| n.parent);
        }
        false
    }

    /// Compute extension distribution statistics for all files under `root_id`.
    pub fn compute_ext_stats(&self, root_id: usize) -> Vec<ExtStat> {
        let Some(root) = self.nodes.get(root_id) else {
            return Vec::new();
        };
        let total_bytes = root.total_size;
        let mut buckets: Vec<(String, u32, u64)> = Vec::new();
        let mut stack = vec![root_id];

        while let Some(id) = stack.pop() {
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            if node.is_dir {
                for &cid in &node.children {
                    stack.push(cid);
                }
            } else {
                let ext = node.ext.as_str();
                if let Some(entry) = buckets.iter_mut().find(|(e, _, _)| e == ext) {
                    entry.1 = entry.1.saturating_add(1);
                    entry.2 = entry.2.saturating_add(node.own_size);
                } else {
                    buckets.push((String::from(ext), 1, node.own_size));
                }
            }
        }

        buckets.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| b.1.cmp(&a.1)).then_with(|| a.0.cmp(&b.0)));

        buckets
            .into_iter()
            .map(|(ext, file_count, size)| {
                let permille = ratio_permille(size, total_bytes);
                let color = ext_color(&ext);
                let description = ext_description(&ext);
                ExtStat {
                    ext,
                    description,
                    file_count,
                    total_size: size,
                    permille,
                    color,
                }
            })
            .collect()
    }

    /// Collect the largest individual files under `root_id`, sorted descending by size.
    pub fn compute_largest_files(&self, root_id: usize, limit: usize) -> Vec<usize> {
        if self.nodes.get(root_id).is_none() {
            return Vec::new();
        }
        let mut files: Vec<usize> = Vec::new();
        let mut stack = vec![root_id];
        while let Some(id) = stack.pop() {
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            if node.is_dir {
                for &cid in &node.children {
                    stack.push(cid);
                }
            } else {
                files.push(id);
            }
        }
        files.sort_by(|&a, &b| {
            let na = &self.nodes[a];
            let nb = &self.nodes[b];
            nb.own_size
                .cmp(&na.own_size)
                .then_with(|| na.path.cmp(&nb.path))
        });
        if files.len() > limit {
            files.truncate(limit);
        }
        files
    }

    /// If a live scan has too few entries/bytes (e.g. fresh QEMU image), merge realistic sample
    /// directories without overwriting any existing real entries.
    pub fn merge_sample_if_tiny(&mut self) {
        self.finalize();
        if self.real_files >= TINY_HOME_MIN_FILES && self.real_bytes >= TINY_HOME_MIN_BYTES {
            self.source = ScanSource::LiveHome;
            return;
        }
        let had_real = self.nodes.len() > 1;
        for &(rel, size) in SAMPLE_FILES {
            self.insert_relative_path(rel, false, size, false);
        }
        self.source = if had_real {
            ScanSource::LivePlusSample
        } else {
            ScanSource::Sample
        };
        self.finalize();
    }
}

/// Extract normalized lowercase file extension (e.g. `".elf"`, `".json"`, or `"(no ext)"`).
pub fn extract_ext(name: &str) -> String {
    let trimmed = name.trim();
    // Ignore leading dot for dotfiles without a secondary extension (e.g. ".bashrc").
    let search_start = if trimmed.starts_with('.') { 1 } else { 0 };
    if let Some(rel_dot) = trimmed[search_start..].rfind('.') {
        let dot_pos = search_start + rel_dot;
        let raw_ext = &trimmed[dot_pos..];
        if raw_ext.len() > 1 && raw_ext.len() <= 12 {
            let mut out = String::with_capacity(raw_ext.len());
            for ch in raw_ext.chars() {
                out.push(ch.to_ascii_lowercase());
            }
            return out;
        }
    }
    String::from("(no ext)")
}

/// Distinct vibrant palette per file extension (100% deterministic, zero float).
pub fn ext_color(ext: &str) -> Color {
    match ext {
        ".elf" => Color::rgb(20, 184, 166),   // Teal
        ".fmp" => Color::rgb(59, 130, 246),   // Electric Blue
        ".png" | ".bmp" | ".jpg" | ".jpeg" | ".ppm" | ".webp" => Color::rgb(244, 63, 94), // Rose
        ".rs" | ".c" | ".h" | ".cpp" | ".py" => Color::rgb(245, 158, 11), // Amber Orange
        ".json" | ".toml" | ".yaml" | ".yml" | ".xml" => Color::rgb(168, 85, 247), // Violet
        ".txt" | ".md" | ".csv" | ".tsv" => Color::rgb(34, 197, 94), // Emerald Green
        ".log" | ".bak" | ".tmp" => Color::rgb(234, 179, 8), // Golden Yellow
        ".bin" | ".dat" | ".pak" | ".img" | ".iso" => Color::rgb(99, 102, 241), // Indigo
        ".wav" | ".mp3" | ".ogg" | ".flac" => Color::rgb(236, 72, 153), // Magenta Pink
        ".fnt" | ".ttf" | ".otf" => Color::rgb(14, 165, 233), // Sky Cyan
        ".exe" | ".dll" | ".so" | ".wasm" => Color::rgb(239, 68, 68), // Crimson Red
        ".zip" | ".tar" | ".gz" | ".zst" | ".7z" => Color::rgb(249, 115, 22), // Vivid Orange
        ".html" | ".css" | ".js" | ".svg" => Color::rgb(132, 204, 22), // Lime Green
        "(no ext)" => Color::rgb(100, 116, 139), // Cool Slate
        other => {
            // Deterministic vibrant fallback palette via FNV-1a hash.
            const FALLBACK: [Color; 10] = [
                Color::rgb(45, 212, 191),
                Color::rgb(96, 165, 250),
                Color::rgb(251, 113, 133),
                Color::rgb(251, 191, 36),
                Color::rgb(192, 132, 252),
                Color::rgb(74, 222, 128),
                Color::rgb(56, 189, 248),
                Color::rgb(244, 114, 182),
                Color::rgb(129, 140, 248),
                Color::rgb(163, 230, 53),
            ];
            let mut h: u32 = 0x811c_9dc5;
            for &b in other.as_bytes() {
                h ^= b as u32;
                h = h.wrapping_mul(0x0100_0193);
            }
            FALLBACK[(h as usize) % FALLBACK.len()]
        }
    }
}

pub fn ext_description(ext: &str) -> &'static str {
    match ext {
        ".elf" => "Native Executable",
        ".fmp" => "FreeModOS Package",
        ".png" | ".bmp" | ".jpg" | ".jpeg" | ".ppm" | ".webp" => "Bitmap / Image",
        ".rs" | ".c" | ".h" | ".cpp" | ".py" => "Source Code",
        ".json" | ".toml" | ".yaml" | ".yml" | ".xml" => "Config / Structured Data",
        ".txt" | ".md" | ".csv" | ".tsv" => "Text / Document",
        ".log" | ".bak" | ".tmp" => "Diagnostic Log / Temp",
        ".bin" | ".dat" | ".pak" | ".img" | ".iso" => "Binary Asset / Image",
        ".wav" | ".mp3" | ".ogg" | ".flac" => "Audio Media",
        ".fnt" | ".ttf" | ".otf" => "Font Resource",
        ".exe" | ".dll" | ".so" | ".wasm" => "Binary Library / PE",
        ".zip" | ".tar" | ".gz" | ".zst" | ".7z" => "Compressed Archive",
        ".html" | ".css" | ".js" | ".svg" => "Web / Vector Asset",
        "(no ext)" => "Unextended File",
        _ => "Other File Type",
    }
}

/// Pure integer ratio in permille (tenths of a percent, `0..=1000`).
#[inline]
pub fn ratio_permille(part: u64, total: u64) -> u32 {
    if total == 0 || part == 0 {
        return 0;
    }
    let scaled = ((part as u128) * 1000 + (total as u128) / 2) / (total as u128);
    if scaled > 1000 {
        1000
    } else {
        scaled as u32
    }
}

/// Pure integer byte size formatting (`B`, `KiB`, `MiB`, `GiB`).
pub fn format_bytes(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * 1024;
    const GIB: u64 = 1024 * 1024 * 1024;

    if bytes < KIB {
        format!("{} B", bytes)
    } else if bytes < MIB {
        let tenths = (bytes * 10 + KIB / 2) / KIB;
        format!("{}.{} KiB", tenths / 10, tenths % 10)
    } else if bytes < GIB {
        let tenths = (bytes * 10 + MIB / 2) / MIB;
        format!("{}.{} MiB", tenths / 10, tenths % 10)
    } else {
        let hundredths = ((bytes as u128) * 100 + (GIB as u128) / 2) / (GIB as u128);
        format!("{}.{:02} GiB", hundredths / 100, hundredths % 100)
    }
}

/// Pure integer percentage formatting (`"34.2%"`, `"<0.1%"`, `"100.0%"`).
pub fn format_pct(part: u64, total: u64) -> String {
    if total == 0 || part == 0 {
        return String::from("0.0%");
    }
    let pm = ratio_permille(part, total);
    if pm == 0 {
        String::from("<0.1%")
    } else {
        format!("{}.{}%", pm / 10, pm % 10)
    }
}

/// Format integer permille (`0..=1000`) directly.
pub fn format_permille(pm: u32, non_zero: bool) -> String {
    if pm == 0 && non_zero {
        String::from("<0.1%")
    } else {
        format!("{}.{}%", pm / 10, pm % 10)
    }
}

/// Rich, realistic FreeModOS `/home` sample workspace used for host tests and
/// merged cleanly when a live `/home` partition is nearly empty.
pub const SAMPLE_FILES: &[(&str, u64)] = &[
    // Installed FreeModOS apps & packages
    ("apps/treemap/bin/treemap.elf", 428_544),
    ("apps/treemap/manifest.json", 4_280),
    ("apps/treemap/icon.png", 18_432),
    ("apps/diskbench/bin/diskbench.elf", 516_096),
    ("apps/diskbench/manifest.json", 3_920),
    ("apps/picview/bin/picview.elf", 642_048),
    ("apps/picview/shaders.bin", 294_912),
    ("apps/scicalc/bin/scicalc.elf", 398_336),
    ("apps/jsonstudio/bin/jsonstudio.elf", 548_864),
    ("apps/hexforge/bin/hexforge.elf", 471_040),
    ("apps/paint/bin/paint.elf", 589_824),
    ("apps/packages/browser_core.fmp", 4_820_992),
    ("apps/packages/office_suite.fmp", 3_412_480),
    ("apps/packages/media_codecs.fmp", 2_146_304),
    ("apps/packages/dev_toolchain.fmp", 2_981_888),
    ("apps/packages/themes_pack.fmp", 1_126_400),
    // Media & graphics assets
    ("media/wallpapers/aurora_4k.png", 3_245_056),
    ("media/wallpapers/deep_ocean.png", 2_614_272),
    ("media/wallpapers/alpine_dusk.png", 1_942_528),
    ("media/screenshots/desktop_demo.png", 864_256),
    ("media/screenshots/treemap_preview.png", 612_352),
    ("media/audio/startup_chime.wav", 1_843_200),
    ("media/audio/ambient_loop.ogg", 2_384_896),
    ("media/audio/ui_clicks.wav", 312_320),
    ("media/fonts/inter_regular.ttf", 782_336),
    ("media/fonts/jetbrains_mono.ttf", 645_120),
    ("media/fonts/cjk_subset.fnt", 1_458_176),
    // Projects & source code
    ("projects/freemodos/kernel/mm.rs", 286_720),
    ("projects/freemodos/kernel/sched.rs", 241_664),
    ("projects/freemodos/compsrv/renderer.rs", 368_640),
    ("projects/freemodos/uitk/widgets.rs", 196_608),
    ("projects/freemodos/Cargo.toml", 14_336),
    ("projects/freemodos/build_cache.bin", 2_768_896),
    ("projects/analytics/telemetry_2026.json", 1_524_736),
    ("projects/analytics/schema_v4.json", 184_320),
    ("projects/analytics/report_q4.csv", 742_400),
    ("projects/webdemo/index.html", 48_128),
    ("projects/webdemo/app.js", 215_040),
    ("projects/webdemo/styles.css", 92_160),
    ("projects/webdemo/logo.svg", 64_512),
    // Documents & notes
    ("docs/architecture_spec.md", 384_000),
    ("docs/user_manual.txt", 512_000),
    ("docs/release_notes_v1.md", 148_480),
    ("docs/api_reference.json", 628_736),
    ("docs/backups/config_2026_12.zip", 1_982_464),
    ("docs/backups/workspace_snap.tar", 2_457_600),
    // System & diagnostic logs
    ("logs/compsrv_session.log", 1_310_720),
    ("logs/kernel_boot.log", 425_984),
    ("logs/netstack_trace.log", 892_928),
    ("logs/appstore_install.log", 268_288),
    ("logs/crash_archive.tmp", 540_672),
    // AppData settings
    (".appdata/settings.json", 32_768),
    (".appdata/bookmarks.json", 18_944),
    (".appdata/diskbench/history.tsv", 24_576),
];

/// Build the rich deterministic sample tree (used for host unit tests and fallback).
#[cfg(not(target_os = "none"))]
pub fn build_sample_tree() -> DiskTree {
    let mut tree = DiskTree::empty("/home", ScanSource::Sample);
    for &(rel, size) in SAMPLE_FILES {
        tree.insert_relative_path(rel, false, size, false);
    }
    tree.finalize();
    tree
}

/// Scan `/home` on bare-metal FreeModOS using `userlib::syscall::readdir_ex` and `fstat`,
/// bounded by `MAX_SCAN_DEPTH` (6) and `MAX_SCAN_ENTRIES` (1024), never panicking on errors.
/// Merges rich sample workspace data if `/home` has very few files so the UI always displays
/// meaningful live + visual disk analytics.
#[cfg(target_os = "none")]
pub fn scan_home() -> DiskTree {
    use userlib::syscall;

    let mut tree = DiskTree::empty("/home", ScanSource::LiveHome);
    let mut total_scanned: usize = 0;

    // Iterative DFS stack: (node_id, path, depth)
    let mut dir_stack: Vec<(usize, String, u8)> = vec![(0, String::from("/home"), 0)];

    while let Some((dir_id, dir_path, depth)) = dir_stack.pop() {
        if total_scanned >= MAX_SCAN_ENTRIES {
            tree.truncated = true;
            break;
        }
        let Ok(fd) = syscall::open(dir_path.as_bytes(), abi::O_RDONLY | abi::O_DIRECTORY) else {
            continue;
        };

        let mut pending_subdirs: Vec<(usize, String, u8)> = Vec::new();
        loop {
            if total_scanned >= MAX_SCAN_ENTRIES {
                tree.truncated = true;
                break;
            }
            let mut ent = abi::DirEntryEx::EMPTY;
            match syscall::readdir_ex(fd, &mut ent) {
                Ok(true) => {
                    let raw_name = ent.name_bytes();
                    if raw_name.is_empty() {
                        continue;
                    }
                    let Ok(name) = core::str::from_utf8(raw_name) else {
                        continue;
                    };
                    if name == "." || name == ".." || name.contains('/') {
                        continue;
                    }
                    let is_dir = ent.is_dir != 0;
                    let child_path = if dir_path == "/" {
                        format!("/{}", name)
                    } else {
                        format!("{}/{}", dir_path, name)
                    };

                    let file_size = if is_dir {
                        0
                    } else if ent.size > 0 {
                        ent.size
                    } else {
                        stat_file_size(&child_path)
                    };

                    if let Some(child_id) = tree.add_child(dir_id, name, is_dir, file_size, true) {
                        total_scanned = total_scanned.saturating_add(1);
                        if is_dir && depth < MAX_SCAN_DEPTH {
                            pending_subdirs.push((child_id, child_path, depth.saturating_add(1)));
                        }
                    }
                }
                Ok(false) => break,
                Err(_) => break,
            }
        }
        let _ = syscall::close(fd);

        // Push in reverse so earlier entries pop first.
        for sub in pending_subdirs.into_iter().rev() {
            dir_stack.push(sub);
        }
    }

    tree.merge_sample_if_tiny();
    tree
}

#[cfg(target_os = "none")]
fn stat_file_size(path: &str) -> u64 {
    use userlib::syscall;
    let Ok(fd) = syscall::open(path.as_bytes(), abi::O_RDONLY) else {
        return 0;
    };
    let mut st = abi::FileStat::EMPTY;
    let sz = if syscall::fstat(fd, &mut st).is_ok() {
        st.size
    } else {
        0
    };
    let _ = syscall::close(fd);
    sz
}

#[cfg(not(target_os = "none"))]
pub fn scan_home() -> DiskTree {
    build_sample_tree()
}
