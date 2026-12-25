//! Crisp dark-glass `uitk` renderer for BoxStudio Pro (`no_std + alloc`, zero float).

use alloc::format;
use alloc::string::String;
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::{fonts, fonts::Weight, widgets};

use crate::engine::{
    layout, wrap_preview_lines, AppTab, BoxStudioState, ExportKind, FocusField, HitTarget,
    PreviewLineStyle, PreviewMode, VISIBLE_FILES, VISIBLE_PREVIEW_LINES, VISIBLE_PROFILES, WIN_H,
    WIN_W,
};
use crate::export::qemu_command_lines;
use crate::inspector::{format_bytes_human, SampleKind};
use crate::model::{
    validate_profile, BootMode, DisplayMode, NetworkMode, ValidationSeverity, VmTier,
};

// Palette — BoxStudio Pro Obsidian / Cyan / Emerald / Amber engineering theme
const BG_APP: Color = Color::rgb(13, 19, 31);
const BG_HEADER: Color = Color::rgb(18, 27, 44);
const BG_SIDEBAR: Color = Color::rgb(16, 23, 37);
const BG_CARD: Color = Color::rgb(22, 32, 50);
const BG_CARD_ALT: Color = Color::rgb(28, 40, 62);
const BG_WELL: Color = Color::rgb(10, 15, 25);
const BG_STATUS: Color = Color::rgb(11, 16, 27);

const BORDER: Color = Color::rgb(44, 61, 90);
const BORDER_BRIGHT: Color = Color::rgb(78, 108, 154);

const INK_PRI: Color = Color::rgb(241, 246, 252);
const INK_SEC: Color = Color::rgb(186, 204, 226);
const INK_MUTED: Color = Color::rgb(132, 152, 182);
const INK_DARK: Color = Color::rgb(12, 18, 30);

const CYAN_HI: Color = Color::rgb(56, 189, 248);
const CYAN_LO: Color = Color::rgb(2, 132, 199);
const CYAN_SOFT: Color = Color::rgb(18, 56, 86);

const EMERALD: Color = Color::rgb(52, 211, 153);
const EMERALD_BG: Color = Color::rgb(16, 62, 50);

const AMBER_HI: Color = Color::rgb(251, 191, 36);
const AMBER_LO: Color = Color::rgb(217, 119, 6);
const AMBER_BG: Color = Color::rgb(72, 48, 14);

const DANGER_HI: Color = Color::rgb(244, 63, 94);
const DANGER_BG: Color = Color::rgb(74, 18, 34);

const VIOLET: Color = Color::rgb(167, 139, 250);

const BTN_TOP: Color = Color::rgb(33, 46, 70);
const BTN_BOT: Color = Color::rgb(24, 34, 54);
const BTN_HOV_TOP: Color = Color::rgb(45, 63, 96);
const BTN_HOV_BOT: Color = Color::rgb(34, 49, 76);

#[derive(Debug, Default, Clone, Copy)]
pub struct PointerUi {
    pub hover: Option<HitTarget>,
    pub pressed: Option<HitTarget>,
}

#[inline]
fn text_cy(r: Rect) -> i32 {
    (r.top + r.bottom) / 2 - FONT_H / 2
}

fn draw_centered(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    w: Weight,
    px: u16,
    rect: Rect,
    text: &str,
    ink: Color,
) {
    let tw = fonts::text_width(w, px, text);
    let x = rect.left + ((rect.width() - tw) / 2).max(2);
    fonts::draw_text(surf, font, w, px, x, text_cy(rect), text, ink, rect);
}

#[allow(clippy::too_many_arguments)]
fn draw_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    px: u16,
    selected: bool,
    hovered: bool,
    accent: bool,
    disabled: bool,
) {
    let (top, bot, bdr, ink, weight) = if disabled {
        (BG_CARD, BG_CARD, BORDER, INK_MUTED, Weight::Regular)
    } else if accent {
        let (t, b) = if hovered {
            (AMBER_HI, AMBER_LO)
        } else {
            (Color::rgb(245, 158, 11), Color::rgb(180, 83, 9))
        };
        (t, b, AMBER_HI, INK_DARK, Weight::Bold)
    } else if selected {
        (CYAN_HI, CYAN_LO, CYAN_HI, INK_DARK, Weight::Bold)
    } else if hovered {
        (BTN_HOV_TOP, BTN_HOV_BOT, BORDER_BRIGHT, INK_PRI, Weight::Regular)
    } else {
        (BTN_TOP, BTN_BOT, BORDER, INK_SEC, Weight::Regular)
    };
    surf.fill_rounded_vgrad(rect, 5, top, bot);
    surf.draw_rounded_outline(rect, 5, bdr);
    draw_centered(surf, font, weight, px, rect, label, ink);
}

