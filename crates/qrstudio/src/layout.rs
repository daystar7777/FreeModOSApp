//! Pixel-perfect `880x580` layout geometry and hit-testing for QRStudio.
//! Every interactive and informational rectangle is strictly in-bounds and non-overlapping.

use gui_core::Rect;

use crate::model::PayloadTemplate;

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

/// Reserved titlebar rect for `NID_APP_CTL` (`id=1`), strictly disjoint from all client controls.
pub const APP_CTL_RECT: Rect = Rect::from_xywh(0, 0, WIN_W, 32);

pub const TOOLBAR_RECT: Rect = Rect::new(0, 32, WIN_W, 70);
pub const LEFT_PANEL_RECT: Rect = Rect::new(8, 78, 296, 546);
pub const CENTER_STAGE_RECT: Rect = Rect::new(304, 78, 648, 546);
pub const RIGHT_PANEL_RECT: Rect = Rect::new(656, 78, 872, 546);
pub const STATUS_RECT: Rect = Rect::new(0, 554, WIN_W, WIN_H);

// Center Stage sub-regions (strictly non-overlapping)
pub const SPEC_BADGE_RECT: Rect = Rect::new(314, 86, 526, 110);
pub const CONTRAST_BADGE_RECT: Rect = Rect::new(532, 86, 638, 110);
pub const PREVIEW_CARD_RECT: Rect = Rect::new(316, 118, 636, 464);
pub const VERIFY_BAR_RECT: Rect = Rect::new(314, 516, 638, 538);

// Left Panel payload preview card
pub const PAYLOAD_PREVIEW_RECT: Rect = Rect::new(18, 408, 286, 502);

// ============================================================================
// Top Toolbar Controls (`y: 38..64`, h=26)
// ============================================================================

pub const fn mode_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(10, 38, 84, 26),  // QR Code
        1 => Rect::from_xywh(98, 38, 84, 26),  // Code 128
        _ => Rect::from_xywh(186, 38, 76, 26), // EAN-13
    }
}

pub const fn undo_rect() -> Rect { Rect::from_xywh(278, 38, 52, 26) }
pub const fn redo_rect() -> Rect { Rect::from_xywh(334, 38, 52, 26) }
pub const fn save_rect() -> Rect { Rect::from_xywh(394, 38, 54, 26) }
pub const fn load_rect() -> Rect { Rect::from_xywh(452, 38, 54, 26) }
pub const fn reset_rect() -> Rect { Rect::from_xywh(510, 38, 56, 26) }

pub const fn toolbar_svg_rect() -> Rect { Rect::from_xywh(582, 38, 66, 26) }
pub const fn toolbar_png_rect() -> Rect { Rect::from_xywh(652, 38, 66, 26) }
pub const fn toolbar_pdf_rect() -> Rect { Rect::from_xywh(722, 38, 76, 26) }
pub const fn toolbar_copy_rect() -> Rect { Rect::from_xywh(802, 38, 68, 26) }

// ============================================================================
// Left Panel Controls (`x: 18..286`)
// ============================================================================

pub const fn template_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(18, 104, 86, 26),  // URL / Link
        1 => Rect::from_xywh(108, 104, 86, 26), // Wi-Fi
        2 => Rect::from_xywh(198, 104, 88, 26), // vCard
        3 => Rect::from_xywh(18, 134, 131, 26), // Email / Text
        _ => Rect::from_xywh(153, 134, 133, 26), // EAN-13 Product
    }
}

/// Editable textbox slots 0..=3 inside Left Panel (`y: 206..374`).
pub const fn slot_input_rect(slot: usize) -> Rect {
    let y = 206 + (slot as i32) * 44;
    Rect::from_xywh(18, y, 268, 26)
}

/// Quick URL/Code presets (rendered in Slots 2 & 3 area when template == Url).
pub const fn url_preset_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(18, 294, 86, 26),  // App Store
        1 => Rect::from_xywh(108, 294, 86, 26), // Short V2
        2 => Rect::from_xywh(198, 294, 88, 26), // Docs
        3 => Rect::from_xywh(18, 326, 131, 26), // Code 128 Sample
        _ => Rect::from_xywh(153, 326, 133, 26), // EAN-13 Sample
    }
}

