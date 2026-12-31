//! Application engine, layout geometry, hit-testing, and FsBackend I/O for BoxStudio Pro.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::Rect;
use studio_io::FsBackend;

/// Cross-target timestamp in milliseconds (pure integer, zero float).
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

use crate::export::{
    export_audit_markdown, export_audit_pdf, export_profile_json, export_qemu_script,
    parse_profile_json,
};
use crate::inspector::{inspect_bytes, make_sample_binary, InspectionReport, SampleKind};
use crate::model::{
    BootMode, DisplayMode, NetworkMode, VmProfile, VmTier, MAX_DISK_MIB, MAX_RAM_MIB, MAX_VCPUS,
    MIN_DISK_MIB, MIN_RAM_MIB, MIN_VCPUS,
};

pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;
pub const WIN_X: i32 = 62;
pub const WIN_Y: i32 = 36;
pub const TITLEBAR_H: i32 = 32;

pub const VISIBLE_PROFILES: usize = 5;
pub const VISIBLE_FILES: usize = 12;
pub const VISIBLE_PREVIEW_LINES: usize = 23;
pub const PREVIEW_WRAP_COLS: usize =
    ((layout::PREVIEW_VIEWPORT.right - layout::PREVIEW_VIEWPORT.left - 52) / 8) as usize;
