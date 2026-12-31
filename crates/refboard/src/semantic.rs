//! RefBoard — OS-Native Semantic Control v3 tree builder (`<= 96` nodes, `NID_APP_CTL` id=1,
//! `Role::Canvas`, `Role::Slider`, `Role::ScrollArea` + `parent_id`, explicit `CAP_*` bits,
//! declarative `COMMANDS` + `schema_json`) and `OP_SEMANTIC_ACT` router.

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_ADJUST, CAP_COMMAND, CAP_INVOKE, CAP_SCROLL, CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED,
    ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use studio_io::FsBackend;

use crate::engine::{now_ms, scale_step_down, scale_step_up, RefBoardDoc, PAN_KEY_STEP};
use crate::layout::{self, CANVAS_RECT, STATUS_RECT};
use crate::model::{
    FocusField, StudyPreset, Tool, CARD_SCALE_STEP, MAX_CARD_SCALE, MIN_CARD_SCALE, PALETTE_SLOTS,
    ZOOM_STEPS,
};

// Stable unique non-zero semantic node IDs (`NID_APP_CTL = 1` reserved by app_semantic)
pub const NID_ADD_IMG: u32 = 10;
pub const NID_ADD_NOTE: u32 = 11;
pub const NID_ADD_STUDY: u32 = 12;
pub const NID_SAVE: u32 = 13;
pub const NID_LOAD: u32 = 14;
pub const NID_EXPORT_PNG: u32 = 15;
pub const NID_EXPORT_GPL: u32 = 16;
pub const NID_EXPORT_HEX: u32 = 17;
pub const NID_UNDO: u32 = 18;
pub const NID_REDO: u32 = 19;
pub const NID_TOOL_SELECT: u32 = 20;
pub const NID_TOOL_EYEDROPPER: u32 = 21;
pub const NID_GRAY_GLOBAL: u32 = 22;
pub const NID_ARRANGE_GRID: u32 = 23;
pub const NID_ARRANGE_ROW: u32 = 24;
pub const NID_FOCUS_SEL: u32 = 25;
pub const NID_CENTER_CANVAS: u32 = 26;
pub const NID_ZOOM_OUT: u32 = 27;
pub const NID_ZOOM_CYCLE: u32 = 28;
pub const NID_ZOOM_IN: u32 = 29;

pub const NID_CARD_SCALE_DOWN: u32 = 30;
pub const NID_CARD_SCALE_RESET: u32 = 31;
pub const NID_CARD_SCALE_UP: u32 = 32;
pub const NID_CARD_FLIP_H: u32 = 33;
pub const NID_CARD_FLIP_V: u32 = 34;
pub const NID_CARD_GRAY: u32 = 35;
pub const NID_CARD_FRONT: u32 = 36;
pub const NID_CARD_LOCK: u32 = 37;
pub const NID_CARD_DELETE: u32 = 38;
pub const NID_ZOOM_PRESET_BASE: u32 = 40; // 40..=44 (50%, 75%, 100%, 125%, 150%)

pub const NID_NOTE_INPUT: u32 = 50;
pub const NID_PIN_COLOR: u32 = 51;
pub const NID_RESET_SHOWCASE: u32 = 52;
pub const NID_CARD_LIST: u32 = 53;
pub const NID_CARD_ITEM_BASE: u32 = 54; // 54..=58 (up to 5 visible card rows, parent = NID_CARD_LIST)
pub const NID_PATH_INPUT: u32 = 60;

pub const NID_EXTRACT_PALETTE: u32 = 62;
pub const NID_SORT_PALETTE: u32 = 63;
pub const NID_PALETTE_SLOT_BASE: u32 = 64; // 64..=71 (8 palette swatches)

pub const NID_CANVAS: u32 = 80;
pub const NID_STATUS: u32 = 81;