/// Wi-Fi Security radio pills (in Slot 2 area when template == Wifi).
pub const fn wifi_sec_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(18, 294, 86, 26),
        1 => Rect::from_xywh(108, 294, 86, 26),
        _ => Rect::from_xywh(198, 294, 88, 26),
    }
}

/// Wi-Fi Hidden SSID checkbox (in Slot 3 area when template == Wifi).
pub const fn wifi_hidden_rect() -> Rect {
    Rect::from_xywh(18, 336, 268, 26)
}

/// Email / Text plain-text mode checkbox (in Slot 3 area when template == EmailText).
pub const fn plain_text_rect() -> Rect {
    Rect::from_xywh(18, 338, 268, 26)
}

/// EAN-13 check digit info box + 2 quick presets (in Slots 2 & 3 area when template == Ean13Product).
pub const fn ean_info_rect() -> Rect {
    Rect::from_xywh(18, 290, 268, 32)
}

pub const fn ean_preset_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(18, 332, 131, 26),
        _ => Rect::from_xywh(153, 332, 133, 26),
    }
}

/// Bottom payload helper strip (`y: 508..534`).
pub const fn clear_fields_rect() -> Rect { Rect::from_xywh(18, 508, 86, 26) }
pub const fn load_sample_rect() -> Rect { Rect::from_xywh(108, 508, 86, 26) }
pub const fn verify_iso_rect() -> Rect { Rect::from_xywh(198, 508, 88, 26) }

// ============================================================================
// Right Panel Controls (`x: 666..862`)
// ============================================================================

pub const fn ecc_rect(idx: usize) -> Rect {
    let x = 666 + (idx as i32) * 50;
    Rect::from_xywh(x, 100, 46, 24)
}

pub const fn theme_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(666, 148, 96, 24),
        1 => Rect::from_xywh(766, 148, 96, 24),
        2 => Rect::from_xywh(666, 176, 96, 24),
        3 => Rect::from_xywh(766, 176, 96, 24),
        _ => Rect::from_xywh(666, 204, 196, 24),
    }
}

pub const fn style_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(666, 252, 96, 24),
        _ => Rect::from_xywh(766, 252, 96, 24),
    }
}

pub const fn quiet_slider_rect() -> Rect { Rect::from_xywh(666, 282, 196, 16) }

pub const fn quiet_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(666, 300, 96, 24),
        _ => Rect::from_xywh(766, 300, 96, 24),
    }
}

pub const fn caption_input_rect() -> Rect { Rect::from_xywh(666, 348, 152, 24) }
pub const fn caption_toggle_rect() -> Rect { Rect::from_xywh(822, 348, 40, 24) }
pub const fn project_path_rect() -> Rect { Rect::from_xywh(666, 396, 196, 24) }

pub const fn panel_svg_rect() -> Rect { Rect::from_xywh(666, 444, 196, 26) }
pub const fn panel_png_rect() -> Rect { Rect::from_xywh(666, 474, 196, 26) }
pub const fn panel_pdf_rect() -> Rect { Rect::from_xywh(666, 504, 196, 26) }

/// Telemetry cards inside Center Stage (`y: 472..512`, 3 equal cards).
pub const fn telemetry_card_rect(idx: usize) -> Rect {
    let x = 314 + (idx as i32) * 110;
    Rect::from_xywh(x, 472, 104, 40)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    Mode(usize),
    Undo,
    Redo,
    Save,
    Load,
    Reset,
    ExportSvg,
    ExportPng,
    ExportPdf,
    CopyPayload,
    Template(usize),
    SlotInput(usize),
    UrlPreset(usize),
    WifiSec(usize),
    WifiHidden,
    PlainTextToggle,
    EanPreset(usize),
    ClearFields,
    LoadSample,
    VerifyIso,
    Ecc(usize),
    Theme(usize),
    ModuleStyle(usize),
    QuietZone(usize),
    CaptionInput,
    CaptionToggle,
    ProjectPath,
    PanelSvg,
    PanelPng,
    PanelPdf,
    PreviewCard,
}

