//! OS-Native Semantic UI v3 tree builder, command schema, and `OP_SEMANTIC_ACT` dispatcher
//! for BoxStudio Pro.
//!
//! Exposes `NID_APP_CTL` (`id=1`), 60+ labeled interactive controls with `CAP_*` bits,
//! `Role::Slider` resource controls, `Role::ScrollArea` containers with `parent_id` links,
//! and a complete declarative `COMMANDS` schema covering VM profile management, guided wizard,
//! binary image inspection (QCOW2/FAT32/GPT/MBR/ELF64/FMPK), QEMU/Audit preview, and exports.

use alloc::format;
use alloc::string::String;
use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, LogActor,
    SemanticAction, SemanticOutcome, SemanticTree,
};
use gui_core::Rect;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{
    layout, now_ms, wrap_preview_lines, AppTab, BoxStudioState, ExportKind, FocusField,
    PreviewMode, PREVIEW_WRAP_COLS, VISIBLE_FILES, VISIBLE_PREVIEW_LINES, VISIBLE_PROFILES,
};
use crate::inspector::SampleKind;
use crate::model::{
    validate_profile, BootMode, DiskFormat, DisplayMode, NetworkMode, VmTier, MAX_DISK_MIB,
    MAX_RAM_MIB, MAX_VCPUS, MIN_DISK_MIB, MIN_RAM_MIB, MIN_VCPUS,
};

// ===========================================================================
// Stable Semantic Node IDs (NID_APP_CTL = 1 is reserved)
// ===========================================================================

// Top Header Tabs & Exports (10..=16)
pub const ID_TAB_PROFILES: u32 = 10;
pub const ID_TAB_INSPECTOR: u32 = 11;
pub const ID_TAB_PREVIEW: u32 = 12;
pub const ID_BTN_EXPORT_JSON: u32 = 13;
pub const ID_BTN_EXPORT_SH: u32 = 14;
pub const ID_BTN_EXPORT_MD: u32 = 15;
pub const ID_BTN_EXPORT_PDF: u32 = 16;

// Left Sidebar Profile CRUD, ScrollArea, List, Guided Wizard & Quick Inspector (20..=42)
pub const ID_BTN_NEW_PROFILE: u32 = 20;
pub const ID_BTN_CLONE_PROFILE: u32 = 21;
pub const ID_BTN_DELETE_PROFILE: u32 = 22;
pub const ID_LIST_PROFILES: u32 = 23;
pub const ID_PROFILE_ROW_BASE: u32 = 24; // 24..=28 (5 visible rows, parent=ID_LIST_PROFILES)
pub const ID_WIZARD_CONSOLE: u32 = 30;
pub const ID_WIZARD_SLIM: u32 = 31;
pub const ID_WIZARD_FULL: u32 = 32;
pub const ID_WIZARD_CUSTOM: u32 = 33;
pub const ID_BTN_QUICK_SCAN: u32 = 35;
pub const ID_BTN_SAMPLE_QCOW2: u32 = 36;
pub const ID_BTN_SAMPLE_FAT32: u32 = 37;
pub const ID_BTN_SAMPLE_GPT: u32 = 38;
pub const ID_BTN_SAMPLE_ELF64: u32 = 39;
pub const ID_BTN_SAMPLE_FMPK: u32 = 40;

// Profiles & Wizard Main Panel Controls (50..=92)
pub const ID_INPUT_NAME: u32 = 50;
pub const ID_BTN_DISK_FORMAT: u32 = 51;
pub const ID_INPUT_IMAGE_PATH: u32 = 52;
pub const ID_INPUT_SHARED_FOLDER: u32 = 53;

pub const ID_BTN_VCPU_DEC: u32 = 54;
pub const ID_VAL_VCPU: u32 = 55;
pub const ID_BTN_VCPU_INC: u32 = 56;
pub const ID_BTN_VCPU_2: u32 = 57;
pub const ID_BTN_VCPU_4: u32 = 58;
pub const ID_BTN_VCPU_8: u32 = 59;

pub const ID_BTN_RAM_DEC: u32 = 60;
pub const ID_VAL_RAM: u32 = 61;
pub const ID_BTN_RAM_INC: u32 = 62;
pub const ID_BTN_RAM_256: u32 = 63;
pub const ID_BTN_RAM_512: u32 = 64;
pub const ID_BTN_RAM_2048: u32 = 65;

pub const ID_BTN_DISK_DEC: u32 = 66;
pub const ID_VAL_DISK: u32 = 67;
pub const ID_BTN_DISK_INC: u32 = 68;
pub const ID_BTN_DISK_40: u32 = 69;
pub const ID_BTN_DISK_160: u32 = 70;
pub const ID_BTN_DISK_768: u32 = 71;

pub const ID_BTN_TIER_CONSOLE: u32 = 72;
pub const ID_BTN_TIER_SLIM: u32 = 73;
pub const ID_BTN_TIER_FULL: u32 = 74;
pub const ID_BTN_TIER_CUSTOM: u32 = 75;

pub const ID_BTN_DISP_HEADLESS: u32 = 76;
pub const ID_BTN_DISP_VIRTIO: u32 = 77;
pub const ID_BTN_DISP_VGA: u32 = 78;

pub const ID_BTN_NET_NAT: u32 = 79;
pub const ID_BTN_NET_SLIRP: u32 = 80;
pub const ID_BTN_NET_OFFLINE: u32 = 81;

pub const ID_BTN_BOOT_UEFI: u32 = 82;
pub const ID_BTN_BOOT_KERNEL: u32 = 83;

pub const ID_CHK_VIRTIO_BLK: u32 = 84;
pub const ID_CHK_SHARED_9P: u32 = 85;
pub const ID_CHK_SERIAL_MCP: u32 = 86;

pub const ID_LBL_FEASIBILITY: u32 = 87;
pub const ID_BTN_OPEN_PREVIEW: u32 = 88;

// Inspector Tab Controls (100..=125)
pub const ID_INPUT_SCAN_DIR: u32 = 100;
pub const ID_BTN_RUN_SCAN: u32 = 101;
pub const ID_BTN_IMPORT_JSON: u32 = 102;
pub const ID_BTN_FILES_UP: u32 = 103;
pub const ID_BTN_FILES_DOWN: u32 = 104;
pub const ID_SCROLL_FILES: u32 = 105;
pub const ID_FILE_ROW_BASE: u32 = 106; // 106..=117 (12 visible rows, parent=ID_SCROLL_FILES)
pub const ID_PANEL_INSPECT_REPORT: u32 = 120;

// Preview Tab Controls (130..=138)
pub const ID_BTN_PREV_QEMU: u32 = 130;
pub const ID_BTN_PREV_JSON: u32 = 131;
pub const ID_BTN_PREV_MD: u32 = 132;
pub const ID_BTN_COPY_PREVIEW: u32 = 133;
pub const ID_BTN_PREV_UP: u32 = 134;
pub const ID_BTN_PREV_DOWN: u32 = 135;
pub const ID_DOC_PREVIEW: u32 = 136;