fn draw_textbox(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    placeholder: &str,
    value: &str,
    focused: bool,
    hovered: bool,
) {
    surf.fill_rounded_rect(rect, 5, BG_WELL);
    let bdr = if focused {
        CYAN_HI
    } else if hovered {
        BORDER_BRIGHT
    } else {
        BORDER
    };
    surf.draw_rounded_outline(rect, 5, bdr);
    let inner = Rect::new(rect.left + 8, rect.top + 2, rect.right - 8, rect.bottom - 2);
    let (txt, ink) = if value.is_empty() {
        (placeholder, INK_MUTED)
    } else {
        (value, INK_PRI)
    };
    let end_x = fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        inner.left,
        text_cy(inner),
        txt,
        ink,
        inner,
    );
    if focused {
        let cx = (end_x + 2).min(inner.right - 2);
        surf.fill_rect(Rect::from_xywh(cx, rect.top + 5, 2, rect.height() - 10), CYAN_HI);
    }
}

fn draw_checkbox(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    checked: bool,
    hovered: bool,
) {
    surf.fill_rounded_rect(rect, 5, if checked { CYAN_SOFT } else { BG_WELL });
    surf.draw_rounded_outline(
        rect,
        5,
        if checked {
            CYAN_HI
        } else if hovered {
            BORDER_BRIGHT
        } else {
            BORDER
        },
    );
    let box_r = Rect::from_xywh(rect.left + 6, rect.top + 6, 14, 14);
    surf.fill_rounded_rect(box_r, 3, if checked { EMERALD } else { BG_CARD });
    surf.draw_rounded_outline(box_r, 3, if checked { EMERALD } else { BORDER_BRIGHT });
    if checked {
        draw_centered(surf, font, Weight::Bold, 12, box_r, "x", INK_DARK);
    }
    let tr = Rect::new(rect.left + 24, rect.top, rect.right - 4, rect.bottom);
    fonts::draw_text(
        surf,
        font,
        if checked { Weight::Bold } else { Weight::Regular },
        12,
        tr.left,
        text_cy(tr),
        label,
        if checked { INK_PRI } else { INK_SEC },
        tr,
    );
}

fn tier_color(t: VmTier) -> Color {
    match t {
        VmTier::Console => EMERALD,
        VmTier::Slim => CYAN_HI,
        VmTier::Full => VIOLET,
        VmTier::Custom => AMBER_HI,
    }
}

pub fn paint(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &BoxStudioState,
    ptr: PointerUi,
    active: bool,
) {
    widgets::draw_window_frame(
        surf,
        font,
        "BoxStudio Pro  —  VM Profile Manager & Binary Image Inspector",
        active,
        true,
    );

    let body = Rect::new(1, crate::engine::TITLEBAR_H, WIN_W - 1, WIN_H - 1);
    surf.fill_rect(body, BG_APP);

    draw_header(surf, font, state, ptr);
    draw_sidebar(surf, font, state, ptr);

    match state.tab {
        AppTab::Profiles => draw_profiles_tab(surf, font, state, ptr),
        AppTab::Inspector => draw_inspector_tab(surf, font, state, ptr),
        AppTab::Preview => draw_preview_tab(surf, font, state, ptr),
    }

    draw_status_bar(surf, font, state);
}

fn draw_header(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &BoxStudioState, ptr: PointerUi) {
    let hdr = layout::HEADER_BAR;
    surf.fill_rect(hdr, BG_HEADER);
    surf.fill_rect(Rect::new(hdr.left, hdr.bottom - 1, hdr.right, hdr.bottom), BORDER);

    for t in AppTab::ALL {
        let r = layout::tab_rect(t);
        let sel = state.tab == t;
        let hov = ptr.hover == Some(HitTarget::Tab(t));
        if sel {
            surf.fill_rounded_rect(r, 5, BG_CARD_ALT);
            surf.draw_rounded_outline(r, 5, CYAN_HI);
            surf.fill_rect(Rect::new(r.left + 10, r.bottom - 3, r.right - 10, r.bottom - 1), CYAN_HI);
        } else if hov {
            surf.fill_rounded_rect(r, 5, BG_CARD);
            surf.draw_rounded_outline(r, 5, BORDER_BRIGHT);
        }
        draw_centered(
            surf,
            font,
            if sel { Weight::Bold } else { Weight::Regular },
            12,
            r,
            t.title(),
            if sel { INK_PRI } else { INK_MUTED },
        );
    }

    draw_btn(
        surf,
        font,
        layout::export_rect(ExportKind::Json),
        "Save .json",
        12,
        false,
        ptr.hover == Some(HitTarget::Export(ExportKind::Json)),
        false,
        false,
    );
    draw_btn(
        surf,
        font,
        layout::export_rect(ExportKind::QemuSh),
        "QEMU .sh",
        12,
        false,
        ptr.hover == Some(HitTarget::Export(ExportKind::QemuSh)),
        true,
        false,
    );
    draw_btn(
        surf,
        font,
        layout::export_rect(ExportKind::AuditMd),
        "Audit .md",
        12,
        false,
        ptr.hover == Some(HitTarget::Export(ExportKind::AuditMd)),
        false,
        false,
    );
    draw_btn(
        surf,
        font,
        layout::export_rect(ExportKind::AuditPdf),
        "Audit .pdf",
        12,
        false,
        ptr.hover == Some(HitTarget::Export(ExportKind::AuditPdf)),
        false,
        false,
    );
}