pub fn hit_ui(x: i32, y: i32, tpl: PayloadTemplate) -> Option<UiTarget> {
    // Top Toolbar
    for i in 0..3 {
        if mode_rect(i).contains_point(x, y) {
            return Some(UiTarget::Mode(i));
        }
    }
    if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
    if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
    if save_rect().contains_point(x, y) { return Some(UiTarget::Save); }
    if load_rect().contains_point(x, y) { return Some(UiTarget::Load); }
    if reset_rect().contains_point(x, y) { return Some(UiTarget::Reset); }
    if toolbar_svg_rect().contains_point(x, y) { return Some(UiTarget::ExportSvg); }
    if toolbar_png_rect().contains_point(x, y) { return Some(UiTarget::ExportPng); }
    if toolbar_pdf_rect().contains_point(x, y) { return Some(UiTarget::ExportPdf); }
    if toolbar_copy_rect().contains_point(x, y) { return Some(UiTarget::CopyPayload); }

    // Left Panel Templates
    for i in 0..5 {
        if template_rect(i).contains_point(x, y) {
            return Some(UiTarget::Template(i));
        }
    }

    // Active template slots & controls
    match tpl {
        PayloadTemplate::Url => {
            for s in 0..2 {
                if slot_input_rect(s).contains_point(x, y) {
                    return Some(UiTarget::SlotInput(s));
                }
            }
            for i in 0..5 {
                if url_preset_rect(i).contains_point(x, y) {
                    return Some(UiTarget::UrlPreset(i));
                }
            }
        }
        PayloadTemplate::Wifi => {
            for s in 0..2 {
                if slot_input_rect(s).contains_point(x, y) {
                    return Some(UiTarget::SlotInput(s));
                }
            }
            for i in 0..3 {
                if wifi_sec_rect(i).contains_point(x, y) {
                    return Some(UiTarget::WifiSec(i));
                }
            }
            if wifi_hidden_rect().contains_point(x, y) {
                return Some(UiTarget::WifiHidden);
            }
        }
        PayloadTemplate::VCard => {
            for s in 0..4 {
                if slot_input_rect(s).contains_point(x, y) {
                    return Some(UiTarget::SlotInput(s));
                }
            }
        }
        PayloadTemplate::EmailText => {
            for s in 0..3 {
                if slot_input_rect(s).contains_point(x, y) {
                    return Some(UiTarget::SlotInput(s));
                }
            }
            if plain_text_rect().contains_point(x, y) {
                return Some(UiTarget::PlainTextToggle);
            }
        }
        PayloadTemplate::Ean13Product => {
            for s in 0..2 {
                if slot_input_rect(s).contains_point(x, y) {
                    return Some(UiTarget::SlotInput(s));
                }
            }
            for i in 0..2 {
                if ean_preset_rect(i).contains_point(x, y) {
                    return Some(UiTarget::EanPreset(i));
                }
            }
        }
    }

    if clear_fields_rect().contains_point(x, y) { return Some(UiTarget::ClearFields); }
    if load_sample_rect().contains_point(x, y) { return Some(UiTarget::LoadSample); }
    if verify_iso_rect().contains_point(x, y) { return Some(UiTarget::VerifyIso); }

    // Right Panel
    for i in 0..4 {
        if ecc_rect(i).contains_point(x, y) {
            return Some(UiTarget::Ecc(i));
        }
    }
    for i in 0..5 {
        if theme_rect(i).contains_point(x, y) {
            return Some(UiTarget::Theme(i));
        }
    }
    for i in 0..2 {
        if style_rect(i).contains_point(x, y) {
            return Some(UiTarget::ModuleStyle(i));
        }
    }
    for i in 0..2 {
        if quiet_rect(i).contains_point(x, y) {
            return Some(UiTarget::QuietZone(i));
        }
    }
    if caption_input_rect().contains_point(x, y) { return Some(UiTarget::CaptionInput); }
    if caption_toggle_rect().contains_point(x, y) { return Some(UiTarget::CaptionToggle); }
    if project_path_rect().contains_point(x, y) { return Some(UiTarget::ProjectPath); }
    if panel_svg_rect().contains_point(x, y) { return Some(UiTarget::PanelSvg); }
    if panel_png_rect().contains_point(x, y) { return Some(UiTarget::PanelPng); }
    if panel_pdf_rect().contains_point(x, y) { return Some(UiTarget::PanelPdf); }

    if PREVIEW_CARD_RECT.contains_point(x, y) {
        return Some(UiTarget::PreviewCard);
    }

    None
}