// Status Bar (150..=151)
pub const ID_STATUS_MSG: u32 = 150;
pub const ID_STATUS_SPEC: u32 = 151;

/// Complete declarative Semantic Control v3 command surface for BoxStudio Pro.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tab",
        args: "<profiles|inspector|preview>",
        summary: "Switch active workspace tab",
    },
    CommandSpec {
        verb: "profile.new",
        args: "[console|slim|full|custom]",
        summary: "Create guided VM profile from tier",
    },
    CommandSpec {
        verb: "profile.clone",
        args: "",
        summary: "Clone selected VM profile",
    },
    CommandSpec {
        verb: "profile.delete",
        args: "",
        summary: "Delete selected VM profile",
    },
    CommandSpec {
        verb: "profile.select",
        args: "<idx|name>",
        summary: "Select VM profile by index or name",
    },
    CommandSpec {
        verb: "profile.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll profiles sidebar list",
    },
    CommandSpec {
        verb: "profile.name",
        args: "<TEXT>",
        summary: "Rename active VM profile",
    },
    CommandSpec {
        verb: "profile.image",
        args: "<PATH>",
        summary: "Set disk image path",
    },
    CommandSpec {
        verb: "profile.shared",
        args: "<PATH>",
        summary: "Set shared 9p folder path",
    },
    CommandSpec {
        verb: "vcpu",
        args: "<+N|-N|=N|inc|dec|min|max>",
        summary: "Adjust or set vCPU count (1..16)",
    },
    CommandSpec {
        verb: "ram",
        args: "<+N|-N|=N|inc|dec|min|max>",
        summary: "Adjust or set guest RAM MiB",
    },
    CommandSpec {
        verb: "disk",
        args: "<+N|-N|=N|inc|dec|min|max>",
        summary: "Adjust or set disk MiB",
    },
    CommandSpec {
        verb: "format",
        args: "<fat32|qcow2|raw|next>",
        summary: "Set or cycle disk format",
    },
    CommandSpec {
        verb: "tier",
        args: "<console|slim|full|custom>",
        summary: "Set FreeModOS VM tier",
    },
    CommandSpec {
        verb: "display",
        args: "<headless|virtio-gpu|vga>",
        summary: "Set guest display adapter",
    },
    CommandSpec {
        verb: "network",
        args: "<isolated-nat|user-slirp|offline>",
        summary: "Set guest network mode",
    },
    CommandSpec {
        verb: "boot",
        args: "<uefi-ovmf|direct-kernel>",
        summary: "Set guest boot mode",
    },
    CommandSpec {
        verb: "toggle",
        args: "<virtio-blk|shared-9p|serial-mcp> [on|off]",
        summary: "Toggle VM device or MCP flag",
    },
    CommandSpec {
        verb: "scan",
        args: "[dir=<PATH>]",
        summary: "Scan directory for disk/ELF/FMPK files",
    },
    CommandSpec {
        verb: "inspect.sample",
        args: "<qcow2|fat32|gpt|elf64|fmpk>",
        summary: "Inspect built-in binary image sample",
    },
    CommandSpec {
        verb: "inspect.file",
        args: "<idx>",
        summary: "Inspect scanned file by index",
    },
    CommandSpec {
        verb: "files.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll scanned image file list",
    },
    CommandSpec {
        verb: "import.json",
        args: "",
        summary: "Import selected .box.json profile",
    },
    CommandSpec {
        verb: "preview",
        args: "<qemu|json|md>",
        summary: "Open QEMU, JSON, or Audit preview",
    },
    CommandSpec {
        verb: "preview.scroll",
        args: "<up|down|page_up|page_down|top|bottom|+N|-N>",
        summary: "Scroll preview document viewport",
    },
    CommandSpec {
        verb: "preview.copy",
        args: "",
        summary: "Copy active preview to clipboard",
    },
    CommandSpec {
        verb: "export",
        args: "<json|sh|md|pdf>",
        summary: "Export profile, QEMU script, or audit",
    },
    CommandSpec {
        verb: "validate",
        args: "",
        summary: "Validate active profile feasibility",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh profile and inspector status",
    },
];

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SemanticEffects {
    pub scan_home: bool,
    pub inspect_file_idx: Option<usize>,
    pub import_json: bool,
    pub export: Option<ExportKind>,
    pub copy_preview: bool,
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for BoxStudio Pro.
pub fn schema_json(state: &BoxStudioState) -> String {
    let tree = build_semantic_tree(state);
    app_semantic::format_schema_json("boxstudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

pub fn build_semantic_tree(state: &BoxStudioState) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let p = state.active_profile();
    let feas = validate_profile(p);

    // 0. Reserved Root Command/Action Controller (NID_APP_CTL = 1)
    let ctl_summary = format!(
        "{} | {} [{}] | {} | {}",
        state.tab.title(),
        p.name,
        feas.badge(),
        p.short_spec(),
        state.profiles.len()
    );
    tree.app_control(
        layout::APP_CONTROL_RECT,
        "BoxStudio Pro Control",
        &ctl_summary,
    );

    // 1. Header Tabs & Export Buttons
    tree.tab(
        ID_TAB_PROFILES,
        layout::tab_rect(AppTab::Profiles),
        "Tab: VM Profiles and Wizard",
        state.tab == AppTab::Profiles,
        false,
    );
    tree.tab(
        ID_TAB_INSPECTOR,
        layout::tab_rect(AppTab::Inspector),
        "Tab: Binary Image Inspector",
        state.tab == AppTab::Inspector,
        false,
    );
    tree.tab(
        ID_TAB_PREVIEW,
        layout::tab_rect(AppTab::Preview),
        "Tab: QEMU Script and Audit Preview",
        state.tab == AppTab::Preview,
        false,
    );
    tree.button(
        ID_BTN_EXPORT_JSON,
        layout::export_rect(ExportKind::Json),
        "Export Profile JSON (.box.json)",
        true,
        false,
    );
    tree.button(
        ID_BTN_EXPORT_SH,
        layout::export_rect(ExportKind::QemuSh),
        "Export QEMU Launch Script (.sh)",
        true,
        false,
    );
    tree.button(
        ID_BTN_EXPORT_MD,
        layout::export_rect(ExportKind::AuditMd),
        "Export Audit Report Markdown (.md)",
        true,
        false,
    );
    tree.button(
        ID_BTN_EXPORT_PDF,
        layout::export_rect(ExportKind::AuditPdf),
        "Export Audit Report PDF (.pdf)",
        true,
        false,
    );

    // 2. Persistent Left Sidebar
    tree.button(ID_BTN_NEW_PROFILE, layout::BTN_NEW, "New VM Profile", true, false);
    tree.button(ID_BTN_CLONE_PROFILE, layout::BTN_CLONE, "Clone Selected Profile", true, false);
    tree.button(
        ID_BTN_DELETE_PROFILE,
        layout::BTN_DELETE,
        "Delete Selected Profile",
        state.profiles.len() > 1,
        false,
    );

    let prof_summary = format!("{}/{} selected", state.selected_profile + 1, state.profiles.len());
    tree.scrollarea(
        ID_LIST_PROFILES,
        layout::PROFILE_LIST_RECT,
        "VM Profiles List",
        &prof_summary,
    );

    let vis_p = state
        .profiles
        .len()
        .saturating_sub(state.profile_scroll)
        .min(VISIBLE_PROFILES);
    for i in 0..vis_p {
        let idx = state.profile_scroll + i;
        let prof = &state.profiles[idx];
        tree.list_item_in(
            ID_PROFILE_ROW_BASE + i as u32,
            ID_LIST_PROFILES,
            layout::profile_row_rect(i),
            &prof.name,
            &format!("[{}] {}", prof.tier.short_badge(), prof.short_spec()),
            idx == state.selected_profile,
        );
    }

    tree.button(
        ID_WIZARD_CONSOLE,
        layout::wizard_btn_rect(VmTier::Console),
        "Wizard: Create Console AI Agent VM",
        true,
        false,
    );
    tree.button(
        ID_WIZARD_SLIM,
        layout::wizard_btn_rect(VmTier::Slim),
        "Wizard: Create Slim GUI VM",
        true,
        false,
    );
    tree.button(
        ID_WIZARD_FULL,
        layout::wizard_btn_rect(VmTier::Full),
        "Wizard: Create Full Offline VM",
        true,
        false,
    );
    tree.button(
        ID_WIZARD_CUSTOM,
        layout::wizard_btn_rect(VmTier::Custom),
        "Wizard: Create Custom Dev Sandbox VM",
        true,
        false,
    );

    tree.button(
        ID_BTN_QUICK_SCAN,
        layout::BTN_QUICK_SCAN,
        "Scan /home Disk Images",
        true,
        false,
    );
    tree.button(
        ID_BTN_SAMPLE_QCOW2,
        layout::sample_btn_rect(SampleKind::Qcow2),
        "Inspect Sample QCOW2 Header",
        true,
        state.active_sample == Some(SampleKind::Qcow2),
    );
    tree.button(
        ID_BTN_SAMPLE_FAT32,
        layout::sample_btn_rect(SampleKind::Fat32),
        "Inspect Sample FAT32 VBR",
        true,
        state.active_sample == Some(SampleKind::Fat32),
    );
    tree.button(
        ID_BTN_SAMPLE_GPT,
        layout::sample_btn_rect(SampleKind::GptMbr),
        "Inspect Sample GPT and MBR Table",
        true,
        state.active_sample == Some(SampleKind::GptMbr),
    );
    tree.button(
        ID_BTN_SAMPLE_ELF64,
        layout::sample_btn_rect(SampleKind::Elf64),
        "Inspect Sample ELF64 Binary",
        true,
        state.active_sample == Some(SampleKind::Elf64),
    );
    tree.button(
        ID_BTN_SAMPLE_FMPK,
        layout::sample_btn_rect(SampleKind::Fmpk),
        "Inspect Sample FreeModOS FMPK Package",
        true,
        state.active_sample == Some(SampleKind::Fmpk),
    );

    // 3. Active Tab Workspace
    match state.tab {
        AppTab::Profiles => {
            tree.textbox(
                ID_INPUT_NAME,
                layout::INPUT_NAME,
                "VM Profile Name",
                &p.name,
                state.focus == FocusField::ProfileName,
            );
            tree.button(
                ID_BTN_DISK_FORMAT,
                layout::BTN_DISK_FORMAT,
                &format!("Disk Format: {}", p.disk_format.label()),
                true,
                false,
            );
            tree.textbox(
                ID_INPUT_IMAGE_PATH,
                layout::INPUT_IMAGE_PATH,
                "Disk Image Path",
                &p.image_path,
                state.focus == FocusField::ImagePath,
            );
            tree.textbox(
                ID_INPUT_SHARED_FOLDER,
                layout::INPUT_SHARED_FOLDER,
                "Shared Folder Path",
                &p.shared_folder,
                state.focus == FocusField::SharedFolder,
            );

            // vCPU slider & steppers
            tree.button(ID_BTN_VCPU_DEC, layout::BTN_VCPU_DEC, "Decrease vCPU", p.vcpus > MIN_VCPUS, false);
            tree.slider(
                ID_VAL_VCPU,
                layout::BOX_VCPU_VAL,
                "vCPU Cores",
                &format!("{}", p.vcpus),
                true,
                false,
            );
            tree.button(ID_BTN_VCPU_INC, layout::BTN_VCPU_INC, "Increase vCPU", p.vcpus < MAX_VCPUS, false);
            tree.button(ID_BTN_VCPU_2, layout::BTN_VCPU_2, "Set 2 vCPU", true, p.vcpus == 2);
            tree.button(ID_BTN_VCPU_4, layout::BTN_VCPU_4, "Set 4 vCPU", true, p.vcpus == 4);
            tree.button(ID_BTN_VCPU_8, layout::BTN_VCPU_8, "Set 8 vCPU", true, p.vcpus == 8);

            // RAM slider & steppers
            tree.button(ID_BTN_RAM_DEC, layout::BTN_RAM_DEC, "Decrease RAM MiB", p.ram_mib > MIN_RAM_MIB, false);
            tree.slider(
                ID_VAL_RAM,
                layout::BOX_RAM_VAL,
                "RAM MiB",
                &format!("{}", p.ram_mib),
                true,
                false,
            );
            tree.button(ID_BTN_RAM_INC, layout::BTN_RAM_INC, "Increase RAM MiB", p.ram_mib < MAX_RAM_MIB, false);
            tree.button(ID_BTN_RAM_256, layout::BTN_RAM_256, "Set RAM 256 MiB", true, p.ram_mib == 256);
            tree.button(ID_BTN_RAM_512, layout::BTN_RAM_512, "Set RAM 512 MiB", true, p.ram_mib == 512);
            tree.button(ID_BTN_RAM_2048, layout::BTN_RAM_2048, "Set RAM 2048 MiB", true, p.ram_mib == 2048);

            // Disk slider & steppers
            tree.button(ID_BTN_DISK_DEC, layout::BTN_DISK_DEC, "Decrease Disk MiB", p.disk_mib > MIN_DISK_MIB, false);
            tree.slider(
                ID_VAL_DISK,
                layout::BOX_DISK_VAL,
                "Disk Size MiB",
                &format!("{}", p.disk_mib),
                true,
                false,
            );
            tree.button(ID_BTN_DISK_INC, layout::BTN_DISK_INC, "Increase Disk MiB", p.disk_mib < MAX_DISK_MIB, false);
            tree.button(ID_BTN_DISK_40, layout::BTN_DISK_40, "Set Disk 40 MiB", true, p.disk_mib == 40);
            tree.button(ID_BTN_DISK_160, layout::BTN_DISK_160, "Set Disk 160 MiB", true, p.disk_mib == 160);
            tree.button(ID_BTN_DISK_768, layout::BTN_DISK_768, "Set Disk 768 MiB", true, p.disk_mib == 768);

            // Tier selectors
            tree.button(
                ID_BTN_TIER_CONSOLE,
                layout::tier_btn_rect(VmTier::Console),
                "Tier: Console",
                true,
                p.tier == VmTier::Console,
            );
            tree.button(
                ID_BTN_TIER_SLIM,
                layout::tier_btn_rect(VmTier::Slim),
                "Tier: Slim GUI",
                true,
                p.tier == VmTier::Slim,
            );
            tree.button(
                ID_BTN_TIER_FULL,
                layout::tier_btn_rect(VmTier::Full),
                "Tier: Full Offline",
                true,
                p.tier == VmTier::Full,
            );
            tree.button(
                ID_BTN_TIER_CUSTOM,
                layout::tier_btn_rect(VmTier::Custom),
                "Tier: Custom",
                true,
                p.tier == VmTier::Custom,
            );

            // Display selectors
            tree.button(
                ID_BTN_DISP_HEADLESS,
                layout::display_btn_rect(DisplayMode::Headless),
                "Display: Headless",
                true,
                p.display == DisplayMode::Headless,
            );
            tree.button(
                ID_BTN_DISP_VIRTIO,
                layout::display_btn_rect(DisplayMode::VirtioGpu),
                "Display: VirtIO-GPU",
                true,
                p.display == DisplayMode::VirtioGpu,
            );
            tree.button(
                ID_BTN_DISP_VGA,
                layout::display_btn_rect(DisplayMode::Vga),
                "Display: VGA",
                true,
                p.display == DisplayMode::Vga,
            );

            // Network selectors
            tree.button(
                ID_BTN_NET_NAT,
                layout::network_btn_rect(NetworkMode::IsolatedNat),
                "Network: Isolated NAT",
                true,
                p.network == NetworkMode::IsolatedNat,
            );
            tree.button(
                ID_BTN_NET_SLIRP,
                layout::network_btn_rect(NetworkMode::UserSlirp),
                "Network: User Slirp",
                true,
                p.network == NetworkMode::UserSlirp,
            );
            tree.button(
                ID_BTN_NET_OFFLINE,
                layout::network_btn_rect(NetworkMode::Offline),
                "Network: Offline",
                true,
                p.network == NetworkMode::Offline,
            );

            // Boot selectors & Checkboxes
            tree.button(
                ID_BTN_BOOT_UEFI,
                layout::boot_btn_rect(BootMode::UefiOvmf),
                "Boot: UEFI OVMF",
                true,
                p.boot_mode == BootMode::UefiOvmf,
            );
            tree.button(
                ID_BTN_BOOT_KERNEL,
                layout::boot_btn_rect(BootMode::DirectKernel),
                "Boot: Direct Kernel",
                true,
                p.boot_mode == BootMode::DirectKernel,
            );
            tree.checkbox(
                ID_CHK_VIRTIO_BLK,
                layout::CHK_VIRTIO_BLK,
                "VirtIO-blk Storage",
                p.virtio_blk,
                true,
            );
            tree.checkbox(
                ID_CHK_SHARED_9P,
                layout::CHK_SHARED_9P,
                "Shared 9p Folder",
                p.shared_folder_enabled,
                true,
            );
            tree.checkbox(
                ID_CHK_SERIAL_MCP,
                layout::CHK_SERIAL_MCP,
                "Serial MCP Console",
                p.serial_mcp,
                true,
            );

            // Feasibility summary label & preview shortcut
            let top_msg = feas
                .items
                .first()
                .map(|it| it.message.as_str())
                .unwrap_or("Ready");
            tree.label_val(
                ID_LBL_FEASIBILITY,
                Rect::new(256, 434, 572, 466),
                &format!("Feasibility {}", feas.badge()),
                top_msg,
            );
            tree.button(
                ID_BTN_OPEN_PREVIEW,
                layout::BTN_OPEN_PREVIEW,
                "Open Full QEMU Script",
                true,
                false,
            );
        }
        AppTab::Inspector => {
            tree.textbox(
                ID_INPUT_SCAN_DIR,
                layout::INPUT_SCAN_DIR,
                "Scan Directory Path",
                &state.scan_dir,
                state.focus == FocusField::ScanDir,
            );
            tree.button(
                ID_BTN_RUN_SCAN,
                layout::BTN_RUN_SCAN,
                "Scan Directory",
                true,
                false,
            );
            tree.button(
                ID_BTN_IMPORT_JSON,
                layout::BTN_IMPORT_JSON,
                "Import .box.json Profile",
                true,
                false,
            );
            tree.button(
                ID_BTN_FILES_UP,
                layout::BTN_FILES_UP,
                "Scroll File List Up",
                state.file_scroll > 0,
                false,
            );
            tree.button(
                ID_BTN_FILES_DOWN,
                layout::BTN_FILES_DOWN,
                "Scroll File List Down",
                state.file_scroll + VISIBLE_FILES < state.scanned_files.len(),
                false,
            );

            let f_total = state.scanned_files.len();
            let f_summary = format!("{} files (scroll {})", f_total, state.file_scroll);
            tree.scrollarea(
                ID_SCROLL_FILES,
                layout::INSPECT_FILES_LIST,
                "Scanned Image Files",
                &f_summary,
            );

            let fvis = f_total
                .saturating_sub(state.file_scroll)
                .min(VISIBLE_FILES);
            for i in 0..fvis {
                let idx = state.file_scroll + i;
                let f = &state.scanned_files[idx];
                tree.list_item_in(
                    ID_FILE_ROW_BASE + i as u32,
                    ID_SCROLL_FILES,
                    layout::file_row_rect(i),
                    &f.display_name,
                    &format!("{} ({} B)", f.ext_badge, f.size),
                    state.selected_file == Some(idx),
                );
            }

            let summary = state
                .inspection
                .as_ref()
                .map(|r| format!("[{}] {}", r.kind.badge(), r.headline))
                .unwrap_or_else(|| String::from("No image inspected"));
            tree.panel(
                ID_PANEL_INSPECT_REPORT,
                layout::INSPECT_DETAIL_PANE,
                "Binary Image Inspection Report",
                &summary,
            );
        }
        AppTab::Preview => {
            tree.button(
                ID_BTN_PREV_QEMU,
                layout::preview_mode_rect(PreviewMode::QemuScript),
                "Preview QEMU Launch Script",
                true,
                state.preview_mode == PreviewMode::QemuScript,
            );
            tree.button(
                ID_BTN_PREV_JSON,
                layout::preview_mode_rect(PreviewMode::JsonProfile),
                "Preview Profile JSON",
                true,
                state.preview_mode == PreviewMode::JsonProfile,
            );
            tree.button(
                ID_BTN_PREV_MD,
                layout::preview_mode_rect(PreviewMode::MarkdownAudit),
                "Preview Audit Markdown",
                true,
                state.preview_mode == PreviewMode::MarkdownAudit,
            );
            tree.button(
                ID_BTN_COPY_PREVIEW,
                layout::BTN_COPY_PREVIEW,
                "Copy Preview Text",
                true,
                false,
            );
            tree.button(
                ID_BTN_PREV_UP,
                layout::BTN_PREV_UP,
                "Scroll Preview Up",
                state.preview_scroll > 0,
                false,
            );
            tree.button(
                ID_BTN_PREV_DOWN,
                layout::BTN_PREV_DOWN,
                "Scroll Preview Down",
                true,
                false,
            );
            let wrapped = wrap_preview_lines(&state.active_preview_text(), PREVIEW_WRAP_COLS);
            let first_line_s: String = wrapped
                .get(state.preview_scroll)
                .map(|r| r.text.trim())
                .unwrap_or("")
                .into();
            tree.document(
                ID_DOC_PREVIEW,
                layout::PREVIEW_VIEWPORT,
                state.preview_mode.label(),
                &first_line_s,
                false,
            );
        }
    }

    // 4. Status bar
    tree.label_val(
        ID_STATUS_MSG,
        Rect::new(10, 576, 620, 596),
        "Status",
        &state.status_msg,
    );
    tree.label_val(
        ID_STATUS_SPEC,
        Rect::new(626, 576, 892, 596),
        "Active Spec",
        &p.short_spec(),
    );

    tree
}

fn unquote(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn handle_profiles_scroll(state: &mut BoxStudioState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_scroll = state.profiles.len().saturating_sub(VISIBLE_PROFILES);
    if verb_eq(s, "up") {
        state.scroll_profiles(-1);
    } else if verb_eq(s, "down") {
        state.scroll_profiles(1);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.scroll_profiles(-(VISIBLE_PROFILES as i32));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.scroll_profiles(VISIBLE_PROFILES as i32);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        state.profile_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        state.profile_scroll = max_scroll;
    } else if let Some(v) = parse_adjust_delta(s, state.profile_scroll as i32, 1, 0, max_scroll as i32) {
        state.profile_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    state.set_status(format!("Profiles scroll {}/{}", state.profile_scroll, max_scroll), false);
    SemanticOutcome::Ok
}

fn handle_files_scroll(state: &mut BoxStudioState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_scroll = state.scanned_files.len().saturating_sub(VISIBLE_FILES);
    if verb_eq(s, "up") {
        state.scroll_files(-3);
    } else if verb_eq(s, "down") {
        state.scroll_files(3);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.scroll_files(-(VISIBLE_FILES as i32));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.scroll_files(VISIBLE_FILES as i32);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        state.file_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        state.file_scroll = max_scroll;
    } else if let Some(v) = parse_adjust_delta(s, state.file_scroll as i32, 3, 0, max_scroll as i32) {
        state.file_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    state.set_status(format!("Files scroll {}/{}", state.file_scroll, max_scroll), false);
    SemanticOutcome::Ok
}

fn handle_preview_scroll(state: &mut BoxStudioState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let total = wrap_preview_lines(&state.active_preview_text(), PREVIEW_WRAP_COLS).len();
    let max_scroll = total.saturating_sub(VISIBLE_PREVIEW_LINES);
    if verb_eq(s, "up") {
        state.scroll_preview(-4);
    } else if verb_eq(s, "down") {
        state.scroll_preview(4);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.scroll_preview(-(VISIBLE_PREVIEW_LINES as i32));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.scroll_preview(VISIBLE_PREVIEW_LINES as i32);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        state.preview_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        state.preview_scroll = max_scroll;
    } else if let Some(v) = parse_adjust_delta(s, state.preview_scroll as i32, 4, 0, max_scroll as i32) {
        state.preview_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    state.set_status(format!("Preview scroll {}/{}", state.preview_scroll, max_scroll), false);
    SemanticOutcome::Ok
}

fn parse_vcpu_adjust(cur: u32, raw: &str) -> Option<u32> {
    let clean = raw
        .trim()
        .strip_suffix("vcpu")
        .or_else(|| raw.trim().strip_suffix("VCPU"))
        .unwrap_or(raw.trim())
        .trim();
    parse_adjust_delta(clean, cur as i32, 1, MIN_VCPUS as i32, MAX_VCPUS as i32).map(|v| v as u32)
}

fn parse_ram_adjust(cur: u32, raw: &str) -> Option<u32> {
    let clean = raw
        .trim()
        .strip_suffix("MiB")
        .or_else(|| raw.trim().strip_suffix("mib"))
        .or_else(|| raw.trim().strip_suffix('M'))
        .or_else(|| raw.trim().strip_suffix('m'))
        .unwrap_or(raw.trim())
        .trim();
    parse_adjust_delta(clean, cur as i32, 64, MIN_RAM_MIB as i32, MAX_RAM_MIB as i32)
        .map(|v| v as u32)
}

fn parse_disk_adjust(cur: u32, raw: &str) -> Option<u32> {
    let clean = raw
        .trim()
        .strip_suffix("MiB")
        .or_else(|| raw.trim().strip_suffix("mib"))
        .or_else(|| raw.trim().strip_suffix('M'))
        .or_else(|| raw.trim().strip_suffix('m'))
        .unwrap_or(raw.trim())
        .trim();
    parse_adjust_delta(clean, cur as i32, 64, MIN_DISK_MIB as i32, MAX_DISK_MIB as i32)
        .map(|v| v as u32)
}

fn parse_sample_kind(raw: &str) -> Option<SampleKind> {
    let s = raw.trim();
    if verb_eq(s, "qcow2") {
        Some(SampleKind::Qcow2)
    } else if verb_eq(s, "fat32") || verb_eq(s, "vbr") {
        Some(SampleKind::Fat32)
    } else if verb_eq(s, "gpt") || verb_eq(s, "mbr") || verb_eq(s, "gpt_mbr") || verb_eq(s, "gpt/mbr") {
        Some(SampleKind::GptMbr)
    } else if verb_eq(s, "elf64") || verb_eq(s, "elf") {
        Some(SampleKind::Elf64)
    } else if verb_eq(s, "fmpk") || verb_eq(s, "fmp") {
        Some(SampleKind::Fmpk)
    } else {
        None
    }
}

fn parse_bool_override(raw: &str) -> Option<Option<bool>> {
    let s = raw.trim();
    if s.is_empty() || verb_eq(s, "toggle") {
        Some(None)
    } else if verb_eq(s, "on") || verb_eq(s, "true") || s == "1" {
        Some(Some(true))
    } else if verb_eq(s, "off") || verb_eq(s, "false") || s == "0" {
        Some(Some(false))
    } else {
        None
    }
}

/// Execute a Semantic Control v3 command string against BoxStudio Pro state.
pub fn execute_command(
    state: &mut BoxStudioState,
    raw: &str,
    eff: &mut SemanticEffects,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    let ts = now_ms();

    if verb_eq(verb, "tab") {
        let a = args.trim();
        let next = if verb_eq(a, "profiles") || verb_eq(a, "wizard") {
            AppTab::Profiles
        } else if verb_eq(a, "inspector") || verb_eq(a, "inspect") {
            AppTab::Inspector
        } else if verb_eq(a, "preview") || verb_eq(a, "qemu") || verb_eq(a, "audit") {
            AppTab::Preview
        } else {
            return SemanticOutcome::Unsupported;
        };
        state.tab = next;
        state.focus = FocusField::None;
        state.set_status(format!("Switched tab -> {}", next.title()), false);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "tab", next.title(), a);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "profile.new") {
        let tier = if args.trim().is_empty() {
            VmTier::Custom
        } else {
            match VmTier::from_str(args) {
                Some(t) => t,
                None => return SemanticOutcome::Unsupported,
            }
        };
        state.create_profile_from_tier(tier);
        let nm = state.active_profile().name.clone();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "profile.new", tier.as_str(), &nm);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "profile.clone") {
        state.clone_selected_profile();
        let nm = state.active_profile().name.clone();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "profile.clone", &nm, "cloned");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "profile.delete") {
        if state.delete_selected_profile() {
            let rem = state.profiles.len();
            state.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "profile.delete",
                "profile",
                &format!("remaining={rem}"),
            );
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "profile.select") {
        let a = unquote(args);
        if a.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let target_idx = if let Ok(idx) = a.parse::<usize>() {
            (idx < state.profiles.len()).then_some(idx)
        } else {
            let needle = a.to_ascii_lowercase();
            state.profiles.iter().position(|p| {
                p.id.to_ascii_lowercase() == needle
                    || p.name.to_ascii_lowercase().contains(&needle)
            })
        };
        let Some(idx) = target_idx else {
            return SemanticOutcome::Unsupported;
        };
        state.select_profile(idx);
        let nm = state.active_profile().name.clone();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "profile.select", &nm, a);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "profile.scroll") {
        let out = handle_profiles_scroll(state, args);
        if out == SemanticOutcome::Ok {
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "profile.scroll", "profiles", args.trim());
        }
        return out;
    }

    if verb_eq(verb, "profile.name") {
        let val = unquote(args);
        if val.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let p = state.active_profile_mut();
        p.name = String::from(val);
        p.sync_id_from_name();
        let id = p.id.clone();
        state.set_status(format!("Renamed profile -> {val}"), false);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "profile.name", &id, val);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "profile.image") {
        let val = unquote(args);
        if val.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.active_profile_mut().image_path = String::from(val);
        state.set_status(format!("Disk image path -> {val}"), false);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "profile.image", "image_path", val);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "profile.shared") {
        let val = unquote(args);
        if val.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.active_profile_mut().shared_folder = String::from(val);
        state.set_status(format!("Shared 9p path -> {val}"), false);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "profile.shared", "shared_folder", val);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "vcpu") {
        let Some(v) = parse_vcpu_adjust(state.active_profile().vcpus, args) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_vcpus(v);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "vcpu", "vcpus", &format!("{v}"));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "ram") {
        let Some(v) = parse_ram_adjust(state.active_profile().ram_mib, args) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_ram(v);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "ram", "ram_mib", &format!("{v}"));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "disk") {
        let Some(v) = parse_disk_adjust(state.active_profile().disk_mib, args) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_disk(v);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "disk", "disk_mib", &format!("{v}"));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "format") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") || verb_eq(a, "cycle") {
            state.cycle_disk_format();
        } else if let Some(fmt) = DiskFormat::from_str(a) {
            state.active_profile_mut().disk_format = fmt;
            state.set_status(format!("Disk format -> {}", fmt.label()), false);
        } else {
            return SemanticOutcome::Unsupported;
        }
        let lbl = state.active_profile().disk_format.label();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "format", "disk_format", lbl);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tier") {
        let Some(t) = VmTier::from_str(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_tier(t);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "tier", t.as_str(), t.label());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "display") {
        let Some(d) = DisplayMode::from_str(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_display(d);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "display", d.as_str(), d.label());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "network") {
        let Some(n) = NetworkMode::from_str(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_network(n);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "network", n.as_str(), n.label());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "boot") {
        let Some(b) = BootMode::from_str(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_boot_mode(b);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "boot", b.as_str(), b.label());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "toggle") {
        let (flag, rest) = parse_command_line(args);
        let Some(override_val) = parse_bool_override(rest) else {
            return SemanticOutcome::Unsupported;
        };
        if verb_eq(flag, "virtio-blk") || verb_eq(flag, "virtio_blk") || verb_eq(flag, "virtio") {
            match override_val {
                Some(b) => {
                    state.active_profile_mut().virtio_blk = b;
                    state.set_status(
                        format!("VirtIO-blk -> {}", if b { "ON" } else { "OFF" }),
                        false,
                    );
                }
                None => state.toggle_virtio_blk(),
            }
            let v = state.active_profile().virtio_blk;
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "toggle", "virtio-blk", if v { "on" } else { "off" });
            return SemanticOutcome::Ok;
        }
        if verb_eq(flag, "shared-9p") || verb_eq(flag, "shared_9p") || verb_eq(flag, "9p") {
            match override_val {
                Some(b) => {
                    state.active_profile_mut().shared_folder_enabled = b;
                    state.set_status(
                        format!("Shared 9p folder -> {}", if b { "ON" } else { "OFF" }),
                        false,
                    );
                }
                None => state.toggle_shared_folder(),
            }
            let v = state.active_profile().shared_folder_enabled;
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "toggle", "shared-9p", if v { "on" } else { "off" });
            return SemanticOutcome::Ok;
        }
        if verb_eq(flag, "serial-mcp") || verb_eq(flag, "serial_mcp") || verb_eq(flag, "mcp") {
            match override_val {
                Some(b) => {
                    state.active_profile_mut().serial_mcp = b;
                    state.set_status(
                        format!("Serial MCP console -> {}", if b { "ON" } else { "OFF" }),
                        false,
                    );
                }
                None => state.toggle_serial_mcp(),
            }
            let v = state.active_profile().serial_mcp;
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "toggle", "serial-mcp", if v { "on" } else { "off" });
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "scan") {
        let dir = parse_kv_arg(args, "dir").unwrap_or_else(|| unquote(args));
        if !dir.is_empty() {
            state.scan_dir = String::from(dir);
        }
        state.tab = AppTab::Inspector;
        eff.scan_home = true;
        let scan_dir = state.scan_dir.clone();
        state.set_status(format!("Queued directory scan: {scan_dir}"), false);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "scan", &scan_dir, "queued");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "inspect.sample") {
        let Some(sample) = parse_sample_kind(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.inspect_sample(sample);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "inspect.sample", sample.label(), sample.sample_path());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "inspect.file") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if idx >= state.scanned_files.len() {
            return SemanticOutcome::Unsupported;
        }
        state.tab = AppTab::Inspector;
        eff.inspect_file_idx = Some(idx);
        let path = state.scanned_files[idx].path.clone();
        state.set_status(format!("Queued inspection of {path}"), false);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "inspect.file", &path, &format!("idx={idx}"));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "files.scroll") {
        let out = handle_files_scroll(state, args);
        if out == SemanticOutcome::Ok {
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "files.scroll", "files", args.trim());
        }
        return out;
    }

    if verb_eq(verb, "import.json") {
        eff.import_json = true;
        state.set_status(String::from("Queued .box.json profile import"), false);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "import.json", "profile", "queued");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "preview") {
        let a = args.trim();
        let mode = if a.is_empty() || verb_eq(a, "qemu") || verb_eq(a, "sh") {
            PreviewMode::QemuScript
        } else if verb_eq(a, "json") || verb_eq(a, "box") {
            PreviewMode::JsonProfile
        } else if verb_eq(a, "md") || verb_eq(a, "markdown") || verb_eq(a, "audit") {
            PreviewMode::MarkdownAudit
        } else {
            return SemanticOutcome::Unsupported;
        };
        state.tab = AppTab::Preview;
        state.preview_mode = mode;
        state.preview_scroll = 0;
        state.set_status(format!("Preview -> {}", mode.label()), false);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "preview", mode.label(), a);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "preview.scroll") {
        let out = handle_preview_scroll(state, args);
        if out == SemanticOutcome::Ok {
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "preview.scroll", "preview", args.trim());
        }
        return out;
    }

    if verb_eq(verb, "preview.copy") {
        eff.copy_preview = true;
        state.set_status(String::from("Queued clipboard copy of active preview"), false);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "preview.copy", state.preview_mode.label(), "queued");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export") {
        let a = args.trim();
        let kind = if verb_eq(a, "json") || verb_eq(a, "box") || verb_eq(a, "box.json") {
            ExportKind::Json
        } else if verb_eq(a, "sh") || verb_eq(a, "qemu") {
            ExportKind::QemuSh
        } else if verb_eq(a, "md") || verb_eq(a, "markdown") {
            ExportKind::AuditMd
        } else if verb_eq(a, "pdf") {
            ExportKind::AuditPdf
        } else {
            return SemanticOutcome::Unsupported;
        };
        eff.export = Some(kind);
        state.set_status(format!("Queued export ({a})"), false);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "export", a, "queued");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "validate") {
        let feas = validate_profile(state.active_profile());
        let top = feas
            .items
            .first()
            .map(|i| i.message.as_str())
            .unwrap_or("Ready");
        state.set_status(
            format!(
                "Feasibility [{}] (host est {} MiB): {}",
                feas.badge(),
                feas.host_ram_est_mib,
                top
            ),
            !feas.is_bootable(),
        );
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "validate", feas.badge(), top);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        state.set_status(
            String::from("Cmds: tab profile.* vcpu ram disk format tier display network boot toggle scan inspect.* preview.* export validate"),
            false,
        );
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "help", "commands", &format!("{}", COMMANDS.len()));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(state);
        state.set_status(
            format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len()),
            false,
        );
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "schema", "v3", &format!("{}B", js.len()));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let p = state.active_profile();
        let pid = p.id.clone();
        let feas = validate_profile(p);
        let msg = format!(
            "{} | {} [{}] | {} | {} profiles | tab={}",
            p.name,
            p.tier.label(),
            feas.badge(),
            p.short_spec(),
            state.profiles.len(),
            state.tab.title()
        );
        state.set_status(msg.clone(), false);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "status", &pid, &msg);
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

