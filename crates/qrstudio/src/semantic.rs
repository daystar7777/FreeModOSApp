//! QRStudio — OS-Native Semantic Control v3 tree builder, declarative command schema,
//! Wi-Fi secret redaction, and `OP_SEMANTIC_ACT` router.
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use app_semantic::{
    contains_secret_pattern, format_schema_json, parse_adjust_delta, parse_command_line,
    parse_kv_arg, verb_eq, CommandSpec, LogActor, Role, SemanticAction, SemanticLogger,
    SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND, CAP_INVOKE, CAP_SCROLL, ST_ENABLED,
    ST_FOCUSED, ST_INTERACTIVE, ST_SECRET, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use studio_io::FsBackend;

use crate::engine::{now_ms, QrDocument, RenderedCode};
use crate::layout::{
    self, APP_CTL_RECT, CONTRAST_BADGE_RECT, PAYLOAD_PREVIEW_RECT, PREVIEW_CARD_RECT,
    SPEC_BADGE_RECT, STATUS_RECT,
};
use crate::model::{
    CodeMode, ColorTheme, FocusField, ModuleStyle, PayloadTemplate, WifiSecurity,
};
use crate::qr::QrEcc;

pub const APP_ID: &str = "qrstudio";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 is reserved by app_semantic)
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
pub const NID_SLOT_BASE: u32 = 40; // 40..=43 (active template inputs; Wi-Fi slot 1 = Password)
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
pub const NID_QUIET_SLIDER: u32 = 90;

pub const NID_SPEC_BADGE: u32 = 95;
pub const NID_CONTRAST_BADGE: u32 = 96;
pub const NID_PREVIEW_STAGE: u32 = 97;
pub const NID_STATUS: u32 = 98;

/// Optional OS side effect requested by a semantic action (e.g., clipboard write).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticEffect {
    None,
    CopyPayload,
}

/// Complete declarative Semantic Control v3 command surface exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "mode",
        args: "<qr|code128|ean13>",
        summary: "Switch barcode symbology mode",
    },
    CommandSpec {
        verb: "template",
        args: "<url|wifi|vcard|email|ean13>",
        summary: "Switch active payload template",
    },
    CommandSpec {
        verb: "ecc",
        args: "<l|m|q|h>",
        summary: "Set QR Reed-Solomon ECC level",
    },
    CommandSpec {
        verb: "theme",
        args: "<classic|navy|emerald|crimson|inverted>",
        summary: "Set high-contrast color theme",
    },
    CommandSpec {
        verb: "style",
        args: "<square|rounded>",
        summary: "Set QR module corner style",
    },
    CommandSpec {
        verb: "quiet",
        args: "<2|4|+N|-N|inc|dec|min|max>",
        summary: "Adjust quiet zone margin modules",
    },
    CommandSpec {
        verb: "caption",
        args: "<on|off|toggle|TEXT>",
        summary: "Toggle or set caption below code",
    },
    CommandSpec {
        verb: "url",
        args: "<URL> [ref=<TAG>]",
        summary: "Set URL payload and optional ref tag",
    },
    CommandSpec {
        verb: "wifi",
        args: "ssid=<NAME> [password=<PASS>] [sec=<wpa|wep|open>] [hidden=<on|off>]",
        summary: "Configure Wi-Fi QR (password redacted)",
    },
    CommandSpec {
        verb: "vcard",
        args: "name=<N> [org=<O>] [phone=<P>] [email=<E>]",
        summary: "Configure vCard 3.0 contact payload",
    },
    CommandSpec {
        verb: "email",
        args: "to=<ADDR> [subject=<S>] [body=<B>] [plain=<on|off>]",
        summary: "Configure mailto or plain text payload",
    },
    CommandSpec {
        verb: "ean",
        args: "<DIGITS> [product=<NAME>]",
        summary: "Configure EAN-13 product barcode",
    },
    CommandSpec {
        verb: "field",
        args: "<0..3> <VALUE>",
        summary: "Set active template slot value",
    },
    CommandSpec {
        verb: "preset",
        args: "<0..4|ean0|ean1>",
        summary: "Apply built-in sample preset",
    },
    CommandSpec {
        verb: "clear",
        args: "",
        summary: "Clear active template fields",
    },
    CommandSpec {
        verb: "sample",
        args: "",
        summary: "Load active template sample",
    },
    CommandSpec {
        verb: "verify",
        args: "",
        summary: "Verify ISO matrix or 1D checksum",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone edit",
    },
    CommandSpec {
        verb: "reset",
        args: "",
        summary: "Reset studio to default showcase",
    },
    CommandSpec {
        verb: "project",
        args: "<PATH>",
        summary: "Set .qr.json project file path",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save project to .qr.json",
    },
    CommandSpec {
        verb: "load",
        args: "",
        summary: "Load project from .qr.json",
    },
    CommandSpec {
        verb: "export",
        args: "<svg|png|pdf>",
        summary: "Export SVG, PNG, or A4 label PDF",
    },
    CommandSpec {
        verb: "copy",
        args: "",
        summary: "Copy raw payload to clipboard",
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
        summary: "Refresh redacted studio status",
    },
];

