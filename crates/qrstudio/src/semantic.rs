//! QRStudio — OS-Native Semantic UI tree builder & `OP_SEMANTIC_ACT` router.
//! Exposes 44-52 non-overlapping in-bounds nodes (`<= 96` max) with descriptive labels,
//! full `SetValue` support on all editable fields, and direct export/verify actions.

use alloc::format;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::{QrDocument, RenderedCode};
use crate::layout::{
    self, CONTRAST_BADGE_RECT, PAYLOAD_PREVIEW_RECT, PREVIEW_CARD_RECT, SPEC_BADGE_RECT,
    STATUS_RECT,
};
use crate::model::{
    CodeMode, ColorTheme, FocusField, ModuleStyle, PayloadTemplate, WifiSecurity,
};
use crate::qr::QrEcc;

// Stable unique non-zero semantic node IDs
pub const NID_MODE_BASE: u32 = 10; // 10..=12 (QR Code, Code 128, EAN-13)
pub const NID_UNDO: u32 = 14;
pub const NID_REDO: u32 = 15;
pub const NID_SAVE: u32 = 16;
pub const NID_LOAD: u32 = 17;
pub const NID_RESET: u32 = 18;
pub const NID_TB_SVG: u32 = 19;
pub const NID_TB_PNG: u32 = 20;
pub const NID_TB_PDF: u32 = 21;
pub const NID_TB_COPY: u32 = 22;

pub const NID_TEMPLATE_BASE: u32 = 30; // 30..=34 (5 payload templates)
pub const NID_SLOT_BASE: u32 = 40; // 40..=43 (active template textboxes)
pub const NID_URL_PRESET_BASE: u32 = 45; // 45..=49 (5 URL/barcode quick presets)
pub const NID_WIFI_SEC_BASE: u32 = 50; // 50..=52 (WPA, WEP, Open)
pub const NID_WIFI_HIDDEN: u32 = 53;
pub const NID_PLAIN_TEXT: u32 = 54;
pub const NID_EAN_INFO: u32 = 55;
pub const NID_EAN_PRESET_BASE: u32 = 56; // 56..=57

pub const NID_CLEAR_FIELDS: u32 = 60;
pub const NID_LOAD_SAMPLE: u32 = 61;
pub const NID_VERIFY_ISO: u32 = 62;
pub const NID_PAYLOAD_PREVIEW: u32 = 63;

pub const NID_ECC_BASE: u32 = 70; // 70..=73 (L, M, Q, H)
pub const NID_THEME_BASE: u32 = 75; // 75..=79 (5 color themes)
pub const NID_STYLE_SQUARE: u32 = 80;
pub const NID_STYLE_ROUNDED: u32 = 81;
pub const NID_QUIET_2: u32 = 82;
pub const NID_QUIET_4: u32 = 83;
pub const NID_CAPTION_INPUT: u32 = 84;
pub const NID_CAPTION_TOGGLE: u32 = 85;
pub const NID_PROJECT_PATH: u32 = 86;
pub const NID_PANEL_SVG: u32 = 87;
pub const NID_PANEL_PNG: u32 = 88;
pub const NID_PANEL_PDF: u32 = 89;

pub const NID_SPEC_BADGE: u32 = 95;
pub const NID_CONTRAST_BADGE: u32 = 96;
pub const NID_PREVIEW_STAGE: u32 = 97;
pub const NID_STATUS: u32 = 98;

