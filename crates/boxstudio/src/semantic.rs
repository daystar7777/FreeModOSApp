//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for BoxStudio Pro.
//!
//! Exposes 55+ labeled interactive controls on the main Profiles & Wizard view (all within
//! `MAX_NODES = 96` and validated strictly inside `900x600`), plus full Image Inspector
//! and QEMU/Audit Preview semantic coverage.

use alloc::format;
use alloc::string::String;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use gui_core::Rect;

use crate::engine::{
    layout, AppTab, BoxStudioState, ExportKind, FocusField, PreviewMode, VISIBLE_FILES,
    VISIBLE_PROFILES,
};
use crate::inspector::SampleKind;
use crate::model::{validate_profile, BootMode, DisplayMode, NetworkMode, VmTier};

// ===========================================================================
// Stable Semantic Node IDs
// ===========================================================================

// Top Header Tabs & Exports (10..=16)
pub const ID_TAB_PROFILES: u32 = 10;
pub const ID_TAB_INSPECTOR: u32 = 11;
pub const ID_TAB_PREVIEW: u32 = 12;
pub const ID_BTN_EXPORT_JSON: u32 = 13;
pub const ID_BTN_EXPORT_SH: u32 = 14;
pub const ID_BTN_EXPORT_MD: u32 = 15;
pub const ID_BTN_EXPORT_PDF: u32 = 16;

// Left Sidebar Profile CRUD, List, Guided Wizard & Quick Inspector (20..=42)
pub const ID_BTN_NEW_PROFILE: u32 = 20;
pub const ID_BTN_CLONE_PROFILE: u32 = 21;
pub const ID_BTN_DELETE_PROFILE: u32 = 22;
pub const ID_PROFILE_ROW_BASE: u32 = 24; // 24..=28 (5 visible rows)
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
pub const ID_FILE_ROW_BASE: u32 = 106; // 106..=117 (12 visible rows)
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

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SemanticEffects {
    pub scan_home: bool,
    pub inspect_file_idx: Option<usize>,
    pub import_json: bool,
    pub export: Option<ExportKind>,
    pub copy_preview: bool,
}