pub fn build_semantic_tree(doc: &QrDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Reserved Semantic Control v3 root Command/Action Controller (NID_APP_CTL = 1)
    let spec = doc.spec_badge();
    let contrast = doc.contrast_badge();
    let ctl_summary = format!(
        "{} | {} | {} | {}",
        doc.state.mode.label(),
        spec,
        contrast,
        doc.state.template.short_label()
    );
    tree.app_control(APP_CTL_RECT, "QRStudio Control", &ctl_summary);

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
            if doc.is_slot_secret(s) {
                tree.password(
                    NID_SLOT_BASE + s as u32,
                    layout::slot_input_rect(s),
                    lbl,
                    doc.focus == FocusField::Slot(s),
                );
            } else {
                tree.textbox(
                    NID_SLOT_BASE + s as u32,
                    layout::slot_input_rect(s),
                    lbl,
                    val,
                    doc.focus == FocusField::Slot(s),
                );
            }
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

    let safe_payload = doc.redacted_payload();
    tree.label_val(
        NID_PAYLOAD_PREVIEW,
        PAYLOAD_PREVIEW_RECT,
        "Live Payload Preview",
        &safe_payload,
    );
    tree.button(NID_CLEAR_FIELDS, layout::clear_fields_rect(), "Clear Fields", true, false);
    tree.button(NID_LOAD_SAMPLE, layout::load_sample_rect(), "Load Template Sample", true, false);
    tree.button(NID_VERIFY_ISO, layout::verify_iso_rect(), "Verify ISO Standard", true, false);

    // 3. Center Stage: Spec Badge, Contrast Badge, Interactive Preview Canvas
    tree.label_val(NID_SPEC_BADGE, SPEC_BADGE_RECT, "Code Specification", &spec);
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
            safe_payload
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
    let mut canvas_st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SCROLL
        | CAP_ADJUST
        | CAP_INVOKE;
    if doc.focus == FocusField::None {
        canvas_st |= ST_FOCUSED;
    }
    tree.push(
        NID_PREVIEW_STAGE,
        Role::Canvas,
        canvas_st,
        PREVIEW_CARD_RECT,
        "Live Scannable Code Canvas",
        &stage_val,
    );

    // 4. Right Panel: ECC, Color Themes, Module Style, Quiet Zone Slider & Presets, Caption, Project & Exports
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

    tree.slider(
        NID_QUIET_SLIDER,
        layout::quiet_slider_rect(),
        "Quiet Zone Modules",
        &format!("{} modules", doc.state.quiet_modules),
        true,
        false,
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

/// Produce compact valid JSON (`<= 8 KiB`) describing QRStudio's Semantic Control v3 schema.
pub fn schema_json(doc: &QrDocument) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json(APP_ID, APP_VERSION, COMMANDS, &tree)
}

/// Detect whether a semantic command string carries or modifies a Wi-Fi password or secret.
pub fn is_sensitive_command(doc: &QrDocument, raw: &str) -> bool {
    if contains_secret_pattern(raw) {
        return true;
    }
    let (verb, args) = parse_command_line(raw);
    if verb_eq(verb, "wifi") {
        if parse_kv_arg(args, "password").is_some()
            || parse_kv_arg(args, "pass").is_some()
            || parse_kv_arg(args, "pwd").is_some()
        {
            return true;
        }
    }
    if verb_eq(verb, "field") && doc.state.template == PayloadTemplate::Wifi {
        let (slot_tok, rest) = parse_command_line(args);
        if slot_tok == "1" && !rest.is_empty() {
            return true;
        }
    }
    false
}

/// Build a semantic tree snapshot for `dispatch_action_logged` / `dispatch_semantic_act_logged`,
/// automatically tagging `NID_APP_CTL` or `NID_PREVIEW_STAGE` as `ST_SECRET` if the command
/// contains a Wi-Fi password so `SemanticLogger` never persists plaintext secrets.
pub fn build_tree_for_dispatch(doc: &QrDocument, node_id: u32, arg: &str) -> SemanticTree {
    let base = build_semantic_tree(doc);
    if !matches!(node_id, NID_APP_CTL | NID_PREVIEW_STAGE) || !is_sensitive_command(doc, arg) {
        return base;
    }
    let mut masked = SemanticTree::new();
    for n in base.nodes() {
        let st = if n.id == node_id {
            n.states | ST_SECRET
        } else {
            n.states
        };
        masked.push_child(n.id, n.parent_id, n.role, st, n.rect, &n.label, &n.value);
    }
    masked
}

/// Merge entries logged by domain/file-I/O calls during a semantic dispatch back into `dst`.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger, fallback_act_id: u32) {
    for e in src.entries() {
        dst.record(
            e.ts_ms,
            e.node_id,
            if e.act_id != 0 { e.act_id } else { fallback_act_id },
            e.kind,
            e.level,
            e.actor,
            e.sensitive,
            e.no_coalesce,
            &e.verb,
            &e.target,
            &e.detail,
        );
    }
}