pub fn build_semantic_tree(doc: &QrDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top Toolbar (12 interactive controls)
    for (i, mode) in CodeMode::ALL.iter().copied().enumerate() {
        tree.tab(
            NID_MODE_BASE + i as u32,
            layout::mode_rect(i),
            mode.label(),
            doc.state.mode == mode,
            false,
        );
    }
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.button(NID_SAVE, layout::save_rect(), "Save Project (.qr.json)", true, false);
    tree.button(NID_LOAD, layout::load_rect(), "Load Project (.qr.json)", true, false);
    tree.button(NID_RESET, layout::reset_rect(), "Reset Showcase", true, false);
    tree.button(NID_TB_SVG, layout::toolbar_svg_rect(), "Export Vector SVG", true, false);
    tree.button(NID_TB_PNG, layout::toolbar_png_rect(), "Export High-Res PNG", true, false);
    tree.button(NID_TB_PDF, layout::toolbar_pdf_rect(), "Export A4 2x4 Label PDF", true, false);
    tree.button(NID_TB_COPY, layout::toolbar_copy_rect(), "Copy Raw Payload", true, false);

    // 2. Left Panel: 5 Smart Payload Templates + Active Fields + Payload Helpers
    for (i, tpl) in PayloadTemplate::ALL.iter().copied().enumerate() {
        tree.tab(
            NID_TEMPLATE_BASE + i as u32,
            layout::template_rect(i),
            tpl.label(),
            doc.state.template == tpl,
            false,
        );
    }

    let sc = doc.slot_count();
    for s in 0..sc {
        if let Some((lbl, val)) = doc.slot_info(s) {
            tree.textbox(
                NID_SLOT_BASE + s as u32,
                layout::slot_input_rect(s),
                lbl,
                val,
                doc.focus == FocusField::Slot(s),
            );
        }
    }

    match doc.state.template {
        PayloadTemplate::Url => {
            const PRESET_NAMES: [&str; 5] = [
                "Preset: App Store URL",
                "Preset: Short V2 URL",
                "Preset: FreeModOS Docs URL",
                "Preset: Code 128 Asset Tag",
                "Preset: EAN-13 Product",
            ];
            for (i, name) in PRESET_NAMES.iter().enumerate() {
                tree.button(
                    NID_URL_PRESET_BASE + i as u32,
                    layout::url_preset_rect(i),
                    name,
                    true,
                    false,
                );
            }
        }
        PayloadTemplate::Wifi => {
            for (i, sec) in WifiSecurity::ALL.iter().copied().enumerate() {
                let lbl = format!("Wi-Fi Security: {}", sec.label());
                tree.button(
                    NID_WIFI_SEC_BASE + i as u32,
                    layout::wifi_sec_rect(i),
                    &lbl,
                    true,
                    doc.state.wifi_security == sec,
                );
            }
            tree.checkbox(
                NID_WIFI_HIDDEN,
                layout::wifi_hidden_rect(),
                "Hidden Wi-Fi Network",
                doc.state.wifi_hidden,
                true,
            );
        }
        PayloadTemplate::VCard => {}
        PayloadTemplate::EmailText => {
            tree.checkbox(
                NID_PLAIN_TEXT,
                layout::plain_text_rect(),
                "Plain Text Mode (No mailto:)",
                doc.state.plain_text_mode,
                true,
            );
        }
        PayloadTemplate::Ean13Product => {
            let info = doc.ean13_preview_info();
            tree.label_val(NID_EAN_INFO, layout::ean_info_rect(), "EAN-13 Check Digit", &info);
            tree.button(
                NID_EAN_PRESET_BASE,
                layout::ean_preset_rect(0),
                "Preset: Korea 880 GTIN",
                true,
                false,
            );
            tree.button(
                NID_EAN_PRESET_BASE + 1,
                layout::ean_preset_rect(1),
                "Preset: ISBN-13 978",
                true,
                false,
            );
        }
    }

    tree.label_val(
        NID_PAYLOAD_PREVIEW,
        PAYLOAD_PREVIEW_RECT,
        "Live Payload Preview",
        &doc.payload,
    );
    tree.button(NID_CLEAR_FIELDS, layout::clear_fields_rect(), "Clear Fields", true, false);
    tree.button(NID_LOAD_SAMPLE, layout::load_sample_rect(), "Load Template Sample", true, false);
    tree.button(NID_VERIFY_ISO, layout::verify_iso_rect(), "Verify ISO Standard", true, false);

    // 3. Center Stage: Spec Badge, Contrast Badge, Interactive Preview Document
    let spec = doc.spec_badge();
    tree.label_val(NID_SPEC_BADGE, SPEC_BADGE_RECT, "Code Specification", &spec);
    let contrast = doc.contrast_badge();
    tree.label_val(NID_CONTRAST_BADGE, CONTRAST_BADGE_RECT, "WCAG Contrast", &contrast);

    let stage_val = match &doc.rendered {
        RenderedCode::Qr(qr) => format!(
            "QR V{} {}x{} ECC {} Mask {} QZ {} | {} | {}",
            qr.version,
            qr.size,
            qr.size,
            qr.ecc.short_code(),
            qr.mask,
            doc.state.quiet_modules,
            contrast,
            doc.payload
        ),
        RenderedCode::Linear(bc) => format!(
            "{} {} mod Chk {} | {} | {}",
            doc.state.mode.label(),
            bc.modules.len(),
            bc.checksum,
            contrast,
            bc.human_text
        ),
        RenderedCode::Error(e) => format!("Error: {e}"),
    };
    tree.document(
        NID_PREVIEW_STAGE,
        PREVIEW_CARD_RECT,
        "Live Scannable Code Preview",
        &stage_val,
        doc.focus == FocusField::None,
    );

    // 4. Right Panel: ECC, Color Themes, Module Style, Quiet Zone, Caption, Project & Export Files
    let is_qr = doc.state.mode == CodeMode::QrCode;
    for (i, ecc) in QrEcc::ALL.iter().copied().enumerate() {
        let lbl = format!("ECC {}", ecc.pill_label());
        tree.button(
            NID_ECC_BASE + i as u32,
            layout::ecc_rect(i),
            &lbl,
            is_qr,
            doc.state.ecc == ecc,
        );
    }

    for (i, theme) in ColorTheme::ALL.iter().copied().enumerate() {
        let lbl = format!("Theme: {}", theme.name());
        tree.button(
            NID_THEME_BASE + i as u32,
            layout::theme_rect(i),
            &lbl,
            true,
            doc.state.theme == theme,
        );
    }

    tree.button(
        NID_STYLE_SQUARE,
        layout::style_rect(0),
        "Module Style: Square",
        true,
        doc.state.module_style == ModuleStyle::Square,
    );
    tree.button(
        NID_STYLE_ROUNDED,
        layout::style_rect(1),
        "Module Style: Rounded",
        true,
        doc.state.module_style == ModuleStyle::Rounded,
    );

    tree.button(
        NID_QUIET_2,
        layout::quiet_rect(0),
        "Quiet Zone: 2 Modules",
        true,
        doc.state.quiet_modules == 2,
    );
    tree.button(
        NID_QUIET_4,
        layout::quiet_rect(1),
        "Quiet Zone: 4 Modules",
        true,
        doc.state.quiet_modules == 4,
    );

    tree.textbox(
        NID_CAPTION_INPUT,
        layout::caption_input_rect(),
        "Caption Label",
        &doc.state.caption,
        doc.focus == FocusField::Caption,
    );
    tree.checkbox(
        NID_CAPTION_TOGGLE,
        layout::caption_toggle_rect(),
        "Show Caption Label",
        doc.state.show_caption,
        true,
    );
    tree.textbox(
        NID_PROJECT_PATH,
        layout::project_path_rect(),
        "Project Path (.qr.json)",
        &doc.project_path,
        doc.focus == FocusField::ProjectPath,
    );

    tree.button(NID_PANEL_SVG, layout::panel_svg_rect(), "Write /home/qrcode.svg", true, false);
    tree.button(NID_PANEL_PNG, layout::panel_png_rect(), "Write /home/qrcode.png", true, false);
    tree.button(NID_PANEL_PDF, layout::panel_pdf_rect(), "Write /home/qr_labels.pdf", true, false);

    // 5. Status Bar
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Dispatch `OP_SEMANTIC_ACT` directly against `QrDocument` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut QrDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        id if (NID_MODE_BASE..NID_MODE_BASE + 3).contains(&id) && is_click => {
            let idx = (id - NID_MODE_BASE) as usize;
            doc.set_mode(CodeMode::ALL[idx]);
            SemanticOutcome::Ok
        }
        NID_UNDO if is_click => {
            doc.undo();
            SemanticOutcome::Ok
        }
        NID_REDO if is_click => {
            doc.redo();
            SemanticOutcome::Ok
        }
        NID_SAVE if is_click => {
            if let Err(e) = doc.save_project_to_fs(fs) {
                doc.status = format!("Save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD if is_click => {
            if let Err(e) = doc.load_project_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_RESET if is_click => {
            doc.reset_showcase();
            SemanticOutcome::Ok
        }
        NID_TB_SVG | NID_PANEL_SVG if is_click => {
            if let Err(e) = doc.export_svg_to_fs(fs) {
                doc.status = format!("SVG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_TB_PNG | NID_PANEL_PNG if is_click => {
            if let Err(e) = doc.export_png_to_fs(fs) {
                doc.status = format!("PNG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_TB_PDF | NID_PANEL_PDF if is_click => {
            if let Err(e) = doc.export_pdf_to_fs(fs) {
                doc.status = format!("PDF export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_TB_COPY if is_click => {
            doc.status = format!("Copied payload ({} B)", doc.payload.len());
            SemanticOutcome::Ok
        }
        id if (NID_TEMPLATE_BASE..NID_TEMPLATE_BASE + 5).contains(&id) && is_click => {
            let idx = (id - NID_TEMPLATE_BASE) as usize;
            doc.set_template(PayloadTemplate::ALL[idx]);
            SemanticOutcome::Ok
        }
        id if (NID_SLOT_BASE..NID_SLOT_BASE + 4).contains(&id) => {
            let slot = (id - NID_SLOT_BASE) as usize;
            if doc.slot_info(slot).is_none() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                    doc.focus = FocusField::Slot(slot);
                    SemanticOutcome::Ok
                }
                SemanticAction::SetValue(val) => {
                    doc.focus = FocusField::Slot(slot);
                    doc.set_slot_value(slot, val);
                    SemanticOutcome::Ok
                }
                SemanticAction::Toggle => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_URL_PRESET_BASE..NID_URL_PRESET_BASE + 5).contains(&id) && is_click => {
            if doc.state.template != PayloadTemplate::Url {
                return SemanticOutcome::NotFound;
            }
            doc.apply_url_preset((id - NID_URL_PRESET_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_WIFI_SEC_BASE..NID_WIFI_SEC_BASE + 3).contains(&id) && is_click => {
            if doc.state.template != PayloadTemplate::Wifi {
                return SemanticOutcome::NotFound;
            }
            let idx = (id - NID_WIFI_SEC_BASE) as usize;
            doc.set_wifi_security(WifiSecurity::ALL[idx]);
            SemanticOutcome::Ok
        }
        NID_WIFI_HIDDEN if is_toggle => {
            if doc.state.template != PayloadTemplate::Wifi {
                return SemanticOutcome::NotFound;
            }
            doc.toggle_wifi_hidden();
            SemanticOutcome::Ok
        }
        NID_PLAIN_TEXT if is_toggle => {
            if doc.state.template != PayloadTemplate::EmailText {
                return SemanticOutcome::NotFound;
            }
            doc.toggle_plain_text();
            SemanticOutcome::Ok
        }
        id if (NID_EAN_PRESET_BASE..NID_EAN_PRESET_BASE + 2).contains(&id) && is_click => {
            if doc.state.template != PayloadTemplate::Ean13Product {
                return SemanticOutcome::NotFound;
            }
            doc.apply_ean_preset((id - NID_EAN_PRESET_BASE) as usize);
            SemanticOutcome::Ok
        }
        NID_CLEAR_FIELDS if is_click => {
            doc.clear_active_template_fields();
            SemanticOutcome::Ok
        }
        NID_LOAD_SAMPLE if is_click => {
            doc.load_template_sample();
            SemanticOutcome::Ok
        }
        NID_VERIFY_ISO if is_click => {
            doc.run_live_verify();
            SemanticOutcome::Ok
        }
        id if (NID_ECC_BASE..NID_ECC_BASE + 4).contains(&id) && is_click => {
            let idx = (id - NID_ECC_BASE) as usize;
            doc.set_ecc(QrEcc::from_index(idx));
            SemanticOutcome::Ok
        }
        id if (NID_THEME_BASE..NID_THEME_BASE + 5).contains(&id) && is_click => {
            let idx = (id - NID_THEME_BASE) as usize;
            doc.set_theme(ColorTheme::ALL[idx]);
            SemanticOutcome::Ok
        }
        NID_STYLE_SQUARE if is_click => {
            doc.set_module_style(ModuleStyle::Square);
            SemanticOutcome::Ok
        }
        NID_STYLE_ROUNDED if is_click => {
            doc.set_module_style(ModuleStyle::Rounded);
            SemanticOutcome::Ok
        }
        NID_QUIET_2 if is_click => {
            doc.set_quiet_modules(2);
            SemanticOutcome::Ok
        }
        NID_QUIET_4 if is_click => {
            doc.set_quiet_modules(4);
            SemanticOutcome::Ok
        }
        NID_CAPTION_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::Caption;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::Caption;
                doc.set_caption_value(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Toggle => SemanticOutcome::Unsupported,
        },
        NID_CAPTION_TOGGLE if is_toggle => {
            doc.toggle_caption();
            SemanticOutcome::Ok
        }
        NID_PROJECT_PATH => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::ProjectPath;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::ProjectPath;
                doc.set_project_path(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Toggle => SemanticOutcome::Unsupported,
        },
        NID_PREVIEW_STAGE => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.run_live_verify();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        _ => {
            let tree = build_semantic_tree(doc);
            if tree.find(node_id).is_some() {
                SemanticOutcome::Unsupported
            } else {
                SemanticOutcome::NotFound
            }
        }
    }
}
