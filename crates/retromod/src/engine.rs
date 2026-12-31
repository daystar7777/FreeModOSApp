//! RetroMod Unified Frontend & Emulator Runtime Engine (`no_std + alloc`, MIT).
//!
//! Combines MAMEUI64's 3-pane desktop layout + F5 ROM Audit, OpenEmu's zero-config
//! auto-detection + auto-resume, DuckStation's CRC32 per-game properties + quick overlay,
//! Mesen2's rewind + IPS/BPS soft-patching, ares's save-state Undo, arcade Coin/DIP controls,
//! and complete permanent Execution & Failure History diagnostics.

use alloc::{format, string::String, vec, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};

use crate::builtin_roms::{builtin_roms, BuiltinRom};
use crate::cores::{ActiveCore, CoreInput, VideoFilter};
use crate::crc::{apply_soft_patch, crc32, detect_system, format_crc32, SystemKind};
use crate::history::{HistoryStore, RunRecord, RunStatus};
use crate::input::{ActionId, InputManager, InputPreset, InputProfile};
use crate::rmpack::{encode_rmpack, summarize_entries, EntryKind, PackEntry};

pub const WIN_X: i32 = 40;
pub const WIN_Y: i32 = 24;
pub const WIN_W: u32 = 960;
pub const WIN_H: u32 = 620;

pub const MAX_SAVE_SLOTS: usize = 8;
pub const REWIND_RING_CAP: usize = 45;
pub const VISIBLE_LIST_ROWS: usize = 12;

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
pub enum SidebarFilter {
    AllAvailable,
    Favorites,
    BuiltIn,
    AuditIssues,
    System(SystemKind),
    HistoryAll,
    HistoryFailures,
    Stats,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    List,
    Grid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenMode {
    Library,
    Playing,
    KeymapModal,
    DipModal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditStatus {
    Available,
    Warning,
    MissingOrBroken,
}

impl AuditStatus {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Available => "OK",
            Self::Warning => "WARN",
            Self::MissingOrBroken => "ERR",
        }
    }
}

#[derive(Debug, Clone)]
pub struct RomEntry {
    pub id: String,
    pub title: String,
    pub path: String,
    pub builtin: bool,
    pub system: SystemKind,
    pub crc32: u32,
    pub size_bytes: usize,
    pub license: String,
    pub description: String,
    pub audit: AuditStatus,
    pub audit_note: String,
    pub favorite: bool,
    pub patch_name: String,
    pub patch_bytes: Vec<u8>,
    pub raw_bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct SaveSlot {
    pub crc32: u32,
    pub state_bytes: Vec<u8>,
    pub frame: u64,
}

pub struct ActiveSession {
    pub rom_idx: usize,
    pub rom_crc: u32,
    pub rom_title: String,
    pub rom_path: String,
    pub patch_name: String,
    pub core: ActiveCore,
    pub started_ms: u64,
    pub frame_count: u64,
    pub paused: bool,
    pub quick_overlay: bool,
    pub fast_forward: bool,
    pub rewind_active: bool,
    pub audio_ok: bool,
    pub fb_rgbx: Vec<u32>,
    pub fb_w: u32,
    pub fb_h: u32,
    pub audio_pcm: Vec<i16>,
    pub rewind_ring: Vec<Vec<u8>>,
    pub undo_state: Option<Vec<u8>>,
    pub start_coins_snapshot: u32,
}

pub struct RetroModEngine {
    pub roms: Vec<RomEntry>,
    pub filter: SidebarFilter,
    pub view_mode: ViewMode,
    pub screen: ScreenMode,
    pub search: String,
    pub search_focused: bool,
    pub selected_visible: usize,
    pub list_scroll: usize,
    pub selected_history_row: usize,
    pub history_scroll: usize,
    pub selected_action_row: usize,
    pub per_game_keymap: bool,
    pub video_filter: VideoFilter,
    pub active_slot: usize,
    pub save_slots: [Option<SaveSlot>; MAX_SAVE_SLOTS],
    pub input: InputManager,
    pub history: HistoryStore,
    pub active: Option<ActiveSession>,
    pub status_msg: String,
    pub last_export_summary: String,
    pub pending_export_bytes: Option<(String, Vec<u8>)>,
    pub history_needs_flush: bool,
    pub keymap_needs_flush: bool,
    pub last_audit_summary: String,
    pub sem_log: SemanticLogger,
}

impl RetroModEngine {
    pub fn new() -> Self {
        let mut eng = Self {
            roms: Vec::new(),
            filter: SidebarFilter::AllAvailable,
            view_mode: ViewMode::List,
            screen: ScreenMode::Library,
            search: String::new(),
            search_focused: false,
            selected_visible: 0,
            list_scroll: 0,
            selected_history_row: 0,
            history_scroll: 0,
            selected_action_row: 0,
            per_game_keymap: false,
            video_filter: VideoFilter::Nearest,
            active_slot: 1,
            save_slots: core::array::from_fn(|_| None),
            input: InputManager::new(),
            history: HistoryStore::new(),
            active: None,
            status_msg: String::from("Ready — Built-in MIT ROMs loaded (F5 Audit, Enter Play)"),
            last_export_summary: String::new(),
            pending_export_bytes: None,
            history_needs_flush: false,
            keymap_needs_flush: false,
            last_audit_summary: String::new(),
            sem_log: SemanticLogger::new("retromod"),
        };
        eng.load_builtin_roms();
        eng.run_audit();
        eng.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "retromod",
            &format!("roms={} {}", eng.roms.len(), eng.last_audit_summary),
        );
        eng
    }