/// Complete declarative Semantic Control v3 command catalog on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec { verb: "add.image", args: "[path]", summary: "Import PNG/BMP/PPM/JPG image card" },
    CommandSpec { verb: "add.note", args: "[text]", summary: "Add sticky critique note card" },
    CommandSpec { verb: "add.study", args: "[preset|next]", summary: "Add procedural art study card" },
    CommandSpec { verb: "card.select", args: "<idx|id|next|title>", summary: "Select board card" },
    CommandSpec { verb: "card.move", args: "x=<N> y=<N>|dx=<N> dy=<N>", summary: "Move selected card" },
    CommandSpec { verb: "card.scale", args: "<+N|-N|=N|reset>", summary: "Scale selected card 50..250%" },
    CommandSpec { verb: "card.flip_h", args: "", summary: "Flip selected card horizontally" },
    CommandSpec { verb: "card.flip_v", args: "", summary: "Flip selected card vertically" },
    CommandSpec { verb: "card.gray", args: "", summary: "Toggle selected card grayscale" },
    CommandSpec { verb: "card.front", args: "", summary: "Bring selected card to front" },
    CommandSpec { verb: "card.lock", args: "", summary: "Lock or unlock selected card" },
    CommandSpec { verb: "card.delete", args: "", summary: "Delete selected unlocked card" },
    CommandSpec { verb: "note", args: "<TEXT>", summary: "Set active sticky note text" },
    CommandSpec { verb: "tool", args: "<select|eyedropper>", summary: "Switch active canvas tool" },
    CommandSpec { verb: "pick", args: "x=<N> y=<N>", summary: "Sample color on board at screen xy" },
    CommandSpec { verb: "gray", args: "[on|off|toggle]", summary: "Toggle global grayscale value check" },
    CommandSpec { verb: "arrange", args: "<grid|row>", summary: "Auto-arrange cards in grid or row" },
    CommandSpec { verb: "focus", args: "", summary: "Focus camera on selected card" },
    CommandSpec { verb: "center", args: "", summary: "Center board camera at 100%" },
    CommandSpec { verb: "pan", args: "dx=<N> dy=<N>|<dir>", summary: "Pan infinite reference canvas" },
    CommandSpec { verb: "zoom", args: "<+N|-N|=N|in|out|reset>", summary: "Adjust canvas zoom 50..150%" },
    CommandSpec { verb: "palette.slot", args: "<1..8>", summary: "Select board palette swatch slot" },
    CommandSpec { verb: "palette.pin", args: "", summary: "Pin sampled color to active slot" },
    CommandSpec { verb: "palette.extract", args: "", summary: "Auto-extract 8-color board palette" },
    CommandSpec { verb: "palette.sort", args: "", summary: "Sort palette by luminance" },
    CommandSpec { verb: "reset", args: "", summary: "Reload 5-card Sci-Fi showcase" },
    CommandSpec { verb: "path", args: "<PATH>", summary: "Set board/image file path" },
    CommandSpec { verb: "save", args: "[path]", summary: "Save .refboard.json board" },
    CommandSpec { verb: "load", args: "[path]", summary: "Load .refboard.json/.gpl/.hex" },
    CommandSpec { verb: "export.png", args: "", summary: "Export flattened moodboard PNG" },
    CommandSpec { verb: "export.gpl", args: "", summary: "Export GIMP .gpl palette" },
    CommandSpec { verb: "export.hex", args: "", summary: "Export .hex color palette" },
    CommandSpec { verb: "undo", args: "", summary: "Undo last edit" },
    CommandSpec { verb: "redo", args: "", summary: "Redo undone edit" },
    CommandSpec { verb: "help", args: "", summary: "List available RefBoard commands" },
    CommandSpec { verb: "schema", args: "", summary: "Report Semantic v3 schema metrics" },
    CommandSpec { verb: "status", args: "", summary: "Refresh board, camera, and selection status" },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for RefBoard.
