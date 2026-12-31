//! OS-Native Semantic Control v3 tree builder, declarative `COMMANDS` + `schema_json`,
//! and `OP_SEMANTIC_ACT` dispatcher for PicView.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;

use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, Role, SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND,
    CAP_INVOKE, CAP_SCROLL, CAP_SELECT, CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE,
    ST_SELECTED, ST_VISIBLE,
};

pub use app_semantic::NID_APP_CTL;

use crate::decode::ScaleFilter;
use crate::engine::{AppState, FocusArea, Layout, ZoomMode, FILMSTRIP_VISIBLE};

// ============================================================================
// Stable Semantic Node IDs (`NID_APP_CTL = 1` reserved by `app_semantic`)
// ============================================================================

pub const NID_PREV: u32 = 10;
pub const NID_NEXT: u32 = 11;
pub const NID_ZOOM_OUT: u32 = 12;
pub const NID_ZOOM_FIT: u32 = 13;
pub const NID_ZOOM_100: u32 = 14;
pub const NID_ZOOM_IN: u32 = 15;
pub const NID_ROTATE_CCW: u32 = 16;
pub const NID_ROTATE_CW: u32 = 17;
pub const NID_FLIP_H: u32 = 18;
pub const NID_FLIP_V: u32 = 19;
pub const NID_FILTER_MODE: u32 = 20;
pub const NID_INFO_HUD: u32 = 21;
pub const NID_SCAN_HOME: u32 = 22;

pub const NID_CANVAS: u32 = 30;
pub const NID_HUD_PANEL: u32 = 31;

pub const NID_STRIP_PREV: u32 = 40;
pub const NID_STRIP_NEXT: u32 = 41;
pub const NID_FILMSTRIP_LIST: u32 = 42;
pub const NID_GALLERY_ITEM_BASE: u32 = 50;

pub const NID_STATUS: u32 = 60;

/// Declarative Semantic Control v3 command surface exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "gallery.next",
        args: "",
        summary: "Select next image in gallery",
    },
    CommandSpec {
        verb: "gallery.prev",
        args: "",
        summary: "Select previous image in gallery",
    },
    CommandSpec {
        verb: "gallery.select",
        args: "<idx|name>",
        summary: "Select gallery image by index or name",
    },
    CommandSpec {
        verb: "gallery.scroll",
        args: "<left|right|start|end|+N|-N>",
        summary: "Scroll bottom gallery filmstrip",
    },
    CommandSpec {
        verb: "gallery.list",
        args: "",
        summary: "Summarize gallery count and active item",
    },
    CommandSpec {
        verb: "scan",
        args: "",
        summary: "Scan /home and /home/apps for images",
    },
    CommandSpec {
        verb: "zoom",
        args: "<fit|100|in|out|+N|-N|=N|min|max>",
        summary: "Adjust or set viewport zoom level",
    },
    CommandSpec {
        verb: "pan",
        args: "dx=<N> dy=<N> | <left|right|up|down|reset>",
        summary: "Pan zoomed image viewport",
    },
    CommandSpec {
        verb: "rotate",
        args: "<cw|ccw|0|90|180|270>",
        summary: "Rotate image in 90-degree increments",
    },
    CommandSpec {
        verb: "flip",
        args: "<h|v|reset>",
        summary: "Flip image horizontally or vertically",
    },
    CommandSpec {
        verb: "filter",
        args: "<nearest|bilinear|toggle>",
        summary: "Switch resampling filter mode",
    },
    CommandSpec {
        verb: "hud",
        args: "<on|off|toggle>",
        summary: "Toggle Info and RGB Histogram HUD",
    },
    CommandSpec {
        verb: "exif",
        args: "",
        summary: "Display EXIF metadata and histogram summary",
    },
    CommandSpec {
        verb: "slideshow",
        args: "<on|off|toggle|next> [ms=<N>]",
        summary: "Control gallery slideshow playback",
    },
    CommandSpec {
        verb: "reset",
        args: "",
        summary: "Reset zoom, pan, rotation, and flips",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available PicView commands",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema metrics",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full viewer and image status",
    },
];

