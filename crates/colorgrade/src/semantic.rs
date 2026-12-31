//! ColorGrade OS-Native Semantic Control v3 tree builder, `NID_APP_CTL` command catalog,
//! declarative JSON schema generator, and `OP_SEMANTIC_ACT` router.
//! Exposes 85 bounded semantic nodes (`<= 96`) with `NID_APP_CTL` (`id=1`), `Role::Canvas`
//! viewport/scopes/curve/wheels, `Role::Slider` primaries & wheel luma tracks, `parent_id`
//! hierarchy, explicit `CAP_*` bits, and full zero-coordinate command control.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec,
    LogActor, Role, SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND,
    CAP_INVOKE, CAP_SCROLL, CAP_SELECT, CAP_SET_VALUE, CAP_TOGGLE, ST_ENABLED, ST_FOCUSED,
    ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::engine::ColorGradeDoc;
use crate::layout::{self, CURVE_GRAPH_RECT, IMAGE_FRAME_RECT, SCOPE_AREA_RECT, STATUS_RECT};
use crate::model::{
    FocusField, PresetId, PrimaryParam, ScopeMode, WheelId, CURVE_LABELS, CURVE_POINTS,
    PRESET_COUNT, PRIMARY_COUNT,
};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 reserved by app_semantic)
pub const NID_OPEN_IMG: u32 = 10;
pub const NID_EXPORT_PNG: u32 = 11;
pub const NID_EXPORT_CUBE: u32 = 12;
pub const NID_IMPORT_CUBE: u32 = 13;
pub const NID_SAVE_PROJ: u32 = 14;
pub const NID_LOAD_PROJ: u32 = 15;
pub const NID_UNDO: u32 = 16;
pub const NID_REDO: u32 = 17;
pub const NID_RESET_ALL: u32 = 18;
pub const NID_WIPE_TOGGLE: u32 = 19;
pub const NID_LUT_TOGGLE: u32 = 20;
pub const NID_BYPASS_TOGGLE: u32 = 21;
pub const NID_RELOAD_DEMO: u32 = 22;

pub const NID_PRESET_BASE: u32 = 30; // 30..=35 (6 presets)
pub const NID_CURVE_GRAPH: u32 = 39; // Role::Canvas parent for 5 tone curve points
pub const NID_CURVE_PT_BASE: u32 = 40; // 40..=44 (5 curve points)
pub const NID_CURVE_DEC: u32 = 45;
pub const NID_CURVE_INC: u32 = 46;
pub const NID_CURVE_RESET: u32 = 47;
pub const NID_PATH_INPUT: u32 = 48;

pub const NID_SCOPE_BASE: u32 = 50; // 50..=53 (4 scope modes)
pub const NID_SCOPES_VIEW: u32 = 54; // Role::Canvas parent for scope tabs

// 3-Way Color Wheels (stride 10 per wheel: Lift=60..68, Gamma=70..78, Gain=80..88)
pub const NID_WHEEL_GROUP_BASE: u32 = 60;
pub const WHEEL_STRIDE: u32 = 10;
pub const WHEEL_OFF_DISC: u32 = 0;
pub const WHEEL_OFF_RESET: u32 = 1;
pub const WHEEL_OFF_XM: u32 = 2;
pub const WHEEL_OFF_XP: u32 = 3;
pub const WHEEL_OFF_YM: u32 = 4;
pub const WHEEL_OFF_YP: u32 = 5;
pub const WHEEL_OFF_LM: u32 = 6;
pub const WHEEL_OFF_LP: u32 = 7;
pub const WHEEL_OFF_LUMA: u32 = 8;

// 7 Primary Controls (stride 4 per primary: 90..=116)
pub const NID_PRIMARY_BASE: u32 = 90;
pub const PRIMARY_STRIDE: u32 = 4;
pub const PRIM_OFF_DEC: u32 = 0;
pub const PRIM_OFF_SLIDER: u32 = 1;
pub const PRIM_OFF_INC: u32 = 2;

pub const NID_VIEWPORT: u32 = 120;
pub const NID_STATUS: u32 = 121;

/// Complete declarative Semantic Control v3 command catalog on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "preset",
        args: "<neutral|teal_orange|kodak_2383|cyber_neon|nordic_cool|noir_bw|0..5>",
        summary: "Apply film/cinema look preset",
    },
    CommandSpec {
        verb: "reset",
        args: "[all|lift|gamma|gain|curve]",
        summary: "Reset full grade, color wheel, or tone curve",
    },
    CommandSpec {
        verb: "wheel",
        args: "<lift|gamma|gain> x=<N> y=<N> [luma=<N>]",
        summary: "Set 3-way color wheel chroma and luma",
    },
    CommandSpec {
        verb: "wheel.nudge",
        args: "<lift|gamma|gain> [dx=<N>] [dy=<N>] [dl=<N>]",
        summary: "Nudge 3-way color wheel by delta",
    },
    CommandSpec {
        verb: "wheel.luma",
        args: "<lift|gamma|gain> <+N|-N|=N|N|min|max>",
        summary: "Adjust wheel master luma (-50..+50)",
    },
    CommandSpec {
        verb: "primary",
        args: "<exposure|contrast|saturation|temperature|tint|highlights|shadows> <+N|-N|=N|N>",
        summary: "Set or adjust primary slider (-100..+100)",
    },
    CommandSpec {
        verb: "curve",
        args: "<black|shadow|mid|high|white|0..4> <+N|-N|=N|N>",
        summary: "Set or adjust tone curve point (-100..+100)",
    },
    CommandSpec {
        verb: "curve.select",
        args: "<black|shadow|mid|high|white|0..4>",
        summary: "Select active tone curve control point",
    },
    CommandSpec {
        verb: "curve.reset",
        args: "",
        summary: "Reset 5-point tone curve to flat",
    },
    CommandSpec {
        verb: "scope",
        args: "<dual|parade|histo|vector|next>",
        summary: "Switch live video scope view",
    },
    CommandSpec {
        verb: "wipe",
        args: "<on|off|toggle|5..95|+N|-N>",
        summary: "Toggle or adjust Before/After split wipe",
    },
    CommandSpec {
        verb: "bypass",
        args: "<on|off|toggle>",
        summary: "Toggle full grade bypass",
    },
    CommandSpec {
        verb: "lut",
        args: "<on|off|toggle>",
        summary: "Toggle imported 3D .cube LUT",
    },
    CommandSpec {
        verb: "path",
        args: "<FILE_PATH>",
        summary: "Set active I/O file path",
    },
    CommandSpec {
        verb: "open",
        args: "[path]",
        summary: "Open PNG/BMP/PPM/JPEG image from disk",
    },
    CommandSpec {
        verb: "export.png",
        args: "[path]",
        summary: "Export full-resolution graded PNG",
    },
    CommandSpec {
        verb: "export.cube",
        args: "[path]",
        summary: "Bake and export 17^3 .cube 3D LUT",
    },
    CommandSpec {
        verb: "import.cube",
        args: "[path]",
        summary: "Import Adobe/DaVinci .cube 3D LUT",
    },
    CommandSpec {
        verb: "project.save",
        args: "[path]",
        summary: "Save .grade.json project state",
    },
    CommandSpec {
        verb: "project.load",
        args: "[path]",
        summary: "Load .grade.json project state",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last grading change",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone grading change",
    },
    CommandSpec {
        verb: "demo",
        args: "",
        summary: "Reload HDR Cinema Still showcase",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available ColorGrade commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 JSON schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh grade, scopes, wipe, LUT, and log status",
    },
];