fn draw_sidebar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &BoxStudioState, ptr: PointerUi) {
    let sb = layout::SIDEBAR;
    surf.fill_rect(sb, BG_SIDEBAR);
    surf.fill_rect(Rect::new(sb.right - 1, sb.top, sb.right, sb.bottom), BORDER);

    draw_btn(
        surf,
        font,
        layout::BTN_NEW,
        "+ New",
        12,
        false,
        ptr.hover == Some(HitTarget::NewProfile),
        false,
        false,
    );
    draw_btn(
        surf,
        font,
        layout::BTN_CLONE,
        "Clone",
        12,
        false,
        ptr.hover == Some(HitTarget::CloneProfile),
        false,
        false,
    );
    draw_btn(
        surf,
        font,
        layout::BTN_DELETE,
        "Delete",
        12,
        false,
        ptr.hover == Some(HitTarget::DeleteProfile),
        false,
        state.profiles.len() <= 1,
    );

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        12,
        104,
        &format!("VM PROFILES ({})", state.profiles.len()),
        INK_MUTED,
        sb,
    );

    let vis = state
        .profiles
        .len()
        .saturating_sub(state.profile_scroll)
        .min(VISIBLE_PROFILES);
    for i in 0..vis {
        let idx = state.profile_scroll + i;
        let prof = &state.profiles[idx];
        let r = layout::profile_row_rect(i);
        let sel = idx == state.selected_profile;
        let hov = ptr.hover == Some(HitTarget::ProfileRow(idx));
        let bg = if sel {
            CYAN_SOFT
        } else if hov {
            BG_CARD_ALT
        } else {
            BG_CARD
        };
        surf.fill_rounded_rect(r, 6, bg);
        surf.draw_rounded_outline(r, 6, if sel { CYAN_HI } else { BORDER });
        // Tier accent stripe
        surf.fill_rounded_rect(
            Rect::from_xywh(r.left + 3, r.top + 6, 4, r.height() - 12),
            2,
            tier_color(prof.tier),
        );
        let top_r = Rect::new(r.left + 12, r.top + 3, r.right - 6, r.top + 21);
        let bot_r = Rect::new(r.left + 12, r.top + 21, r.right - 6, r.bottom - 2);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            top_r.left,
            text_cy(top_r),
            &prof.name,
            if sel { INK_PRI } else { INK_SEC },
            top_r,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            bot_r.left,
            text_cy(bot_r),
            &format!("{} • {}C {}M {}M", prof.tier.short_badge(), prof.vcpus, prof.ram_mib, prof.disk_mib),
            INK_MUTED,
            bot_r,
        );
    }

    // Guided Wizard Templates
    fonts::draw_text(surf, font, Weight::Bold, 12, 12, 346, "GUIDED WIZARD TEMPLATES", INK_MUTED, sb);
    let wiz_labels = [
        (VmTier::Console, "+ Console AI Agent (256M)"),
        (VmTier::Slim, "+ Slim GUI Default (512M)"),
        (VmTier::Full, "+ Full Offline (2048M)"),
        (VmTier::Custom, "+ Dev Sandbox (1024M)"),
    ];
    for (t, lbl) in wiz_labels {
        let r = layout::wizard_btn_rect(t);
        draw_btn(
            surf,
            font,
            r,
            lbl,
            12,
            false,
            ptr.hover == Some(HitTarget::WizardTemplate(t)),
            false,
            false,
        );
    }

    // Quick Binary Image Inspector Dock
    fonts::draw_text(surf, font, Weight::Bold, 12, 12, 478, "BINARY IMAGE INSPECT", INK_MUTED, sb);
    draw_btn(
        surf,
        font,
        layout::BTN_QUICK_SCAN,
        "Scan /home",
        12,
        false,
        ptr.hover == Some(HitTarget::QuickScanHome),
        true,
        false,
    );
    for s in [
        SampleKind::Qcow2,
        SampleKind::Fat32,
        SampleKind::GptMbr,
        SampleKind::Elf64,
        SampleKind::Fmpk,
    ] {
        draw_btn(
            surf,
            font,
            layout::sample_btn_rect(s),
            s.label(),
            12,
            state.active_sample == Some(s) && state.tab == AppTab::Inspector,
            ptr.hover == Some(HitTarget::QuickSample(s)),
            false,
            false,
        );
    }
}