fn parse_bool_toggle(s: &str, current: bool) -> Option<bool> {
    let t = s.trim();
    if verb_eq(t, "on") || verb_eq(t, "true") || t == "1" {
        Some(true)
    } else if verb_eq(t, "off") || verb_eq(t, "false") || t == "0" {
        Some(false)
    } else if verb_eq(t, "toggle") {
        Some(!current)
    } else {
        None
    }
}

fn parse_mode(s: &str) -> Option<CodeMode> {
    let t = s.trim();
    if verb_eq(t, "qr") || verb_eq(t, "qrcode") || verb_eq(t, "qr_code") {
        Some(CodeMode::QrCode)
    } else if verb_eq(t, "code128") || verb_eq(t, "c128") || verb_eq(t, "128") {
        Some(CodeMode::Code128)
    } else if verb_eq(t, "ean13") || verb_eq(t, "ean-13") || verb_eq(t, "ean") {
        Some(CodeMode::Ean13)
    } else {
        None
    }
}

fn parse_template(s: &str) -> Option<PayloadTemplate> {
    let t = s.trim();
    if verb_eq(t, "url") || verb_eq(t, "link") {
        Some(PayloadTemplate::Url)
    } else if verb_eq(t, "wifi") || verb_eq(t, "wi-fi") {
        Some(PayloadTemplate::Wifi)
    } else if verb_eq(t, "vcard") || verb_eq(t, "contact") {
        Some(PayloadTemplate::VCard)
    } else if verb_eq(t, "email") || verb_eq(t, "email_text") || verb_eq(t, "text") {
        Some(PayloadTemplate::EmailText)
    } else if verb_eq(t, "ean13") || verb_eq(t, "ean13_product") || verb_eq(t, "product") {
        Some(PayloadTemplate::Ean13Product)
    } else {
        None
    }
}