pub fn handle_semantic_act(
    state: &mut BoxStudioState,
    node_id: u32,
    action: SemanticAction<'_>,
    eff: &mut SemanticEffects,
) -> SemanticOutcome {
    // Root Command/Action Controller (NID_APP_CTL = 1)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, cmd, eff)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    match node_id {
        // Tabs
        ID_TAB_PROFILES => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.tab = AppTab::Profiles;
                state.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_TAB_INSPECTOR => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.tab = AppTab::Inspector;
                state.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_TAB_PREVIEW => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.tab = AppTab::Preview;
                state.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Exports
        ID_BTN_EXPORT_JSON => match action {
            SemanticAction::Invoke => {
                eff.export = Some(ExportKind::Json);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_EXPORT_SH => match action {
            SemanticAction::Invoke => {
                eff.export = Some(ExportKind::QemuSh);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_EXPORT_MD => match action {
            SemanticAction::Invoke => {
                eff.export = Some(ExportKind::AuditMd);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_EXPORT_PDF => match action {
            SemanticAction::Invoke => {
                eff.export = Some(ExportKind::AuditPdf);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        // Sidebar Profile CRUD, ScrollArea, Rows, Wizard & Quick Inspector
        ID_BTN_NEW_PROFILE => match action {
            SemanticAction::Invoke => {
                state.create_profile_from_tier(VmTier::Custom);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_CLONE_PROFILE => match action {
            SemanticAction::Invoke => {
                state.clone_selected_profile();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_DELETE_PROFILE => match action {
            SemanticAction::Invoke => {
                state.delete_selected_profile();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_LIST_PROFILES => match action {
            SemanticAction::Scroll(arg) => handle_profiles_scroll(state, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (ID_PROFILE_ROW_BASE..ID_PROFILE_ROW_BASE + VISIBLE_PROFILES as u32).contains(&id) => {
            if let SemanticAction::Scroll(arg) = action {
                return handle_profiles_scroll(state, arg);
            }
            let idx = state.profile_scroll + (id - ID_PROFILE_ROW_BASE) as usize;
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    if state.select_profile(idx) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        ID_WIZARD_CONSOLE => match action {
            SemanticAction::Invoke => {
                state.create_profile_from_tier(VmTier::Console);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_WIZARD_SLIM => match action {
            SemanticAction::Invoke => {
                state.create_profile_from_tier(VmTier::Slim);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_WIZARD_FULL => match action {
            SemanticAction::Invoke => {
                state.create_profile_from_tier(VmTier::Full);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_WIZARD_CUSTOM => match action {
            SemanticAction::Invoke => {
                state.create_profile_from_tier(VmTier::Custom);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_QUICK_SCAN => match action {
            SemanticAction::Invoke => {
                state.tab = AppTab::Inspector;
                eff.scan_home = true;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_SAMPLE_QCOW2 => match action {
            SemanticAction::Invoke => {
                state.inspect_sample(SampleKind::Qcow2);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_SAMPLE_FAT32 => match action {
            SemanticAction::Invoke => {
                state.inspect_sample(SampleKind::Fat32);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_SAMPLE_GPT => match action {
            SemanticAction::Invoke => {
                state.inspect_sample(SampleKind::GptMbr);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_SAMPLE_ELF64 => match action {
            SemanticAction::Invoke => {
                state.inspect_sample(SampleKind::Elf64);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_SAMPLE_FMPK => match action {
            SemanticAction::Invoke => {
                state.inspect_sample(SampleKind::Fmpk);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        // Textboxes
        ID_INPUT_NAME => match action {
            SemanticAction::Focus => {
                state.focus = FocusField::ProfileName;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                let p = state.active_profile_mut();
                p.name = String::from(val.trim());
                p.sync_id_from_name();
                state.focus = FocusField::ProfileName;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_DISK_FORMAT => match action {
            SemanticAction::Invoke => {
                state.cycle_disk_format();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_INPUT_IMAGE_PATH => match action {
            SemanticAction::Focus => {
                state.focus = FocusField::ImagePath;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                state.active_profile_mut().image_path = String::from(val.trim());
                state.focus = FocusField::ImagePath;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_INPUT_SHARED_FOLDER => match action {
            SemanticAction::Focus => {
                state.focus = FocusField::SharedFolder;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                state.active_profile_mut().shared_folder = String::from(val.trim());
                state.focus = FocusField::SharedFolder;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Resource controls & Sliders (CAP_ADJUST | CAP_SET_VALUE)
        ID_BTN_VCPU_DEC => match action {
            SemanticAction::Invoke => {
                state.adjust_vcpus(-1);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_VAL_VCPU => match action {
            SemanticAction::Adjust(s) | SemanticAction::SetValue(s) => {
                if let Some(v) = parse_vcpu_adjust(state.active_profile().vcpus, s) {
                    state.set_vcpus(v);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_VCPU_INC => match action {
            SemanticAction::Invoke => {
                state.adjust_vcpus(1);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_VCPU_2 => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_vcpus(2);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_VCPU_4 => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_vcpus(4);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_VCPU_8 => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_vcpus(8);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        ID_BTN_RAM_DEC => match action {
            SemanticAction::Invoke => {
                state.adjust_ram(-64);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_VAL_RAM => match action {
            SemanticAction::Adjust(s) | SemanticAction::SetValue(s) => {
                if let Some(v) = parse_ram_adjust(state.active_profile().ram_mib, s) {
                    state.set_ram(v);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_RAM_INC => match action {
            SemanticAction::Invoke => {
                state.adjust_ram(64);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_RAM_256 => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_ram(256);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_RAM_512 => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_ram(512);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_RAM_2048 => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_ram(2048);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        ID_BTN_DISK_DEC => match action {
            SemanticAction::Invoke => {
                state.adjust_disk(-64);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_VAL_DISK => match action {
            SemanticAction::Adjust(s) | SemanticAction::SetValue(s) => {
                if let Some(v) = parse_disk_adjust(state.active_profile().disk_mib, s) {
                    state.set_disk(v);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_DISK_INC => match action {
            SemanticAction::Invoke => {
                state.adjust_disk(64);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_DISK_40 => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_disk(40);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_DISK_160 => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_disk(160);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_DISK_768 => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_disk(768);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        // Tier / Display / Network / Boot / Checkboxes
        ID_BTN_TIER_CONSOLE => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_tier(VmTier::Console);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_TIER_SLIM => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_tier(VmTier::Slim);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_TIER_FULL => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_tier(VmTier::Full);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_TIER_CUSTOM => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_tier(VmTier::Custom);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        ID_BTN_DISP_HEADLESS => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_display(DisplayMode::Headless);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_DISP_VIRTIO => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_display(DisplayMode::VirtioGpu);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_DISP_VGA => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_display(DisplayMode::Vga);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        ID_BTN_NET_NAT => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_network(NetworkMode::IsolatedNat);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_NET_SLIRP => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_network(NetworkMode::UserSlirp);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_NET_OFFLINE => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_network(NetworkMode::Offline);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        ID_BTN_BOOT_UEFI => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_boot_mode(BootMode::UefiOvmf);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_BOOT_KERNEL => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_boot_mode(BootMode::DirectKernel);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        ID_CHK_VIRTIO_BLK => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_virtio_blk();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_CHK_SHARED_9P => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_shared_folder();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_CHK_SERIAL_MCP => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_serial_mcp();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_OPEN_PREVIEW => match action {
            SemanticAction::Invoke => {
                state.tab = AppTab::Preview;
                state.preview_mode = PreviewMode::QemuScript;
                state.preview_scroll = 0;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        // Inspector tab controls
        ID_INPUT_SCAN_DIR => match action {
            SemanticAction::Focus => {
                state.focus = FocusField::ScanDir;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                state.scan_dir = String::from(val.trim());
                state.focus = FocusField::ScanDir;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_RUN_SCAN => match action {
            SemanticAction::Invoke => {
                eff.scan_home = true;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_IMPORT_JSON => match action {
            SemanticAction::Invoke => {
                eff.import_json = true;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_FILES_UP => match action {
            SemanticAction::Invoke => {
                state.scroll_files(-3);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_files_scroll(state, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_FILES_DOWN => match action {
            SemanticAction::Invoke => {
                state.scroll_files(3);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_files_scroll(state, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_SCROLL_FILES => match action {
            SemanticAction::Scroll(arg) => handle_files_scroll(state, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (ID_FILE_ROW_BASE..ID_FILE_ROW_BASE + VISIBLE_FILES as u32).contains(&id) => {
            if let SemanticAction::Scroll(arg) = action {
                return handle_files_scroll(state, arg);
            }
            let idx = state.file_scroll + (id - ID_FILE_ROW_BASE) as usize;
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    if idx < state.scanned_files.len() {
                        eff.inspect_file_idx = Some(idx);
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        // Preview tab controls
        ID_BTN_PREV_QEMU => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.preview_mode = PreviewMode::QemuScript;
                state.preview_scroll = 0;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_PREV_JSON => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.preview_mode = PreviewMode::JsonProfile;
                state.preview_scroll = 0;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_PREV_MD => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.preview_mode = PreviewMode::MarkdownAudit;
                state.preview_scroll = 0;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_COPY_PREVIEW => match action {
            SemanticAction::Invoke => {
                eff.copy_preview = true;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_PREV_UP => match action {
            SemanticAction::Invoke => {
                state.scroll_preview(-4);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_preview_scroll(state, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_PREV_DOWN => match action {
            SemanticAction::Invoke => {
                state.scroll_preview(4);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_preview_scroll(state, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_DOC_PREVIEW => match action {
            SemanticAction::Scroll(arg) => handle_preview_scroll(state, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        _ => SemanticOutcome::NotFound,
    }
}