pub fn schema_json(doc: &RefBoardDoc) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("refboard", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge inner domain log entries from `src` into `dst`.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
        for _ in 0..e.repeat_count.max(1) {
            dst.record(
                e.ts_ms,
                e.node_id,
                e.act_id,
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
}

/// Build the bounded (`<= 96` nodes, ~57 controls) OS-Native Semantic Control v3 Tree.
pub fn build_semantic_tree(doc: &RefBoardDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    let sel = doc.selected_card();
    let sel_name = sel.map(|c| c.title.as_str()).unwrap_or("None");

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = format!(
        "{} cards | {}% | Cam({},{}) | {} | Sel:{}",
        doc.cards.len(),
        doc.zoom_pct,
        doc.cam_x,
        doc.cam_y,
        doc.tool.name(),
        sel_name,
    );
    tree.app_control(layout::app_control_rect(), "RefBoard Control", &ctl_summary);

    // 1. Top Toolbar (20 interactive controls, including Zoom Slider)
    tree.button(NID_ADD_IMG, layout::add_img_rect(), "Import Image from /home", true, false);
    tree.button(NID_ADD_NOTE, layout::add_note_rect(), "Add Sticky Note Card", true, false);
    tree.button(NID_ADD_STUDY, layout::add_study_rect(), "Add Built-in Study Card", true, false);
    tree.button(NID_SAVE, layout::save_rect(), "Save Board (.refboard.json)", true, false);
    tree.button(NID_LOAD, layout::load_rect(), "Load Board (.refboard.json)", true, false);
    tree.button(NID_EXPORT_PNG, layout::export_png_rect(), "Export Flattened Moodboard PNG", true, false);
    tree.button(NID_EXPORT_GPL, layout::export_gpl_rect(), "Export GIMP Palette (.gpl)", true, false);
    tree.button(NID_EXPORT_HEX, layout::export_hex_rect(), "Export Hex Palette (.hex)", true, false);
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.button(
        NID_TOOL_SELECT,
        layout::tool_select_rect(),
        "Tool: Select & Pan",
        true,
        doc.tool == Tool::Select,
    );
    tree.button(
        NID_TOOL_EYEDROPPER,
        layout::tool_pick_rect(),
        "Tool: Eyedropper Sampler (I)",
        true,
        doc.tool == Tool::Eyedropper,
    );
    tree.checkbox(
        NID_GRAY_GLOBAL,
        layout::global_gray_rect(),
        "Global Grayscale Value-Check (Shift+G)",
        doc.global_grayscale,
        true,
    );
    tree.button(NID_ARRANGE_GRID, layout::arrange_grid_rect(), "Auto-Arrange: Pack Grid", !doc.cards.is_empty(), false);
    tree.button(NID_ARRANGE_ROW, layout::arrange_row_rect(), "Auto-Arrange: Row Strip", !doc.cards.is_empty(), false);
    tree.button(NID_FOCUS_SEL, layout::focus_sel_rect(), "Focus Selected Card (F)", sel.is_some(), false);
    tree.button(NID_CENTER_CANVAS, layout::center_canvas_rect(), "Center Canvas (Home)", true, false);
    tree.button(
        NID_ZOOM_OUT,
        layout::zoom_out_rect(),
        "Zoom Out",
        doc.zoom_pct > ZOOM_STEPS[0],
        false,
    );
    tree.push(
        NID_ZOOM_CYCLE,
        Role::Slider,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_ADJUST | CAP_SET_VALUE | CAP_INVOKE,
        layout::zoom_cycle_rect(),
        "Canvas Zoom",
        &format!("{}%", doc.zoom_pct),
    );
    tree.button(
        NID_ZOOM_IN,
        layout::zoom_in_rect(),
        "Zoom In",
        doc.zoom_pct < ZOOM_STEPS[ZOOM_STEPS.len() - 1],
        false,
    );

    // 2. Right Inspector — Selected Card Controls & Zoom Presets (14 interactive controls)
    let has_sel = sel.is_some();
    let unlocked = sel.map(|c| !c.locked).unwrap_or(false);
    let cur_scale = sel.map(|c| c.scale_pct).unwrap_or(100);
    let flip_h = sel.map(|c| c.flip_h).unwrap_or(false);
    let flip_v = sel.map(|c| c.flip_v).unwrap_or(false);
    let card_gray = sel.map(|c| c.grayscale).unwrap_or(false);
    let card_locked = sel.map(|c| c.locked).unwrap_or(false);

    tree.button(
        NID_CARD_SCALE_DOWN,
        layout::card_scale_down_rect(),
        "Scale Selected Card Down (-)",
        unlocked && cur_scale > MIN_CARD_SCALE,
        false,
    );
    let mut scale_st = ST_VISIBLE | ST_INTERACTIVE | CAP_ADJUST | CAP_SET_VALUE | CAP_INVOKE;
    if unlocked {
        scale_st |= ST_ENABLED;
    }
    if cur_scale == 100 {
        scale_st |= ST_SELECTED;
    }
    tree.push(
        NID_CARD_SCALE_RESET,
        Role::Slider,
        scale_st,
        layout::card_scale_reset_rect(),
        "Card Scale",
        &format!("{cur_scale}%"),
    );
    tree.button(
        NID_CARD_SCALE_UP,
        layout::card_scale_up_rect(),
        "Scale Selected Card Up (+)",
        unlocked && cur_scale < MAX_CARD_SCALE,
        false,
    );
    tree.checkbox(NID_CARD_FLIP_H, layout::card_flip_h_rect(), "Flip Card Horizontal (H)", flip_h, unlocked);
    tree.checkbox(NID_CARD_FLIP_V, layout::card_flip_v_rect(), "Flip Card Vertical (V)", flip_v, unlocked);
    tree.checkbox(NID_CARD_GRAY, layout::card_gray_rect(), "Card Grayscale Value-Check (G)", card_gray, unlocked);
    tree.button(NID_CARD_FRONT, layout::card_front_rect(), "Bring Card to Front (B)", has_sel, false);
    tree.checkbox(NID_CARD_LOCK, layout::card_lock_rect(), "Lock Selected Card (L)", card_locked, has_sel);
    tree.button(NID_CARD_DELETE, layout::card_delete_rect(), "Delete Selected Card (Del)", unlocked, false);

    for (i, &pct) in ZOOM_STEPS.iter().enumerate() {
        let lbl = format!("Zoom {pct}%");
        tree.button(
            NID_ZOOM_PRESET_BASE + i as u32,
            layout::zoom_preset_rect(i),
            &lbl,
            true,
            doc.zoom_pct == pct,
        );
    }

    // 3. Right Inspector — Sticky Note Editor, Sample Pin, Card List ScrollArea, Path Input
    tree.textbox(
        NID_NOTE_INPUT,
        layout::note_input_rect(),
        "Sticky Note Text",
        doc.active_note_text(),
        doc.focus == FocusField::NoteText,
    );
    let pin_lbl = format!(
        "Pin Sampled #{:02X}{:02X}{:02X} to Slot {}",
        doc.sampled_rgb.0,
        doc.sampled_rgb.1,
        doc.sampled_rgb.2,
        doc.active_swatch + 1
    );
    tree.button(NID_PIN_COLOR, layout::pin_color_rect(), &pin_lbl, true, false);
    tree.button(
        NID_RESET_SHOWCASE,
        layout::reset_showcase_rect(),
        "Reload 5-Card Showcase Board",
        true,
        false,
    );

    let vis_indices = doc.visible_card_list_indices();
    let list_val = format!("{} total (showing {})", doc.cards.len(), vis_indices.len());
    tree.scrollarea(NID_CARD_LIST, layout::card_list_rect(), "Board Cards Stack", &list_val);

    for (row, &ci) in vis_indices.iter().enumerate() {
        let card = &doc.cards[ci];
        let val = if let Some(txt) = card.note_text() {
            format!("Note {}% | {}", card.scale_pct, txt)
        } else {
            format!(
                "{}x{} {}%{}{}{}{}",
                card.base_w,
                card.base_h,
                card.scale_pct,
                if card.flip_h { " H" } else { "" },
                if card.flip_v { " V" } else { "" },
                if card.grayscale { " G" } else { "" },
                if card.locked { " [L]" } else { "" },
            )
        };
        tree.list_item_in(
            NID_CARD_ITEM_BASE + row as u32,
            NID_CARD_LIST,
            layout::card_list_item_rect(row),
            &card.title,
            &val,
            doc.selected_id == Some(card.id),
        );
    }

    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Board / Image File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );

    // 4. Bottom 8-Color Board Palette Bar (10 interactive controls)
    tree.button(
        NID_EXTRACT_PALETTE,
        layout::extract_palette_rect(),
        "Auto-Extract 8-Color Board Palette",
        true,
        false,
    );
    tree.button(
        NID_SORT_PALETTE,
        layout::sort_palette_rect(),
        "Sort Palette by Luminance Value",
        true,
        false,
    );
    for i in 0..PALETTE_SLOTS {
        let sw = &doc.palette[i];
        let lbl = format!("Palette Slot {}: {}", i + 1, sw.hex_upper());
        tree.button(
            NID_PALETTE_SLOT_BASE + i as u32,
            layout::palette_slot_rect(i),
            &lbl,
            true,
            doc.active_swatch == i,
        );
    }

    // 5. Infinite Reference Canvas (`Role::Canvas`) & Status Bar
    let canvas_val = format!(
        "{} cards | Zoom {}% | Cam ({},{}) | GrayAll:{} | Tool:{} | Sel:{}",
        doc.cards.len(),
        doc.zoom_pct,
        doc.cam_x,
        doc.cam_y,
        if doc.global_grayscale { "ON" } else { "OFF" },
        doc.tool.name(),
        sel_name,
    );
    let mut canvas_st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SCROLL
        | CAP_SET_VALUE
        | CAP_INVOKE;
    if doc.focus == FocusField::None {
        canvas_st |= ST_FOCUSED;
    }
    tree.push(
        NID_CANVAS,
        Role::Canvas,
        canvas_st,
        CANVAS_RECT,
        "Infinite Reference Moodboard Canvas",
        &canvas_val,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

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

fn parse_bool_mode(arg: &str, current: bool) -> Option<bool> {
    let s = arg.trim();
    if s.is_empty() || verb_eq(s, "toggle") {
        Some(!current)
    } else if verb_eq(s, "on") || verb_eq(s, "true") || s == "1" {
        Some(true)
    } else if verb_eq(s, "off") || verb_eq(s, "false") || s == "0" {
        Some(false)
    } else {
        None
    }
}

fn parse_study_preset(arg: &str) -> Option<StudyPreset> {
    let s = arg.trim().to_ascii_lowercase();
    if let Some(p) = StudyPreset::from_id_str(&s) {
        return Some(p);
    }
    if let Ok(idx) = s.parse::<usize>() {
        return StudyPreset::ALL.get(idx).copied();
    }
    match s.as_str() {
        "rim" | "sphere" => Some(StudyPreset::RimLightingSphere),
        "sunset" | "sky" => Some(StudyPreset::SunsetSkyPalette),
        "mech" => Some(StudyPreset::MechSilhouette),
        "material" | "roughness" => Some(StudyPreset::MaterialRoughness),
        "wheel" | "harmony" => Some(StudyPreset::ColorWheelHarmony),
        "neon" | "alley" => Some(StudyPreset::NeonAlleyMood),
        "value" | "steps" => Some(StudyPreset::ValueScaleSteps),
        "subsurface" | "orb" => Some(StudyPreset::SubsurfaceOrb),
        _ => None,
    }
}

fn handle_zoom_arg(doc: &mut RefBoardDoc, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "in") {
        doc.zoom_step(1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "out") {
        doc.zoom_step(-1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "reset") {
        doc.set_zoom_pct(100);
        return SemanticOutcome::Ok;
    }
    let clean = s.strip_suffix('%').unwrap_or(s).trim();
    let Some(next) = parse_adjust_delta(
        clean,
        doc.zoom_pct,
        25,
        ZOOM_STEPS[0],
        ZOOM_STEPS[ZOOM_STEPS.len() - 1],
    ) else {
        return SemanticOutcome::Unsupported;
    };
    doc.set_zoom_pct(next);
    SemanticOutcome::Ok
}

fn handle_card_scale_arg(doc: &mut RefBoardDoc, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "reset") {
        return if doc.reset_selected_scale() {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }
    let cur = doc.selected_card().map(|c| c.scale_pct).unwrap_or(100);
    let clean = s.strip_suffix('%').unwrap_or(s).trim();
    let Some(next) =
        parse_adjust_delta(clean, cur, CARD_SCALE_STEP, MIN_CARD_SCALE, MAX_CARD_SCALE)
    else {
        return SemanticOutcome::Unsupported;
    };
    if doc.set_selected_scale_pct(next) {
        SemanticOutcome::Ok
    } else {
        SemanticOutcome::Unsupported
    }
}

fn handle_canvas_scroll(doc: &mut RefBoardDoc, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "left") {
        doc.pan_by(-PAN_KEY_STEP, 0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") {
        doc.pan_by(PAN_KEY_STEP, 0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "up") {
        doc.pan_by(0, -PAN_KEY_STEP);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") {
        doc.pan_by(0, PAN_KEY_STEP);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        doc.pan_by(0, -PAN_KEY_STEP * 3);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        doc.pan_by(0, PAN_KEY_STEP * 3);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "reset") || verb_eq(s, "home") || verb_eq(s, "center") {
        doc.center_canvas();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "zoom_in") || verb_eq(s, "in") {
        doc.zoom_step(1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "zoom_out") || verb_eq(s, "out") {
        doc.zoom_step(-1);
        return SemanticOutcome::Ok;
    }
    let dx_kv = parse_kv_arg(s, "dx");
    let dy_kv = parse_kv_arg(s, "dy");
    if dx_kv.is_some() || dy_kv.is_some() {
        let dx = match dx_kv {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        let dy = match dy_kv {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        doc.pan_by(dx, dy);
        return SemanticOutcome::Ok;
    }
    let mut parts = s.split_whitespace();
    if let (Some(xs), Some(ys)) = (parts.next(), parts.next()) {
        if let (Ok(dx), Ok(dy)) = (xs.parse::<i32>(), ys.parse::<i32>()) {
            doc.pan_by(dx, dy);
            return SemanticOutcome::Ok;
        }
    }
    SemanticOutcome::Unsupported
}

/// Execute a Semantic Control v3 command string against `RefBoardDoc` and `FsBackend`.
pub fn execute_command(
    doc: &mut RefBoardDoc,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let ts = now_ms();

    if verb_eq(verb, "add.image") {
        let p = parse_kv_arg(args, "path").unwrap_or_else(|| unquote(args));
        let path_opt = if p.is_empty() { None } else { Some(p) };
        if let Err(e) = doc.add_image_from_fs(fs, path_opt) {
            doc.status = format!("Import image: {e}");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "add.note") {
        let txt = parse_kv_arg(args, "text").unwrap_or_else(|| unquote(args));
        let id = doc.add_sticky_note(if txt.is_empty() { None } else { Some(txt) });
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "add.note", "board", &format!("id={id}"));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "add.study") {
        let a = parse_kv_arg(args, "preset").unwrap_or(args).trim();
        let explicit = if a.is_empty() || verb_eq(a, "next") {
            None
        } else {
            match parse_study_preset(a) {
                Some(p) => Some(p),
                None => {
                    doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.add.study", a, "unknown study preset");
                    return SemanticOutcome::Unsupported;
                }
            }
        };
        let id = doc.add_study_card(explicit);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "add.study", "board", &format!("id={id}"));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "card.select") {
        let a = parse_kv_arg(args, "id")
            .or_else(|| parse_kv_arg(args, "idx"))
            .unwrap_or_else(|| unquote(args));
        if a.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if verb_eq(a, "next") {
            doc.cycle_selected_card();
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "card.select", "board", "next");
            return SemanticOutcome::Ok;
        }
        if let Ok(num) = a.parse::<u32>() {
            if doc.select_card_by_id(num) {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "card.select", "card", &format!("id={num}"));
                return SemanticOutcome::Ok;
            }
            if doc.select_visible_list_row(num as usize) {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "card.select", "card", &format!("row={num}"));
                return SemanticOutcome::Ok;
            }
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.card.select", a, "card not found");
            return SemanticOutcome::Unsupported;
        }
        let low = a.to_ascii_lowercase();
        if let Some(id) = doc
            .cards
            .iter()
            .find(|c| c.title.to_ascii_lowercase().contains(&low))
            .map(|c| c.id)
        {
            doc.select_card_by_id(id);
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "card.select", a, &format!("id={id}"));
            return SemanticOutcome::Ok;
        }
        doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.card.select", a, "card not found");
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(verb, "card.move") || verb_eq(verb, "move") {
        let x_kv = parse_kv_arg(args, "x");
        let y_kv = parse_kv_arg(args, "y");
        let dx_kv = parse_kv_arg(args, "dx");
        let dy_kv = parse_kv_arg(args, "dy");
        if x_kv.is_some() || y_kv.is_some() {
            let cur = doc.selected_card().map(|c| (c.x, c.y)).unwrap_or((0, 0));
            let nx = match x_kv {
                Some(v) => match v.parse::<i32>() {
                    Ok(n) => n,
                    Err(_) => return SemanticOutcome::Unsupported,
                },
                None => cur.0,
            };
            let ny = match y_kv {
                Some(v) => match v.parse::<i32>() {
                    Ok(n) => n,
                    Err(_) => return SemanticOutcome::Unsupported,
                },
                None => cur.1,
            };
            return if doc.move_selected_to(nx, ny) {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "card.move", "card", &format!("({nx},{ny})"));
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            };
        }
        if dx_kv.is_some() || dy_kv.is_some() {
            let dx = match dx_kv {
                Some(v) => match v.parse::<i32>() {
                    Ok(n) => n,
                    Err(_) => return SemanticOutcome::Unsupported,
                },
                None => 0,
            };
            let dy = match dy_kv {
                Some(v) => match v.parse::<i32>() {
                    Ok(n) => n,
                    Err(_) => return SemanticOutcome::Unsupported,
                },
                None => 0,
            };
            return if doc.move_selected_by(dx, dy) {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "card.move", "card", &format!("d({dx},{dy})"));
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            };
        }
        let mut parts = args.split_whitespace();
        if let (Some(xs), Some(ys)) = (parts.next(), parts.next()) {
            if let (Ok(x), Ok(y)) = (xs.parse::<i32>(), ys.parse::<i32>()) {
                return if doc.move_selected_to(x, y) {
                    doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "card.move", "card", &format!("({x},{y})"));
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                };
            }
        }
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(verb, "card.scale") {
        let out = handle_card_scale_arg(doc, args);
        if out == SemanticOutcome::Ok {
            let sc = doc.selected_card().map(|c| c.scale_pct).unwrap_or(100);
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "card.scale", "card", &format!("{sc}%"));
        }
        return out;
    }
    if verb_eq(verb, "card.flip_h") {
        return if doc.toggle_flip_h() {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "card.flip_h", "card", "toggle");
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }
    if verb_eq(verb, "card.flip_v") {
        return if doc.toggle_flip_v() {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "card.flip_v", "card", "toggle");
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }
    if verb_eq(verb, "card.gray") {
        return if doc.toggle_card_grayscale() {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "card.gray", "card", "toggle");
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }
    if verb_eq(verb, "card.front") {
        return if doc.bring_selected_to_front() {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "card.front", "card", "front");
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }
    if verb_eq(verb, "card.lock") {
        return if doc.toggle_card_lock() {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "card.lock", "card", "toggle");
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }
    if verb_eq(verb, "card.delete") || verb_eq(verb, "card.del") {
        return if doc.delete_selected_card() {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "card.delete", "board", &format!("{} left", doc.cards.len()));
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }
    if verb_eq(verb, "note") {
        let txt = parse_kv_arg(args, "text").unwrap_or_else(|| unquote(args));
        return if doc.set_active_note_text(txt) {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "note", "sticky", txt);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }
    if verb_eq(verb, "tool") {
        let t = parse_kv_arg(args, "tool").unwrap_or(args).trim();
        if verb_eq(t, "select") || verb_eq(t, "move") {
            doc.set_tool(Tool::Select);
        } else if verb_eq(t, "eyedropper") || verb_eq(t, "pick") {
            doc.set_tool(Tool::Eyedropper);
        } else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.tool", t, "expected select|eyedropper");
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "tool", "canvas", doc.tool.name());
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "pick") {
        let (sx, sy) = if let (Some(xs), Some(ys)) = (parse_kv_arg(args, "x"), parse_kv_arg(args, "y")) {
            let (Ok(x), Ok(y)) = (xs.parse::<i32>(), ys.parse::<i32>()) else {
                return SemanticOutcome::Unsupported;
            };
            (x, y)
        } else {
            let mut parts = args.split_whitespace();
            let (Some(xs), Some(ys)) = (parts.next(), parts.next()) else {
                return SemanticOutcome::Unsupported;
            };
            let (Ok(x), Ok(y)) = (xs.parse::<i32>(), ys.parse::<i32>()) else {
                return SemanticOutcome::Unsupported;
            };
            (x, y)
        };
        doc.sample_pixel_at_screen(sx, sy);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "pick", "eyedropper", &format!("({sx},{sy})"));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "gray") {
        let Some(next) = parse_bool_mode(args, doc.global_grayscale) else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.gray", args, "expected on|off|toggle");
            return SemanticOutcome::Unsupported;
        };
        if next != doc.global_grayscale {
            doc.toggle_global_grayscale();
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "gray", "board", if doc.global_grayscale { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "arrange") {
        let mode = parse_kv_arg(args, "mode").unwrap_or(args).trim();
        if verb_eq(mode, "grid") || verb_eq(mode, "pack") {
            doc.arrange_pack_grid();
        } else if verb_eq(mode, "row") || verb_eq(mode, "strip") {
            doc.arrange_row_strip();
        } else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.arrange", mode, "expected grid|row");
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "arrange", "board", mode);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "focus") {
        return if doc.focus_selected() {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "focus", "camera", &format!("({},{})", doc.cam_x, doc.cam_y));
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }
    if verb_eq(verb, "center") {
        doc.center_canvas();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "center", "camera", &format!("({},{})", doc.cam_x, doc.cam_y));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "pan") {
        let out = handle_canvas_scroll(doc, args);
        if out == SemanticOutcome::Ok {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "pan", "camera", &format!("({},{})", doc.cam_x, doc.cam_y));
        }
        return out;
    }
    if verb_eq(verb, "zoom") {
        let out = handle_zoom_arg(doc, args);
        if out == SemanticOutcome::Ok {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "zoom", "camera", &format!("{}%", doc.zoom_pct));
        }
        return out;
    }
    if verb_eq(verb, "palette.slot") {
        let a = parse_kv_arg(args, "slot").unwrap_or(args).trim();
        let Ok(n) = a.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if !(1..=PALETTE_SLOTS).contains(&n) {
            return SemanticOutcome::Unsupported;
        }
        doc.select_swatch(n - 1);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "palette.slot", "palette", &format!("slot={n}"));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "palette.pin") {
        doc.pin_sampled_to_active_slot();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "palette.pin", "palette", &format!("slot={}", doc.active_swatch + 1));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "palette.extract") {
        doc.auto_extract_palette();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "palette.extract", "palette", "8 colors");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "palette.sort") {
        doc.sort_palette_by_luma();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "palette.sort", "palette", "luma");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "reset") {
        doc.reload_showcase();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "reset", "board", "showcase");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "path") {
        let p = parse_kv_arg(args, "path").unwrap_or_else(|| unquote(args));
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.file_path = String::from(p);
        doc.status = format!("Path set: {}", doc.file_path);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "path", "board", p);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "save") {
        let p = parse_kv_arg(args, "path").unwrap_or_else(|| unquote(args));
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        if let Err(e) = doc.save_board_json(fs) {
            doc.status = format!("Save failed: {e}");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "load") {
        let p = parse_kv_arg(args, "path").unwrap_or_else(|| unquote(args));
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        if let Err(e) = doc.load_board_json(fs) {
            doc.status = format!("Load failed: {e}");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export.png") {
        if let Err(e) = doc.export_moodboard_png(fs) {
            doc.status = format!("PNG export failed: {e}");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export.gpl") {
        if let Err(e) = doc.export_palette_gpl_to_fs(fs) {
            doc.status = format!("GPL export failed: {e}");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export.hex") {
        if let Err(e) = doc.export_palette_hex_to_fs(fs) {
            doc.status = format!("HEX export failed: {e}");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "undo") {
        doc.undo();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "undo", "history", &doc.status);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "redo") {
        doc.redo();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "redo", "history", &doc.status);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "help") {
        let mut verbs = String::new();
        for (i, c) in COMMANDS.iter().enumerate() {
            if i > 0 {
                verbs.push_str(", ");
            }
            verbs.push_str(c.verb);
        }
        doc.status = format!("Commands ({}): {}", COMMANDS.len(), verbs);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "help", "schema", &format!("{} cmds", COMMANDS.len()));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!(
            "Schema v3: {} commands, {} bytes JSON (<= 8192)",
            COMMANDS.len(),
            js.len()
        );
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "schema", "v3", &format!("{}B", js.len()));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "status") {
        let sel = doc.selected_card().map(|c| c.title.as_str()).unwrap_or("None");
        doc.status = format!(
            "{} | {} cards | {}% | Cam({},{}) | Gray:{} | Sel:{}",
            doc.board_title,
            doc.cards.len(),
            doc.zoom_pct,
            doc.cam_x,
            doc.cam_y,
            if doc.global_grayscale { "ON" } else { "OFF" },
            sel,
        );
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "status", "refboard", "ok");
        return SemanticOutcome::Ok;
    }

    doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.unknown", verb, "unknown command");
    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `RefBoardDoc` and `FsBackend`.
