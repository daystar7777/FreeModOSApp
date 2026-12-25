//! Core VM profile data model and FreeModOS 3-tier feasibility validator (`no_std + alloc`).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

pub const MIN_VCPUS: u32 = 1;
pub const MAX_VCPUS: u32 = 16;
pub const MIN_RAM_MIB: u32 = 128;
pub const MAX_RAM_MIB: u32 = 8192;
pub const MIN_DISK_MIB: u32 = 40;
pub const MAX_DISK_MIB: u32 = 32768;

/// FreeModOS finalized 3-tier guest profiles + custom sandbox tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VmTier {
    Console,
    Slim,
    Full,
    Custom,
}

impl VmTier {
    pub const ALL: [Self; 4] = [Self::Console, Self::Slim, Self::Full, Self::Custom];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Console => "console",
            Self::Slim => "slim",
            Self::Full => "full",
            Self::Custom => "custom",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Console => "Console",
            Self::Slim => "Slim GUI",
            Self::Full => "Full Offline",
            Self::Custom => "Custom",
        }
    }

    pub const fn short_badge(self) -> &'static str {
        match self {
            Self::Console => "CONSOLE",
            Self::Slim => "SLIM",
            Self::Full => "FULL",
            Self::Custom => "CUSTOM",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim() {
            "console" | "Console" | "CONSOLE" => Some(Self::Console),
            "slim" | "Slim" | "SLIM" | "slim-gui" => Some(Self::Slim),
            "full" | "Full" | "FULL" | "full-offline" => Some(Self::Full),
            "custom" | "Custom" | "CUSTOM" => Some(Self::Custom),
            _ => None,
        }
    }

    pub const fn min_ram_mib(self) -> u32 {
        match self {
            Self::Console => 152,
            Self::Slim => 192,
            Self::Full => 1024,
            Self::Custom => 128,
        }
    }

    pub const fn min_disk_mib(self) -> u32 {
        match self {
            Self::Console => 40,
            Self::Slim => 120,
            Self::Full => 512,
            Self::Custom => 40,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayMode {
    Headless,
    VirtioGpu,
    Vga,
}

impl DisplayMode {
    pub const ALL: [Self; 3] = [Self::Headless, Self::VirtioGpu, Self::Vga];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Headless => "headless",
            Self::VirtioGpu => "virtio-gpu",
            Self::Vga => "vga",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Headless => "Headless",
            Self::VirtioGpu => "VirtIO-GPU",
            Self::Vga => "VGA",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim() {
            "headless" | "Headless" | "none" => Some(Self::Headless),
            "virtio-gpu" | "VirtIO-GPU" | "virtio" => Some(Self::VirtioGpu),
            "vga" | "VGA" | "std" => Some(Self::Vga),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkMode {
    IsolatedNat,
    UserSlirp,
    Offline,
}

impl NetworkMode {
    pub const ALL: [Self; 3] = [Self::IsolatedNat, Self::UserSlirp, Self::Offline];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::IsolatedNat => "isolated-nat",
            Self::UserSlirp => "user-slirp",
            Self::Offline => "offline",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::IsolatedNat => "Isolated NAT",
            Self::UserSlirp => "User Slirp",
            Self::Offline => "Offline",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim() {
            "isolated-nat" | "Isolated NAT" | "nat" => Some(Self::IsolatedNat),
            "user-slirp" | "User Slirp" | "slirp" | "user" => Some(Self::UserSlirp),
            "offline" | "Offline" | "none" => Some(Self::Offline),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootMode {
    UefiOvmf,
    DirectKernel,
}

impl BootMode {
    pub const ALL: [Self; 2] = [Self::UefiOvmf, Self::DirectKernel];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UefiOvmf => "uefi-ovmf",
            Self::DirectKernel => "direct-kernel",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::UefiOvmf => "UEFI OVMF",
            Self::DirectKernel => "Direct Kernel",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim() {
            "uefi-ovmf" | "UEFI OVMF" | "uefi" => Some(Self::UefiOvmf),
            "direct-kernel" | "Direct Kernel" | "direct" => Some(Self::DirectKernel),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskFormat {
    Fat32,
    Qcow2,
    Raw,
}

impl DiskFormat {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fat32 => "fat32",
            Self::Qcow2 => "qcow2",
            Self::Raw => "raw",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Fat32 => "FAT32",
            Self::Qcow2 => "QCOW2",
            Self::Raw => "RAW",
        }
    }

    pub const fn qemu_format(self) -> &'static str {
        match self {
            Self::Fat32 | Self::Raw => "raw",
            Self::Qcow2 => "qcow2",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Fat32 => Self::Qcow2,
            Self::Qcow2 => Self::Raw,
            Self::Raw => Self::Fat32,
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim() {
            "fat32" | "FAT32" => Some(Self::Fat32),
            "qcow2" | "QCOW2" => Some(Self::Qcow2),
            "raw" | "RAW" => Some(Self::Raw),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmProfile {
    pub id: String,
    pub name: String,
    pub tier: VmTier,
    pub vcpus: u32,
    pub ram_mib: u32,
    pub disk_mib: u32,
    pub disk_format: DiskFormat,
    pub kernel_profile: String,
    pub image_path: String,
    pub display: DisplayMode,
    pub network: NetworkMode,
    pub boot_mode: BootMode,
    pub virtio_blk: bool,
    pub shared_folder_enabled: bool,
    pub shared_folder: String,
    pub serial_mcp: bool,
    pub notes: String,
}

impl VmProfile {
    /// Four official FreeModOS 3-tier + Dev Sandbox profiles preloaded in BoxStudio Pro.
    pub fn official_presets() -> Vec<Self> {
        vec![
            Self::template_for_tier(VmTier::Console),
            Self::template_for_tier(VmTier::Slim),
            Self::template_for_tier(VmTier::Full),
            Self::template_for_tier(VmTier::Custom),
        ]
    }

    pub fn template_for_tier(tier: VmTier) -> Self {
        match tier {
            VmTier::Console => Self {
                id: String::from("freemodos-console"),
                name: String::from("FreeModOS Console (AI Agent)"),
                tier: VmTier::Console,
                vcpus: 2,
                ram_mib: 256,
                disk_mib: 40,
                disk_format: DiskFormat::Fat32,
                kernel_profile: String::from("slim-guest"),
                image_path: String::from("/home/images/freemodos-console.img"),
                display: DisplayMode::Headless,
                network: NetworkMode::IsolatedNat,
                boot_mode: BootMode::DirectKernel,
                virtio_blk: true,
                shared_folder_enabled: false,
                shared_folder: String::from("/home/shared"),
                serial_mcp: true,
                notes: String::from("Headless serial/MCP AI agent appliance on slim-guest kernel"),
            },
            VmTier::Slim => Self {
                id: String::from("freemodos-slim"),
                name: String::from("FreeModOS Slim GUI (Default)"),
                tier: VmTier::Slim,
                vcpus: 4,
                ram_mib: 512,
                disk_mib: 160,
                disk_format: DiskFormat::Fat32,
                kernel_profile: String::from("slim-guest"),
                image_path: String::from("/home/images/freemodos-slim.img"),
                display: DisplayMode::VirtioGpu,
                network: NetworkMode::IsolatedNat,
                boot_mode: BootMode::UefiOvmf,
                virtio_blk: true,
                shared_folder_enabled: true,
                shared_folder: String::from("/home/shared"),
                serial_mcp: true,
                notes: String::from("Default slim-guest GUI desktop with VirtIO-GPU and network"),
            },
            VmTier::Full => Self {
                id: String::from("freemodos-full"),
                name: String::from("FreeModOS Full Offline"),
                tier: VmTier::Full,
                vcpus: 4,
                ram_mib: 2048,
                disk_mib: 768,
                disk_format: DiskFormat::Fat32,
                kernel_profile: String::from("full-baremetal"),
                image_path: String::from("/home/images/freemodos-full.img"),
                display: DisplayMode::VirtioGpu,
                network: NetworkMode::Offline,
                boot_mode: BootMode::UefiOvmf,
                virtio_blk: true,
                shared_folder_enabled: false,
                shared_folder: String::from("/home/shared"),
                serial_mcp: false,
                notes: String::from("Full bare-metal offline tier with Chromium engine and HiDPI fonts"),
            },
            VmTier::Custom => Self {
                id: String::from("custom-dev-sandbox"),
                name: String::from("Custom Dev Sandbox"),
                tier: VmTier::Custom,
                vcpus: 4,
                ram_mib: 1024,
                disk_mib: 512,
                disk_format: DiskFormat::Qcow2,
                kernel_profile: String::from("custom-sandbox"),
                image_path: String::from("/home/images/dev-sandbox.qcow2"),
                display: DisplayMode::VirtioGpu,
                network: NetworkMode::IsolatedNat,
                boot_mode: BootMode::UefiOvmf,
                virtio_blk: true,
                shared_folder_enabled: true,
                shared_folder: String::from("/home/shared"),
                serial_mcp: true,
                notes: String::from("Isolated NAT developer container sandbox with VirtIO-blk + shared folder"),
            },
        }
    }

    pub fn slug(&self) -> String {
        let mut out = String::new();
        let mut last_dash = false;
        let src = if !self.id.trim().is_empty() {
            self.id.as_str()
        } else {
            self.name.as_str()
        };
        for b in src.bytes() {
            let c = b.to_ascii_lowercase();
            if c.is_ascii_alphanumeric() {
                out.push(c as char);
                last_dash = false;
            } else if !last_dash && !out.is_empty() {
                out.push('_');
                last_dash = true;
            }
            if out.len() >= 32 {
                break;
            }
        }
        while out.ends_with('_') {
            out.pop();
        }
        if out.is_empty() {
            String::from("vm_profile")
        } else {
            out
        }
    }

    pub fn sync_id_from_name(&mut self) {
        let mut out = String::new();
        let mut last_dash = false;
        for b in self.name.bytes() {
            let c = b.to_ascii_lowercase();
            if c.is_ascii_alphanumeric() {
                out.push(c as char);
                last_dash = false;
            } else if !last_dash && !out.is_empty() {
                out.push('-');
                last_dash = true;
            }
            if out.len() >= 32 {
                break;
            }
        }
        while out.ends_with('-') {
            out.pop();
        }
        self.id = if out.is_empty() {
            String::from("vm-profile")
        } else {
            out
        };
    }

    pub fn clamp_bounds(&mut self) {
        self.vcpus = self.vcpus.clamp(MIN_VCPUS, MAX_VCPUS);
        self.ram_mib = self.ram_mib.clamp(MIN_RAM_MIB, MAX_RAM_MIB);
        self.disk_mib = self.disk_mib.clamp(MIN_DISK_MIB, MAX_DISK_MIB);
    }

    pub fn short_spec(&self) -> String {
        format!(
            "{} vCPU | {} MiB | {} MiB {}",
            self.vcpus,
            self.ram_mib,
            self.disk_mib,
            self.disk_format.label()
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationSeverity {
    Ok,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationItem {
    pub severity: ValidationSeverity,
    pub code: &'static str,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeasibilityReport {
    pub severity: ValidationSeverity,
    pub host_ram_est_mib: u32,
    pub items: Vec<ValidationItem>,
}

impl FeasibilityReport {
    pub const fn badge(&self) -> &'static str {
        match self.severity {
            ValidationSeverity::Ok => "READY",
            ValidationSeverity::Warning => "CAUTION",
            ValidationSeverity::Error => "BLOCKED",
        }
    }

    pub fn is_bootable(&self) -> bool {
        self.severity != ValidationSeverity::Error
    }
}

/// Evaluate RAM, storage, display, and boot feasibility against FreeModOS 3-tier constraints.
pub fn validate_profile(p: &VmProfile) -> FeasibilityReport {
    let mut items: Vec<ValidationItem> = Vec::new();
    let mut worst = ValidationSeverity::Ok;

    let mut push = |sev: ValidationSeverity, code: &'static str, msg: String| {
        if (sev == ValidationSeverity::Error)
            || (sev == ValidationSeverity::Warning && worst == ValidationSeverity::Ok)
        {
            worst = sev;
        }
        items.push(ValidationItem {
            severity: sev,
            code,
            message: msg,
        });
    };

    // Bounds sanity
    if p.vcpus < MIN_VCPUS || p.vcpus > MAX_VCPUS {
        push(
            ValidationSeverity::Error,
            "VCPU_RANGE",
            format!("vCPU count {} out of supported range {}..{}", p.vcpus, MIN_VCPUS, MAX_VCPUS),
        );
    }
    if p.ram_mib < MIN_RAM_MIB || p.ram_mib > MAX_RAM_MIB {
        push(
            ValidationSeverity::Error,
            "RAM_RANGE",
            format!("RAM {} MiB outside {}..{} MiB", p.ram_mib, MIN_RAM_MIB, MAX_RAM_MIB),
        );
    }
    if p.disk_mib < MIN_DISK_MIB || p.disk_mib > MAX_DISK_MIB {
        push(
            ValidationSeverity::Error,
            "DISK_RANGE",
            format!("Disk {} MiB outside {}..{} MiB", p.disk_mib, MIN_DISK_MIB, MAX_DISK_MIB),
        );
    }

    // 3-tier RAM and storage feasibility rules
    match p.tier {
        VmTier::Console => {
            if p.ram_mib < 152 {
                push(
                    ValidationSeverity::Error,
                    "CONSOLE_RAM_LOW",
                    format!("Console tier needs >= 152 MiB RAM (current {} MiB)", p.ram_mib),
                );
            } else if p.ram_mib < 256 {
                push(
                    ValidationSeverity::Warning,
                    "CONSOLE_RAM_TIGHT",
                    format!("Console RAM {} MiB is tight; 256 MiB recommended", p.ram_mib),
                );
            }
            if p.disk_mib < 40 {
                push(
                    ValidationSeverity::Error,
                    "CONSOLE_DISK_LOW",
                    format!("Console FAT32 image needs >= 40 MiB (current {} MiB)", p.disk_mib),
                );
            }
            if p.display != DisplayMode::Headless {
                push(
                    ValidationSeverity::Warning,
                    "CONSOLE_HEADLESS",
                    String::from("Console AI Agent tier runs best with Headless serial/MCP"),
                );
            }
        }
        VmTier::Slim => {
            if p.ram_mib < 192 {
                push(
                    ValidationSeverity::Error,
                    "SLIM_RAM_LOW",
                    format!("Slim GUI tier needs >= 192 MiB RAM (current {} MiB)", p.ram_mib),
                );
            } else if p.ram_mib < 384 {
                push(
                    ValidationSeverity::Warning,
                    "SLIM_RAM_REC",
                    format!("Slim GUI RAM {} MiB is below 512 MiB default target", p.ram_mib),
                );
            }
            if p.disk_mib < 120 {
                push(
                    ValidationSeverity::Error,
                    "SLIM_DISK_LOW",
                    format!("Slim GUI FAT32 image needs >= 120 MiB (current {} MiB)", p.disk_mib),
                );
            } else if p.disk_mib < 160 {
                push(
                    ValidationSeverity::Warning,
                    "SLIM_DISK_REC",
                    format!("Slim GUI recommends 160 MiB disk for apps (current {} MiB)", p.disk_mib),
                );
            }
            if p.display == DisplayMode::Headless {
                push(
                    ValidationSeverity::Warning,
                    "SLIM_DISPLAY",
                    String::from("Slim GUI tier normally requires VirtIO-GPU or VGA display"),
                );
            }
        }
        VmTier::Full => {
            if p.ram_mib < 1024 {
                push(
                    ValidationSeverity::Error,
                    "FULL_RAM_LOW",
                    format!("Full Offline tier needs >= 1024 MiB RAM for Chromium/fonts (current {} MiB)", p.ram_mib),
                );
            } else if p.ram_mib < 2048 {
                push(
                    ValidationSeverity::Warning,
                    "FULL_RAM_REC",
                    format!("Full Offline recommends 2048 MiB RAM (current {} MiB)", p.ram_mib),
                );
            }
            if p.disk_mib < 512 {
                push(
                    ValidationSeverity::Error,
                    "FULL_DISK_LOW",
                    format!("Full Offline image needs >= 512 MiB disk (current {} MiB)", p.disk_mib),
                );
            } else if p.disk_mib < 768 {
                push(
                    ValidationSeverity::Warning,
                    "FULL_DISK_REC",
                    format!("Full Offline recommends 768 MiB disk (current {} MiB)", p.disk_mib),
                );
            }
        }
        VmTier::Custom => {
            if p.vcpus > 8 && p.ram_mib < 512 {
                push(
                    ValidationSeverity::Warning,
                    "CUSTOM_CPU_RAM_RATIO",
                    format!("{} vCPUs with only {} MiB RAM may starve guest heap", p.vcpus, p.ram_mib),
                );
            }
        }
    }

    if p.shared_folder_enabled && p.shared_folder.trim().is_empty() {
        push(
            ValidationSeverity::Warning,
            "SHARED_PATH_EMPTY",
            String::from("Shared folder enabled but host path is empty"),
        );
    }

    if p.image_path.trim().is_empty() {
        push(
            ValidationSeverity::Warning,
            "IMAGE_PATH_EMPTY",
            String::from("Disk image path is empty; launcher will use fallback path"),
        );
    }

    if items.is_empty() {
        items.push(ValidationItem {
            severity: ValidationSeverity::Ok,
            code: "TIER_PASS",
            message: format!(
                "{} profile meets FreeModOS {} RAM/storage targets",
                p.tier.label(),
                p.tier.as_str()
            ),
        });
    }

    let overhead = match p.display {
        DisplayMode::Headless => 48,
        DisplayMode::Vga => 64,
        DisplayMode::VirtioGpu => 96,
    };

    FeasibilityReport {
        severity: worst,
        host_ram_est_mib: p.ram_mib.saturating_add(overhead),
        items,
    }
}