fn parse_ecc(s: &str) -> Option<QrEcc> {
    let t = s.trim();
    if verb_eq(t, "l") || verb_eq(t, "low") || t == "0" {
        Some(QrEcc::L)
    } else if verb_eq(t, "m") || verb_eq(t, "medium") || t == "1" {
        Some(QrEcc::M)
    } else if verb_eq(t, "q") || verb_eq(t, "quartile") || t == "2" {
        Some(QrEcc::Q)
    } else if verb_eq(t, "h") || verb_eq(t, "high") || t == "3" {
        Some(QrEcc::H)
    } else {
        None
    }
}

fn parse_theme(s: &str) -> Option<ColorTheme> {
    let t = s.trim();
    if verb_eq(t, "classic") || verb_eq(t, "ink") || t == "0" {
        Some(ColorTheme::ClassicInk)
    } else if verb_eq(t, "navy") || verb_eq(t, "deep_navy") || t == "1" {
        Some(ColorTheme::DeepNavy)
    } else if verb_eq(t, "emerald") || t == "2" {
        Some(ColorTheme::EmeraldStudio)
    } else if verb_eq(t, "crimson") || t == "3" {
        Some(ColorTheme::CrimsonBrand)
    } else if verb_eq(t, "inverted") || verb_eq(t, "dark") || t == "4" {
        Some(ColorTheme::InvertedDark)
    } else {
        None
    }
}

fn parse_style(s: &str) -> Option<ModuleStyle> {
    let t = s.trim();
    if verb_eq(t, "square") || t == "0" {
        Some(ModuleStyle::Square)
    } else if verb_eq(t, "rounded") || verb_eq(t, "round") || t == "1" {
        Some(ModuleStyle::Rounded)
    } else {
        None
    }
}

fn parse_wifi_sec(s: &str) -> Option<WifiSecurity> {
    let t = s.trim();
    if verb_eq(t, "wpa") || verb_eq(t, "wpa2") {
        Some(WifiSecurity::Wpa)
    } else if verb_eq(t, "wep") {
        Some(WifiSecurity::Wep)
    } else if verb_eq(t, "open") || verb_eq(t, "nopass") || verb_eq(t, "none") {
        Some(WifiSecurity::Open)
    } else {
        None
    }
}

fn adjust_quiet_zone(doc: &mut QrDocument, arg: &str) -> SemanticOutcome {
    let cur = doc.state.quiet_modules as i32;
    let Some(next) = parse_adjust_delta(arg, cur, 2, 2, 4) else {
        return SemanticOutcome::Unsupported;
    };
    let target = if next <= 2 { 2 } else { 4 };
    doc.set_quiet_modules(target);
    SemanticOutcome::Ok
}

fn cycle_theme_by_delta(doc: &mut QrDocument, arg: &str) -> SemanticOutcome {
    let s = arg.trim();
    let cur = ColorTheme::ALL
        .iter()
        .position(|&t| t == doc.state.theme)
        .unwrap_or(0) as i32;
    let next_idx = if verb_eq(s, "up") || verb_eq(s, "left") || verb_eq(s, "prev") {
        (cur - 1).rem_euclid(ColorTheme::ALL.len() as i32)
    } else if verb_eq(s, "down") || verb_eq(s, "right") || verb_eq(s, "next") {
        (cur + 1).rem_euclid(ColorTheme::ALL.len() as i32)
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        0
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        (ColorTheme::ALL.len() - 1) as i32
    } else if let Some(v) =
        parse_adjust_delta(s, cur, 1, 0, (ColorTheme::ALL.len() - 1) as i32)
    {
        v
    } else {
        return SemanticOutcome::Unsupported;
    };
    doc.set_theme(ColorTheme::ALL[next_idx as usize]);
    SemanticOutcome::Ok
}