fn draw_profiles_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &BoxStudioState,
    ptr: PointerUi,
) {
    let p = state.active_profile();
    let feas = validate_profile(p);

    // Card 1: Profile Identity & Disk Image Path
    let c1 = layout::CARD_IDENTITY;
    surf.fill_rounded_rect(c1, 8, BG_CARD);
    surf.draw_rounded_outline(c1, 8, BORDER);
    fonts::draw_text(surf, font, Weight::Bold, 12, c1.left + 10, c1.top + 6, "VM PROFILE IDENTITY & STORAGE", INK_SEC, c1);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        c1.right - 168,
        c1.top + 6,
        &format!("ID: {}", p.id),
        INK_MUTED,
        c1,
    );

    draw_textbox(
        surf,
        font,
        layout::INPUT_NAME,
        "Profile Name...",
        &p.name,
        state.focus == FocusField::ProfileName,
        ptr.hover == Some(HitTarget::InputName),
    );
    draw_btn(
        surf,
        font,
        layout::BTN_DISK_FORMAT,
        &format!("Fmt: {}", p.disk_format.label()),
        12,
        false,
        ptr.hover == Some(HitTarget::DiskFormatBtn),
        false,
        false,
    );
    let kb = layout::BADGE_KERNEL;
    surf.fill_rounded_rect(kb, 5, BG_WELL);
    surf.draw_rounded_outline(kb, 5, BORDER);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        kb.left + 8,
        text_cy(kb),
        &format!("Kernel: {}", p.kernel_profile),
        CYAN_HI,
        kb,
    );

    draw_textbox(
        surf,
        font,
        layout::INPUT_IMAGE_PATH,
        "Disk image path (/home/images/...)",
        &p.image_path,
        state.focus == FocusField::ImagePath,
        ptr.hover == Some(HitTarget::InputImagePath),
    );
    draw_textbox(
        surf,
        font,
        layout::INPUT_SHARED_FOLDER,
        "Shared folder (/home/shared)",
        &p.shared_folder,
        state.focus == FocusField::SharedFolder,
        ptr.hover == Some(HitTarget::InputSharedFolder),
    );

    // Card 2: Compute, Memory & Storage Resources
    let c2 = layout::CARD_RESOURCES;
    surf.fill_rounded_rect(c2, 8, BG_CARD);
    surf.draw_rounded_outline(c2, 8, BORDER);
    fonts::draw_text(surf, font, Weight::Bold, 12, 256, c2.top + 8, "vCPU CORES (1..16)", INK_MUTED, c2);
    fonts::draw_text(surf, font, Weight::Bold, 12, 468, c2.top + 8, "GUEST RAM (128..8192 MiB)", INK_MUTED, c2);
    fonts::draw_text(surf, font, Weight::Bold, 12, 680, c2.top + 8, "DISK SIZE (40..32768 MiB)", INK_MUTED, c2);

    // vCPU controls
    draw_btn(surf, font, layout::BTN_VCPU_DEC, "-", 14, false, ptr.hover == Some(HitTarget::VcpuDec), false, p.vcpus <= 1);
    surf.fill_rounded_rect(layout::BOX_VCPU_VAL, 5, BG_WELL);
    surf.draw_rounded_outline(layout::BOX_VCPU_VAL, 5, BORDER);
    draw_centered(surf, font, Weight::Bold, 14, layout::BOX_VCPU_VAL, &format!("{} vCPU", p.vcpus), INK_PRI);
    draw_btn(surf, font, layout::BTN_VCPU_INC, "+", 14, false, ptr.hover == Some(HitTarget::VcpuInc), false, p.vcpus >= 16);
    draw_btn(surf, font, layout::BTN_VCPU_2, "2C", 12, p.vcpus == 2, ptr.hover == Some(HitTarget::VcpuPreset(2)), false, false);
    draw_btn(surf, font, layout::BTN_VCPU_4, "4C", 12, p.vcpus == 4, ptr.hover == Some(HitTarget::VcpuPreset(4)), false, false);
    draw_btn(surf, font, layout::BTN_VCPU_8, "8C", 12, p.vcpus == 8, ptr.hover == Some(HitTarget::VcpuPreset(8)), false, false);

    // RAM controls
    let ram_bad = p.ram_mib < p.tier.min_ram_mib();
    draw_btn(surf, font, layout::BTN_RAM_DEC, "-", 14, false, ptr.hover == Some(HitTarget::RamDec), false, p.ram_mib <= 128);
    surf.fill_rounded_rect(layout::BOX_RAM_VAL, 5, if ram_bad { DANGER_BG } else { BG_WELL });
    surf.draw_rounded_outline(layout::BOX_RAM_VAL, 5, if ram_bad { DANGER_HI } else { BORDER });
    draw_centered(
        surf,
        font,
        Weight::Bold,
        14,
        layout::BOX_RAM_VAL,
        &format!("{} MiB", p.ram_mib),
        if ram_bad { DANGER_HI } else { CYAN_HI },
    );
    draw_btn(surf, font, layout::BTN_RAM_INC, "+", 14, false, ptr.hover == Some(HitTarget::RamInc), false, p.ram_mib >= 8192);
    draw_btn(surf, font, layout::BTN_RAM_256, "256M", 12, p.ram_mib == 256, ptr.hover == Some(HitTarget::RamPreset(256)), false, false);
    draw_btn(surf, font, layout::BTN_RAM_512, "512M", 12, p.ram_mib == 512, ptr.hover == Some(HitTarget::RamPreset(512)), false, false);
    draw_btn(surf, font, layout::BTN_RAM_2048, "2048M", 12, p.ram_mib == 2048, ptr.hover == Some(HitTarget::RamPreset(2048)), false, false);

    // Disk controls
    let disk_bad = p.disk_mib < p.tier.min_disk_mib();
    draw_btn(surf, font, layout::BTN_DISK_DEC, "-", 14, false, ptr.hover == Some(HitTarget::DiskDec), false, p.disk_mib <= 40);
    surf.fill_rounded_rect(layout::BOX_DISK_VAL, 5, if disk_bad { DANGER_BG } else { BG_WELL });
    surf.draw_rounded_outline(layout::BOX_DISK_VAL, 5, if disk_bad { DANGER_HI } else { BORDER });
    draw_centered(
        surf,
        font,
        Weight::Bold,
        14,
        layout::BOX_DISK_VAL,
        &format!("{} MiB", p.disk_mib),
        if disk_bad { DANGER_HI } else { EMERALD },
    );
    draw_btn(surf, font, layout::BTN_DISK_INC, "+", 14, false, ptr.hover == Some(HitTarget::DiskInc), false, p.disk_mib >= 32768);
    draw_btn(surf, font, layout::BTN_DISK_40, "40M", 12, p.disk_mib == 40, ptr.hover == Some(HitTarget::DiskPreset(40)), false, false);
    draw_btn(surf, font, layout::BTN_DISK_160, "160M", 12, p.disk_mib == 160, ptr.hover == Some(HitTarget::DiskPreset(160)), false, false);
    draw_btn(surf, font, layout::BTN_DISK_768, "768M", 12, p.disk_mib == 768, ptr.hover == Some(HitTarget::DiskPreset(768)), false, false);

    // Card 3: Tier, Display, Network, Boot & VirtIO IO
    let c3 = layout::CARD_ARCH;
    surf.fill_rounded_rect(c3, 8, BG_CARD);
    surf.draw_rounded_outline(c3, 8, BORDER);

    fonts::draw_text(surf, font, Weight::Bold, 12, 256, 287, "3-TIER", INK_MUTED, c3);
    for t in VmTier::ALL {
        draw_btn(
            surf,
            font,
            layout::tier_btn_rect(t),
            t.label(),
            12,
            p.tier == t,
            ptr.hover == Some(HitTarget::TierSelect(t)),
            false,
            false,
        );
    }

    fonts::draw_text(surf, font, Weight::Bold, 12, 256, 319, "DISPLAY", INK_MUTED, c3);
    for d in DisplayMode::ALL {
        draw_btn(
            surf,
            font,
            layout::display_btn_rect(d),
            d.label(),
            12,
            p.display == d,
            ptr.hover == Some(HitTarget::DisplaySelect(d)),
            false,
            false,
        );
    }

    fonts::draw_text(surf, font, Weight::Bold, 12, 256, 351, "NETWORK", INK_MUTED, c3);
    for n in NetworkMode::ALL {
        draw_btn(
            surf,
            font,
            layout::network_btn_rect(n),
            n.label(),
            12,
            p.network == n,
            ptr.hover == Some(HitTarget::NetworkSelect(n)),
            false,
            false,
        );
    }

    fonts::draw_text(surf, font, Weight::Bold, 12, 256, 383, "BOOT & IO", INK_MUTED, c3);
    for b in BootMode::ALL {
        draw_btn(
            surf,
            font,
            layout::boot_btn_rect(b),
            b.label(),
            12,
            p.boot_mode == b,
            ptr.hover == Some(HitTarget::BootSelect(b)),
            false,
            false,
        );
    }
    draw_checkbox(
        surf,
        font,
        layout::CHK_VIRTIO_BLK,
        "VirtIO-blk",
        p.virtio_blk,
        ptr.hover == Some(HitTarget::ToggleVirtioBlk),
    );
    draw_checkbox(
        surf,
        font,
        layout::CHK_SHARED_9P,
        "Share 9p",
        p.shared_folder_enabled,
        ptr.hover == Some(HitTarget::ToggleShared9p),
    );
    draw_checkbox(
        surf,
        font,
        layout::CHK_SERIAL_MCP,
        "Serial MCP",
        p.serial_mcp,
        ptr.hover == Some(HitTarget::ToggleSerialMcp),
    );

    // Card 4: Live Feasibility Audit + Compact QEMU Command Preview
    let c4 = layout::CARD_FEASIBILITY;
    surf.fill_rounded_rect(c4, 8, BG_CARD);
    surf.draw_rounded_outline(c4, 8, BORDER);

    let (b_bg, b_fg) = match feas.severity {
        ValidationSeverity::Ok => (EMERALD_BG, EMERALD),
        ValidationSeverity::Warning => (AMBER_BG, AMBER_HI),
        ValidationSeverity::Error => (DANGER_BG, DANGER_HI),
    };
    let badge_r = Rect::from_xywh(256, 434, 72, 20);
    surf.fill_rounded_rect(badge_r, 4, b_bg);
    draw_centered(surf, font, Weight::Bold, 12, badge_r, feas.badge(), b_fg);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        336,
        436,
        &format!("3-TIER FEASIBILITY  •  Host Est. {} MiB", feas.host_ram_est_mib),
        INK_SEC,
        c4,
    );

    let left_clip = Rect::new(256, 460, 574, 560);
    for (idx, item) in feas.items.iter().take(4).enumerate() {
        let y = 462 + (idx as i32) * 23;
        let dot = match item.severity {
            ValidationSeverity::Ok => EMERALD,
            ValidationSeverity::Warning => AMBER_HI,
            ValidationSeverity::Error => DANGER_HI,
        };
        surf.fill_circle(263, y + 8, 4, dot, left_clip);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            274,
            y,
            &item.message,
            if item.severity == ValidationSeverity::Error { DANGER_HI } else { INK_PRI },
            left_clip,
        );
    }

    // Right compact QEMU command well
    let qwell = Rect::new(582, 434, 880, 528);
    surf.fill_rounded_rect(qwell, 6, BG_WELL);
    surf.draw_rounded_outline(qwell, 6, BORDER);
    let qlines = qemu_command_lines(p);
    for (i, line) in qlines.iter().take(5).enumerate() {
        let y = qwell.top + 6 + (i as i32) * 17;
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            qwell.left + 8,
            y,
            line,
            if i == 0 { CYAN_HI } else { INK_SEC },
            Rect::new(qwell.left + 6, y, qwell.right - 6, y + 17),
        );
    }
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        584,
        538,
        &format!("{} flags generated", qlines.len()),
        INK_MUTED,
        c4,
    );
    draw_btn(
        surf,
        font,
        layout::BTN_OPEN_PREVIEW,
        "Full QEMU Script >",
        12,
        false,
        ptr.hover == Some(HitTarget::OpenPreviewBtn),
        false,
        false,
    );
}