/// Side effect requested by a semantic action (e.g. scanning `/home` on FreeModOS).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticEffect {
    None,
    ScanHome,
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for PicView.
pub fn schema_json(state: &AppState, l: &Layout) -> String {
    let tree = build_semantic_tree(state, l);
    format_schema_json("picview", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the complete, deterministic OS-native Semantic Control v3 `SemanticTree` for PicView.
pub fn build_semantic_tree(state: &AppState, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let has_images = !state.gallery.is_empty();
    let zoom_pct = state.effective_zoom_pct(l.canvas);

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = format!(
        "{}/{} | {}% | R{} | {}{}",
        if has_images { state.selected + 1 } else { 0 },
        state.gallery.len(),
        zoom_pct,
        state.rotation_deg,
        state.filter.label(),
        if state.slideshow_active { " | Slide" } else { "" }
    );
    tree.app_control(l.app_ctl, "PicView Control", &ctl_summary);

    // 1. Top Toolbar controls (10..=22)
    tree.button(NID_PREV, l.btn_prev, "Prev", state.gallery.len() > 1, false);
    tree.button(NID_NEXT, l.btn_next, "Next", state.gallery.len() > 1, false);
    tree.button(
        NID_ZOOM_OUT,
        l.btn_zoom_out,
        "Zoom -",
        has_images && zoom_pct > 25,
        false,
    );
    tree.button(
        NID_ZOOM_FIT,
        l.btn_zoom_fit,
        "Fit",
        has_images,
        state.zoom_mode == ZoomMode::Fit,
    );
    {
        let zoom_val = format!("{}%", zoom_pct);
        let mut st =
            ST_VISIBLE | ST_INTERACTIVE | CAP_ADJUST | CAP_SET_VALUE | CAP_INVOKE | CAP_SELECT;
        if has_images {
            st |= ST_ENABLED;
        }
        if state.zoom_mode == ZoomMode::Manual(100) {
            st |= ST_SELECTED;
        }
        tree.push(NID_ZOOM_100, Role::Slider, st, l.btn_zoom_100, "100%", &zoom_val);
    }
    tree.button(
        NID_ZOOM_IN,
        l.btn_zoom_in,
        "Zoom +",
        has_images && zoom_pct < 400,
        false,
    );
    tree.button(NID_ROTATE_CCW, l.btn_rot_ccw, "Rotate CCW", has_images, false);
    {
        let rot_val = format!("{} deg", state.rotation_deg);
        let mut st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST | CAP_SET_VALUE;
        if has_images {
            st |= ST_ENABLED;
        }
        if state.rotation_deg != 0 {
            st |= ST_SELECTED;
        }
        tree.push(NID_ROTATE_CW, Role::Button, st, l.btn_rot_cw, "Rotate", &rot_val);
    }
    tree.checkbox(NID_FLIP_H, l.btn_flip_h, "Flip H", state.flip_h, has_images);
    tree.checkbox(NID_FLIP_V, l.btn_flip_v, "Flip V", state.flip_v, has_images);
    tree.checkbox(
        NID_FILTER_MODE,
        l.btn_filter,
        "Bilinear",
        state.filter == ScaleFilter::Bilinear,
        has_images,
    );
    tree.checkbox(NID_INFO_HUD, l.chk_hud, "Info HUD", state.show_hud, true);
    tree.button(NID_SCAN_HOME, l.btn_scan, "Scan /home", true, false);

    // 2. Active Image Canvas (`Role::Canvas`, `CAP_COMMAND | CAP_SCROLL | CAP_ADJUST | CAP_INVOKE`)
    let canvas_val = if let Some(item) = state.active_item() {
        let mode_s = match state.zoom_mode {
            ZoomMode::Fit => "Fit",
            ZoomMode::Manual(_) => "Manual",
        };
        format!(
            "{} | {}x{} | {} | {}% {} | {} | R{}",
            item.name,
            state.view_image.width,
            state.view_image.height,
            item.format.label(),
            zoom_pct,
            mode_s,
            state.filter.label(),
            state.rotation_deg
        )
    } else {
        format!("Empty | 0x0 | {}%", zoom_pct)
    };
    {
        let mut st = ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_COMMAND
            | CAP_SCROLL
            | CAP_ADJUST
            | CAP_INVOKE;
        if state.focus == FocusArea::Canvas {
            st |= ST_FOCUSED;
        }
        tree.push(
            NID_CANVAS,
            Role::Canvas,
            st,
            l.canvas,
            "Active Image Canvas",
            &canvas_val,
        );
    }

    if state.show_hud {
        let fmt_lbl = state
            .active_item()
            .map(|i| i.format.label())
            .unwrap_or("NONE");
        let hud_val = format!(
            "{}x{} {} | Zoom {}% | RGB {}/{}/{} Luma {}",
            state.view_image.width,
            state.view_image.height,
            fmt_lbl,
            zoom_pct,
            state.histogram.mean_r,
            state.histogram.mean_g,
            state.histogram.mean_b,
            state.histogram.mean_luma
        );
        tree.panel(NID_HUD_PANEL, l.hud_rect, "Info & Histogram HUD", &hud_val);
    }

    // 3. Filmstrip navigation, ScrollArea container, and visible gallery items (`parent_id = NID_FILMSTRIP_LIST`)
    tree.button(
        NID_STRIP_PREV,
        l.strip_prev,
        "Scroll Filmstrip Left",
        state.strip_scroll > 0,
        false,
    );
    tree.button(
        NID_STRIP_NEXT,
        l.strip_next,
        "Scroll Filmstrip Right",
        state.strip_scroll + FILMSTRIP_VISIBLE < state.gallery.len(),
        false,
    );
    let list_val = format!(
        "{}/{} images",
        if has_images { state.selected + 1 } else { 0 },
        state.gallery.len()
    );
    tree.scrollarea(
        NID_FILMSTRIP_LIST,
        l.filmstrip,
        "Gallery Filmstrip",
        &list_val,
    );

    for (slot, rect) in l.strip_cards.iter().enumerate() {
        let idx = state.strip_scroll + slot;
        let Some(item) = state.gallery.get(idx) else {
            break;
        };
        let val = format!(
            "{}x{} {}",
            item.original.width,
            item.original.height,
            item.format.label()
        );
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SELECT | CAP_INVOKE;
        if idx == state.selected {
            st |= ST_SELECTED;
            if state.focus == FocusArea::Filmstrip {
                st |= ST_FOCUSED;
            }
        }
        tree.push_child(
            NID_GALLERY_ITEM_BASE + slot as u32,
            NID_FILMSTRIP_LIST,
            Role::ListItem,
            st,
            *rect,
            &item.name,
            &val,
        );
    }

    // 4. Status Bar (60)
    tree.label_val(NID_STATUS, l.status_bar, "Status", &state.status);

    tree
}

fn handle_zoom_arg(state: &mut AppState, l: &Layout, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "fit") || verb_eq(s, "reset") {
        state.zoom_fit(l.canvas);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "in") {
        state.zoom_in(l.canvas);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "out") {
        state.zoom_out(l.canvas);
        return SemanticOutcome::Ok;
    }
    let clean = s.strip_suffix('%').unwrap_or(s).trim();
    let cur = state.effective_zoom_pct(l.canvas) as i32;
    let Some(next) = parse_adjust_delta(clean, cur, 25, 25, 400) else {
        return SemanticOutcome::Unsupported;
    };
    state.set_zoom_pct(next as u32, l.canvas);
    SemanticOutcome::Ok
}

fn handle_rotate_arg(state: &mut AppState, l: &Layout, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() || verb_eq(s, "cw") || verb_eq(s, "right") || verb_eq(s, "inc") {
        state.rotate_cw(l.canvas);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "ccw") || verb_eq(s, "left") || verb_eq(s, "dec") {
        state.rotate_ccw(l.canvas);
        return SemanticOutcome::Ok;
    }
    let clean = s
        .strip_suffix("deg")
        .or_else(|| s.strip_suffix("DEG"))
        .unwrap_or(s)
        .trim();
    if let Some(rest) = clean.strip_prefix('+') {
        let Ok(d) = rest.parse::<i32>() else {
            return SemanticOutcome::Unsupported;
        };
        if d % 90 != 0 {
            return SemanticOutcome::Unsupported;
        }
        let target = ((state.rotation_deg as i32 + d).rem_euclid(360)) as u16;
        state.set_rotation_deg(target, l.canvas);
        return SemanticOutcome::Ok;
    }
    if let Some(rest) = clean.strip_prefix('-') {
        let Ok(d) = rest.parse::<i32>() else {
            return SemanticOutcome::Unsupported;
        };
        if d % 90 != 0 {
            return SemanticOutcome::Unsupported;
        }
        let target = ((state.rotation_deg as i32 - d).rem_euclid(360)) as u16;
        state.set_rotation_deg(target, l.canvas);
        return SemanticOutcome::Ok;
    }
    let trimmed = clean.strip_prefix('=').unwrap_or(clean).trim();
    let Ok(deg) = trimmed.parse::<i32>() else {
        return SemanticOutcome::Unsupported;
    };
    if deg % 90 != 0 {
        return SemanticOutcome::Unsupported;
    }
    let target = deg.rem_euclid(360) as u16;
    state.set_rotation_deg(target, l.canvas);
    SemanticOutcome::Ok
}

fn handle_pan_or_canvas_scroll(state: &mut AppState, l: &Layout, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "left") {
        state.pan_by(48, 0, l.canvas);
        state.refresh_status(l.canvas);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") {
        state.pan_by(-48, 0, l.canvas);
        state.refresh_status(l.canvas);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "up") {
        state.pan_by(0, 48, l.canvas);
        state.refresh_status(l.canvas);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") {
        state.pan_by(0, -48, l.canvas);
        state.refresh_status(l.canvas);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.pan_by(0, 120, l.canvas);
        state.refresh_status(l.canvas);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.pan_by(0, -120, l.canvas);
        state.refresh_status(l.canvas);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "reset") || verb_eq(s, "center") || verb_eq(s, "home") {
        state.reset_pan();
        state.refresh_status(l.canvas);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "zoom_in") || verb_eq(s, "in") {
        state.zoom_in(l.canvas);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "zoom_out") || verb_eq(s, "out") {
        state.zoom_out(l.canvas);
        return SemanticOutcome::Ok;
    }

    let dx_arg = parse_kv_arg(s, "dx");
    let dy_arg = parse_kv_arg(s, "dy");
    if dx_arg.is_some() || dy_arg.is_some() {
        let dx = match dx_arg {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        let dy = match dy_arg {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        state.pan_by(dx, dy, l.canvas);
        state.refresh_status(l.canvas);
        return SemanticOutcome::Ok;
    }

    if let Some(next_y) = parse_adjust_delta(s, state.pan_y, 48, -1000, 1000) {
        let dy = next_y - state.pan_y;
        state.pan_by(0, dy, l.canvas);
        state.refresh_status(l.canvas);
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

fn handle_filmstrip_scroll(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_scroll = state.gallery.len().saturating_sub(FILMSTRIP_VISIBLE);
    if verb_eq(s, "left") || verb_eq(s, "up") || verb_eq(s, "prev") {
        state.scroll_strip(-1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") || verb_eq(s, "down") || verb_eq(s, "next") {
        state.scroll_strip(1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.scroll_strip(-(FILMSTRIP_VISIBLE as i32));
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.scroll_strip(FILMSTRIP_VISIBLE as i32);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "start") || verb_eq(s, "top") || verb_eq(s, "home") {
        state.strip_scroll = 0;
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "end") || verb_eq(s, "bottom") {
        state.strip_scroll = max_scroll;
        return SemanticOutcome::Ok;
    }
    if let Some(next) = parse_adjust_delta(s, state.strip_scroll as i32, 1, 0, max_scroll as i32) {
        state.strip_scroll = next.max(0) as usize;
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

/// Execute a Semantic Control v3 command string against PicView state.
pub fn execute_command(
    state: &mut AppState,
    l: &Layout,
    raw: &str,
) -> (SemanticOutcome, SemanticEffect) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "gallery.next") || verb_eq(verb, "next") {
        state.next_image(l.canvas);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }
    if verb_eq(verb, "gallery.prev") || verb_eq(verb, "prev") {
        state.prev_image(l.canvas);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }
    if verb_eq(verb, "gallery.select") || verb_eq(verb, "select") {
        let q = parse_kv_arg(args, "idx")
            .or_else(|| parse_kv_arg(args, "name"))
            .unwrap_or(args.trim());
        return if state.select_by_query(q, l.canvas) {
            (SemanticOutcome::Ok, SemanticEffect::None)
        } else {
            (SemanticOutcome::Unsupported, SemanticEffect::None)
        };
    }
    if verb_eq(verb, "gallery.scroll") {
        return (handle_filmstrip_scroll(state, args), SemanticEffect::None);
    }
    if verb_eq(verb, "gallery.list") {
        let cur = state
            .active_item()
            .map(|i| i.name.as_str())
            .unwrap_or("none");
        state.status = format!(
            "Gallery: {} image(s), active {}/{}: {}",
            state.gallery.len(),
            if state.gallery.is_empty() {
                0
            } else {
                state.selected + 1
            },
            state.gallery.len(),
            cur
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }
    if verb_eq(verb, "scan") {
        return (SemanticOutcome::Ok, SemanticEffect::ScanHome);
    }
    if verb_eq(verb, "zoom") {
        return (handle_zoom_arg(state, l, args), SemanticEffect::None);
    }
    if verb_eq(verb, "pan") {
        return (
            handle_pan_or_canvas_scroll(state, l, args),
            SemanticEffect::None,
        );
    }
    if verb_eq(verb, "rotate") {
        return (handle_rotate_arg(state, l, args), SemanticEffect::None);
    }
    if verb_eq(verb, "flip") {
        let a = args.trim();
        if verb_eq(a, "h") || verb_eq(a, "horizontal") {
            state.toggle_flip_h(l.canvas);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(a, "v") || verb_eq(a, "vertical") {
            state.toggle_flip_v(l.canvas);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(a, "reset") || verb_eq(a, "none") {
            state.reset_flips(l.canvas);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }
    if verb_eq(verb, "filter") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            state.toggle_filter(l.canvas);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(a, "nearest") {
            state.set_filter(ScaleFilter::Nearest, l.canvas);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(a, "bilinear") {
            state.set_filter(ScaleFilter::Bilinear, l.canvas);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }
    if verb_eq(verb, "hud") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            state.toggle_hud(l.canvas);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            state.set_hud(true, l.canvas);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            state.set_hud(false, l.canvas);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }
    if verb_eq(verb, "exif") {
        state.status = state.exif_info_summary(l.canvas);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }
    if verb_eq(verb, "slideshow") {
        let (mode_tok, _) = parse_command_line(args);
        let interval = match parse_kv_arg(args, "ms") {
            Some(v) => match v.parse::<u32>() {
                Ok(n) => Some(n),
                Err(_) => return (SemanticOutcome::Unsupported, SemanticEffect::None),
            },
            None => None,
        };
        if mode_tok.is_empty() || verb_eq(mode_tok, "toggle") {
            let next_active = !state.slideshow_active;
            state.set_slideshow(next_active, interval, l.canvas);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(mode_tok, "on") || verb_eq(mode_tok, "start") {
            state.set_slideshow(true, interval, l.canvas);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(mode_tok, "off") || verb_eq(mode_tok, "stop") {
            state.set_slideshow(false, interval, l.canvas);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(mode_tok, "next") || verb_eq(mode_tok, "step") {
            state.next_image(l.canvas);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if mode_tok.contains('=') && interval.is_some() {
            state.set_slideshow(state.slideshow_active, interval, l.canvas);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }
    if verb_eq(verb, "reset") {
        state.reset_view(l.canvas);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }
    if verb_eq(verb, "help") {
        state.status = String::from(
            "Cmds: gallery.* scan zoom pan rotate flip filter hud exif slideshow reset schema status",
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }
    if verb_eq(verb, "schema") {
        let js = schema_json(state, l);
        state.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }
    if verb_eq(verb, "status") {
        state.refresh_status(l.canvas);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    (SemanticOutcome::Unsupported, SemanticEffect::None)
}

/// Handle a direct `OP_SEMANTIC_ACT` action (all 8 `SemanticAction` variants)
/// and return `(SemanticOutcome, SemanticEffect)`.
pub fn handle_semantic_act_with_effect(
    state: &mut AppState,
    l: &Layout,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    // Root App Controller (NID_APP_CTL = 1)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, l, cmd)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    match node_id {
        NID_PREV => match action {
            SemanticAction::Invoke => {
                state.prev_image(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_NEXT => match action {
            SemanticAction::Invoke => {
                state.next_image(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_ZOOM_OUT => match action {
            SemanticAction::Invoke => {
                state.zoom_out(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Adjust(arg) => (handle_zoom_arg(state, l, arg), SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_ZOOM_FIT => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.zoom_fit(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_ZOOM_100 => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.zoom_100(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                (handle_zoom_arg(state, l, arg), SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_ZOOM_IN => match action {
            SemanticAction::Invoke => {
                state.zoom_in(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Adjust(arg) => (handle_zoom_arg(state, l, arg), SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_ROTATE_CCW => match action {
            SemanticAction::Invoke => {
                state.rotate_ccw(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Adjust(arg) => {
                (handle_rotate_arg(state, l, arg), SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_ROTATE_CW => match action {
            SemanticAction::Invoke => {
                state.rotate_cw(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                (handle_rotate_arg(state, l, arg), SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_FLIP_H => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_flip_h(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_FLIP_V => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_flip_v(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_FILTER_MODE => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_filter(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_INFO_HUD => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_hud(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_SCAN_HOME => match action {
            SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticEffect::ScanHome),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_CANVAS => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, l, cmd)
            }
            SemanticAction::Scroll(arg) => (
                handle_pan_or_canvas_scroll(state, l, arg),
                SemanticEffect::None,
            ),
            SemanticAction::Adjust(arg) => (handle_zoom_arg(state, l, arg), SemanticEffect::None),
            SemanticAction::Focus => {
                state.focus = FocusArea::Canvas;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Invoke => {
                state.focus = FocusArea::Canvas;
                state.reset_pan();
                state.refresh_status(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_STRIP_PREV => match action {
            SemanticAction::Invoke => {
                state.scroll_strip(-1);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Scroll(arg) => (handle_filmstrip_scroll(state, arg), SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_STRIP_NEXT => match action {
            SemanticAction::Invoke => {
                state.scroll_strip(1);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Scroll(arg) => (handle_filmstrip_scroll(state, arg), SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_HUD_PANEL => {
            if state.show_hud {
                (SemanticOutcome::Unsupported, SemanticEffect::None)
            } else {
                (SemanticOutcome::NotFound, SemanticEffect::None)
            }
        }
        NID_FILMSTRIP_LIST => match action {
            SemanticAction::Focus => {
                state.focus = FocusArea::Filmstrip;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Scroll(arg) => (handle_filmstrip_scroll(state, arg), SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_STATUS => (SemanticOutcome::Unsupported, SemanticEffect::None),
        id if (NID_GALLERY_ITEM_BASE..NID_GALLERY_ITEM_BASE + FILMSTRIP_VISIBLE as u32)
            .contains(&id) =>
        {
            if let SemanticAction::Scroll(arg) = action {
                return (handle_filmstrip_scroll(state, arg), SemanticEffect::None);
            }
            let slot = (id - NID_GALLERY_ITEM_BASE) as usize;
            let idx = state.strip_scroll + slot;
            if idx >= state.gallery.len() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke => {
                    state.focus = FocusArea::Filmstrip;
                    state.select_index(idx, l.canvas);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::Focus => {
                    state.focus = FocusArea::Filmstrip;
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        _ => (SemanticOutcome::NotFound, SemanticEffect::None),
    }
}

/// Pure host-testable semantic action dispatcher without filesystem side effects.
#[cfg_attr(target_os = "none", allow(dead_code))]
pub fn handle_semantic_act(
    state: &mut AppState,
    l: &Layout,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    handle_semantic_act_with_effect(state, l, node_id, action).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SemanticLogger,
        SCHEMA_JSON_MAX, ST_CHECKED, ST_SECRET,
    };
    use crate::engine::{layout, WIN_H, WIN_W};

    #[test]
    fn semantic_tree_is_valid_v3_within_window_and_has_no_secrets() {
        let l = layout();
        let st = AppState::new();
        let tree = build_semantic_tree(&st, &l);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(tree.len(), 23);

        let ctl = tree.find(NID_APP_CTL).expect("app_control");
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "PicView Control");
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        assert_ne!(ctl.states & CAP_SET_VALUE, 0);

        let zoom = tree.find(NID_ZOOM_100).expect("zoom slider");
        assert_eq!(zoom.role, Role::Slider);
        assert_ne!(zoom.states & CAP_ADJUST, 0);

        let canvas = tree.find(NID_CANVAS).expect("canvas");
        assert_eq!(canvas.role, Role::Canvas);
        assert_ne!(canvas.states & CAP_COMMAND, 0);
        assert_ne!(canvas.states & CAP_SCROLL, 0);
        assert!(canvas.value.contains("480x320"));
        assert!(canvas.value.contains("GEN"));
        assert!(canvas.value.contains("Fit"));

        let strip = tree.find(NID_FILMSTRIP_LIST).expect("filmstrip scrollarea");
        assert_eq!(strip.role, Role::ScrollArea);
        assert_ne!(strip.states & CAP_SCROLL, 0);
        assert_eq!(
            tree.find(NID_GALLERY_ITEM_BASE).unwrap().parent_id,
            NID_FILMSTRIP_LIST
        );

        let hud_chk = tree.find(NID_INFO_HUD).expect("info hud checkbox");
        assert_eq!(hud_chk.role, Role::Checkbox);
        assert_ne!(hud_chk.states & ST_CHECKED, 0);
        assert!(tree.find(NID_HUD_PANEL).is_some());

        let status = tree.find(NID_STATUS).expect("status bar");
        assert!(status.value.contains("FreeModOS Sunset Landscape"));

        for n in tree.nodes() {
            assert_eq!(n.states & ST_SECRET, 0);
        }
    }

    #[test]
    fn semantic_act_invoke_select_toggle_focus_adjust_and_scroll_transitions() {
        let l = layout();
        let mut st = AppState::new();

        // Select gallery item 2 directly
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_GALLERY_ITEM_BASE + 2, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected, 2);
        assert_eq!(st.focus, FocusArea::Filmstrip);

        // Focus canvas directly
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_CANVAS, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(st.focus, FocusArea::Canvas);

        // Zoom 100% -> Adjust +25 -> SetValue =150% -> Fit
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_ZOOM_100, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.zoom_mode, ZoomMode::Manual(100));
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_ZOOM_100, SemanticAction::Adjust("+25")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.zoom_mode, ZoomMode::Manual(125));
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_ZOOM_100, SemanticAction::SetValue("=150%")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.zoom_mode, ZoomMode::Manual(150));
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_ZOOM_FIT, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.zoom_mode, ZoomMode::Fit);

        // Scroll on canvas pans and resets
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_CANVAS, SemanticAction::Scroll("dx=30 dy=-20")),
            SemanticOutcome::Ok
        );
        assert_eq!((st.pan_x, st.pan_y), (30, -20));
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_CANVAS, SemanticAction::Scroll("reset")),
            SemanticOutcome::Ok
        );
        assert_eq!((st.pan_x, st.pan_y), (0, 0));

        // Adjust on canvas zooms
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_CANVAS, SemanticAction::Adjust("200")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.zoom_mode, ZoomMode::Manual(200));

        // Rotate CW & Adjust rotate & Flip H/V & Filter toggle
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_ROTATE_CW, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.rotation_deg, 90);
        assert_eq!((st.view_image.width, st.view_image.height), (320, 480));
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_ROTATE_CW, SemanticAction::Adjust("180")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.rotation_deg, 180);
        assert_eq!((st.view_image.width, st.view_image.height), (480, 320));
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_ROTATE_CW, SemanticAction::Adjust("-90")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.rotation_deg, 90);
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_FLIP_H, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(st.flip_h);
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_FLIP_V, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(st.flip_v);
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_FILTER_MODE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(st.filter, ScaleFilter::Nearest);

        // Verify updated semantic tree remains valid v3 and reflects new state
        let tree = build_semantic_tree(&st, &l);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(tree.len(), 23);
        let canvas = tree.find(NID_CANVAS).unwrap();
        assert!(canvas.value.contains("320x480"));
        assert!(canvas.value.contains("Nearest"));
        assert!(canvas.value.contains("R90"));
    }

    #[test]
    fn v3_commands_on_app_ctl_and_set_value_fallback() {
        let l = layout();
        let mut st = AppState::new();

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_APP_CTL, SemanticAction::SetValue("gallery.next")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected, 1);

        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_APP_CTL, SemanticAction::Command("gallery.prev")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected, 0);

        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_APP_CTL, SemanticAction::Command("gallery.select 2")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected, 2);

        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_APP_CTL, SemanticAction::Command("gallery.list")),
            SemanticOutcome::Ok
        );
        assert!(st.status.contains("Gallery: 3 image(s)"));

        // Zoom, pan, rotate, flip, filter, hud, exif, slideshow, reset
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_APP_CTL, SemanticAction::Command("zoom 200")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.zoom_mode, ZoomMode::Manual(200));

        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_APP_CTL, SemanticAction::Command("pan dx=24 dy=-12")),
            SemanticOutcome::Ok
        );
        assert_eq!((st.pan_x, st.pan_y), (24, -12));

        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_APP_CTL, SemanticAction::Command("rotate 270")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.rotation_deg, 270);

        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_APP_CTL, SemanticAction::Command("flip h")),
            SemanticOutcome::Ok
        );
        assert!(st.flip_h);
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_APP_CTL, SemanticAction::Command("flip v")),
            SemanticOutcome::Ok
        );
        assert!(st.flip_v);
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_APP_CTL, SemanticAction::Command("flip reset")),
            SemanticOutcome::Ok
        );
        assert!(!st.flip_h && !st.flip_v);

        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_APP_CTL, SemanticAction::Command("filter nearest")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.filter, ScaleFilter::Nearest);

        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_APP_CTL, SemanticAction::Command("hud off")),
            SemanticOutcome::Ok
        );
        assert!(!st.show_hud);
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_APP_CTL, SemanticAction::Command("hud on")),
            SemanticOutcome::Ok
        );
        assert!(st.show_hud);

        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_APP_CTL, SemanticAction::Command("exif")),
            SemanticOutcome::Ok
        );
        assert!(st.status.contains("EXIF"));
        assert!(st.status.contains("RGB"));

        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_APP_CTL, SemanticAction::Command("slideshow on ms=2000")),
            SemanticOutcome::Ok
        );
        assert!(st.slideshow_active);
        assert_eq!(st.slideshow_interval_ms, 2000);
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_APP_CTL, SemanticAction::Command("slideshow next")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected, 0);
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_APP_CTL, SemanticAction::Command("slideshow off")),
            SemanticOutcome::Ok
        );
        assert!(!st.slideshow_active);

        let (out_scan, eff_scan) = handle_semantic_act_with_effect(
            &mut st,
            &l,
            NID_APP_CTL,
            SemanticAction::Command("scan"),
        );
        assert_eq!((out_scan, eff_scan), (SemanticOutcome::Ok, SemanticEffect::ScanHome));

        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_APP_CTL, SemanticAction::Command("reset")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.zoom_mode, ZoomMode::Fit);
        assert_eq!(st.rotation_deg, 0);

        // help, schema, status
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(st.status.contains("slideshow"));
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(st.status.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );
        assert!(st.status.contains("FreeModOS Sunset Landscape"));

        // Canvas also executes commands
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_CANVAS, SemanticAction::Command("zoom 125")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.zoom_mode, ZoomMode::Manual(125));

        // Malformed commands return Unsupported cleanly
        for bad in [
            "",
            "bogus_cmd",
            "gallery.select 999",
            "zoom banana",
            "rotate 45",
            "flip diag",
            "filter cubic",
            "hud maybe",
            "slideshow bogus",
        ] {
            assert_eq!(
                handle_semantic_act(&mut st, &l, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        build_semantic_tree(&st, &l).assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn semantic_act_toggles_hud_visibility_and_handles_errors() {
        let l = layout();
        let mut st = AppState::new();
        assert!(st.show_hud);

        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_INFO_HUD, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!st.show_hud);
        let tree = build_semantic_tree(&st, &l);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(tree.len(), 22);
        assert!(tree.find(NID_HUD_PANEL).is_none());
        assert_eq!(tree.find(NID_INFO_HUD).unwrap().states & ST_CHECKED, 0);

        let (outcome, effect) =
            handle_semantic_act_with_effect(&mut st, &l, NID_SCAN_HOME, SemanticAction::Invoke);
        assert_eq!(outcome, SemanticOutcome::Ok);
        assert_eq!(effect, SemanticEffect::ScanHome);

        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_PREV, SemanticAction::SetValue("abc")),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_STATUS, SemanticAction::Invoke),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            handle_semantic_act(&mut st, &l, 9999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_GALLERY_ITEM_BASE + 5, SemanticAction::Select),
            SemanticOutcome::NotFound
        );
    }

    #[test]
    fn semantic_fingerprint_changes_on_state_mutation() {
        let l = layout();
        let mut st = AppState::new();
        let fp1 = build_semantic_tree(&st, &l).fingerprint();
        st.next_image(l.canvas);
        let fp2 = build_semantic_tree(&st, &l).fingerprint();
        assert_ne!(fp1, fp2);
        st.toggle_hud(l.canvas);
        let fp3 = build_semantic_tree(&st, &l).fingerprint();
        assert_ne!(fp2, fp3);
    }

    #[test]
    fn semantic_filmstrip_scroll_and_selection_with_overflow_gallery() {
        use crate::decode::{Image, ImageFormat};
        let l = layout();
        let mut st = AppState::new();
        for i in 0..5 {
            let img = Image::new_solid(16, 16, (i * 50) as u8, 120, 200, 255).unwrap();
            st.add_loaded_file(
                format!("icon_{}.png", i),
                format!("/home/apps/a{}/icon.png", i),
                ImageFormat::Png,
                128,
                img,
            );
        }
        assert_eq!(st.gallery.len(), 8);
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_FILMSTRIP_LIST, SemanticAction::Scroll("end")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.strip_scroll, 2);
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_FILMSTRIP_LIST, SemanticAction::Scroll("start")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.strip_scroll, 0);
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_STRIP_NEXT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.strip_scroll, 1);
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_GALLERY_ITEM_BASE + 5, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected, 6);
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_STRIP_PREV, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.strip_scroll, 0);
        let tree = build_semantic_tree(&st, &l);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(tree.len(), 26);
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let l = layout();
        let mut st = AppState::new();
        let tree = build_semantic_tree(&st, &l);
        let mut logger = core::mem::replace(&mut st.sem_log, SemanticLogger::new("picview"));

        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("zoom 150")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut st, &l, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.zoom_mode, ZoomMode::Manual(150));
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "PicView Control");

        assert_logger_bounded_and_redacted(&mut logger);
        st.sem_log = logger;
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let l = layout();
        let st = AppState::new();
        let json = schema_json(&st, &l);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"picview\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&AppState::new(), &layout())"
        );
    }
}