fn adjust_ecc_or_quiet(doc: &mut QrDocument, arg: &str) -> SemanticOutcome {
    if doc.state.mode == CodeMode::QrCode {
        let cur = QrEcc::ALL
            .iter()
            .position(|&e| e == doc.state.ecc)
            .unwrap_or(1) as i32;
        if let Some(next) = parse_adjust_delta(arg, cur, 1, 0, (QrEcc::ALL.len() - 1) as i32) {
            doc.set_ecc(QrEcc::from_index(next as usize));
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }
    adjust_quiet_zone(doc, arg)
}

/// Execute a Semantic Control v3 command string against `QrDocument` and `FsBackend`.
pub fn execute_command(
    doc: &mut QrDocument,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> (SemanticOutcome, SemanticEffect) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }
    let sensitive = is_sensitive_command(doc, raw);
    let (outcome, effect) = execute_command_inner(doc, fs, verb, args);
    if outcome == SemanticOutcome::Ok {
        let ts = now_ms();
        if sensitive {
            doc.sem_log
                .log_secret(ts, LogActor::Agent, NID_APP_CTL, verb, "QRStudio Control");
        } else {
            let detail = if args.is_empty() { "ok" } else { args };
            doc.sem_log
                .log_cmd(ts, LogActor::Agent, 0, verb, "QRStudio Control", detail);
        }
    }
    (outcome, effect)
}