fn draw_inspector_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &BoxStudioState,
    ptr: PointerUi,
) {
    // Top scan bar
    let bar = layout::INSPECT_SCAN_BAR;
    surf.fill_rounded_rect(bar, 8, BG_CARD);
    surf.draw_rounded_outline(bar, 8, BORDER);

    draw_textbox(
        surf,
        font,
        layout::INPUT_SCAN_DIR,
        "Directory to scan (e.g. /home)",
        &state.scan_dir,
        state.focus == FocusField::ScanDir,
        ptr.hover == Some(HitTarget::InputScanDir),
    );
    draw_btn(
        surf,
        font,
        layout::BTN_RUN_SCAN,
        "Scan Directory",
        12,
        false,
        ptr.hover == Some(HitTarget::RunScanBtn),
        true,
        false,
    );
    draw_btn(
        surf,
        font,
        layout::BTN_IMPORT_JSON,
        "Import .box.json",
        12,
        false,
        ptr.hover == Some(HitTarget::ImportJsonBtn),
        false,
        false,
    );

    // Left files list pane
    let fp = layout::INSPECT_FILES_PANE;
    surf.fill_rounded_rect(fp, 8, BG_CARD);
    surf.draw_rounded_outline(fp, 8, BORDER);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        fp.left + 10,
        fp.top + 9,
        &format!("FILES ({})", state.scanned_files.len()),
        INK_SEC,
        fp,
    );
    draw_btn(
        surf,
        font,
        layout::BTN_FILES_UP,
        "Up",
        12,
        false,
        ptr.hover == Some(HitTarget::FilesScrollUp),
        false,
        state.file_scroll == 0,
    );
    draw_btn(
        surf,
        font,
        layout::BTN_FILES_DOWN,
        "Dn",
        12,
        false,
        ptr.hover == Some(HitTarget::FilesScrollDown),
        false,
        state.file_scroll + VISIBLE_FILES >= state.scanned_files.len(),
    );

    if state.scanned_files.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            fp.left + 12,
            174,
            "Click 'Scan Directory' to",
            INK_MUTED,
            fp,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            fp.left + 12,
            194,
            "inspect /home disk images,",
            INK_MUTED,
            fp,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            fp.left + 12,
            214,
            "ELF64 binaries & .fmp pkgs,",
            INK_MUTED,
            fp,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            fp.left + 12,
            234,
            "or use Sidebar Samples.",
            CYAN_HI,
            fp,
        );
    } else {
        let fvis = state
            .scanned_files
            .len()
            .saturating_sub(state.file_scroll)
            .min(VISIBLE_FILES);
        for i in 0..fvis {
            let idx = state.file_scroll + i;
            let f = &state.scanned_files[idx];
            let r = layout::file_row_rect(i);
            let sel = state.selected_file == Some(idx);
            let hov = ptr.hover == Some(HitTarget::FileRow(idx));
            surf.fill_rounded_rect(r, 5, if sel { CYAN_SOFT } else if hov { BG_CARD_ALT } else { BG_WELL });
            surf.draw_rounded_outline(r, 5, if sel { CYAN_HI } else { BORDER });
            let tag_r = Rect::from_xywh(r.left + 4, r.top + 5, 46, 19);
            surf.fill_rounded_rect(tag_r, 3, BG_CARD_ALT);
            draw_centered(surf, font, Weight::Bold, 12, tag_r, f.ext_badge, AMBER_HI);
            let name_r = Rect::new(r.left + 54, r.top + 2, r.right - 56, r.bottom - 2);
            fonts::draw_text(surf, font, Weight::Regular, 12, name_r.left, text_cy(name_r), &f.display_name, INK_PRI, name_r);
            let sz_s = format_bytes_human(f.size);
            let sz_r = Rect::new(r.right - 54, r.top + 2, r.right - 4, r.bottom - 2);
            fonts::draw_text(surf, font, Weight::Regular, 12, sz_r.left, text_cy(sz_r), &sz_s, INK_MUTED, sz_r);
        }
    }

    // Right binary inspection report pane
    let dp = layout::INSPECT_DETAIL_PANE;
    surf.fill_rounded_rect(dp, 8, BG_CARD);
    surf.draw_rounded_outline(dp, 8, BORDER);

    if let Some(ir) = &state.inspection {
        let b_r = Rect::from_xywh(dp.left + 12, dp.top + 10, 92, 22);
        surf.fill_rounded_rect(b_r, 4, CYAN_SOFT);
        surf.draw_rounded_outline(b_r, 4, CYAN_HI);
        draw_centered(surf, font, Weight::Bold, 12, b_r, ir.kind.badge(), CYAN_HI);

        let head_r = Rect::new(dp.left + 112, dp.top + 10, dp.right - 10, dp.top + 32);
        fonts::draw_text(surf, font, Weight::Bold, 12, head_r.left, text_cy(head_r), &ir.headline, INK_PRI, head_r);

        let src_r = Rect::new(dp.left + 12, dp.top + 36, dp.right - 12, dp.top + 54);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            src_r.left,
            src_r.top,
            &format!("Source: {}  ({} total)", ir.source_path, format_bytes_human(ir.file_size)),
            INK_MUTED,
            src_r,
        );

        surf.fill_rect(Rect::new(dp.left + 12, dp.top + 58, dp.right - 12, dp.top + 59), BORDER);

        // Decoded binary header fields (up to 11 rows)
        for (i, (k, v)) in ir.kv_rows.iter().take(11).enumerate() {
            let y = dp.top + 66 + (i as i32) * 24;
            let row_bg = if i % 2 == 0 { BG_WELL } else { BG_CARD_ALT };
            let rr = Rect::new(dp.left + 12, y, dp.right - 12, y + 22);
            surf.fill_rounded_rect(rr, 4, row_bg);
            let kr = Rect::new(rr.left + 8, rr.top, rr.left + 132, rr.bottom);
            let vr = Rect::new(rr.left + 136, rr.top, rr.right - 6, rr.bottom);
            fonts::draw_text(surf, font, Weight::Bold, 12, kr.left, text_cy(kr), k, INK_MUTED, kr);
            fonts::draw_text(surf, font, Weight::Regular, 12, vr.left, text_cy(vr), v, INK_PRI, vr);
        }

        // Hex + ASCII magic header preview well at bottom of pane (8 bytes/row -> 40 chars = 320px)
        let hex_r = Rect::new(dp.left + 12, dp.bottom - 110, dp.right - 12, dp.bottom - 8);
        surf.fill_rounded_rect(hex_r, 6, BG_WELL);
        surf.draw_rounded_outline(hex_r, 6, BORDER);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            hex_r.left + 8,
            hex_r.top + 4,
            "HEADER HEX + ASCII PREVIEW (FIRST 40 BYTES)",
            EMERALD,
            hex_r,
        );
        for (i, line) in ir.hex_preview.iter().take(5).enumerate() {
            let y = hex_r.top + 22 + (i as i32) * 15;
            surf.draw_text_8x16(
                font,
                hex_r.left + 8,
                y,
                line,
                INK_SEC,
                None,
                Rect::new(hex_r.left + 4, y, hex_r.right - 4, y + 16),
            );
        }
    } else {
        draw_centered(surf, font, Weight::Regular, 14, dp, "Select a file or sample to inspect", INK_MUTED);
    }
}