pub fn build_semantic_tree(state: &BoxStudioState) -> SemanticTree {
    let mut tree = SemanticTree::new();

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

    let vis_p = state
        .profiles
        .len()
        .saturating_sub(state.profile_scroll)
        .min(VISIBLE_PROFILES);
    for i in 0..vis_p {
        let idx = state.profile_scroll + i;
        let prof = &state.profiles[idx];
        tree.list_item(
            ID_PROFILE_ROW_BASE + i as u32,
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
    let p = state.active_profile();
    match state.tab {
        AppTab::Profiles => {
            let feas = validate_profile(p);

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

            // vCPU
            tree.button(ID_BTN_VCPU_DEC, layout::BTN_VCPU_DEC, "Decrease vCPU", p.vcpus > 1, false);
            tree.textbox(
                ID_VAL_VCPU,
                layout::BOX_VCPU_VAL,
                "vCPU Cores",
                &format!("{}", p.vcpus),
                false,
            );
            tree.button(ID_BTN_VCPU_INC, layout::BTN_VCPU_INC, "Increase vCPU", p.vcpus < 16, false);
            tree.button(ID_BTN_VCPU_2, layout::BTN_VCPU_2, "Set 2 vCPU", true, p.vcpus == 2);
            tree.button(ID_BTN_VCPU_4, layout::BTN_VCPU_4, "Set 4 vCPU", true, p.vcpus == 4);
            tree.button(ID_BTN_VCPU_8, layout::BTN_VCPU_8, "Set 8 vCPU", true, p.vcpus == 8);

            // RAM
            tree.button(ID_BTN_RAM_DEC, layout::BTN_RAM_DEC, "Decrease RAM MiB", p.ram_mib > 128, false);
            tree.textbox(
                ID_VAL_RAM,
                layout::BOX_RAM_VAL,
                "RAM MiB",
                &format!("{}", p.ram_mib),
                false,
            );
            tree.button(ID_BTN_RAM_INC, layout::BTN_RAM_INC, "Increase RAM MiB", p.ram_mib < 8192, false);
            tree.button(ID_BTN_RAM_256, layout::BTN_RAM_256, "Set RAM 256 MiB", true, p.ram_mib == 256);
            tree.button(ID_BTN_RAM_512, layout::BTN_RAM_512, "Set RAM 512 MiB", true, p.ram_mib == 512);
            tree.button(ID_BTN_RAM_2048, layout::BTN_RAM_2048, "Set RAM 2048 MiB", true, p.ram_mib == 2048);

            // Disk
            tree.button(ID_BTN_DISK_DEC, layout::BTN_DISK_DEC, "Decrease Disk MiB", p.disk_mib > 40, false);
            tree.textbox(
                ID_VAL_DISK,
                layout::BOX_DISK_VAL,
                "Disk Size MiB",
                &format!("{}", p.disk_mib),
                false,
            );
            tree.button(ID_BTN_DISK_INC, layout::BTN_DISK_INC, "Increase Disk MiB", p.disk_mib < 32768, false);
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

            let fvis = state
                .scanned_files
                .len()
                .saturating_sub(state.file_scroll)
                .min(VISIBLE_FILES);
            for i in 0..fvis {
                let idx = state.file_scroll + i;
                let f = &state.scanned_files[idx];
                tree.list_item(
                    ID_FILE_ROW_BASE + i as u32,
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
            let wrapped = crate::engine::wrap_preview_lines(
                &state.active_preview_text(),
                crate::engine::PREVIEW_WRAP_COLS,
            );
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

pub fn handle_semantic_act(
    state: &mut BoxStudioState,
    node_id: u32,
    action: SemanticAction<'_>,
    eff: &mut SemanticEffects,
) -> SemanticOutcome {
    match node_id {
        // Tabs
        ID_TAB_PROFILES => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.tab = AppTab::Profiles;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_TAB_INSPECTOR => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.tab = AppTab::Inspector;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_TAB_PREVIEW => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.tab = AppTab::Preview;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Exports
        ID_BTN_EXPORT_JSON => {
            eff.export = Some(ExportKind::Json);
            SemanticOutcome::Ok
        }
        ID_BTN_EXPORT_SH => {
            eff.export = Some(ExportKind::QemuSh);
            SemanticOutcome::Ok
        }
        ID_BTN_EXPORT_MD => {
            eff.export = Some(ExportKind::AuditMd);
            SemanticOutcome::Ok
        }
        ID_BTN_EXPORT_PDF => {
            eff.export = Some(ExportKind::AuditPdf);
            SemanticOutcome::Ok
        }

        // Sidebar Profile CRUD & Wizard & Quick Inspector
        ID_BTN_NEW_PROFILE => {
            state.create_profile_from_tier(VmTier::Custom);
            SemanticOutcome::Ok
        }
        ID_BTN_CLONE_PROFILE => {
            state.clone_selected_profile();
            SemanticOutcome::Ok
        }
        ID_BTN_DELETE_PROFILE => {
            state.delete_selected_profile();
            SemanticOutcome::Ok
        }
        id if (ID_PROFILE_ROW_BASE..ID_PROFILE_ROW_BASE + VISIBLE_PROFILES as u32).contains(&id) => {
            let idx = state.profile_scroll + (id - ID_PROFILE_ROW_BASE) as usize;
            if state.select_profile(idx) {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        ID_WIZARD_CONSOLE => {
            state.create_profile_from_tier(VmTier::Console);
            SemanticOutcome::Ok
        }
        ID_WIZARD_SLIM => {
            state.create_profile_from_tier(VmTier::Slim);
            SemanticOutcome::Ok
        }
        ID_WIZARD_FULL => {
            state.create_profile_from_tier(VmTier::Full);
            SemanticOutcome::Ok
        }
        ID_WIZARD_CUSTOM => {
            state.create_profile_from_tier(VmTier::Custom);
            SemanticOutcome::Ok
        }
        ID_BTN_QUICK_SCAN => {
            state.tab = AppTab::Inspector;
            eff.scan_home = true;
            SemanticOutcome::Ok
        }
        ID_BTN_SAMPLE_QCOW2 => {
            state.inspect_sample(SampleKind::Qcow2);
            SemanticOutcome::Ok
        }
        ID_BTN_SAMPLE_FAT32 => {
            state.inspect_sample(SampleKind::Fat32);
            SemanticOutcome::Ok
        }
        ID_BTN_SAMPLE_GPT => {
            state.inspect_sample(SampleKind::GptMbr);
            SemanticOutcome::Ok
        }
        ID_BTN_SAMPLE_ELF64 => {
            state.inspect_sample(SampleKind::Elf64);
            SemanticOutcome::Ok
        }
        ID_BTN_SAMPLE_FMPK => {
            state.inspect_sample(SampleKind::Fmpk);
            SemanticOutcome::Ok
        }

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
        ID_BTN_DISK_FORMAT => {
            state.cycle_disk_format();
            SemanticOutcome::Ok
        }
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

        // Resource controls
        ID_BTN_VCPU_DEC => {
            state.adjust_vcpus(-1);
            SemanticOutcome::Ok
        }
        ID_VAL_VCPU => match action {
            SemanticAction::SetValue(s) => {
                if let Ok(v) = s.trim().parse::<u32>() {
                    state.set_vcpus(v);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_VCPU_INC => {
            state.adjust_vcpus(1);
            SemanticOutcome::Ok
        }
        ID_BTN_VCPU_2 => {
            state.set_vcpus(2);
            SemanticOutcome::Ok
        }
        ID_BTN_VCPU_4 => {
            state.set_vcpus(4);
            SemanticOutcome::Ok
        }
        ID_BTN_VCPU_8 => {
            state.set_vcpus(8);
            SemanticOutcome::Ok
        }

        ID_BTN_RAM_DEC => {
            state.adjust_ram(-64);
            SemanticOutcome::Ok
        }
        ID_VAL_RAM => match action {
            SemanticAction::SetValue(s) => {
                if let Ok(v) = s.trim().parse::<u32>() {
                    state.set_ram(v);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_RAM_INC => {
            state.adjust_ram(64);
            SemanticOutcome::Ok
        }
        ID_BTN_RAM_256 => {
            state.set_ram(256);
            SemanticOutcome::Ok
        }
        ID_BTN_RAM_512 => {
            state.set_ram(512);
            SemanticOutcome::Ok
        }
        ID_BTN_RAM_2048 => {
            state.set_ram(2048);
            SemanticOutcome::Ok
        }

        ID_BTN_DISK_DEC => {
            state.adjust_disk(-64);
            SemanticOutcome::Ok
        }
        ID_VAL_DISK => match action {
            SemanticAction::SetValue(s) => {
                if let Ok(v) = s.trim().parse::<u32>() {
                    state.set_disk(v);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_DISK_INC => {
            state.adjust_disk(64);
            SemanticOutcome::Ok
        }
        ID_BTN_DISK_40 => {
            state.set_disk(40);
            SemanticOutcome::Ok
        }
        ID_BTN_DISK_160 => {
            state.set_disk(160);
            SemanticOutcome::Ok
        }
        ID_BTN_DISK_768 => {
            state.set_disk(768);
            SemanticOutcome::Ok
        }

        // Tier / Display / Network / Boot / Checkboxes
        ID_BTN_TIER_CONSOLE => {
            state.set_tier(VmTier::Console);
            SemanticOutcome::Ok
        }
        ID_BTN_TIER_SLIM => {
            state.set_tier(VmTier::Slim);
            SemanticOutcome::Ok
        }
        ID_BTN_TIER_FULL => {
            state.set_tier(VmTier::Full);
            SemanticOutcome::Ok
        }
        ID_BTN_TIER_CUSTOM => {
            state.set_tier(VmTier::Custom);
            SemanticOutcome::Ok
        }

        ID_BTN_DISP_HEADLESS => {
            state.set_display(DisplayMode::Headless);
            SemanticOutcome::Ok
        }
        ID_BTN_DISP_VIRTIO => {
            state.set_display(DisplayMode::VirtioGpu);
            SemanticOutcome::Ok
        }
        ID_BTN_DISP_VGA => {
            state.set_display(DisplayMode::Vga);
            SemanticOutcome::Ok
        }

        ID_BTN_NET_NAT => {
            state.set_network(NetworkMode::IsolatedNat);
            SemanticOutcome::Ok
        }
        ID_BTN_NET_SLIRP => {
            state.set_network(NetworkMode::UserSlirp);
            SemanticOutcome::Ok
        }
        ID_BTN_NET_OFFLINE => {
            state.set_network(NetworkMode::Offline);
            SemanticOutcome::Ok
        }

        ID_BTN_BOOT_UEFI => {
            state.set_boot_mode(BootMode::UefiOvmf);
            SemanticOutcome::Ok
        }
        ID_BTN_BOOT_KERNEL => {
            state.set_boot_mode(BootMode::DirectKernel);
            SemanticOutcome::Ok
        }

        ID_CHK_VIRTIO_BLK => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_virtio_blk();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_CHK_SHARED_9P => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_shared_folder();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_CHK_SERIAL_MCP => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_serial_mcp();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_OPEN_PREVIEW => {
            state.tab = AppTab::Preview;
            state.preview_mode = PreviewMode::QemuScript;
            state.preview_scroll = 0;
            SemanticOutcome::Ok
        }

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
        ID_BTN_RUN_SCAN => {
            eff.scan_home = true;
            SemanticOutcome::Ok
        }
        ID_BTN_IMPORT_JSON => {
            eff.import_json = true;
            SemanticOutcome::Ok
        }
        ID_BTN_FILES_UP => {
            state.scroll_files(-3);
            SemanticOutcome::Ok
        }
        ID_BTN_FILES_DOWN => {
            state.scroll_files(3);
            SemanticOutcome::Ok
        }
        id if (ID_FILE_ROW_BASE..ID_FILE_ROW_BASE + VISIBLE_FILES as u32).contains(&id) => {
            let idx = state.file_scroll + (id - ID_FILE_ROW_BASE) as usize;
            if idx < state.scanned_files.len() {
                eff.inspect_file_idx = Some(idx);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }

        // Preview tab controls
        ID_BTN_PREV_QEMU => {
            state.preview_mode = PreviewMode::QemuScript;
            state.preview_scroll = 0;
            SemanticOutcome::Ok
        }
        ID_BTN_PREV_JSON => {
            state.preview_mode = PreviewMode::JsonProfile;
            state.preview_scroll = 0;
            SemanticOutcome::Ok
        }
        ID_BTN_PREV_MD => {
            state.preview_mode = PreviewMode::MarkdownAudit;
            state.preview_scroll = 0;
            SemanticOutcome::Ok
        }
        ID_BTN_COPY_PREVIEW => {
            eff.copy_preview = true;
            SemanticOutcome::Ok
        }
        ID_BTN_PREV_UP => {
            state.scroll_preview(-4);
            SemanticOutcome::Ok
        }
        ID_BTN_PREV_DOWN => {
            state.scroll_preview(4);
            SemanticOutcome::Ok
        }

        _ => SemanticOutcome::NotFound,
    }
}