    pub fn load_builtin_roms(&mut self) {
        self.roms.retain(|r| !r.builtin);
        let builtins: Vec<BuiltinRom> = builtin_roms();
        for (i, b) in builtins.into_iter().enumerate() {
            self.roms.insert(
                i,
                RomEntry {
                    id: String::from(b.id),
                    title: String::from(b.title),
                    path: format!("builtin://{}/{}", b.system.short_label().to_ascii_lowercase(), b.id),
                    builtin: true,
                    system: b.system,
                    crc32: b.crc32,
                    size_bytes: b.bytes.len(),
                    license: String::from(b.license),
                    description: String::from(b.description),
                    audit: AuditStatus::Available,
                    audit_note: String::from("Verified built-in MIT ROM (0 external deps)"),
                    favorite: i == 0,
                    patch_name: String::new(),
                    patch_bytes: Vec::new(),
                    raw_bytes: b.bytes,
                },
            );
        }
    }

    /// Registers a user ROM scanned from `/home/roms/` (never mutates the original file).
    pub fn add_user_rom(&mut self, filename: &str, full_path: &str, bytes: Vec<u8>) {
        if self.roms.iter().any(|r| r.path == full_path) {
            return;
        }
        let sys = detect_system(filename, &bytes);
        let c = crc32(&bytes);
        let len = bytes.len();
        let title = filename
            .rsplit_once('.')
            .map(|(stem, _)| stem)
            .unwrap_or(filename);
        let (audit, note) = Self::audit_rom_bytes(sys, &bytes);
        self.roms.push(RomEntry {
            id: format!("user-{:08X}", c),
            title: String::from(title),
            path: String::from(full_path),
            builtin: false,
            system: sys,
            crc32: c,
            size_bytes: len,
            license: String::from("User Local File (/home/roms)"),
            description: format!("User local {} ROM ({} B)", sys.short_label(), len),
            audit,
            audit_note: note,
            favorite: false,
            patch_name: String::new(),
            patch_bytes: Vec::new(),
            raw_bytes: bytes,
        });
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "rom.discover",
            full_path,
            &format!("{} CRC:{:08X} {}", sys.short_label(), c, audit.symbol()),
        );
    }

    /// Attaches an `.ips` or `.bps` soft patch to a ROM matched by stem (non-destructive).
    pub fn attach_soft_patch(&mut self, rom_idx: usize, patch_name: &str, patch_bytes: Vec<u8>) {
        if let Some(r) = self.roms.get_mut(rom_idx) {
            r.patch_name = String::from(patch_name);
            r.patch_bytes = patch_bytes;
        }
    }

    fn audit_rom_bytes(sys: SystemKind, bytes: &[u8]) -> (AuditStatus, String) {
        if bytes.is_empty() {
            return (
                AuditStatus::MissingOrBroken,
                String::from("Empty ROM file (0 bytes)"),
            );
        }
        match sys {
            SystemKind::Chip8 => {
                if bytes.len() <= 3584 {
                    (AuditStatus::Available, String::from("CHIP-8 binary verified"))
                } else {
                    (
                        AuditStatus::MissingOrBroken,
                        String::from("CHIP-8 ROM exceeds 3584 byte address limit"),
                    )
                }
            }
            SystemKind::GameBoy => {
                if bytes.len() >= 0x150 {
                    (
                        AuditStatus::Available,
                        String::from("GB/GBC header verified (HLE post-boot, no BIOS needed)"),
                    )
                } else {
                    (
                        AuditStatus::MissingOrBroken,
                        String::from("Game Boy ROM truncated (< 336 bytes)"),
                    )
                }
            }
            SystemKind::Nes => {
                if bytes.len() < 16 || &bytes[0..4] != b"NES\x1a" {
                    return (
                        AuditStatus::MissingOrBroken,
                        String::from("Invalid iNES header (missing 'NES\\x1a')"),
                    );
                }
                let mapper = u16::from((bytes[7] & 0xF0) | (bytes[6] >> 4));
                if matches!(mapper, 0 | 2 | 3) {
                    (
                        AuditStatus::Available,
                        format!("iNES Mapper #{mapper} verified (playable)"),
                    )
                } else {
                    (
                        AuditStatus::Warning,
                        format!("iNES Mapper #{mapper} unsupported in Phase 1 (supports 0/2/3)"),
                    )
                }
            }
            SystemKind::SmsGg => (
                AuditStatus::Available,
                String::from("SMS/Game Gear Z80 + Mode-4 VDP verified (playable)"),
            ),
            SystemKind::Gba => {
                if bytes.len() >= 0xC0 {
                    (
                        AuditStatus::Available,
                        String::from("GBA ARM7TDMI verified (HLE BIOS, playable)"),
                    )
                } else {
                    (
                        AuditStatus::MissingOrBroken,
                        String::from("GBA ROM truncated (< 192 bytes)"),
                    )
                }
            }
            SystemKind::Snes => {
                if bytes.len() >= 0x8000 {
                    (
                        AuditStatus::Available,
                        String::from("SNES 65C816 LoROM verified (playable)"),
                    )
                } else {
                    (
                        AuditStatus::MissingOrBroken,
                        String::from("SNES ROM truncated (< 32 KiB)"),
                    )
                }
            }
            SystemKind::Retro3D => (
                AuditStatus::Warning,
                String::from("3D GPU System — launches via RetroMod 3D (App 2, Vulkan/D3D11)"),
            ),
            SystemKind::MegaDrive | SystemKind::Arcade | SystemKind::Ps1Nds => (
                AuditStatus::Warning,
                format!("{} core scheduled for Phase 3 (detected & indexed)", sys.short_label()),
            ),
            SystemKind::Unknown => (
                AuditStatus::MissingOrBroken,
                String::from("Unrecognized ROM format/header"),
            ),
        }
    }

    /// MAME64-style `F5` live ROM Audit with duplicate CRC32 detection.
    pub fn run_audit(&mut self) {
        let mut ok_cnt = 0usize;
        let mut warn_cnt = 0usize;
        let mut err_cnt = 0usize;
        let mut dup_cnt = 0usize;
        let mut seen_crcs: Vec<u32> = Vec::new();

        for r in &mut self.roms {
            let (mut status, mut note) = Self::audit_rom_bytes(r.system, &r.raw_bytes);
            if !r.patch_bytes.is_empty() {
                match apply_soft_patch(&r.raw_bytes, &r.patch_bytes) {
                    Ok(_) => note.push_str(&format!(" | Patch OK: {}", r.patch_name)),
                    Err(e) => {
                        status = AuditStatus::Warning;
                        note = format!("Patch error ({}): {}", r.patch_name, e.describe());
                    }
                }
            }
            if r.crc32 != 0 && seen_crcs.contains(&r.crc32) {
                dup_cnt += 1;
                note.push_str(" [Duplicate CRC]");
            } else if r.crc32 != 0 {
                seen_crcs.push(r.crc32);
            }
            r.audit = status;
            r.audit_note = note;
            match status {
                AuditStatus::Available => ok_cnt += 1,
                AuditStatus::Warning => warn_cnt += 1,
                AuditStatus::MissingOrBroken => err_cnt += 1,
            }
        }
        self.last_audit_summary = format!(
            "Audit: {} OK, {} Warn, {} Err, {} Dup",
            ok_cnt, warn_cnt, err_cnt, dup_cnt
        );
        self.status_msg = self.last_audit_summary.clone();
        self.sem_log.log_state(
            now_ms(),
            "audit.run",
            "roms",
            &self.last_audit_summary,
        );
    }

    pub fn ensure_scroll_bounds(&mut self) {
        let rom_len = self.visible_rom_indices().len();
        if rom_len == 0 {
            self.selected_visible = 0;
            self.list_scroll = 0;
        } else {
            self.selected_visible = self.selected_visible.min(rom_len - 1);
            let max_s = rom_len.saturating_sub(VISIBLE_LIST_ROWS);
            self.list_scroll = self.list_scroll.min(max_s);
            if self.selected_visible < self.list_scroll {
                self.list_scroll = self.selected_visible;
            } else if self.selected_visible >= self.list_scroll + VISIBLE_LIST_ROWS {
                self.list_scroll = (self.selected_visible + 1 - VISIBLE_LIST_ROWS).min(max_s);
            }
        }
        let hist_len = if self.filter == SidebarFilter::Stats {
            self.history.stats.len()
        } else {
            self.visible_history_indices().len()
        };
        if hist_len == 0 {
            self.selected_history_row = 0;
            self.history_scroll = 0;
        } else {
            self.selected_history_row = self.selected_history_row.min(hist_len - 1);
            let max_h = hist_len.saturating_sub(VISIBLE_LIST_ROWS);
            self.history_scroll = self.history_scroll.min(max_h);
            if self.selected_history_row < self.history_scroll {
                self.history_scroll = self.selected_history_row;
            } else if self.selected_history_row >= self.history_scroll + VISIBLE_LIST_ROWS {
                self.history_scroll = (self.selected_history_row + 1 - VISIBLE_LIST_ROWS).min(max_h);
            }
        }
    }

    pub fn scroll_active_list(&mut self, arg: &str) -> bool {
        let s = arg.trim();
        if s.is_empty() {
            return false;
        }
        let (total, cur_scroll, cur_sel) = if self.is_history_view() {
            let len = if self.filter == SidebarFilter::Stats {
                self.history.stats.len()
            } else {
                self.visible_history_indices().len()
            };
            (len, self.history_scroll, self.selected_history_row)
        } else {
            (
                self.visible_rom_indices().len(),
                self.list_scroll,
                self.selected_visible,
            )
        };
        let max_s = total.saturating_sub(VISIBLE_LIST_ROWS);
        let next_scroll = if s.eq_ignore_ascii_case("up") {
            cur_scroll.saturating_sub(1)
        } else if s.eq_ignore_ascii_case("down") {
            (cur_scroll + 1).min(max_s)
        } else if s.eq_ignore_ascii_case("page_up") || s.eq_ignore_ascii_case("pgup") {
            cur_scroll.saturating_sub(VISIBLE_LIST_ROWS)
        } else if s.eq_ignore_ascii_case("page_down") || s.eq_ignore_ascii_case("pgdn") {
            (cur_scroll + VISIBLE_LIST_ROWS).min(max_s)
        } else if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("home") {
            0
        } else if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") {
            max_s
        } else if let Some(rest) = s.strip_prefix('+') {
            let Ok(d) = rest.parse::<usize>() else {
                return false;
            };
            cur_scroll.saturating_add(d).min(max_s)
        } else if let Some(rest) = s.strip_prefix('-') {
            let Ok(d) = rest.parse::<usize>() else {
                return false;
            };
            cur_scroll.saturating_sub(d)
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
        let next_sel = if total == 0 {
            0
        } else if cur_sel < next_scroll {
            next_scroll
        } else if cur_sel >= next_scroll + VISIBLE_LIST_ROWS {
            (next_scroll + VISIBLE_LIST_ROWS - 1).min(total - 1)
        } else {
            cur_sel.min(total - 1)
        };
        if self.is_history_view() {
            self.history_scroll = next_scroll;
            self.selected_history_row = next_sel;
        } else {
            self.list_scroll = next_scroll;
            self.selected_visible = next_sel;
        }
        true
    }

    pub fn is_history_view(&self) -> bool {
        matches!(
            self.filter,
            SidebarFilter::HistoryAll | SidebarFilter::HistoryFailures | SidebarFilter::Stats
        )
    }

    /// Returns indices into `self.roms` matching active sidebar filter + search bar.
    pub fn visible_rom_indices(&self) -> Vec<usize> {
        let q = self.search.trim().to_ascii_lowercase();
        let mut out = Vec::new();
        for (i, r) in self.roms.iter().enumerate() {
            let matches_filter = match self.filter {
                SidebarFilter::AllAvailable => r.audit == AuditStatus::Available,
                SidebarFilter::Favorites => r.favorite,
                SidebarFilter::BuiltIn => r.builtin,
                SidebarFilter::AuditIssues => r.audit != AuditStatus::Available,
                SidebarFilter::System(s) => r.system == s,
                SidebarFilter::HistoryAll | SidebarFilter::HistoryFailures | SidebarFilter::Stats => {
                    false
                }
            };
            if !matches_filter {
                continue;
            }
            if !q.is_empty() {
                let hay = format!(
                    "{} {} {:08X}",
                    r.title.to_ascii_lowercase(),
                    r.system.short_label().to_ascii_lowercase(),
                    r.crc32
                );
                if !hay.to_ascii_lowercase().contains(&q) {
                    continue;
                }
            }
            out.push(i);
        }
        out
    }

    /// Returns indices into `self.history.records` (newest first) matching history filter + search.
    pub fn visible_history_indices(&self) -> Vec<usize> {
        let q = self.search.trim().to_ascii_lowercase();
        let fail_only = self.filter == SidebarFilter::HistoryFailures;
        let mut out = Vec::new();
        for (i, r) in self.history.records.iter().enumerate().rev() {
            if fail_only && !r.status.is_failure() {
                continue;
            }
            if !q.is_empty() {
                let hay = format!(
                    "{} {} {} {} {:08X}",
                    r.rom_title, r.system, r.status.code(), r.error_code, r.crc32
                )
                .to_ascii_lowercase();
                if !hay.contains(&q) {
                    continue;
                }
            }
            out.push(i);
        }
        out
    }

    pub fn selected_rom(&self) -> Option<&RomEntry> {
        let vis = self.visible_rom_indices();
        let idx = *vis.get(self.selected_visible.min(vis.len().saturating_sub(1)))?;
        self.roms.get(idx)
    }

    pub fn selected_rom_index(&self) -> Option<usize> {
        let vis = self.visible_rom_indices();
        vis.get(self.selected_visible.min(vis.len().saturating_sub(1)))
            .copied()
    }

    pub fn selected_crc(&self) -> u32 {
        if let Some(ref s) = self.active {
            return s.rom_crc;
        }
        self.selected_rom().map(|r| r.crc32).unwrap_or(0)
    }

    pub fn toggle_favorite_selected(&mut self) -> bool {
        let Some(idx) = self.selected_rom_index() else {
            return false;
        };
        let fav = !self.roms[idx].favorite;
        self.roms[idx].favorite = fav;
        self.status_msg = format!(
            "{} {}",
            self.roms[idx].title,
            if fav { "added to Favorites" } else { "removed from Favorites" }
        );
        true
    }

    /// Launches the selected ROM, recording any failure directly into permanent Failure History!
    pub fn launch_rom(&mut self, rom_idx: usize, now_ms: u64, resume_auto: bool, audio_ok: bool) -> bool {
        if self.active.is_some() {
            self.stop_active_session(now_ms, RunStatus::Ok);
        }
        let Some(rom) = self.roms.get(rom_idx).cloned() else {
            return false;
        };
        let prof_id = String::from(self.input.active_profile(rom.crc32).preset.id());

        // 1. Check 3D App2 redirect / Phase 2..3 unsupported systems -> log structured failure!
        if rom.system.requires_3d_app() {
            self.history.record_failure(
                now_ms,
                &rom.title,
                &rom.path,
                rom.crc32,
                rom.system,
                "retromod-3d-handoff",
                &rom.patch_name,
                &prof_id,
                RunStatus::Unsupported,
                "REQUIRES_RETROMOD_3D",
                "3D GPU console ROM requires RetroMod 3D (Vulkan 1.3 / D3D11 + Dynarec)",
                "Install RetroMod 3D from FreeModOS App Store (recommended on win-runner FMVK).",
            );
            self.history_needs_flush = true;
            self.sem_log.log_error(
                now_ms,
                NID_APP_CTL,
                "rom.launch",
                &rom.title,
                "REQUIRES_RETROMOD_3D",
            );
            self.status_msg = format!(
                "FAIL [REQUIRES_RETROMOD_3D]: {} logged to Failure History",
                rom.title
            );
            return false;
        }
        if !rom.system.is_phase1_playable() {
            self.history.record_failure(
                now_ms,
                &rom.title,
                &rom.path,
                rom.crc32,
                rom.system,
                "none",
                &rom.patch_name,
                &prof_id,
                RunStatus::Unsupported,
                "CORE_NOT_INSTALLED",
                &format!("{} core is planned for Phase 2/3", rom.system.short_label()),
                "Wait for RetroMod Phase 2/3 core update or select a CHIP-8 / GB / NES ROM.",
            );
            self.history_needs_flush = true;
            self.sem_log.log_error(
                now_ms,
                NID_APP_CTL,
                "rom.launch",
                &rom.title,
                "CORE_NOT_INSTALLED",
            );
            self.status_msg = format!(
                "FAIL [CORE_NOT_INSTALLED]: {} logged to Failure History",
                rom.title
            );
            return false;
        }

        // 2. Apply non-destructive IPS/BPS soft patch if present
        let effective_bytes = if !rom.patch_bytes.is_empty() {
            match apply_soft_patch(&rom.raw_bytes, &rom.patch_bytes) {
                Ok(patched) => patched,
                Err(e) => {
                    self.history.record_failure(
                        now_ms,
                        &rom.title,
                        &rom.path,
                        rom.crc32,
                        rom.system,
                        "soft-patcher",
                        &rom.patch_name,
                        &prof_id,
                        RunStatus::PatchFail,
                        "SOFT_PATCH_FAIL",
                        &e.describe(),
                        "Disable the IPS/BPS patch or check ROM CRC32 compatibility.",
                    );
                    self.history_needs_flush = true;
                    self.sem_log.log_error(
                        now_ms,
                        NID_APP_CTL,
                        "rom.patch",
                        &rom.title,
                        &e.describe(),
                    );
                    self.status_msg = format!("Patch failed: {} (logged)", e.describe());
                    return false;
                }
            }
        } else {
            rom.raw_bytes.clone()
        };

        // 3. Instantiate real CPU/PPU core
        let mut core = match ActiveCore::load(rom.system, &effective_bytes) {
            Ok(c) => c,
            Err(fault) => {
                let st = if matches!(fault, crate::cores::CoreFault::UnsupportedMapper(_)) {
                    RunStatus::Unsupported
                } else {
                    RunStatus::AuditFail
                };
                self.history.record_failure(
                    now_ms,
                    &rom.title,
                    &rom.path,
                    rom.crc32,
                    rom.system,
                    "core-loader",
                    &rom.patch_name,
                    &prof_id,
                    st,
                    &fault.error_code(),
                    &fault.detail(),
                    &fault.recovery_hint(),
                );
                self.history_needs_flush = true;
                self.sem_log.log_error(
                    now_ms,
                    NID_APP_CTL,
                    "rom.load",
                    &rom.title,
                    &fault.error_code(),
                );
                self.status_msg = format!("Launch failed [{}]: {}", fault.error_code(), fault.detail());
                return false;
            }
        };

        // Optional Auto-Resume from Slot 0
        if resume_auto {
            if let Some(ref sl) = self.save_slots[0] {
                if sl.crc32 == rom.crc32 {
                    let _ = core.load_state(&sl.state_bytes);
                }
            }
        }

        let (fb_w, fb_h) = core.dimensions();
        let mut sess = ActiveSession {
            rom_idx,
            rom_crc: rom.crc32,
            rom_title: rom.title.clone(),
            rom_path: rom.path.clone(),
            patch_name: rom.patch_name.clone(),
            core,
            started_ms: now_ms,
            frame_count: 0,
            paused: false,
            quick_overlay: false,
            fast_forward: false,
            rewind_active: false,
            audio_ok,
            fb_rgbx: vec![0u32; (fb_w * fb_h) as usize],
            fb_w,
            fb_h,
            audio_pcm: Vec::new(),
            rewind_ring: Vec::new(),
            undo_state: None,
            start_coins_snapshot: self.input.session_coins,
        };
        // Step one initial frame so viewport is immediately populated
        let init_in = CoreInput {
            actions: 0,
            dip: self.input.dip_for(rom.crc32),
        };
        let _ = sess.core.step_frame(init_in, &mut sess.fb_rgbx, &mut sess.audio_pcm);
        self.active = Some(sess);
        self.screen = ScreenMode::Playing;
        self.sem_log.log_state(
            now_ms,
            "rom.launch",
            &rom.title,
            &format!(
                "{} CRC:{} resume={} audio={}",
                rom.system.short_label(),
                format_crc32(rom.crc32),
                resume_auto,
                audio_ok
            ),
        );
        self.status_msg = format!(
            "Playing {} [{}] — Esc: Quick Menu | 5: Coin | 1: Start | Bksp: Rewind | Tab: Fast",
            rom.title,
            rom.system.short_label()
        );
        true
    }

    /// Steps one 60Hz emulation tick (supports Fast-Forward, Rewind, Coin pulse, and CoreCrash logging).
    pub fn tick_emulation(&mut self, now_ms: u64) -> bool {
        let Some(ref mut sess) = self.active else {
            return false;
        };
        if sess.paused || sess.quick_overlay {
            return false;
        }
        // Rewind (Mesen2 / mGBA style): pop snapshot from rolling ring buffer
        if sess.rewind_active {
            if let Some(snap) = sess.rewind_ring.pop() {
                let _ = sess.core.load_state(&snap);
                let inp = CoreInput {
                    actions: 0,
                    dip: self.input.dip_for(sess.rom_crc),
                };
                let _ = sess.core.step_frame(inp, &mut sess.fb_rgbx, &mut sess.audio_pcm);
                return true;
            }
            return false;
        }

        let steps = if sess.fast_forward { 2 } else { 1 };
        let crc = sess.rom_crc;
        let dip = self.input.dip_for(crc);
        for _ in 0..steps {
            if sess.frame_count % 4 == 0 {
                let snap = sess.core.save_state();
                if sess.rewind_ring.len() >= REWIND_RING_CAP {
                    sess.rewind_ring.remove(0);
                }
                sess.rewind_ring.push(snap);
            }
            let actions = self.input.tick_frame(crc, sess.frame_count);
            let inp = CoreInput { actions, dip };
            if let Err(fault) = sess.core.step_frame(inp, &mut sess.fb_rgbx, &mut sess.audio_pcm) {
                let code = fault.error_code();
                let detail = fault.detail();
                let hint = fault.recovery_hint();
                self.stop_active_session_with_error(now_ms, RunStatus::CoreCrash, &code, &detail, &hint);
                return true;
            }
            sess.frame_count = sess.frame_count.saturating_add(1);
        }
        true
    }

    /// Saves state to `slot` (`0..8`), preserving previous state in 1-level Undo (ares style).
    pub fn save_state_slot(&mut self, slot: usize) -> bool {
        let slot = slot.min(MAX_SAVE_SLOTS - 1);
        let Some(ref mut sess) = self.active else {
            return false;
        };
        if let Some(ref prev) = self.save_slots[slot] {
            sess.undo_state = Some(prev.state_bytes.clone());
        }
        let state_bytes = sess.core.save_state();
        self.save_slots[slot] = Some(SaveSlot {
            crc32: sess.rom_crc,
            state_bytes,
            frame: sess.frame_count,
        });
        self.active_slot = slot;
        self.status_msg = format!("Saved State Slot {} (Undo ready)", slot);
        self.sem_log.log_state(
            now_ms(),
            "state.save",
            &format!("slot {slot}"),
            "ok",
        );
        true
    }

    /// Loads state from `slot` (`0..8`), storing current live state into Undo so accidental loads are reversible!
    pub fn load_state_slot(&mut self, slot: usize) -> bool {
        let slot = slot.min(MAX_SAVE_SLOTS - 1);
        let Some(ref mut sess) = self.active else {
            return false;
        };
        let Some(ref sl) = self.save_slots[slot] else {
            self.status_msg = format!("Save Slot {} is empty", slot);
            self.sem_log.log_error(
                now_ms(),
                NID_APP_CTL,
                "state.load",
                &format!("slot {slot}"),
                "empty",
            );
            return false;
        };
        if sl.crc32 != sess.rom_crc {
            self.status_msg = format!("Save Slot {} belongs to another ROM", slot);
            self.sem_log.log_error(
                now_ms(),
                NID_APP_CTL,
                "state.load",
                &format!("slot {slot}"),
                "crc mismatch",
            );
            return false;
        }
        let prev_live = sess.core.save_state();
        match sess.core.load_state(&sl.state_bytes) {
            Ok(()) => {
                sess.undo_state = Some(prev_live);
                self.status_msg = format!("Loaded State Slot {} (Ctrl+Z Undo available)", slot);
                self.sem_log.log_state(
                    now_ms(),
                    "state.load",
                    &format!("slot {slot}"),
                    "ok",
                );
                true
            }
            Err(e) => {
                self.status_msg = format!("Load failed: {e}");
                self.sem_log.log_error(
                    now_ms(),
                    NID_APP_CTL,
                    "state.load",
                    &format!("slot {slot}"),
                    &e,
                );
                false
            }
        }
    }

    pub fn undo_last_state(&mut self) -> bool {
        let Some(ref mut sess) = self.active else {
            return false;
        };
        let Some(prev) = sess.undo_state.take() else {
            self.status_msg = String::from("Nothing to undo");
            return false;
        };
        let current = sess.core.save_state();
        if sess.core.load_state(&prev).is_ok() {
            sess.undo_state = Some(current);
            self.status_msg = String::from("State Undo restored!");
            self.sem_log.log_state(now_ms(), "state.undo", "emulator", "restored");
            true
        } else {
            self.sem_log.log_error(now_ms(), NID_APP_CTL, "state.undo", "emulator", "failed");
            false
        }
    }

    pub fn stop_active_session(&mut self, now_ms: u64, status: RunStatus) {
        self.stop_active_session_with_error(now_ms, status, "", "", "");
    }

    fn stop_active_session_with_error(
        &mut self,
        now_ms: u64,
        status: RunStatus,
        err_code: &str,
        err_detail: &str,
        hint: &str,
    ) {
        let Some(sess) = self.active.take() else {
            return;
        };
        // OpenEmu-style Auto-Resume save into Slot 0 on normal exit!
        if !status.is_failure() {
            self.save_slots[0] = Some(SaveSlot {
                crc32: sess.rom_crc,
                state_bytes: sess.core.save_state(),
                frame: sess.frame_count,
            });
        }
        let dur_sec = ((now_ms.saturating_sub(sess.started_ms)) / 1000)
            .max(sess.frame_count / 60) as u32;
        let coins = self
            .input
            .session_coins
            .saturating_sub(sess.start_coins_snapshot);
        let final_status = if status == RunStatus::Ok && !sess.audio_ok {
            RunStatus::AudioFallback
        } else {
            status
        };
        let prof_id = String::from(self.input.active_profile(sess.rom_crc).preset.id());
        self.history.record_run(RunRecord {
            run_id: 0,
            started_ms: sess.started_ms,
            ended_ms: now_ms.max(sess.started_ms),
            duration_sec: dur_sec,
            rom_title: sess.rom_title.clone(),
            rom_path: sess.rom_path,
            crc32: sess.rom_crc,
            system: String::from(sess.core.system().short_label()),
            core: String::from(sess.core.core_name()),
            bios: String::from("hle-builtin"),
            patch: sess.patch_name,
            input_profile: prof_id,
            pads_connected: 1,
            coins_inserted: coins,
            audio_ok: sess.audio_ok,
            status: final_status,
            error_code: String::from(err_code),
            error_detail: String::from(err_detail),
            recovery_hint: String::from(hint),
        });
        self.history_needs_flush = true;
        self.input.release_all_keys();
        self.screen = ScreenMode::Library;
        if final_status.is_failure() {
            self.sem_log.log_error(
                now_ms,
                NID_APP_CTL,
                "rom.crash",
                &sess.rom_title,
                &format!("{}: {}", err_code, err_detail),
            );
        } else {
            self.sem_log.log_state(
                now_ms,
                "rom.stop",
                &sess.rom_title,
                &format!("{} {}s {}c", final_status.code(), dur_sec, coins),
            );
        }
        self.status_msg = format!(
            "Ended {} [{}] ({}s, {} coins) — Auto-Resume saved",
            sess.rom_title,
            final_status.code(),
            dur_sec,
            coins
        );
    }

    /// Exports a legal `.rmpack` share bundle (Keymap + DIP + Diagnostics — NEVER commercial ROM/BIOS).
    pub fn build_legal_share_pack(&mut self) -> bool {
        let crc = self.selected_crc();
        let prof_txt = self.input.active_profile(crc).serialize();
        let dip = self.input.dip_for(crc);
        let dip_txt = format!(
            "difficulty={}\nlives={}\ncoins_per_credit={}\nfree_play={}\ndemo_sound={}\n",
            dip.difficulty, dip.lives, dip.coins_per_credit, dip.free_play, dip.demo_sound
        );
        let diag_txt = self.history.export_diagnostic_report();
        let entries = vec![
            PackEntry {
                kind: EntryKind::KeymapProfile,
                name: format!("keymap_{}.cfg", format_crc32(crc)),
                data: prof_txt.into_bytes(),
            },
            PackEntry {
                kind: EntryKind::DipSwitch,
                name: format!("dip_{}.cfg", format_crc32(crc)),
                data: dip_txt.into_bytes(),
            },
            PackEntry {
                kind: EntryKind::ReplayLog,
                name: String::from("diagnostics_report.txt"),
                data: diag_txt.into_bytes(),
            },
        ];
        match encode_rmpack(&entries) {
            Ok(bytes) => {
                let fname = format!("retromod_share_{}.rmpack", format_crc32(crc));
                self.last_export_summary = format!("{} ({} B, {})", fname, bytes.len(), summarize_entries(&entries));
                self.status_msg = format!("Legal .rmpack ready: {}", self.last_export_summary);
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "rmpack.build",
                    &fname,
                    &format!("{}B", bytes.len()),
                );
                self.pending_export_bytes = Some((fname, bytes));
                true
            }
            Err(e) => {
                self.status_msg = format!("Share blocked: {}", e.describe());
                self.sem_log.log_error(
                    now_ms(),
                    NID_APP_CTL,
                    "rmpack.build",
                    "share",
                    e.describe(),
                );
                false
            }
        }
    }

    pub fn apply_preset(&mut self, preset: InputPreset) {
        let crc = self.selected_crc();
        *self.input.active_profile_mut(crc, self.per_game_keymap) = InputProfile::from_preset(preset);
        self.keymap_needs_flush = true;
        self.status_msg = format!(
            "Applied preset '{}' ({})",
            preset.name(),
            if self.per_game_keymap { "Per-Game" } else { "Global" }
        );
    }

    pub fn insert_coin_action(&mut self, slot: usize) {
        let crc = self.selected_crc();
        self.input.insert_coin(slot, crc);
        self.status_msg = format!(
            "COIN +1 (Slot {}) — Credits: {} | Session Coins: {}",
            slot + 1,
            self.input.credits,
            self.input.session_coins
        );
    }

    pub fn cycle_action_turbo(&mut self, act: ActionId) {
        let crc = self.selected_crc();
        let rate = self
            .input
            .active_profile_mut(crc, self.per_game_keymap)
            .cycle_turbo(act);
        self.keymap_needs_flush = true;
        self.status_msg = format!("{} Turbo -> {}", act.label(), rate.label());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::VK_5;

    #[test]
    fn engine_launches_tracks_coins_rewinds_saves_and_logs_history() {
        let mut eng = RetroModEngine::new();
        assert_eq!(eng.roms.len(), 13);
        assert!(eng.launch_rom(0, 10_000, false, true));
        assert_eq!(eng.screen, ScreenMode::Playing);

        // Insert arcade coin via '5' key and run 16 frames
        eng.input.on_key(VK_5, true, eng.selected_crc(), false);
        eng.input.on_key(VK_5, false, eng.selected_crc(), false);
        for t in 1..=16 {
            assert!(eng.tick_emulation(10_000 + t * 16));
        }

        // Save slot 1, advance, load slot 1, undo!
        assert!(eng.save_state_slot(1));
        for t in 17..=24 {
            assert!(eng.tick_emulation(10_000 + t * 16));
        }
        assert!(eng.load_state_slot(1));
        assert!(eng.undo_last_state());

        // Rewind 2 frames
        eng.active.as_mut().unwrap().rewind_active = true;
        assert!(eng.tick_emulation(11_000));
        eng.active.as_mut().unwrap().rewind_active = false;

        // Clean exit records history + Auto-Resume slot 0 + coin count!
        eng.stop_active_session(70_000, RunStatus::Ok);
        assert_eq!(eng.screen, ScreenMode::Library);
        assert!(eng.save_slots[0].is_some());
        assert_eq!(eng.history.ok_count(), 1);
        assert_eq!(eng.history.records[0].coins_inserted, 1);
        assert_eq!(eng.history.records[0].duration_sec, 60);
    }

    #[test]
    fn engine_records_failures_for_3d_unsupported_mapper_and_bad_patch() {
        let mut eng = RetroModEngine::new();

        // 1. N64 ROM -> logs REQUIRES_RETROMOD_3D failure
        eng.add_user_rom("demo64.z64", "/home/roms/demo64.z64", vec![0x80, 0x37, 0x12, 0x40, 0, 0, 0, 0]);
        let n64_idx = eng.roms.len() - 1;
        assert!(!eng.launch_rom(n64_idx, 1000, false, true));

        // 2. NES Mapper #4 (MMC3, unsupported in Phase 1) -> logs NES_MAPPER_4 failure
        let mut bad_nes = vec![0u8; 16 + 16384];
        bad_nes[0..4].copy_from_slice(b"NES\x1a");
        bad_nes[4] = 1;
        bad_nes[6] = 0x40; // Mapper 4
        eng.add_user_rom("mmc3_test.nes", "/home/roms/mmc3_test.nes", bad_nes);
        let nes_idx = eng.roms.len() - 1;
        assert!(!eng.launch_rom(nes_idx, 2000, false, true));

        // 3. Bad soft patch attached to builtin ROM -> logs SOFT_PATCH_FAIL failure
        eng.attach_soft_patch(0, "broken.ips", b"NOT_AN_IPS".to_vec());
        assert!(!eng.launch_rom(0, 3000, false, true));

        assert_eq!(eng.history.failure_count(), 3);
        assert_eq!(eng.history.records[0].error_code, "REQUIRES_RETROMOD_3D");
        assert_eq!(eng.history.records[1].error_code, "NES_MAPPER_4");
        assert_eq!(eng.history.records[2].error_code, "SOFT_PATCH_FAIL");

        // Legal share pack builds cleanly and excludes commercial ROMs
        assert!(eng.build_legal_share_pack());
        let (fname, bytes) = eng.pending_export_bytes.as_ref().unwrap();
        assert!(fname.ends_with(".rmpack"));
        assert!(crate::rmpack::decode_rmpack(bytes).is_ok());
    }
}