fn draw_preview_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &BoxStudioState,
    ptr: PointerUi,
) {
    let bar = layout::PREVIEW_BAR;
    surf.fill_rounded_rect(bar, 8, BG_CARD);
    surf.draw_rounded_outline(bar, 8, BORDER);

    for m in PreviewMode::ALL {
        draw_btn(
            surf,
            font,
            layout::preview_mode_rect(m),
            m.label(),
            12,
            state.preview_mode == m,
            ptr.hover == Some(HitTarget::PreviewModeBtn(m)),
            false,
            false,
        );
    }
    draw_btn(
        surf,
        font,
        layout::BTN_COPY_PREVIEW,
        "Copy",
        12,
        false,
        ptr.hover == Some(HitTarget::CopyPreviewBtn),
        true,
        false,
    );
    draw_btn(
        surf,
        font,
        layout::BTN_PREV_UP,
        "^",
        12,
        false,
        ptr.hover == Some(HitTarget::PreviewScrollUp),
        false,
        state.preview_scroll == 0,
    );
    draw_btn(
        surf,
        font,
        layout::BTN_PREV_DOWN,
        "v",
        12,
        false,
        ptr.hover == Some(HitTarget::PreviewScrollDown),
        false,
        false,
    );

    let vp = layout::PREVIEW_VIEWPORT;
    surf.fill_rounded_rect(vp, 8, BG_WELL);
    surf.draw_rounded_outline(vp, 8, BORDER);

    let max_cols = ((vp.width() - 52) / 8).max(16) as usize;
    let text = state.active_preview_text();
    let rows = wrap_preview_lines(&text, max_cols);
    let start = state.preview_scroll.min(rows.len());
    for (vis_row, row) in rows.iter().skip(start).take(VISIBLE_PREVIEW_LINES).enumerate() {
        let y = vp.top + 10 + (vis_row as i32) * 18;
        if let Some(n) = row.line_no {
            let ln_no = format!("{n:02}");
            surf.draw_text_8x16(font, vp.left + 10, y, &ln_no, INK_MUTED, None, vp);
        }
        let col = match row.style {
            PreviewLineStyle::Comment => EMERALD,
            PreviewLineStyle::Heading => CYAN_HI,
            PreviewLineStyle::Flag => AMBER_HI,
            PreviewLineStyle::Normal => INK_PRI,
        };
        let clip = Rect::new(vp.left + 36, y, vp.right - 10, y + 18);
        surf.draw_text_8x16(font, vp.left + 38, y, &row.text, col, None, clip);
    }
}