fn execute_command_inner(
    doc: &mut QrDocument,
    fs: &mut dyn FsBackend,
    verb: &str,
    args: &str,
) -> (SemanticOutcome, SemanticEffect) {

    if verb_eq(verb, "mode") {
        let (tok, _) = parse_command_line(args);
        let Some(mode) = parse_mode(tok) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        doc.set_mode(mode);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "template") {
        let (tok, _) = parse_command_line(args);
        let Some(tpl) = parse_template(tok) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        doc.set_template(tpl);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "ecc") {
        let (tok, _) = parse_command_line(args);
        let Some(ecc) = parse_ecc(tok) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        doc.set_ecc(ecc);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "theme") {
        let (tok, _) = parse_command_line(args);
        let Some(theme) = parse_theme(tok) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        doc.set_theme(theme);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "style") {
        let (tok, _) = parse_command_line(args);
        let Some(style) = parse_style(tok) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        doc.set_module_style(style);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "quiet") {
        return (adjust_quiet_zone(doc, args), SemanticEffect::None);
    }

    if verb_eq(verb, "caption") {
        let trimmed = args.trim();
        if trimmed.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        if let Some(show) = parse_bool_toggle(trimmed, doc.state.show_caption) {
            if doc.state.show_caption != show {
                doc.toggle_caption();
            }
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        doc.set_caption_value(trimmed);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "url") {
        let trimmed = args.trim();
        if trimmed.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        doc.set_template(PayloadTemplate::Url);
        let url_val = if let Some(v) = parse_kv_arg(trimmed, "url") {
            v
        } else {
            parse_command_line(trimmed).0
        };
        if url_val.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        doc.set_slot_value(0, url_val);
        if let Some(r) = parse_kv_arg(trimmed, "ref") {
            doc.set_slot_value(1, r);
        }
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "wifi") {
        let ssid = parse_kv_arg(args, "ssid");
        let pass = parse_kv_arg(args, "password")
            .or_else(|| parse_kv_arg(args, "pass"))
            .or_else(|| parse_kv_arg(args, "pwd"));
        let sec = parse_kv_arg(args, "sec").or_else(|| parse_kv_arg(args, "security"));
        let hidden = parse_kv_arg(args, "hidden");
        if ssid.is_none() && pass.is_none() && sec.is_none() && hidden.is_none() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        doc.set_template(PayloadTemplate::Wifi);
        if let Some(s) = ssid {
            doc.set_slot_value(0, s);
        }
        if let Some(p) = pass {
            doc.set_slot_value(1, p);
            doc.sem_log
                .log_secret(now_ms(), LogActor::Agent, NID_SLOT_BASE + 1, "wifi.password", "Wi-Fi Passphrase");
        }
        if let Some(sec_s) = sec {
            let Some(ws) = parse_wifi_sec(sec_s) else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            };
            doc.set_wifi_security(ws);
        }
        if let Some(h_s) = hidden {
            let Some(hv) = parse_bool_toggle(h_s, doc.state.wifi_hidden) else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            };
            if doc.state.wifi_hidden != hv {
                doc.toggle_wifi_hidden();
            }
        }
        doc.status = format!("Configured Wi-Fi SSID '{}' ({})", doc.state.wifi_ssid, doc.state.wifi_security.label());
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "vcard") {
        let name = parse_kv_arg(args, "name");
        let org = parse_kv_arg(args, "org");
        let phone = parse_kv_arg(args, "phone");
        let email = parse_kv_arg(args, "email");
        if name.is_none() && org.is_none() && phone.is_none() && email.is_none() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        doc.set_template(PayloadTemplate::VCard);
        if let Some(v) = name {
            doc.set_slot_value(0, v);
        }
        if let Some(v) = org {
            doc.set_slot_value(1, v);
        }
        if let Some(v) = phone {
            doc.set_slot_value(2, v);
        }
        if let Some(v) = email {
            doc.set_slot_value(3, v);
        }
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "email") {
        let to = parse_kv_arg(args, "to");
        let subject = parse_kv_arg(args, "subject");
        let body = parse_kv_arg(args, "body");
        let plain = parse_kv_arg(args, "plain");
        if to.is_none() && subject.is_none() && body.is_none() && plain.is_none() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        doc.set_template(PayloadTemplate::EmailText);
        if let Some(v) = to {
            doc.set_slot_value(0, v);
        }
        if let Some(v) = subject {
            doc.set_slot_value(1, v);
        }
        if let Some(v) = body {
            doc.set_slot_value(2, v);
        }
        if let Some(p_s) = plain {
            let Some(pv) = parse_bool_toggle(p_s, doc.state.plain_text_mode) else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            };
            if doc.state.plain_text_mode != pv {
                doc.toggle_plain_text();
            }
        }
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "ean") {
        let trimmed = args.trim();
        if trimmed.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let digits = parse_kv_arg(trimmed, "digits").unwrap_or_else(|| parse_command_line(trimmed).0);
        if digits.is_empty() || !digits.bytes().any(|b| b.is_ascii_digit()) {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        doc.set_template(PayloadTemplate::Ean13Product);
        doc.set_slot_value(0, digits);
        if let Some(prod) = parse_kv_arg(trimmed, "product") {
            doc.set_slot_value(1, prod);
        }
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "field") {
        let (slot_tok, val) = parse_command_line(args);
        let Ok(slot) = slot_tok.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        if !doc.set_slot_value(slot, val) {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        if doc.is_slot_secret(slot) {
            doc.sem_log
                .log_secret(now_ms(), LogActor::Agent, NID_SLOT_BASE + slot as u32, "field.secret", "Wi-Fi Passphrase");
        }
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "preset") {
        let (tok, _) = parse_command_line(args);
        if verb_eq(tok, "ean0") {
            doc.apply_ean_preset(0);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(tok, "ean1") {
            doc.apply_ean_preset(1);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        let Ok(idx) = tok.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        if idx >= 5 {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        doc.apply_url_preset(idx);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "clear") {
        doc.clear_active_template_fields();
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "sample") {
        doc.load_template_sample();
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "verify") {
        doc.run_live_verify();
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "undo") {
        doc.undo();
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "redo") {
        doc.redo();
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "reset") {
        doc.reset_showcase();
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "project") {
        let trimmed = args.trim();
        if trimmed.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        doc.set_project_path(trimmed);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "save") {
        if let Err(e) = doc.save_project_to_fs(fs) {
            doc.status = format!("Save failed: {e}");
        }
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "load") {
        if let Err(e) = doc.load_project_from_fs(fs) {
            doc.status = format!("Load failed: {e}");
        }
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "export") {
        let (tok, _) = parse_command_line(args);
        if verb_eq(tok, "svg") {
            if let Err(e) = doc.export_svg_to_fs(fs) {
                doc.status = format!("SVG export failed: {e}");
            }
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(tok, "png") {
            if let Err(e) = doc.export_png_to_fs(fs) {
                doc.status = format!("PNG export failed: {e}");
            }
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(tok, "pdf") {
            if let Err(e) = doc.export_pdf_to_fs(fs) {
                doc.status = format!("PDF export failed: {e}");
            }
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "copy") {
        doc.status = format!("Copied payload ({} B)", doc.payload.len());
        return (SemanticOutcome::Ok, SemanticEffect::CopyPayload);
    }

    if verb_eq(verb, "help") {
        let mut verbs = String::new();
        for (i, c) in COMMANDS.iter().enumerate() {
            if i > 0 {
                verbs.push(',');
            }
            verbs.push_str(c.verb);
        }
        doc.status = format!("Commands ({}): {}", COMMANDS.len(), verbs);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "schema") {
        let json = schema_json(doc);
        doc.status = format!(
            "Schema v3: {} v{} ({} cmds, {} B)",
            APP_ID,
            APP_VERSION,
            COMMANDS.len(),
            json.len()
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "status") {
        doc.status = format!(
            "{} | {} | {} | {} | QZ {}",
            doc.state.mode.label(),
            doc.spec_badge(),
            doc.contrast_badge(),
            doc.state.template.label(),
            doc.state.quiet_modules
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    (SemanticOutcome::Unsupported, SemanticEffect::None)
}

/// Dispatch `OP_SEMANTIC_ACT` with optional OS side-effect return.
pub fn handle_semantic_act_with_effect(
    doc: &mut QrDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Invoke | SemanticAction::Focus => execute_command(doc, fs, "status"),
            SemanticAction::Toggle
            | SemanticAction::Select
            | SemanticAction::Scroll(_)
            | SemanticAction::Adjust(_) => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        id if (NID_MODE_BASE..NID_MODE_BASE + 3).contains(&id) && is_click => {
            let idx = (id - NID_MODE_BASE) as usize;
            doc.set_mode(CodeMode::ALL[idx]);
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        NID_UNDO if is_click => {
            doc.undo();
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        NID_REDO if is_click => {
            doc.redo();
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        NID_SAVE if is_click => {
            if let Err(e) = doc.save_project_to_fs(fs) {
                doc.status = format!("Save failed: {e}");
            }
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        NID_LOAD if is_click => {
            if let Err(e) = doc.load_project_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        NID_RESET if is_click => {
            doc.reset_showcase();
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        NID_TB_SVG | NID_PANEL_SVG if is_click => {
            if let Err(e) = doc.export_svg_to_fs(fs) {
                doc.status = format!("SVG export failed: {e}");
            }
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        NID_TB_PNG | NID_PANEL_PNG if is_click => {
            if let Err(e) = doc.export_png_to_fs(fs) {
                doc.status = format!("PNG export failed: {e}");
            }
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        NID_TB_PDF | NID_PANEL_PDF if is_click => {
            if let Err(e) = doc.export_pdf_to_fs(fs) {
                doc.status = format!("PDF export failed: {e}");
            }
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        NID_TB_COPY if is_click => {
            doc.status = format!("Copied payload ({} B)", doc.payload.len());
            (SemanticOutcome::Ok, SemanticEffect::CopyPayload)
        }
        id if (NID_TEMPLATE_BASE..NID_TEMPLATE_BASE + 5).contains(&id) && is_click => {
            let idx = (id - NID_TEMPLATE_BASE) as usize;
            doc.set_template(PayloadTemplate::ALL[idx]);
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        id if (NID_SLOT_BASE..NID_SLOT_BASE + 4).contains(&id) => {
            let slot = (id - NID_SLOT_BASE) as usize;
            if doc.slot_info(slot).is_none() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                    doc.focus = FocusField::Slot(slot);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::SetValue(val) => {
                    doc.focus = FocusField::Slot(slot);
                    doc.set_slot_value(slot, val);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::Toggle
                | SemanticAction::Scroll(_)
                | SemanticAction::Adjust(_)
                | SemanticAction::Command(_) => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        id if (NID_URL_PRESET_BASE..NID_URL_PRESET_BASE + 5).contains(&id) && is_click => {
            if doc.state.template != PayloadTemplate::Url {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            doc.apply_url_preset((id - NID_URL_PRESET_BASE) as usize);
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        id if (NID_WIFI_SEC_BASE..NID_WIFI_SEC_BASE + 3).contains(&id) && is_click => {
            if doc.state.template != PayloadTemplate::Wifi {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            let idx = (id - NID_WIFI_SEC_BASE) as usize;
            doc.set_wifi_security(WifiSecurity::ALL[idx]);
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        NID_WIFI_HIDDEN if is_toggle => {
            if doc.state.template != PayloadTemplate::Wifi {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            doc.toggle_wifi_hidden();
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        NID_PLAIN_TEXT if is_toggle => {
            if doc.state.template != PayloadTemplate::EmailText {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            doc.toggle_plain_text();
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        id if (NID_EAN_PRESET_BASE..NID_EAN_PRESET_BASE + 2).contains(&id) && is_click => {
            if doc.state.template != PayloadTemplate::Ean13Product {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            doc.apply_ean_preset((id - NID_EAN_PRESET_BASE) as usize);
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        NID_CLEAR_FIELDS if is_click => {
            doc.clear_active_template_fields();
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        NID_LOAD_SAMPLE if is_click => {
            doc.load_template_sample();
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        NID_VERIFY_ISO if is_click => {
            doc.run_live_verify();
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        id if (NID_ECC_BASE..NID_ECC_BASE + 4).contains(&id) && is_click => {
            let idx = (id - NID_ECC_BASE) as usize;
            doc.set_ecc(QrEcc::from_index(idx));
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        id if (NID_THEME_BASE..NID_THEME_BASE + 5).contains(&id) && is_click => {
            let idx = (id - NID_THEME_BASE) as usize;
            doc.set_theme(ColorTheme::ALL[idx]);
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        NID_STYLE_SQUARE if is_click => {
            doc.set_module_style(ModuleStyle::Square);
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        NID_STYLE_ROUNDED if is_click => {
            doc.set_module_style(ModuleStyle::Rounded);
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        NID_QUIET_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                (adjust_quiet_zone(doc, arg), SemanticEffect::None)
            }
            SemanticAction::Invoke | SemanticAction::Toggle => {
                let next = if doc.state.quiet_modules <= 2 { 4 } else { 2 };
                doc.set_quiet_modules(next);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            SemanticAction::Select | SemanticAction::Scroll(_) | SemanticAction::Command(_) => {
                (SemanticOutcome::Unsupported, SemanticEffect::None)
            }
        },
        NID_QUIET_2 if is_click => {
            doc.set_quiet_modules(2);
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        NID_QUIET_4 if is_click => {
            doc.set_quiet_modules(4);
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        NID_CAPTION_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::Caption;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::Caption;
                doc.set_caption_value(v);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Toggle
            | SemanticAction::Scroll(_)
            | SemanticAction::Adjust(_)
            | SemanticAction::Command(_) => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_CAPTION_TOGGLE if is_toggle => {
            doc.toggle_caption();
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
        NID_PROJECT_PATH => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::ProjectPath;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::ProjectPath;
                doc.set_project_path(v);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Toggle
            | SemanticAction::Scroll(_)
            | SemanticAction::Adjust(_)
            | SemanticAction::Command(_) => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_PREVIEW_STAGE => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.run_live_verify();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Scroll(arg) => (cycle_theme_by_delta(doc, arg), SemanticEffect::None),
            SemanticAction::Adjust(arg) => (adjust_ecc_or_quiet(doc, arg), SemanticEffect::None),
            SemanticAction::Command(cmd) => execute_command(doc, fs, cmd),
            SemanticAction::SetValue(_) | SemanticAction::Toggle => {
                (SemanticOutcome::Unsupported, SemanticEffect::None)
            }
        },
        _ => {
            let tree = build_semantic_tree(doc);
            if tree.find(node_id).is_some() {
                (SemanticOutcome::Unsupported, SemanticEffect::None)
            } else {
                (SemanticOutcome::NotFound, SemanticEffect::None)
            }
        }
    }
}

/// Dispatch `OP_SEMANTIC_ACT` directly against `QrDocument` and `FsBackend`.
#[cfg_attr(target_os = "none", allow(dead_code))]
pub fn handle_semantic_act(
    doc: &mut QrDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    handle_semantic_act_with_effect(doc, fs, node_id, action).0
}