pub const fn wheel_nid(wheel_idx: usize, offset: u32) -> u32 {
    NID_WHEEL_GROUP_BASE + (wheel_idx as u32) * WHEEL_STRIDE + offset
}

pub const fn primary_nid(prim_idx: usize, offset: u32) -> u32 {
    NID_PRIMARY_BASE + (prim_idx as u32) * PRIMARY_STRIDE + offset
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for ColorGrade.
pub fn schema_json(doc: &ColorGradeDoc) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("colorgrade", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the bounded (`85 <= 96` nodes) OS-Native Semantic Control v3 tree.
pub fn build_semantic_tree(doc: &ColorGradeDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = format!(
        "{} | Scope:{} | Wipe:{}{} | LUT:{} | Y:{}",
        if doc.bypass {
            "BYPASS"
        } else {
            doc.grade.preset_label()
        },
        doc.scope_mode.label(),
        if doc.wipe_enabled { "ON " } else { "OFF" },
        if doc.wipe_enabled {
            format!("{}%", doc.wipe_pct)
        } else {
            String::new()
        },
        if doc.lut_enabled { "ON" } else { "OFF" },
        doc.scopes.mean_luma
    );
    tree.app_control(layout::app_control_rect(), "ColorGrade Control", &ctl_summary);

    // 1. Top Toolbar (13 interactive controls)
    tree.button(NID_OPEN_IMG, layout::open_img_rect(), "Open Image", true, false);
    tree.button(NID_EXPORT_PNG, layout::export_png_rect(), "Export PNG", true, false);
    tree.button(NID_EXPORT_CUBE, layout::export_cube_rect(), "Export .cube LUT", true, false);
    tree.button(NID_IMPORT_CUBE, layout::import_cube_rect(), "Import .cube LUT", true, false);
    tree.button(NID_SAVE_PROJ, layout::save_proj_rect(), "Save Project", true, false);
    tree.button(NID_LOAD_PROJ, layout::load_proj_rect(), "Load Project", true, false);
    tree.button(NID_UNDO, layout::undo_rect(), "Undo", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo", doc.can_redo(), false);
    tree.button(NID_RESET_ALL, layout::reset_rect(), "Reset Grade", true, false);
    tree.checkbox(
        NID_WIPE_TOGGLE,
        layout::wipe_rect(),
        "Split Wipe",
        doc.wipe_enabled,
        true,
    );
    tree.checkbox(
        NID_LUT_TOGGLE,
        layout::lut_toggle_rect(),
        "3D LUT",
        doc.lut_enabled,
        doc.active_lut.is_some(),
    );
    tree.checkbox(
        NID_BYPASS_TOGGLE,
        layout::bypass_rect(),
        "Bypass Grade",
        doc.bypass,
        true,
    );
    tree.button(NID_RELOAD_DEMO, layout::demo_rect(), "Demo Still", true, false);

    // 2. Left Panel: 6 Presets + Curve Canvas + 5 Curve Points + 3 Curve Actions + Path Input
    for i in 0..PRESET_COUNT {
        let pid = PresetId::ALL[i];
        let lbl = format!("Preset: {}", pid.name());
        tree.button(
            NID_PRESET_BASE + i as u32,
            layout::preset_rect(i),
            &lbl,
            true,
            doc.grade.preset == Some(pid),
        );
    }

    let curve_summary = format!(
        "Sel:{} {:+} | [{},{},{},{},{}]",
        CURVE_LABELS[doc.selected_curve_pt.min(CURVE_POINTS - 1)],
        doc.grade.curve[doc.selected_curve_pt.min(CURVE_POINTS - 1)],
        doc.grade.curve[0],
        doc.grade.curve[1],
        doc.grade.curve[2],
        doc.grade.curve[3],
        doc.grade.curve[4]
    );
    tree.push(
        NID_CURVE_GRAPH,
        Role::Canvas,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_COMMAND | CAP_ADJUST | CAP_SCROLL,
        CURVE_GRAPH_RECT,
        "Tone Curve Graph",
        &curve_summary,
    );

    for i in 0..CURVE_POINTS {
        let lbl = format!("Curve: {}", CURVE_LABELS[i]);
        let val = format!("{:+}", doc.grade.curve[i]);
        let mut st = ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_SELECT
            | CAP_INVOKE
            | CAP_ADJUST
            | CAP_SET_VALUE;
        if doc.selected_curve_pt == i {
            st |= ST_SELECTED;
        }
        tree.push_child(
            NID_CURVE_PT_BASE + i as u32,
            NID_CURVE_GRAPH,
            Role::ListItem,
            st,
            layout::curve_pt_btn_rect(i),
            &lbl,
            &val,
        );
    }
    tree.button(NID_CURVE_DEC, layout::curve_dec_rect(), "Curve -", true, false);
    tree.button(NID_CURVE_INC, layout::curve_inc_rect(), "Curve +", true, false);
    tree.button(NID_CURVE_RESET, layout::curve_reset_rect(), "Curve Flat", true, false);
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );

    // 3. Right Panel: Live Video Scopes Canvas + 4 Scope Tabs (parented to NID_SCOPES_VIEW)
    let scopes_summary = format!(
        "{} | Y:{} RGB({},{},{}) Skin:{}",
        doc.scope_mode.full_name(),
        doc.scopes.mean_luma,
        doc.scopes.mean_rgb.0,
        doc.scopes.mean_rgb.1,
        doc.scopes.mean_rgb.2,
        doc.scopes.skin_hits
    );
    tree.push(
        NID_SCOPES_VIEW,
        Role::Canvas,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_COMMAND | CAP_SCROLL | CAP_SELECT,
        SCOPE_AREA_RECT,
        "Live Video Scopes",
        &scopes_summary,
    );
    for (i, &mode) in ScopeMode::ALL.iter().enumerate() {
        let lbl = format!("Scope: {}", mode.label());
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SELECT;
        if doc.scope_mode == mode {
            st |= ST_SELECTED;
        }
        tree.push_child(
            NID_SCOPE_BASE + i as u32,
            NID_SCOPES_VIEW,
            Role::Tab,
            st,
            layout::scope_tab_rect(i),
            &lbl,
            "",
        );
    }

    // 4. Bottom Left: 3-Way Color Wheels (Lift, Gamma, Gain — 9 controls each = 27)
    for (i, &wid) in WheelId::ALL.iter().enumerate() {
        let w = doc.grade.wheel(wid);
        let disc_lbl = format!("{} Wheel", wid.title());
        let disc_val = format!("x:{:+} y:{:+} L:{:+}", w.x, w.y, w.luma);
        tree.push(
            wheel_nid(i, WHEEL_OFF_DISC),
            Role::Canvas,
            ST_VISIBLE
                | ST_ENABLED
                | ST_INTERACTIVE
                | CAP_COMMAND
                | CAP_ADJUST
                | CAP_SET_VALUE
                | CAP_INVOKE,
            layout::wheel_disc_rect(i),
            &disc_lbl,
            &disc_val,
        );
        tree.button(
            wheel_nid(i, WHEEL_OFF_RESET),
            layout::wheel_reset_rect(i),
            &format!("Reset {}", wid.title()),
            true,
            false,
        );
        tree.button(
            wheel_nid(i, WHEEL_OFF_XM),
            layout::wheel_xm_rect(i),
            &format!("{} X-", wid.title()),
            true,
            false,
        );
        tree.button(
            wheel_nid(i, WHEEL_OFF_XP),
            layout::wheel_xp_rect(i),
            &format!("{} X+", wid.title()),
            true,
            false,
        );
        tree.button(
            wheel_nid(i, WHEEL_OFF_YM),
            layout::wheel_ym_rect(i),
            &format!("{} Y-", wid.title()),
            true,
            false,
        );
        tree.button(
            wheel_nid(i, WHEEL_OFF_YP),
            layout::wheel_yp_rect(i),
            &format!("{} Y+", wid.title()),
            true,
            false,
        );
        tree.button(
            wheel_nid(i, WHEEL_OFF_LM),
            layout::wheel_lm_rect(i),
            &format!("{} L-", wid.title()),
            true,
            false,
        );
        let luma_val = format!("{:+}", w.luma);
        tree.push(
            wheel_nid(i, WHEEL_OFF_LUMA),
            Role::Slider,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_ADJUST | CAP_SET_VALUE | CAP_INVOKE,
            layout::wheel_luma_track_rect(i),
            &format!("{} Luma", wid.title()),
            &luma_val,
        );
        tree.button(
            wheel_nid(i, WHEEL_OFF_LP),
            layout::wheel_lp_rect(i),
            &format!("{} L+", wid.title()),
            true,
            false,
        );
    }

    // 5. Bottom Right: 7 Primary Controls (`-`, Role::Slider, `+` = 21 interactive controls)
    for (i, &param) in PrimaryParam::ALL.iter().enumerate() {
        let cur = doc.grade.primary(param);
        tree.button(
            primary_nid(i, PRIM_OFF_DEC),
            layout::primary_dec_rect(i),
            &format!("{} -", param.label()),
            cur > -100,
            false,
        );
        let slider_val = format!("{cur:+}");
        tree.push(
            primary_nid(i, PRIM_OFF_SLIDER),
            Role::Slider,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_ADJUST | CAP_SET_VALUE | CAP_INVOKE,
            layout::primary_slider_rect(i),
            param.label(),
            &slider_val,
        );
        tree.button(
            primary_nid(i, PRIM_OFF_INC),
            layout::primary_inc_rect(i),
            &format!("{} +", param.label()),
            cur < 100,
            false,
        );
    }

    // 6. Center Cinema Viewport (`Role::Canvas`) + Status Bar (`Role::Label`)
    let vp_val = format!(
        "{} {}x{} | Look:{} | Wipe:{}{} | Scope:{} | Y:{} RGB({},{},{})",
        doc.source_name,
        doc.source_full.width,
        doc.source_full.height,
        if doc.bypass {
            "BYPASS"
        } else {
            doc.grade.preset_label()
        },
        if doc.wipe_enabled { "ON " } else { "OFF" },
        if doc.wipe_enabled {
            format!("{}%", doc.wipe_pct)
        } else {
            String::new()
        },
        doc.scope_mode.label(),
        doc.scopes.mean_luma,
        doc.scopes.mean_rgb.0,
        doc.scopes.mean_rgb.1,
        doc.scopes.mean_rgb.2,
    );
    let mut vp_st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SCROLL
        | CAP_ADJUST
        | CAP_SET_VALUE
        | CAP_INVOKE
        | CAP_TOGGLE;
    if doc.focus == FocusField::None {
        vp_st |= ST_FOCUSED;
    }
    tree.push(
        NID_VIEWPORT,
        Role::Canvas,
        vp_st,
        IMAGE_FRAME_RECT,
        "Cinema Preview Viewport",
        &vp_val,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn parse_preset_arg(arg: &str) -> Option<PresetId> {
    let s = arg.trim();
    if let Ok(idx) = s.parse::<usize>() {
        return PresetId::from_index(idx);
    }
    if let Some(pid) = PresetId::from_slug(s) {
        return Some(pid);
    }
    for pid in PresetId::ALL {
        if s.eq_ignore_ascii_case(pid.slug()) || s.eq_ignore_ascii_case(pid.name()) {
            return Some(pid);
        }
    }
    if verb_eq(s, "teal") || verb_eq(s, "tealorange") {
        Some(PresetId::TealOrange)
    } else if verb_eq(s, "kodak") || verb_eq(s, "2383") {
        Some(PresetId::Kodak2383)
    } else if verb_eq(s, "cyber") || verb_eq(s, "neon") {
        Some(PresetId::CyberNeon)
    } else if verb_eq(s, "nordic") || verb_eq(s, "cool") {
        Some(PresetId::NordicCool)
    } else if verb_eq(s, "noir") || verb_eq(s, "bw") {
        Some(PresetId::NoirBw)
    } else {
        None
    }
}

fn parse_wheel_arg(arg: &str) -> Option<WheelId> {
    let s = arg.trim();
    if verb_eq(s, "lift") || verb_eq(s, "shadows") || s == "0" {
        Some(WheelId::Lift)
    } else if verb_eq(s, "gamma") || verb_eq(s, "midtones") || s == "1" {
        Some(WheelId::Gamma)
    } else if verb_eq(s, "gain") || verb_eq(s, "highlights") || s == "2" {
        Some(WheelId::Gain)
    } else {
        None
    }
}

fn parse_primary_arg(arg: &str) -> Option<PrimaryParam> {
    let s = arg.trim();
    if let Ok(idx) = s.parse::<usize>() {
        return PrimaryParam::from_index(idx);
    }
    if verb_eq(s, "exposure") || verb_eq(s, "exp") {
        Some(PrimaryParam::Exposure)
    } else if verb_eq(s, "contrast") || verb_eq(s, "con") {
        Some(PrimaryParam::Contrast)
    } else if verb_eq(s, "saturation") || verb_eq(s, "sat") {
        Some(PrimaryParam::Saturation)
    } else if verb_eq(s, "temperature") || verb_eq(s, "temp") {
        Some(PrimaryParam::Temperature)
    } else if verb_eq(s, "tint") {
        Some(PrimaryParam::Tint)
    } else if verb_eq(s, "highlights") || verb_eq(s, "high") {
        Some(PrimaryParam::Highlights)
    } else if verb_eq(s, "shadows") || verb_eq(s, "shad") {
        Some(PrimaryParam::Shadows)
    } else {
        None
    }
}

fn parse_curve_pt_arg(arg: &str) -> Option<usize> {
    let s = arg.trim();
    if let Ok(idx) = s.parse::<usize>() {
        return (idx < CURVE_POINTS).then_some(idx);
    }
    if verb_eq(s, "black") || verb_eq(s, "blk") {
        Some(0)
    } else if verb_eq(s, "shadow") || verb_eq(s, "shd") || verb_eq(s, "shadows") {
        Some(1)
    } else if verb_eq(s, "mid") || verb_eq(s, "midtone") || verb_eq(s, "midtones") {
        Some(2)
    } else if verb_eq(s, "high") || verb_eq(s, "hgh") || verb_eq(s, "highlights") {
        Some(3)
    } else if verb_eq(s, "white") || verb_eq(s, "wht") {
        Some(4)
    } else {
        None
    }
}

fn parse_scope_arg(arg: &str) -> Option<ScopeMode> {
    let s = arg.trim();
    if verb_eq(s, "dual") || s == "0" {
        Some(ScopeMode::Dual)
    } else if verb_eq(s, "parade") || s == "1" {
        Some(ScopeMode::Parade)
    } else if verb_eq(s, "histo") || verb_eq(s, "histogram") || s == "2" {
        Some(ScopeMode::Histo)
    } else if verb_eq(s, "vector") || verb_eq(s, "vectorscope") || s == "3" {
        Some(ScopeMode::Vector)
    } else {
        None
    }
}

fn cycle_scope(doc: &mut ColorGradeDoc, forward: bool) {
    let cur = ScopeMode::ALL
        .iter()
        .position(|&m| m == doc.scope_mode)
        .unwrap_or(0);
    let len = ScopeMode::ALL.len();
    let next = if forward {
        (cur + 1) % len
    } else if cur == 0 {
        len - 1
    } else {
        cur - 1
    };
    doc.set_scope_mode(ScopeMode::ALL[next]);
}

fn handle_wipe_arg(doc: &mut ColorGradeDoc, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() || verb_eq(s, "toggle") {
        doc.toggle_wipe();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "on") || verb_eq(s, "true") {
        if !doc.wipe_enabled {
            doc.toggle_wipe();
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "off") || verb_eq(s, "false") {
        if doc.wipe_enabled {
            doc.toggle_wipe();
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "left") || verb_eq(s, "up") {
        doc.set_wipe_pct(doc.wipe_pct - 5);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") || verb_eq(s, "down") {
        doc.set_wipe_pct(doc.wipe_pct + 5);
        return SemanticOutcome::Ok;
    }
    let clean = s
        .strip_prefix("wipe=")
        .unwrap_or(s)
        .strip_suffix('%')
        .unwrap_or(s.strip_prefix("wipe=").unwrap_or(s))
        .trim();
    if let Some(next) = parse_adjust_delta(clean, doc.wipe_pct, 5, 5, 95) {
        doc.set_wipe_pct(next);
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

/// Execute a Semantic Control v3 command string on `NID_APP_CTL`.
pub fn execute_command(
    doc: &mut ColorGradeDoc,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "preset") {
        let a = parse_kv_arg(args, "name").unwrap_or(args.trim());
        if verb_eq(a, "next") {
            let cur = doc.grade.preset.map(|p| p as usize).unwrap_or(0);
            let next = PresetId::ALL[(cur + 1) % PRESET_COUNT];
            doc.apply_preset(next);
            return SemanticOutcome::Ok;
        }
        let Some(pid) = parse_preset_arg(a) else {
            return SemanticOutcome::Unsupported;
        };
        doc.apply_preset(pid);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "reset") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "all") || verb_eq(a, "grade") {
            doc.reset_grade();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "curve") {
            doc.reset_curve();
            return SemanticOutcome::Ok;
        }
        if let Some(wid) = parse_wheel_arg(a) {
            doc.reset_wheel(wid);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "wheel") {
        let (target_tok, rest) = parse_command_line(args);
        let Some(wid) = parse_wheel_arg(target_tok) else {
            return SemanticOutcome::Unsupported;
        };
        if let (Some(xs), Some(ys)) = (parse_kv_arg(rest, "x"), parse_kv_arg(rest, "y")) {
            let (Ok(x), Ok(y)) = (xs.parse::<i16>(), ys.parse::<i16>()) else {
                return SemanticOutcome::Unsupported;
            };
            doc.set_wheel_xy(wid, x, y, true);
            if let Some(ls) = parse_kv_arg(rest, "luma").or_else(|| parse_kv_arg(rest, "l")) {
                let Ok(l) = ls.parse::<i16>() else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_wheel_luma(wid, l, false);
            }
            return SemanticOutcome::Ok;
        }
        if parse_and_apply_wheel_value(doc, wid, rest) {
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "wheel.nudge") {
        let (target_tok, rest) = parse_command_line(args);
        let Some(wid) = parse_wheel_arg(target_tok) else {
            return SemanticOutcome::Unsupported;
        };
        let dx_arg = parse_kv_arg(rest, "dx");
        let dy_arg = parse_kv_arg(rest, "dy");
        let dl_arg = parse_kv_arg(rest, "dl").or_else(|| parse_kv_arg(rest, "dluma"));
        if dx_arg.is_none() && dy_arg.is_none() && dl_arg.is_none() {
            return SemanticOutcome::Unsupported;
        }
        let dx = match dx_arg {
            Some(v) => match v.parse::<i16>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        let dy = match dy_arg {
            Some(v) => match v.parse::<i16>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        let dl = match dl_arg {
            Some(v) => match v.parse::<i16>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        doc.nudge_wheel(wid, dx, dy, dl);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "wheel.luma") {
        let (target_tok, rest) = parse_command_line(args);
        let Some(wid) = parse_wheel_arg(target_tok) else {
            return SemanticOutcome::Unsupported;
        };
        let cur = doc.grade.wheel(wid).luma as i32;
        let Some(next) = parse_adjust_delta(rest.trim(), cur, 4, -50, 50) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_wheel_luma(wid, next as i16, true);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "primary") {
        let (p_tok, rest) = parse_command_line(args);
        let Some(param) = parse_primary_arg(p_tok) else {
            return SemanticOutcome::Unsupported;
        };
        let cur = doc.grade.primary(param) as i32;
        let Some(next) = parse_adjust_delta(rest.trim(), cur, 10, -100, 100) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_primary(param, next as i16, true);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "curve") {
        let (pt_tok, rest) = parse_command_line(args);
        let Some(idx) = parse_curve_pt_arg(pt_tok) else {
            return SemanticOutcome::Unsupported;
        };
        let cur = doc.grade.curve[idx] as i32;
        let Some(next) = parse_adjust_delta(rest.trim(), cur, 8, -100, 100) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_curve_point(idx, next as i16, true);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "curve.select") {
        let Some(idx) = parse_curve_pt_arg(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.select_curve_point(idx);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "curve.reset") {
        doc.reset_curve();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scope") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") {
            cycle_scope(doc, true);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "prev") {
            cycle_scope(doc, false);
            return SemanticOutcome::Ok;
        }
        let Some(mode) = parse_scope_arg(a) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_scope_mode(mode);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "wipe") {
        return handle_wipe_arg(doc, args);
    }

    if verb_eq(verb, "bypass") {
        let a = args.trim();
        let next = if a.is_empty() || verb_eq(a, "toggle") {
            !doc.bypass
        } else if verb_eq(a, "on") || verb_eq(a, "true") || a == "1" {
            true
        } else if verb_eq(a, "off") || verb_eq(a, "false") || a == "0" {
            false
        } else {
            return SemanticOutcome::Unsupported;
        };
        if doc.bypass != next {
            doc.toggle_bypass();
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "lut") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.toggle_lut();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "on") || verb_eq(a, "true") || a == "1" {
            if !doc.lut_enabled {
                doc.toggle_lut();
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "off") || verb_eq(a, "false") || a == "0" {
            if doc.lut_enabled {
                doc.toggle_lut();
            }
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "path") {
        let p = parse_kv_arg(args, "path").unwrap_or(args.trim());
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.file_path = String::from(p);
        doc.status = format!("Path set: {}", doc.file_path);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "open") {
        let p = parse_kv_arg(args, "path").unwrap_or(args.trim());
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        let target = doc.file_path.clone();
        match doc.open_image_from_fs(fs) {
            Ok(()) => doc
                .sem_log
                .log_file(0, LogActor::Agent, "image.open", &target, &doc.source_name),
            Err(e) => {
                doc.status = format!("Open image failed: {e}");
                doc.sem_log
                    .log_error(0, NID_OPEN_IMG, "image.open", &target, &e);
            }
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.png") {
        let p = parse_kv_arg(args, "path").unwrap_or(args.trim());
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        match doc.export_png_to_fs(fs) {
            Ok(out_p) => doc
                .sem_log
                .log_file(0, LogActor::Agent, "png.export", &out_p, "ok"),
            Err(e) => {
                doc.status = format!("PNG export failed: {e}");
                doc.sem_log
                    .log_error(0, NID_EXPORT_PNG, "png.export", &doc.file_path, &e);
            }
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.cube") {
        let p = parse_kv_arg(args, "path").unwrap_or(args.trim());
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        match doc.export_cube_to_fs(fs) {
            Ok(out_p) => doc
                .sem_log
                .log_file(0, LogActor::Agent, "cube.export", &out_p, "17^3"),
            Err(e) => {
                doc.status = format!(".cube export failed: {e}");
                doc.sem_log
                    .log_error(0, NID_EXPORT_CUBE, "cube.export", &doc.file_path, &e);
            }
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "import.cube") {
        let p = parse_kv_arg(args, "path").unwrap_or(args.trim());
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        let target = doc.file_path.clone();
        match doc.import_cube_from_fs(fs) {
            Ok(()) => doc
                .sem_log
                .log_file(0, LogActor::Agent, "cube.import", &target, "ok"),
            Err(e) => {
                doc.status = format!(".cube import failed: {e}");
                doc.sem_log
                    .log_error(0, NID_IMPORT_CUBE, "cube.import", &target, &e);
            }
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "project.save") {
        let p = parse_kv_arg(args, "path").unwrap_or(args.trim());
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        match doc.save_project_to_fs(fs) {
            Ok(out_p) => doc
                .sem_log
                .log_file(0, LogActor::Agent, "proj.save", &out_p, "ok"),
            Err(e) => {
                doc.status = format!("Save failed: {e}");
                doc.sem_log
                    .log_error(0, NID_SAVE_PROJ, "proj.save", &doc.file_path, &e);
            }
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "project.load") {
        let p = parse_kv_arg(args, "path").unwrap_or(args.trim());
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        let target = doc.file_path.clone();
        match doc.load_project_from_fs(fs) {
            Ok(()) => doc
                .sem_log
                .log_file(0, LogActor::Agent, "proj.load", &target, "ok"),
            Err(e) => {
                doc.status = format!("Load failed: {e}");
                doc.sem_log
                    .log_error(0, NID_LOAD_PROJ, "proj.load", &target, &e);
            }
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "undo") {
        doc.undo();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        doc.redo();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "demo") {
        doc.reload_showcase();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        let verbs: Vec<&str> = COMMANDS.iter().map(|c| c.verb).collect();
        doc.status = format!("Commands ({}): {}", COMMANDS.len(), verbs.join(", "));
        doc.sem_log
            .log_state(0, "cmd.help", "colorgrade", "listed commands");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let json = schema_json(doc);
        doc.status = format!(
            "Schema v3: {} commands ({} bytes JSON)",
            COMMANDS.len(),
            json.len()
        );
        doc.sem_log.log_state(
            0,
            "cmd.schema",
            "colorgrade",
            &format!("{} cmds {}B", COMMANDS.len(), json.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let log_tail = doc.sem_log.summary_text();
        doc.status = if log_tail.is_empty() {
            format!(
                "{} | Look:{} | Scope:{} | Wipe:{}{} | LUT:{} | Y:{}",
                doc.source_name,
                if doc.bypass {
                    "BYPASS"
                } else {
                    doc.grade.preset_label()
                },
                doc.scope_mode.label(),
                if doc.wipe_enabled { "ON " } else { "OFF" },
                if doc.wipe_enabled {
                    format!("{}%", doc.wipe_pct)
                } else {
                    String::new()
                },
                if doc.lut_enabled { "ON" } else { "OFF" },
                doc.scopes.mean_luma
            )
        } else {
            format!(
                "{} | Scope:{} | Y:{} | log: {}",
                doc.grade.preset_label(),
                doc.scope_mode.label(),
                doc.scopes.mean_luma,
                log_tail
            )
        };
        doc.sem_log
            .log_state(0, "cmd.status", "colorgrade", "reported status");
        return SemanticOutcome::Ok;
    }

    doc.sem_log
        .log_error(0, NID_APP_CTL, "cmd.unknown", verb, "unknown command");
    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` covering all 8 `SemanticAction` variants.
pub fn handle_semantic_act(
    doc: &mut ColorGradeDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Invoke | SemanticAction::Select => {
                execute_command(doc, fs, "status")
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            SemanticAction::Toggle => {
                doc.toggle_bypass();
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                let s = arg.trim();
                if verb_eq(s, "prev") || verb_eq(s, "up") || verb_eq(s, "dec") || s == "-1" {
                    cycle_scope(doc, false);
                    SemanticOutcome::Ok
                } else if verb_eq(s, "next") || verb_eq(s, "down") || verb_eq(s, "inc") || s == "+1"
                {
                    cycle_scope(doc, true);
                    SemanticOutcome::Ok
                } else {
                    handle_wipe_arg(doc, s)
                }
            }
        };
    }

    match node_id {
        NID_OPEN_IMG if is_click => {
            let target = doc.file_path.clone();
            match doc.open_image_from_fs(fs) {
                Ok(()) => doc
                    .sem_log
                    .log_file(0, LogActor::Agent, "image.open", &target, &doc.source_name),
                Err(e) => {
                    doc.status = format!("Open image failed: {e}");
                    doc.sem_log
                        .log_error(0, NID_OPEN_IMG, "image.open", &target, &e);
                }
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PNG if is_click => {
            match doc.export_png_to_fs(fs) {
                Ok(out_p) => doc
                    .sem_log
                    .log_file(0, LogActor::Agent, "png.export", &out_p, "ok"),
                Err(e) => {
                    doc.status = format!("PNG export failed: {e}");
                    doc.sem_log
                        .log_error(0, NID_EXPORT_PNG, "png.export", &doc.file_path, &e);
                }
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_CUBE if is_click => {
            match doc.export_cube_to_fs(fs) {
                Ok(out_p) => doc
                    .sem_log
                    .log_file(0, LogActor::Agent, "cube.export", &out_p, "17^3"),
                Err(e) => {
                    doc.status = format!(".cube export failed: {e}");
                    doc.sem_log
                        .log_error(0, NID_EXPORT_CUBE, "cube.export", &doc.file_path, &e);
                }
            }
            SemanticOutcome::Ok
        }
        NID_IMPORT_CUBE if is_click => {
            let target = doc.file_path.clone();
            match doc.import_cube_from_fs(fs) {
                Ok(()) => doc
                    .sem_log
                    .log_file(0, LogActor::Agent, "cube.import", &target, "ok"),
                Err(e) => {
                    doc.status = format!(".cube import failed: {e}");
                    doc.sem_log
                        .log_error(0, NID_IMPORT_CUBE, "cube.import", &target, &e);
                }
            }
            SemanticOutcome::Ok
        }
        NID_SAVE_PROJ if is_click => {
            match doc.save_project_to_fs(fs) {
                Ok(out_p) => doc
                    .sem_log
                    .log_file(0, LogActor::Agent, "proj.save", &out_p, "ok"),
                Err(e) => {
                    doc.status = format!("Save failed: {e}");
                    doc.sem_log
                        .log_error(0, NID_SAVE_PROJ, "proj.save", &doc.file_path, &e);
                }
            }
            SemanticOutcome::Ok
        }
        NID_LOAD_PROJ if is_click => {
            let target = doc.file_path.clone();
            match doc.load_project_from_fs(fs) {
                Ok(()) => doc
                    .sem_log
                    .log_file(0, LogActor::Agent, "proj.load", &target, "ok"),
                Err(e) => {
                    doc.status = format!("Load failed: {e}");
                    doc.sem_log
                        .log_error(0, NID_LOAD_PROJ, "proj.load", &target, &e);
                }
            }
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
        NID_RESET_ALL if is_click => {
            doc.reset_grade();
            SemanticOutcome::Ok
        }
        NID_WIPE_TOGGLE => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                doc.toggle_wipe();
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) | SemanticAction::Scroll(arg) => handle_wipe_arg(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_LUT_TOGGLE if is_toggle => {
            doc.toggle_lut();
            SemanticOutcome::Ok
        }
        NID_BYPASS_TOGGLE if is_toggle => {
            doc.toggle_bypass();
            SemanticOutcome::Ok
        }
        NID_RELOAD_DEMO if is_click => {
            doc.reload_showcase();
            SemanticOutcome::Ok
        }

        // Presets
        id if (NID_PRESET_BASE..NID_PRESET_BASE + PRESET_COUNT as u32).contains(&id) => {
            if is_click {
                if let Some(pid) = PresetId::from_index((id - NID_PRESET_BASE) as usize) {
                    doc.apply_preset(pid);
                    return SemanticOutcome::Ok;
                }
            }
            SemanticOutcome::Unsupported
        }

        // Tone Curve Canvas container
        NID_CURVE_GRAPH => match action {
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::Command(cmd) => execute_command(doc, fs, cmd),
            SemanticAction::Adjust(arg) => {
                let idx = doc.selected_curve_pt.min(CURVE_POINTS - 1);
                let cur = doc.grade.curve[idx] as i32;
                let Some(next) = parse_adjust_delta(arg, cur, 8, -100, 100) else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_curve_point(idx, next as i16, true);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => {
                let s = arg.trim();
                if verb_eq(s, "left") || verb_eq(s, "prev") {
                    let prev = doc.selected_curve_pt.saturating_sub(1);
                    doc.select_curve_point(prev);
                    SemanticOutcome::Ok
                } else if verb_eq(s, "right") || verb_eq(s, "next") {
                    let next = (doc.selected_curve_pt + 1).min(CURVE_POINTS - 1);
                    doc.select_curve_point(next);
                    SemanticOutcome::Ok
                } else if verb_eq(s, "up") {
                    doc.nudge_selected_curve(8);
                    SemanticOutcome::Ok
                } else if verb_eq(s, "down") {
                    doc.nudge_selected_curve(-8);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Tone Curve points (Select/Invoke selects; SetValue / Adjust adjusts offset -100..=100)
        id if (NID_CURVE_PT_BASE..NID_CURVE_PT_BASE + CURVE_POINTS as u32).contains(&id) => {
            let idx = (id - NID_CURVE_PT_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    doc.select_curve_point(idx);
                    SemanticOutcome::Ok
                }
                SemanticAction::SetValue(s) | SemanticAction::Adjust(s) => {
                    let cur = doc.grade.curve[idx] as i32;
                    if let Some(next) = parse_adjust_delta(s, cur, 8, -100, 100) {
                        doc.set_curve_point(idx, next as i16, true);
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_CURVE_DEC if is_click => {
            doc.nudge_selected_curve(-8);
            SemanticOutcome::Ok
        }
        NID_CURVE_INC if is_click => {
            doc.nudge_selected_curve(8);
            SemanticOutcome::Ok
        }
        NID_CURVE_RESET if is_click => {
            doc.reset_curve();
            SemanticOutcome::Ok
        }

        // Path Input
        NID_PATH_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::FilePath;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(s) => {
                doc.file_path = String::from(s.trim());
                doc.focus = FocusField::FilePath;
                doc.status = format!("Path set: {}", doc.file_path);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Live Video Scopes Canvas container
        NID_SCOPES_VIEW => match action {
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke | SemanticAction::Select => {
                cycle_scope(doc, true);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                let s = arg.trim();
                if let Some(mode) = parse_scope_arg(s) {
                    doc.set_scope_mode(mode);
                    SemanticOutcome::Ok
                } else if verb_eq(s, "prev") || verb_eq(s, "up") || verb_eq(s, "dec") || s == "-1" {
                    cycle_scope(doc, false);
                    SemanticOutcome::Ok
                } else if verb_eq(s, "next") || verb_eq(s, "down") || verb_eq(s, "inc") || s == "+1"
                {
                    cycle_scope(doc, true);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Command(cmd) => execute_command(doc, fs, cmd),
            _ => SemanticOutcome::Unsupported,
        },

        // Scope Mode Tabs
        id if (NID_SCOPE_BASE..NID_SCOPE_BASE + ScopeMode::ALL.len() as u32).contains(&id) => {
            if is_click || matches!(action, SemanticAction::Focus) {
                let idx = (id - NID_SCOPE_BASE) as usize;
                doc.set_scope_mode(ScopeMode::ALL[idx]);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }

        // 3-Way Color Wheels (`60..90`)
        id if (NID_WHEEL_GROUP_BASE..NID_WHEEL_GROUP_BASE + 3 * WHEEL_STRIDE).contains(&id) => {
            let rel = id - NID_WHEEL_GROUP_BASE;
            let w_idx = (rel / WHEEL_STRIDE) as usize;
            let off = rel % WHEEL_STRIDE;
            let Some(wid) = WheelId::from_index(w_idx) else {
                return SemanticOutcome::NotFound;
            };
            match off {
                WHEEL_OFF_DISC => match action {
                    SemanticAction::SetValue(s) => {
                        if parse_and_apply_wheel_value(doc, wid, s) {
                            SemanticOutcome::Ok
                        } else {
                            SemanticOutcome::Unsupported
                        }
                    }
                    SemanticAction::Adjust(s) => {
                        let dx_arg = parse_kv_arg(s, "dx");
                        let dy_arg = parse_kv_arg(s, "dy");
                        let dl_arg = parse_kv_arg(s, "dl").or_else(|| parse_kv_arg(s, "luma"));
                        if dx_arg.is_some() || dy_arg.is_some() || dl_arg.is_some() {
                            let dx = dx_arg.and_then(|v| v.parse::<i16>().ok()).unwrap_or(0);
                            let dy = dy_arg.and_then(|v| v.parse::<i16>().ok()).unwrap_or(0);
                            let dl = dl_arg.and_then(|v| v.parse::<i16>().ok()).unwrap_or(0);
                            doc.nudge_wheel(wid, dx, dy, dl);
                            SemanticOutcome::Ok
                        } else if parse_and_apply_wheel_value(doc, wid, s) {
                            SemanticOutcome::Ok
                        } else if let Some(next_l) =
                            parse_adjust_delta(s, doc.grade.wheel(wid).luma as i32, 4, -50, 50)
                        {
                            doc.set_wheel_luma(wid, next_l as i16, true);
                            SemanticOutcome::Ok
                        } else {
                            SemanticOutcome::Unsupported
                        }
                    }
                    SemanticAction::Command(cmd) => execute_command(doc, fs, cmd),
                    SemanticAction::Invoke | SemanticAction::Select => {
                        doc.reset_wheel(wid);
                        SemanticOutcome::Ok
                    }
                    SemanticAction::Focus => {
                        doc.focus = FocusField::None;
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                },
                WHEEL_OFF_RESET if is_click => {
                    doc.reset_wheel(wid);
                    SemanticOutcome::Ok
                }
                WHEEL_OFF_XM if is_click => {
                    doc.nudge_wheel(wid, -8, 0, 0);
                    SemanticOutcome::Ok
                }
                WHEEL_OFF_XP if is_click => {
                    doc.nudge_wheel(wid, 8, 0, 0);
                    SemanticOutcome::Ok
                }
                WHEEL_OFF_YM if is_click => {
                    doc.nudge_wheel(wid, 0, -8, 0);
                    SemanticOutcome::Ok
                }
                WHEEL_OFF_YP if is_click => {
                    doc.nudge_wheel(wid, 0, 8, 0);
                    SemanticOutcome::Ok
                }
                WHEEL_OFF_LM if is_click => {
                    doc.nudge_wheel(wid, 0, 0, -4);
                    SemanticOutcome::Ok
                }
                WHEEL_OFF_LP if is_click => {
                    doc.nudge_wheel(wid, 0, 0, 4);
                    SemanticOutcome::Ok
                }
                WHEEL_OFF_LUMA => match action {
                    SemanticAction::Adjust(s) | SemanticAction::SetValue(s) => {
                        let cur = doc.grade.wheel(wid).luma as i32;
                        if let Some(next) = parse_adjust_delta(s, cur, 4, -50, 50) {
                            doc.set_wheel_luma(wid, next as i16, true);
                            SemanticOutcome::Ok
                        } else {
                            SemanticOutcome::Unsupported
                        }
                    }
                    SemanticAction::Invoke | SemanticAction::Select => {
                        doc.set_wheel_luma(wid, 0, true);
                        SemanticOutcome::Ok
                    }
                    SemanticAction::Focus => SemanticOutcome::Ok,
                    _ => SemanticOutcome::Unsupported,
                },
                _ => SemanticOutcome::Unsupported,
            }
        }

        // 7 Primary Controls (`90..118`)
        id if (NID_PRIMARY_BASE..NID_PRIMARY_BASE + PRIMARY_COUNT as u32 * PRIMARY_STRIDE)
            .contains(&id) =>
        {
            let rel = id - NID_PRIMARY_BASE;
            let p_idx = (rel / PRIMARY_STRIDE) as usize;
            let off = rel % PRIMARY_STRIDE;
            let Some(param) = PrimaryParam::from_index(p_idx) else {
                return SemanticOutcome::NotFound;
            };
            match off {
                PRIM_OFF_DEC if is_click => {
                    doc.nudge_primary(param, -10);
                    SemanticOutcome::Ok
                }
                PRIM_OFF_INC if is_click => {
                    doc.nudge_primary(param, 10);
                    SemanticOutcome::Ok
                }
                PRIM_OFF_SLIDER => match action {
                    SemanticAction::SetValue(s) | SemanticAction::Adjust(s) => {
                        let cur = doc.grade.primary(param) as i32;
                        if let Some(next) = parse_adjust_delta(s, cur, 10, -100, 100) {
                            doc.set_primary(param, next as i16, true);
                            SemanticOutcome::Ok
                        } else {
                            SemanticOutcome::Unsupported
                        }
                    }
                    SemanticAction::Invoke | SemanticAction::Select => {
                        doc.set_primary(param, 0, true);
                        SemanticOutcome::Ok
                    }
                    SemanticAction::Focus => SemanticOutcome::Ok,
                    _ => SemanticOutcome::Unsupported,
                },
                _ => SemanticOutcome::Unsupported,
            }
        }

        // Cinema Preview Viewport (`Role::Canvas`)
        NID_VIEWPORT => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_wipe();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(s) | SemanticAction::Adjust(s) | SemanticAction::Scroll(s) => {
                handle_wipe_arg(doc, s)
            }
            SemanticAction::Command(cmd) => execute_command(doc, fs, cmd),
            _ => SemanticOutcome::Unsupported,
        },

        NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}

/// Parse `"x,y"` or `"x,y,luma"` for semantic color wheel adjustments.
fn parse_and_apply_wheel_value(doc: &mut ColorGradeDoc, wid: WheelId, s: &str) -> bool {
    let mut parts = s.split(|c: char| c == ',' || c == ' ').filter(|p| !p.is_empty());
    let Some(xs) = parts.next().and_then(|v| v.parse::<i16>().ok()) else {
        return false;
    };
    let Some(ys) = parts.next().and_then(|v| v.parse::<i16>().ok()) else {
        return false;
    };
    doc.set_wheel_xy(wid, xs, ys, true);
    if let Some(ls) = parts.next().and_then(|v| v.parse::<i16>().ok()) {
        doc.set_wheel_luma(wid, ls, false);
    }
    true
}