fn fit_text(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 0 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let ell = "...";
    let ell_w = fonts::text_width(weight, px, ell);
    if ell_w >= max_w {
        return String::new();
    }
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if fonts::text_width(weight, px, &out) + ell_w > max_w {
            out.pop();
            break;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out.push_str(ell);
    out
}

fn draw_status_bar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &BoxStudioState) {
    let sb = layout::STATUS_BAR;
    surf.fill_rect(sb, BG_STATUS);
    surf.fill_rect(Rect::new(sb.left, sb.top, sb.right, sb.top + 1), BORDER);

    let dot = if state.status_err { DANGER_HI } else { EMERALD };
    surf.fill_circle(sb.left + 12, (sb.top + sb.bottom) / 2, 4, dot, sb);

    let right_txt = format!("{}  |  Alt+F4 Exit", state.active_profile().short_spec());
    let tw = fonts::text_width(Weight::Regular, 12, &right_txt);
    let rx = (sb.right - 10 - tw).max(480);

    let left_r = Rect::new(sb.left + 22, sb.top + 2, (rx - 14).max(sb.left + 40), sb.bottom - 2);
    let left_txt = fit_text(Weight::Regular, 12, &state.status_msg, left_r.width());
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        left_r.left,
        text_cy(left_r),
        &left_txt,
        if state.status_err { DANGER_HI } else { INK_SEC },
        left_r,
    );

    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        rx,
        text_cy(sb),
        &right_txt,
        INK_MUTED,
        Rect::new(rx - 2, sb.top, sb.right - 6, sb.bottom),
    );
}