/// Handles all 8 `SemanticAction` variants (`Invoke`, `SetValue`, `Toggle`, `Select`,
/// `Focus`, `Scroll`, `Adjust`, `Command`).
pub fn handle_semantic_act(
    doc: &mut RefBoardDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ADD_IMG if is_click => {
            if let Err(e) = doc.add_image_from_fs(fs, None) {
                doc.status = format!("Import image: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_ADD_NOTE if is_click => {
            doc.add_sticky_note(None);
            SemanticOutcome::Ok
        }
        NID_ADD_STUDY if is_click => {
            doc.add_study_card(None);
            SemanticOutcome::Ok
        }
        NID_SAVE if is_click => {
            if let Err(e) = doc.save_board_json(fs) {
                doc.status = format!("Save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD if is_click => {
            if let Err(e) = doc.load_board_json(fs) {
                doc.status = format!("Load failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PNG if is_click => {
            if let Err(e) = doc.export_moodboard_png(fs) {
                doc.status = format!("PNG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_GPL if is_click => {
            if let Err(e) = doc.export_palette_gpl_to_fs(fs) {
                doc.status = format!("GPL export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_HEX if is_click => {
            if let Err(e) = doc.export_palette_hex_to_fs(fs) {
                doc.status = format!("HEX export failed: {e}");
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
        NID_TOOL_SELECT if is_click => {
            doc.set_tool(Tool::Select);
            SemanticOutcome::Ok
        }
        NID_TOOL_EYEDROPPER if is_click => {
            doc.set_tool(Tool::Eyedropper);
            SemanticOutcome::Ok
        }
        NID_GRAY_GLOBAL if is_toggle => {
            doc.toggle_global_grayscale();
            SemanticOutcome::Ok
        }
        NID_ARRANGE_GRID if is_click => {
            doc.arrange_pack_grid();
            SemanticOutcome::Ok
        }
        NID_ARRANGE_ROW if is_click => {
            doc.arrange_row_strip();
            SemanticOutcome::Ok
        }
        NID_FOCUS_SEL if is_click => {
            doc.focus_selected();
            SemanticOutcome::Ok
        }
        NID_CENTER_CANVAS if is_click => {
            doc.center_canvas();
            SemanticOutcome::Ok
        }
        NID_ZOOM_OUT if is_click => {
            doc.zoom_step(-1);
            SemanticOutcome::Ok
        }
        NID_ZOOM_CYCLE => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.cycle_zoom();
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => handle_zoom_arg(doc, arg),
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ZOOM_IN if is_click => {
            doc.zoom_step(1);
            SemanticOutcome::Ok
        }
        NID_CARD_SCALE_DOWN if is_click => {
            doc.scale_selected_by(scale_step_down());
            SemanticOutcome::Ok
        }
        NID_CARD_SCALE_RESET => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.reset_selected_scale();
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_card_scale_arg(doc, arg)
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CARD_SCALE_UP if is_click => {
            doc.scale_selected_by(scale_step_up());
            SemanticOutcome::Ok
        }
        NID_CARD_FLIP_H if is_toggle => {
            doc.toggle_flip_h();
            SemanticOutcome::Ok
        }
        NID_CARD_FLIP_V if is_toggle => {
            doc.toggle_flip_v();
            SemanticOutcome::Ok
        }
        NID_CARD_GRAY if is_toggle => {
            doc.toggle_card_grayscale();
            SemanticOutcome::Ok
        }
        NID_CARD_FRONT if is_click => {
            doc.bring_selected_to_front();
            SemanticOutcome::Ok
        }
        NID_CARD_LOCK if is_toggle => {
            doc.toggle_card_lock();
            SemanticOutcome::Ok
        }
        NID_CARD_DELETE if is_click => {
            doc.delete_selected_card();
            SemanticOutcome::Ok
        }
        n if (NID_ZOOM_PRESET_BASE..NID_ZOOM_PRESET_BASE + ZOOM_STEPS.len() as u32).contains(&n)
            && is_click =>
        {
            let idx = (n - NID_ZOOM_PRESET_BASE) as usize;
            doc.set_zoom_pct(ZOOM_STEPS[idx]);
            SemanticOutcome::Ok
        }
        NID_NOTE_INPUT => match action {
            SemanticAction::SetValue(val) => {
                doc.set_active_note_text(val);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::NoteText;
                doc.status = String::from("Editing sticky note text");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PIN_COLOR if is_click => {
            doc.pin_sampled_to_active_slot();
            SemanticOutcome::Ok
        }
        NID_RESET_SHOWCASE if is_click => {
            doc.reload_showcase();
            SemanticOutcome::Ok
        }
        NID_CARD_LIST => match action {
            SemanticAction::Scroll(dir) => {
                if doc.scroll_card_selection(dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if (NID_CARD_ITEM_BASE..NID_CARD_ITEM_BASE + layout::MAX_VISIBLE_CARD_LIST as u32)
            .contains(&n) =>
        {
            let row = (n - NID_CARD_ITEM_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    if doc.select_visible_list_row(row) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                SemanticAction::SetValue(val) => {
                    if doc.select_visible_list_row(row) {
                        if doc.selected_card().map(|c| c.is_note()).unwrap_or(false) {
                            doc.set_active_note_text(val);
                            SemanticOutcome::Ok
                        } else {
                            SemanticOutcome::Unsupported
                        }
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(val) => {
                doc.file_path = String::from(val.trim());
                doc.status = format!("Path set: {}", doc.file_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::FilePath;
                doc.status = String::from("Editing file path");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXTRACT_PALETTE if is_click => {
            doc.auto_extract_palette();
            SemanticOutcome::Ok
        }
        NID_SORT_PALETTE if is_click => {
            doc.sort_palette_by_luma();
            SemanticOutcome::Ok
        }
        n if (NID_PALETTE_SLOT_BASE..NID_PALETTE_SLOT_BASE + PALETTE_SLOTS as u32).contains(&n)
            && is_click =>
        {
            let idx = (n - NID_PALETTE_SLOT_BASE) as usize;
            doc.select_swatch(idx);
            SemanticOutcome::Ok
        }
        NID_CANVAS => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(dir) => handle_canvas_scroll(doc, dir),
            SemanticAction::Adjust(arg) => handle_zoom_arg(doc, arg),
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