pub const MAX_INSPECT_READ_BYTES: usize = 65_536;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewLineStyle {
    Comment,
    Heading,
    Flag,
    Normal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrappedPreviewRow {
    pub line_no: Option<usize>,
    pub text: String,
    pub style: PreviewLineStyle,
}

/// Soft-wrap preview text to `max_cols` characters per visual row with hanging continuation rows
/// (continuation rows carry `line_no: None` so logical line numbers stay accurate).
pub fn wrap_preview_lines(text: &str, max_cols: usize) -> Vec<WrappedPreviewRow> {
    let cols = max_cols.max(16);
    let cont_cols = cols.saturating_sub(2).max(8);
    let mut out = Vec::new();

    for (idx, raw) in text.lines().enumerate() {
        let style = if raw.starts_with('#') {
            PreviewLineStyle::Comment
        } else if raw.contains("qemu-system") || raw.starts_with("##") {
            PreviewLineStyle::Heading
        } else if raw.trim_start().starts_with('-') {
            PreviewLineStyle::Flag
        } else {
            PreviewLineStyle::Normal
        };

        if raw.chars().count() <= cols {
            out.push(WrappedPreviewRow {
                line_no: Some(idx + 1),
                text: String::from(raw),
                style,
            });
            continue;
        }

        let mut rem = raw;
        let mut is_first = true;
        while !rem.is_empty() {
            let budget = if is_first { cols } else { cont_cols };
            let rem_chars = rem.chars().count();
            if rem_chars <= budget {
                let row_text = if is_first {
                    String::from(rem)
                } else {
                    format!("  {rem}")
                };
                out.push(WrappedPreviewRow {
                    line_no: if is_first { Some(idx + 1) } else { None },
                    text: row_text,
                    style,
                });
                break;
            }

            let min_break = budget / 3;
            let mut last_space: Option<usize> = None;
            let mut last_delim_after: Option<usize> = None;
            let mut hard_byte = rem.len();
            for (ci, (bi, ch)) in rem.char_indices().enumerate() {
                if ci == budget {
                    hard_byte = bi;
                    break;
                }
                if ci >= min_break {
                    if ch == ' ' {
                        last_space = Some(bi);
                    } else if matches!(ch, ',' | '/') {
                        last_delim_after = Some(bi + ch.len_utf8());
                    }
                }
            }

            let (piece, next_rem) = if let Some(sp) = last_space {
                (&rem[..sp], rem[sp + 1..].trim_start())
            } else if let Some(da) = last_delim_after {
                (&rem[..da], &rem[da..])
            } else {
                (&rem[..hard_byte], &rem[hard_byte..])
            };

            let row_text = if is_first {
                String::from(piece)
            } else {
                format!("  {piece}")
            };
            out.push(WrappedPreviewRow {
                line_no: if is_first { Some(idx + 1) } else { None },
                text: row_text,
                style,
            });
            rem = next_rem;
            is_first = false;
        }
    }
    out
}

pub const DEFAULT_EXPORT_DIR: &str = "/home/.appdata/boxstudio";
pub const DEFAULT_SCAN_DIR: &str = "/home";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppTab {
    Profiles,
    Inspector,
    Preview,
}

impl AppTab {
    pub const ALL: [Self; 3] = [Self::Profiles, Self::Inspector, Self::Preview];

    pub const fn title(self) -> &'static str {
        match self {
            Self::Profiles => "Profiles & Wizard",
            Self::Inspector => "Image Inspector",
            Self::Preview => "QEMU & Audit",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Profiles => Self::Inspector,
            Self::Inspector => Self::Preview,
            Self::Preview => Self::Profiles,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::Profiles => Self::Preview,
            Self::Inspector => Self::Profiles,
            Self::Preview => Self::Inspector,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewMode {
    QemuScript,
    JsonProfile,
    MarkdownAudit,
}

impl PreviewMode {
    pub const ALL: [Self; 3] = [Self::QemuScript, Self::JsonProfile, Self::MarkdownAudit];

    pub const fn label(self) -> &'static str {
        match self {
            Self::QemuScript => "QEMU Launch .sh",
            Self::JsonProfile => "Profile .box.json",
            Self::MarkdownAudit => "Audit Report .md",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    ProfileName,
    ImagePath,
    SharedFolder,
    ScanDir,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportKind {
    Json,
    QemuSh,
    AuditMd,
    AuditPdf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedFile {
    pub path: String,
    pub display_name: String,
    pub size: u64,
    pub ext_badge: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    Tab(AppTab),
    Export(ExportKind),
    NewProfile,
    CloneProfile,
    DeleteProfile,
    ProfileRow(usize),
    WizardTemplate(VmTier),
    QuickScanHome,
    QuickSample(SampleKind),
    // Profiles tab
    InputName,
    DiskFormatBtn,
    InputImagePath,
    InputSharedFolder,
    VcpuDec,
    VcpuInc,
    VcpuPreset(u32),
    RamDec,
    RamInc,
    RamPreset(u32),
    DiskDec,
    DiskInc,
    DiskPreset(u32),
    TierSelect(VmTier),
    DisplaySelect(DisplayMode),
    NetworkSelect(NetworkMode),
    BootSelect(BootMode),
    ToggleVirtioBlk,
    ToggleShared9p,
    ToggleSerialMcp,
    OpenPreviewBtn,
    // Inspector tab
    InputScanDir,
    RunScanBtn,
    ImportJsonBtn,
    FilesScrollUp,
    FilesScrollDown,
    FileRow(usize),
    // Preview tab
    PreviewModeBtn(PreviewMode),
    CopyPreviewBtn,
    PreviewScrollUp,
    PreviewScrollDown,
}

/// Deterministic layout rectangles for 900x600 window (used identically by renderer, hit-test, and Semantic UI).
pub mod layout {
    use super::*;

    pub const APP_CONTROL_RECT: Rect = Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H);
    pub const HEADER_BAR: Rect = Rect::new(1, TITLEBAR_H, WIN_W - 1, 68);
    pub const SIDEBAR: Rect = Rect::new(1, 68, 238, 572);
    pub const STATUS_BAR: Rect = Rect::new(1, 572, WIN_W - 1, WIN_H - 1);
    pub const PROFILE_LIST_RECT: Rect =
        Rect::from_xywh(10, 122, 218, (VISIBLE_PROFILES as i32) * 44 - 4);
    pub const INSPECT_FILES_LIST: Rect =
        Rect::from_xywh(254, 156, 216, (VISIBLE_FILES as i32) * 33 - 4);

    pub const fn tab_rect(t: AppTab) -> Rect {
        match t {
            AppTab::Profiles => Rect::from_xywh(10, 37, 148, 26),
            AppTab::Inspector => Rect::from_xywh(164, 37, 140, 26),
            AppTab::Preview => Rect::from_xywh(310, 37, 130, 26),
        }
    }

    pub const fn export_rect(k: ExportKind) -> Rect {
        match k {
            ExportKind::Json => Rect::from_xywh(474, 37, 100, 26),
            ExportKind::QemuSh => Rect::from_xywh(580, 37, 100, 26),
            ExportKind::AuditMd => Rect::from_xywh(686, 37, 100, 26),
            ExportKind::AuditPdf => Rect::from_xywh(792, 37, 98, 26),
        }
    }

    pub const BTN_NEW: Rect = Rect::from_xywh(10, 74, 70, 26);
    pub const BTN_CLONE: Rect = Rect::from_xywh(84, 74, 70, 26);
    pub const BTN_DELETE: Rect = Rect::from_xywh(158, 74, 70, 26);

    pub const fn profile_row_rect(vis_idx: usize) -> Rect {
        Rect::from_xywh(10, 122 + (vis_idx as i32) * 44, 218, 40)
    }

    pub const fn wizard_btn_rect(tier: VmTier) -> Rect {
        let idx = match tier {
            VmTier::Console => 0,
            VmTier::Slim => 1,
            VmTier::Full => 2,
            VmTier::Custom => 3,
        };
        Rect::from_xywh(10, 364 + idx * 27, 218, 24)
    }

    pub const BTN_QUICK_SCAN: Rect = Rect::from_xywh(10, 496, 106, 26);
    pub const fn sample_btn_rect(s: SampleKind) -> Rect {
        match s {
            SampleKind::Qcow2 => Rect::from_xywh(120, 496, 52, 26),
            SampleKind::Fat32 => Rect::from_xywh(176, 496, 52, 26),
            SampleKind::GptMbr => Rect::from_xywh(10, 528, 70, 26),
            SampleKind::Elf64 => Rect::from_xywh(84, 528, 70, 26),
            SampleKind::Fmpk => Rect::from_xywh(158, 528, 70, 26),
        }
    }

    // Profiles tab cards
    pub const CARD_IDENTITY: Rect = Rect::new(246, 74, 890, 166);
    pub const INPUT_NAME: Rect = Rect::from_xywh(256, 98, 300, 26);
    pub const BTN_DISK_FORMAT: Rect = Rect::from_xywh(564, 98, 96, 26);
    pub const BADGE_KERNEL: Rect = Rect::from_xywh(668, 98, 212, 26);
    pub const INPUT_IMAGE_PATH: Rect = Rect::from_xywh(256, 132, 300, 26);
    pub const INPUT_SHARED_FOLDER: Rect = Rect::from_xywh(564, 132, 316, 26);

    pub const CARD_RESOURCES: Rect = Rect::new(246, 172, 890, 266);
    pub const BTN_VCPU_DEC: Rect = Rect::from_xywh(256, 200, 34, 26);
    pub const BOX_VCPU_VAL: Rect = Rect::from_xywh(294, 200, 126, 26);
    pub const BTN_VCPU_INC: Rect = Rect::from_xywh(424, 200, 34, 26);
    pub const BTN_VCPU_2: Rect = Rect::from_xywh(256, 232, 64, 24);
    pub const BTN_VCPU_4: Rect = Rect::from_xywh(325, 232, 64, 24);
    pub const BTN_VCPU_8: Rect = Rect::from_xywh(394, 232, 64, 24);

    pub const BTN_RAM_DEC: Rect = Rect::from_xywh(468, 200, 34, 26);
    pub const BOX_RAM_VAL: Rect = Rect::from_xywh(506, 200, 126, 26);
    pub const BTN_RAM_INC: Rect = Rect::from_xywh(636, 200, 34, 26);
    pub const BTN_RAM_256: Rect = Rect::from_xywh(468, 232, 64, 24);
    pub const BTN_RAM_512: Rect = Rect::from_xywh(537, 232, 64, 24);
    pub const BTN_RAM_2048: Rect = Rect::from_xywh(606, 232, 64, 24);

    pub const BTN_DISK_DEC: Rect = Rect::from_xywh(680, 200, 34, 26);
    pub const BOX_DISK_VAL: Rect = Rect::from_xywh(718, 200, 124, 26);
    pub const BTN_DISK_INC: Rect = Rect::from_xywh(846, 200, 34, 26);
    pub const BTN_DISK_40: Rect = Rect::from_xywh(680, 232, 62, 24);
    pub const BTN_DISK_160: Rect = Rect::from_xywh(748, 232, 64, 24);
    pub const BTN_DISK_768: Rect = Rect::from_xywh(818, 232, 62, 24);

    pub const CARD_ARCH: Rect = Rect::new(246, 272, 890, 418);
    pub const fn tier_btn_rect(t: VmTier) -> Rect {
        let idx = match t {
            VmTier::Console => 0,
            VmTier::Slim => 1,
            VmTier::Full => 2,
            VmTier::Custom => 3,
        };
        Rect::from_xywh(334 + idx * 138, 282, 132, 26)
    }

    pub const fn display_btn_rect(d: DisplayMode) -> Rect {
        let idx = match d {
            DisplayMode::Headless => 0,
            DisplayMode::VirtioGpu => 1,
            DisplayMode::Vga => 2,
        };
        Rect::from_xywh(334 + idx * 184, 314, 178, 26)
    }

    pub const fn network_btn_rect(n: NetworkMode) -> Rect {
        let idx = match n {
            NetworkMode::IsolatedNat => 0,
            NetworkMode::UserSlirp => 1,
            NetworkMode::Offline => 2,
        };
        Rect::from_xywh(334 + idx * 184, 346, 178, 26)
    }

    pub const fn boot_btn_rect(b: BootMode) -> Rect {
        match b {
            BootMode::UefiOvmf => Rect::from_xywh(334, 378, 106, 26),
            BootMode::DirectKernel => Rect::from_xywh(446, 378, 112, 26),
        }
    }

    pub const CHK_VIRTIO_BLK: Rect = Rect::from_xywh(566, 378, 100, 26);
    pub const CHK_SHARED_9P: Rect = Rect::from_xywh(672, 378, 100, 26);
    pub const CHK_SERIAL_MCP: Rect = Rect::from_xywh(778, 378, 102, 26);

    pub const CARD_FEASIBILITY: Rect = Rect::new(246, 424, 890, 566);
    pub const BTN_OPEN_PREVIEW: Rect = Rect::from_xywh(742, 534, 138, 24);

    // Inspector tab
    pub const INSPECT_SCAN_BAR: Rect = Rect::new(246, 74, 890, 116);
    pub const INPUT_SCAN_DIR: Rect = Rect::from_xywh(256, 82, 326, 26);
    pub const BTN_RUN_SCAN: Rect = Rect::from_xywh(590, 82, 130, 26);
    pub const BTN_IMPORT_JSON: Rect = Rect::from_xywh(728, 82, 152, 26);

    pub const INSPECT_FILES_PANE: Rect = Rect::new(246, 122, 478, 566);
    pub const BTN_FILES_UP: Rect = Rect::from_xywh(398, 128, 34, 22);
    pub const BTN_FILES_DOWN: Rect = Rect::from_xywh(436, 128, 34, 22);
    pub const fn file_row_rect(vis_idx: usize) -> Rect {
        Rect::from_xywh(254, 156 + (vis_idx as i32) * 33, 216, 29)
    }

    pub const INSPECT_DETAIL_PANE: Rect = Rect::new(486, 122, 890, 566);

    // Preview tab
    pub const PREVIEW_BAR: Rect = Rect::new(246, 74, 890, 112);
    pub const fn preview_mode_rect(m: PreviewMode) -> Rect {
        let idx = match m {
            PreviewMode::QemuScript => 0,
            PreviewMode::JsonProfile => 1,
            PreviewMode::MarkdownAudit => 2,
        };
        Rect::from_xywh(256 + idx * 160, 80, 154, 26)
    }
    pub const BTN_COPY_PREVIEW: Rect = Rect::from_xywh(736, 80, 74, 26);
    pub const BTN_PREV_UP: Rect = Rect::from_xywh(816, 80, 30, 26);
    pub const BTN_PREV_DOWN: Rect = Rect::from_xywh(850, 80, 30, 26);
    pub const PREVIEW_VIEWPORT: Rect = Rect::new(246, 118, 890, 566);
}

fn file_ext_badge(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".qcow2") {
        "QCOW2"
    } else if lower.ends_with(".img") || lower.ends_with(".raw") || lower.ends_with(".vhd") {
        "IMG"
    } else if lower.ends_with(".fmp") {
        "FMPK"
    } else if lower.ends_with(".elf") {
        "ELF"
    } else if lower.ends_with(".box.json") || lower.ends_with(".json") {
        "JSON"
    } else if lower.ends_with(".sh") {
        "SH"
    } else if lower.ends_with(".pdf") {
        "PDF"
    } else if lower.ends_with(".md") {
        "MD"
    } else {
        "BIN"
    }
}

fn file_priority(name: &str) -> u8 {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".qcow2") || lower.ends_with(".img") || lower.ends_with(".fmp") || lower.ends_with(".elf") {
        0
    } else if lower.ends_with(".box.json") || lower.ends_with(".sh") {
        1
    } else {
        2
    }
}

pub struct BoxStudioState {
    pub tab: AppTab,
    pub profiles: Vec<VmProfile>,
    pub selected_profile: usize,
    pub profile_scroll: usize,
    pub scan_dir: String,
    pub scanned_files: Vec<ScannedFile>,
    pub selected_file: Option<usize>,
    pub file_scroll: usize,
    pub inspection: Option<InspectionReport>,
    pub active_sample: Option<SampleKind>,
    pub preview_mode: PreviewMode,
    pub preview_scroll: usize,
    pub focus: FocusField,
    pub export_dir: String,
    pub status_msg: String,
    pub status_err: bool,
    pub next_custom_seq: u32,
    pub sem_log: SemanticLogger,
}

impl BoxStudioState {
    pub fn new() -> Self {
        let profiles = VmProfile::official_presets();
        let sample_bytes = make_sample_binary(SampleKind::Qcow2);
        let init_insp = inspect_bytes(
            SampleKind::Qcow2.sample_path(),
            &sample_bytes,
            sample_bytes.len() as u64,
        );
        let mut sem_log = SemanticLogger::new("boxstudio");
        sem_log.record(
            now_ms(),
            app_semantic::NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "boxstudio",
            &format!("profiles={} tab=profiles", profiles.len()),
        );
        Self {
            tab: AppTab::Profiles,
            profiles,
            selected_profile: 1, // Default: FreeModOS Slim GUI (Default)
            profile_scroll: 0,
            scan_dir: String::from(DEFAULT_SCAN_DIR),
            scanned_files: Vec::new(),
            selected_file: None,
            file_scroll: 0,
            inspection: Some(init_insp),
            active_sample: Some(SampleKind::Qcow2),
            preview_mode: PreviewMode::QemuScript,
            preview_scroll: 0,
            focus: FocusField::None,
            export_dir: String::from(DEFAULT_EXPORT_DIR),
            status_msg: String::from(
                "Ready  •  4 official FreeModOS profiles loaded  •  Exports -> /home/.appdata/boxstudio",
            ),
            status_err: false,
            next_custom_seq: 1,
            sem_log,
        }
    }

    pub fn active_profile(&self) -> &VmProfile {
        let idx = self.selected_profile.min(self.profiles.len().saturating_sub(1));
        &self.profiles[idx]
    }

    pub fn active_profile_mut(&mut self) -> &mut VmProfile {
        let idx = self.selected_profile.min(self.profiles.len().saturating_sub(1));
        &mut self.profiles[idx]
    }

    pub fn set_status(&mut self, msg: String, is_err: bool) {
        self.status_msg = msg;
        self.status_err = is_err;
    }

    pub fn select_profile(&mut self, idx: usize) -> bool {
        if idx >= self.profiles.len() {
            return false;
        }
        self.selected_profile = idx;
        if idx < self.profile_scroll {
            self.profile_scroll = idx;
        } else if idx >= self.profile_scroll + VISIBLE_PROFILES {
            self.profile_scroll = idx + 1 - VISIBLE_PROFILES;
        }
        self.preview_scroll = 0;
        let name = self.profiles[idx].name.clone();
        self.set_status(format!("Selected profile: {name}"), false);
        true
    }

    pub fn create_profile_from_tier(&mut self, tier: VmTier) {
        let mut p = VmProfile::template_for_tier(tier);
        let seq = self.next_custom_seq;
        self.next_custom_seq = self.next_custom_seq.saturating_add(1);
        p.name = format!("{} #{}", tier.label(), seq);
        p.sync_id_from_name();
        p.image_path = format!("/home/images/{}.{}", p.slug(), if p.disk_format == crate::model::DiskFormat::Qcow2 { "qcow2" } else { "img" });
        self.profiles.push(p);
        let idx = self.profiles.len() - 1;
        self.select_profile(idx);
        let nm = self.profiles[idx].name.clone();
        self.set_status(format!("Created guided {} profile: {nm}", tier.label()), false);
    }

    pub fn clone_selected_profile(&mut self) {
        let mut cloned = self.active_profile().clone();
        let seq = self.next_custom_seq;
        self.next_custom_seq = self.next_custom_seq.saturating_add(1);
        cloned.name = format!("{} Copy {}", cloned.name, seq);
        cloned.sync_id_from_name();
        self.profiles.push(cloned);
        let idx = self.profiles.len() - 1;
        self.select_profile(idx);
        let nm = self.profiles[idx].name.clone();
        self.set_status(format!("Cloned profile -> {nm}"), false);
    }

    pub fn delete_selected_profile(&mut self) -> bool {
        if self.profiles.len() <= 1 {
            self.set_status(String::from("Cannot delete the last remaining VM profile"), true);
            self.sem_log.log_error(
                now_ms(),
                crate::semantic::ID_BTN_DELETE_PROFILE,
                "profile.delete",
                "last",
                "cannot delete last remaining VM profile",
            );
            return false;
        }
        let removed = self.profiles.remove(self.selected_profile);
        if self.selected_profile >= self.profiles.len() {
            self.selected_profile = self.profiles.len() - 1;
        }
        if self.profile_scroll > self.selected_profile {
            self.profile_scroll = self.selected_profile;
        }
        self.set_status(format!("Deleted profile: {}", removed.name), false);
        true
    }

    pub fn scroll_profiles(&mut self, delta: i32) {
        let max_scroll = self.profiles.len().saturating_sub(VISIBLE_PROFILES);
        if delta < 0 {
            self.profile_scroll = self.profile_scroll.saturating_sub(delta.unsigned_abs() as usize);
        } else {
            self.profile_scroll = (self.profile_scroll + delta as usize).min(max_scroll);
        }
    }

    pub fn adjust_vcpus(&mut self, delta: i32) {
        let p = self.active_profile_mut();
        let next = (p.vcpus as i32 + delta).clamp(MIN_VCPUS as i32, MAX_VCPUS as i32) as u32;
        p.vcpus = next;
        self.set_status(format!("Set vCPUs = {next}"), false);
    }

    pub fn set_vcpus(&mut self, val: u32) {
        let clamped = val.clamp(MIN_VCPUS, MAX_VCPUS);
        self.active_profile_mut().vcpus = clamped;
        self.set_status(format!("Set vCPUs = {clamped}"), false);
    }

    pub fn adjust_ram(&mut self, delta: i32) {
        let p = self.active_profile_mut();
        let next = (p.ram_mib as i32 + delta).clamp(MIN_RAM_MIB as i32, MAX_RAM_MIB as i32) as u32;
        p.ram_mib = next;
        self.set_status(format!("Set Guest RAM = {next} MiB"), false);
    }

    pub fn set_ram(&mut self, val: u32) {
        let clamped = val.clamp(MIN_RAM_MIB, MAX_RAM_MIB);
        self.active_profile_mut().ram_mib = clamped;
        self.set_status(format!("Set Guest RAM = {clamped} MiB"), false);
    }

    pub fn adjust_disk(&mut self, delta: i32) {
        let p = self.active_profile_mut();
        let next = (p.disk_mib as i32 + delta).clamp(MIN_DISK_MIB as i32, MAX_DISK_MIB as i32) as u32;
        p.disk_mib = next;
        self.set_status(format!("Set Disk Capacity = {next} MiB"), false);
    }

    pub fn set_disk(&mut self, val: u32) {
        let clamped = val.clamp(MIN_DISK_MIB, MAX_DISK_MIB);
        self.active_profile_mut().disk_mib = clamped;
        self.set_status(format!("Set Disk Capacity = {clamped} MiB"), false);
    }

    pub fn set_tier(&mut self, tier: VmTier) {
        let p = self.active_profile_mut();
        p.tier = tier;
        p.kernel_profile = match tier {
            VmTier::Console | VmTier::Slim => String::from("slim-guest"),
            VmTier::Full => String::from("full-baremetal"),
            VmTier::Custom => String::from("custom-sandbox"),
        };
        self.set_status(
            format!(
                "Tier -> {} (min {} MiB RAM / {} MiB disk)",
                tier.label(),
                tier.min_ram_mib(),
                tier.min_disk_mib()
            ),
            false,
        );
    }

    pub fn set_display(&mut self, d: DisplayMode) {
        self.active_profile_mut().display = d;
        self.set_status(format!("Display -> {}", d.label()), false);
    }

    pub fn set_network(&mut self, n: NetworkMode) {
        self.active_profile_mut().network = n;
        self.set_status(format!("Network -> {}", n.label()), false);
    }

    pub fn set_boot_mode(&mut self, b: BootMode) {
        self.active_profile_mut().boot_mode = b;
        self.set_status(format!("Boot mode -> {}", b.label()), false);
    }

    pub fn cycle_disk_format(&mut self) {
        let next = self.active_profile().disk_format.next();
        self.active_profile_mut().disk_format = next;
        self.set_status(format!("Disk format -> {}", next.label()), false);
    }

    pub fn toggle_virtio_blk(&mut self) {
        let v = !self.active_profile().virtio_blk;
        self.active_profile_mut().virtio_blk = v;
        self.set_status(format!("VirtIO-blk -> {}", if v { "ON" } else { "OFF" }), false);
    }

    pub fn toggle_shared_folder(&mut self) {
        let v = !self.active_profile().shared_folder_enabled;
        self.active_profile_mut().shared_folder_enabled = v;
        self.set_status(format!("Shared 9p folder -> {}", if v { "ON" } else { "OFF" }), false);
    }

    pub fn toggle_serial_mcp(&mut self) {
        let v = !self.active_profile().serial_mcp;
        self.active_profile_mut().serial_mcp = v;
        self.set_status(format!("Serial MCP console -> {}", if v { "ON" } else { "OFF" }), false);
    }

    pub fn inspect_sample(&mut self, sample: SampleKind) {
        let raw = make_sample_binary(sample);
        let report = inspect_bytes(sample.sample_path(), &raw, raw.len() as u64);
        let headline = report.headline.clone();
        self.inspection = Some(report);
        self.active_sample = Some(sample);
        self.selected_file = None;
        self.tab = AppTab::Inspector;
        self.set_status(format!("Inspected sample {}  •  {}", sample.label(), headline), false);
    }

    /// Scan `scan_dir` (and common FreeModOS subdirs when scanning `/home`) for disk/ELF/FMPK/config files.
    pub fn scan_directory(&mut self, fs: &dyn FsBackend) -> usize {
        let base = if self.scan_dir.trim().is_empty() {
            String::from(DEFAULT_SCAN_DIR)
        } else {
            String::from(self.scan_dir.trim().trim_end_matches('/'))
        };
        let base_norm = if base.is_empty() { String::from("/") } else { base };

        let mut dirs_to_scan = Vec::new();
        dirs_to_scan.push(base_norm.clone());
        if base_norm == "/home" {
            dirs_to_scan.push(String::from("/home/images"));
            dirs_to_scan.push(String::from("/home/.appdata/boxstudio"));
            dirs_to_scan.push(String::from("/home/apps"));
        }

        let mut found: Vec<ScannedFile> = Vec::new();
        for dir in &dirs_to_scan {
            if let Ok(entries) = fs.list_dir(dir) {
                for ent in entries {
                    if ent.is_dir {
                        continue;
                    }
                    let full = if dir == "/" {
                        format!("/{}", ent.name)
                    } else {
                        format!("{}/{}", dir, ent.name)
                    };
                    if found.iter().any(|f| f.path == full) {
                        continue;
                    }
                    let rel = full
                        .strip_prefix("/home/")
                        .map(String::from)
                        .unwrap_or_else(|| ent.name.clone());
                    found.push(ScannedFile {
                        ext_badge: file_ext_badge(&ent.name),
                        display_name: rel,
                        path: full,
                        size: ent.size,
                    });
                }
            }
        }

        found.sort_by(|a, b| {
            file_priority(&a.path)
                .cmp(&file_priority(&b.path))
                .then_with(|| a.display_name.cmp(&b.display_name))
        });

        let count = found.len();
        self.scanned_files = found;
        self.file_scroll = 0;
        self.selected_file = if count > 0 { Some(0) } else { None };

        if count > 0 {
            let first_path = self.scanned_files[0].path.clone();
            let first_size = self.scanned_files[0].size;
            self.inspect_file_at(fs, &first_path, first_size);
            self.set_status(
                format!("Scanned {} -> {} file(s) found; inspecting {}", base_norm, count, first_path),
                false,
            );
        } else {
            self.set_status(
                format!("Scanned {} -> 0 files found (try Quick Sample buttons!)", base_norm),
                false,
            );
        }
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "dir.scan",
            &base_norm,
            &format!("{count} file(s)"),
        );
        count
    }

    pub fn inspect_file_at(&mut self, fs: &dyn FsBackend, path: &str, known_size: u64) -> bool {
        match fs.read_file(path, MAX_INSPECT_READ_BYTES) {
            Ok(bytes) => {
                let sz = known_size.max(bytes.len() as u64);
                let report = inspect_bytes(path, &bytes, sz);
                let headline = report.headline.clone();
                self.inspection = Some(report);
                self.active_sample = None;
                self.set_status(format!("Inspected {path}  •  {headline}"), false);
                self.sem_log
                    .log_file(now_ms(), LogActor::App, "img.inspect", path, &headline);
                true
            }
            Err(e) => {
                self.set_status(format!("Inspect failed for {path}: {e}"), true);
                self.sem_log.log_error(
                    now_ms(),
                    crate::semantic::ID_PANEL_INSPECT_REPORT,
                    "img.inspect",
                    path,
                    &e,
                );
                false
            }
        }
    }

    pub fn select_scanned_file(&mut self, fs: &dyn FsBackend, idx: usize) -> bool {
        let Some(entry) = self.scanned_files.get(idx) else {
            return false;
        };
        let path = entry.path.clone();
        let sz = entry.size;
        self.selected_file = Some(idx);
        self.inspect_file_at(fs, &path, sz)
    }

    pub fn import_selected_box_json(&mut self, fs: &dyn FsBackend) -> bool {
        let candidate = self
            .selected_file
            .and_then(|i| self.scanned_files.get(i))
            .filter(|f| f.path.ends_with(".box.json") || f.path.ends_with(".json"))
            .map(|f| f.path.clone())
            .or_else(|| {
                self.scanned_files
                    .iter()
                    .find(|f| f.path.ends_with(".box.json"))
                    .map(|f| f.path.clone())
            });
        let Some(path) = candidate else {
            self.set_status(
                String::from("No .box.json file selected — scan /home or export a profile first"),
                true,
            );
            self.sem_log.log_error(
                now_ms(),
                crate::semantic::ID_BTN_IMPORT_JSON,
                "profile.import",
                "none",
                "no .box.json file selected",
            );
            return false;
        };
        match fs.read_file(&path, 32_768) {
            Ok(bytes) => match core::str::from_utf8(&bytes) {
                Ok(text) => match parse_profile_json(text) {
                    Ok(prof) => {
                        let name = prof.name.clone();
                        self.profiles.push(prof);
                        let idx = self.profiles.len() - 1;
                        self.select_profile(idx);
                        self.tab = AppTab::Profiles;
                        self.set_status(format!("Imported profile '{name}' from {path}"), false);
                        self.sem_log.log_file(
                            now_ms(),
                            LogActor::App,
                            "profile.import",
                            &path,
                            &name,
                        );
                        true
                    }
                    Err(e) => {
                        self.set_status(format!("Invalid .box.json ({path}): {e}"), true);
                        self.sem_log.log_error(
                            now_ms(),
                            crate::semantic::ID_BTN_IMPORT_JSON,
                            "profile.import",
                            &path,
                            &e,
                        );
                        false
                    }
                },
                Err(_) => {
                    self.set_status(format!("File {path} is binary, not UTF-8 JSON"), true);
                    self.sem_log.log_error(
                        now_ms(),
                        crate::semantic::ID_BTN_IMPORT_JSON,
                        "profile.import",
                        &path,
                        "not UTF-8 JSON",
                    );
                    false
                }
            },
            Err(e) => {
                self.set_status(format!("Read error ({path}): {e}"), true);
                self.sem_log.log_error(
                    now_ms(),
                    crate::semantic::ID_BTN_IMPORT_JSON,
                    "profile.import",
                    &path,
                    &e,
                );
                false
            }
        }
    }

    pub fn export_artifact(
        &mut self,
        fs: &mut dyn FsBackend,
        kind: ExportKind,
    ) -> Result<String, String> {
        let dir = self.export_dir.trim_end_matches('/');
        let slug = self.active_profile().slug();
        let (path, bytes): (String, Vec<u8>) = match kind {
            ExportKind::Json => (
                format!("{dir}/{slug}.box.json"),
                export_profile_json(self.active_profile()).into_bytes(),
            ),
            ExportKind::QemuSh => (
                format!("{dir}/launch_{slug}.sh"),
                export_qemu_script(self.active_profile()).into_bytes(),
            ),
            ExportKind::AuditMd => (
                format!("{dir}/audit_{slug}.md"),
                export_audit_markdown(self.active_profile(), self.inspection.as_ref()).into_bytes(),
            ),
            ExportKind::AuditPdf => (
                format!("{dir}/audit_{slug}.pdf"),
                export_audit_pdf(self.active_profile(), self.inspection.as_ref()),
            ),
        };
        match fs.write_file(&path, &bytes) {
            Ok(()) => {
                self.set_status(format!("Exported {} ({} B)", path, bytes.len()), false);
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "file.export",
                    &path,
                    &format!("{} B", bytes.len()),
                );
                Ok(path)
            }
            Err(e) => {
                self.set_status(format!("Export failed ({path}): {e}"), true);
                self.sem_log.log_error(
                    now_ms(),
                    app_semantic::NID_APP_CTL,
                    "file.export",
                    &path,
                    &e,
                );
                Err(e)
            }
        }
    }

    pub fn active_preview_text(&self) -> String {
        match self.preview_mode {
            PreviewMode::QemuScript => export_qemu_script(self.active_profile()),
            PreviewMode::JsonProfile => export_profile_json(self.active_profile()),
            PreviewMode::MarkdownAudit => {
                export_audit_markdown(self.active_profile(), self.inspection.as_ref())
            }
        }
    }

    pub fn scroll_preview(&mut self, delta: i32) {
        let total = wrap_preview_lines(&self.active_preview_text(), PREVIEW_WRAP_COLS).len();
        let max_scroll = total.saturating_sub(VISIBLE_PREVIEW_LINES);
        if delta < 0 {
            self.preview_scroll = self.preview_scroll.saturating_sub(delta.unsigned_abs() as usize);
        } else {
            self.preview_scroll = (self.preview_scroll + delta as usize).min(max_scroll);
        }
    }

    pub fn scroll_files(&mut self, delta: i32) {
        let max_scroll = self.scanned_files.len().saturating_sub(VISIBLE_FILES);
        if delta < 0 {
            self.file_scroll = self.file_scroll.saturating_sub(delta.unsigned_abs() as usize);
        } else {
            self.file_scroll = (self.file_scroll + delta as usize).min(max_scroll);
        }
    }

    pub fn edit_focused_push(&mut self, ch: char) -> bool {
        if ch.is_control() {
            return false;
        }
        match self.focus {
            FocusField::ProfileName => {
                let p = self.active_profile_mut();
                if p.name.len() < 48 {
                    p.name.push(ch);
                    p.sync_id_from_name();
                    return true;
                }
                false
            }
            FocusField::ImagePath => {
                let p = self.active_profile_mut();
                if p.image_path.len() < 96 {
                    p.image_path.push(ch);
                    return true;
                }
                false
            }
            FocusField::SharedFolder => {
                let p = self.active_profile_mut();
                if p.shared_folder.len() < 96 {
                    p.shared_folder.push(ch);
                    return true;
                }
                false
            }
            FocusField::ScanDir => {
                if self.scan_dir.len() < 96 {
                    self.scan_dir.push(ch);
                    return true;
                }
                false
            }
            FocusField::None => false,
        }
    }

    pub fn edit_focused_backspace(&mut self) -> bool {
        match self.focus {
            FocusField::ProfileName => {
                let p = self.active_profile_mut();
                if p.name.pop().is_some() {
                    p.sync_id_from_name();
                    return true;
                }
                false
            }
            FocusField::ImagePath => self.active_profile_mut().image_path.pop().is_some(),
            FocusField::SharedFolder => self.active_profile_mut().shared_folder.pop().is_some(),
            FocusField::ScanDir => self.scan_dir.pop().is_some(),
            FocusField::None => false,
        }
    }

    pub fn hit_test(&self, x: i32, y: i32) -> Option<HitTarget> {
        // 1. Header tabs & exports
        for t in AppTab::ALL {
            if layout::tab_rect(t).contains_point(x, y) {
                return Some(HitTarget::Tab(t));
            }
        }
        for k in [
            ExportKind::Json,
            ExportKind::QemuSh,
            ExportKind::AuditMd,
            ExportKind::AuditPdf,
        ] {
            if layout::export_rect(k).contains_point(x, y) {
                return Some(HitTarget::Export(k));
            }
        }

        // 2. Persistent sidebar
        if layout::BTN_NEW.contains_point(x, y) {
            return Some(HitTarget::NewProfile);
        }
        if layout::BTN_CLONE.contains_point(x, y) {
            return Some(HitTarget::CloneProfile);
        }
        if layout::BTN_DELETE.contains_point(x, y) {
            return Some(HitTarget::DeleteProfile);
        }
        let vis_count = self.profiles.len().saturating_sub(self.profile_scroll).min(VISIBLE_PROFILES);
        for i in 0..vis_count {
            if layout::profile_row_rect(i).contains_point(x, y) {
                return Some(HitTarget::ProfileRow(self.profile_scroll + i));
            }
        }
        for t in VmTier::ALL {
            if layout::wizard_btn_rect(t).contains_point(x, y) {
                return Some(HitTarget::WizardTemplate(t));
            }
        }
        if layout::BTN_QUICK_SCAN.contains_point(x, y) {
            return Some(HitTarget::QuickScanHome);
        }
        for s in [
            SampleKind::Qcow2,
            SampleKind::Fat32,
            SampleKind::GptMbr,
            SampleKind::Elf64,
            SampleKind::Fmpk,
        ] {
            if layout::sample_btn_rect(s).contains_point(x, y) {
                return Some(HitTarget::QuickSample(s));
            }
        }

        // 3. Active tab body
        match self.tab {
            AppTab::Profiles => {
                if layout::INPUT_NAME.contains_point(x, y) {
                    return Some(HitTarget::InputName);
                }
                if layout::BTN_DISK_FORMAT.contains_point(x, y) {
                    return Some(HitTarget::DiskFormatBtn);
                }
                if layout::INPUT_IMAGE_PATH.contains_point(x, y) {
                    return Some(HitTarget::InputImagePath);
                }
                if layout::INPUT_SHARED_FOLDER.contains_point(x, y) {
                    return Some(HitTarget::InputSharedFolder);
                }
                if layout::BTN_VCPU_DEC.contains_point(x, y) {
                    return Some(HitTarget::VcpuDec);
                }
                if layout::BTN_VCPU_INC.contains_point(x, y) {
                    return Some(HitTarget::VcpuInc);
                }
                if layout::BTN_VCPU_2.contains_point(x, y) {
                    return Some(HitTarget::VcpuPreset(2));
                }
                if layout::BTN_VCPU_4.contains_point(x, y) {
                    return Some(HitTarget::VcpuPreset(4));
                }
                if layout::BTN_VCPU_8.contains_point(x, y) {
                    return Some(HitTarget::VcpuPreset(8));
                }
                if layout::BTN_RAM_DEC.contains_point(x, y) {
                    return Some(HitTarget::RamDec);
                }
                if layout::BTN_RAM_INC.contains_point(x, y) {
                    return Some(HitTarget::RamInc);
                }
                if layout::BTN_RAM_256.contains_point(x, y) {
                    return Some(HitTarget::RamPreset(256));
                }
                if layout::BTN_RAM_512.contains_point(x, y) {
                    return Some(HitTarget::RamPreset(512));
                }
                if layout::BTN_RAM_2048.contains_point(x, y) {
                    return Some(HitTarget::RamPreset(2048));
                }
                if layout::BTN_DISK_DEC.contains_point(x, y) {
                    return Some(HitTarget::DiskDec);
                }
                if layout::BTN_DISK_INC.contains_point(x, y) {
                    return Some(HitTarget::DiskInc);
                }
                if layout::BTN_DISK_40.contains_point(x, y) {
                    return Some(HitTarget::DiskPreset(40));
                }
                if layout::BTN_DISK_160.contains_point(x, y) {
                    return Some(HitTarget::DiskPreset(160));
                }
                if layout::BTN_DISK_768.contains_point(x, y) {
                    return Some(HitTarget::DiskPreset(768));
                }
                for t in VmTier::ALL {
                    if layout::tier_btn_rect(t).contains_point(x, y) {
                        return Some(HitTarget::TierSelect(t));
                    }
                }
                for d in DisplayMode::ALL {
                    if layout::display_btn_rect(d).contains_point(x, y) {
                        return Some(HitTarget::DisplaySelect(d));
                    }
                }
                for n in NetworkMode::ALL {
                    if layout::network_btn_rect(n).contains_point(x, y) {
                        return Some(HitTarget::NetworkSelect(n));
                    }
                }
                for b in BootMode::ALL {
                    if layout::boot_btn_rect(b).contains_point(x, y) {
                        return Some(HitTarget::BootSelect(b));
                    }
                }
                if layout::CHK_VIRTIO_BLK.contains_point(x, y) {
                    return Some(HitTarget::ToggleVirtioBlk);
                }
                if layout::CHK_SHARED_9P.contains_point(x, y) {
                    return Some(HitTarget::ToggleShared9p);
                }
                if layout::CHK_SERIAL_MCP.contains_point(x, y) {
                    return Some(HitTarget::ToggleSerialMcp);
                }
                if layout::BTN_OPEN_PREVIEW.contains_point(x, y) {
                    return Some(HitTarget::OpenPreviewBtn);
                }
            }
            AppTab::Inspector => {
                if layout::INPUT_SCAN_DIR.contains_point(x, y) {
                    return Some(HitTarget::InputScanDir);
                }
                if layout::BTN_RUN_SCAN.contains_point(x, y) {
                    return Some(HitTarget::RunScanBtn);
                }
                if layout::BTN_IMPORT_JSON.contains_point(x, y) {
                    return Some(HitTarget::ImportJsonBtn);
                }
                if layout::BTN_FILES_UP.contains_point(x, y) {
                    return Some(HitTarget::FilesScrollUp);
                }
                if layout::BTN_FILES_DOWN.contains_point(x, y) {
                    return Some(HitTarget::FilesScrollDown);
                }
                let fvis = self
                    .scanned_files
                    .len()
                    .saturating_sub(self.file_scroll)
                    .min(VISIBLE_FILES);
                for i in 0..fvis {
                    if layout::file_row_rect(i).contains_point(x, y) {
                        return Some(HitTarget::FileRow(self.file_scroll + i));
                    }
                }
            }
            AppTab::Preview => {
                for m in PreviewMode::ALL {
                    if layout::preview_mode_rect(m).contains_point(x, y) {
                        return Some(HitTarget::PreviewModeBtn(m));
                    }
                }
                if layout::BTN_COPY_PREVIEW.contains_point(x, y) {
                    return Some(HitTarget::CopyPreviewBtn);
                }
                if layout::BTN_PREV_UP.contains_point(x, y) {
                    return Some(HitTarget::PreviewScrollUp);
                }
                if layout::BTN_PREV_DOWN.contains_point(x, y) {
                    return Some(HitTarget::PreviewScrollDown);
                }
            }
        }
        None
    }
}
