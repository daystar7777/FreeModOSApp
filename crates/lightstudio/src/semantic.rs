//! OS-Native Semantic Control v3 tree builder, declarative command schema, and
//! `OP_SEMANTIC_ACT` dispatcher for LightStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).
//! Guarantees <= 96 semantic nodes, unique non-zero IDs (with reserved `NID_APP_CTL = 1`),
//! strictly in-bounds rectangles, `CAP_*` capability bits on every interactive node,
//! `Role::Canvas` develop viewport, `Role::Slider` controls for Basic/Curve/HSL,
//! `Role::ScrollArea` containers with parent links for Filmstrip & Files, and complete
//! zero-coordinate control over every develop, catalog, XMP, and export feature.

use alloc::format;
use alloc::string::String;

use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec,
    LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree, CAP_ADJUST,
    CAP_COMMAND, CAP_INVOKE, CAP_SCROLL, CAP_SELECT, CAP_SET_VALUE, CAP_TOGGLE, ST_CHECKED,
    ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use gui_core::Rect;
use studio_io::FsBackend;

use crate::catalog::{CatalogFilter, ColorLabel, Flag};
use crate::develop::{BasicSlider, CurvePoint, HslBand, Preset};
use crate::engine::{
    format_basic_value, now_ms, stars_ascii, AppState, InspectorTab, Layout, FILES_VISIBLE,
    FILMSTRIP_VISIBLE,
};
use crate::xmp::fmt_ev_hundredths;

// ============================================================================
// Stable Semantic Node IDs (NID_APP_CTL = 1 is reserved by app_semantic)
// ============================================================================

// Toolbar Row 1 (10..=21)
pub const NID_OPEN_HOME: u32 = 10;
pub const NID_SAVE_XMP: u32 = 11;
pub const NID_LOAD_XMP: u32 = 12;
pub const NID_EXP_PNG: u32 = 13;
pub const NID_EXP_BMP: u32 = 14;
pub const NID_EXP_PPM: u32 = 15;
pub const NID_EXP_PDF: u32 = 16;
pub const NID_UNDO: u32 = 17;
pub const NID_REDO: u32 = 18;
pub const NID_COPY_SET: u32 = 19;
pub const NID_PASTE_SET: u32 = 20;
pub const NID_SPLIT_TOGGLE: u32 = 21;

// Row 2: Filter, Stars, Flag, Color Label, Reset (30..=43)
pub const NID_FILTER_ALL: u32 = 30;
pub const NID_FILTER_PICKED: u32 = 31;
pub const NID_FILTER_RATED3: u32 = 32;
pub const NID_STAR_BASE: u32 = 33; // 33..=38 (0..=5 stars)
pub const NID_FLAG_PICK: u32 = 39;
pub const NID_FLAG_REJECT: u32 = 40;
pub const NID_FLAG_UNFLAG: u32 = 41;
pub const NID_COLOR_LABEL: u32 = 42;
pub const NID_RESET_DEV: u32 = 43;

// Left Presets Rail (50..=55)
pub const NID_PRESET_BASE: u32 = 50; // 50..=55 (6 creative presets)

// Center Viewport Canvas, Histogram Child, EXIF Card (60..=62)
pub const NID_VIEWPORT: u32 = 60;
pub const NID_HISTOGRAM: u32 = 61;
pub const NID_EXIF_CARD: u32 = 62;

// Right Inspector Tabs (70..=72)
pub const NID_TAB_BASIC: u32 = 70;
pub const NID_TAB_CURVE_HSL: u32 = 71;
pub const NID_TAB_FILES: u32 = 72;

// Basic Tab Step Buttons (80..=103) & Sliders (170..=181)
pub const NID_BASIC_DEC_BASE: u32 = 80; // 80..=91 (12 sliders -)
pub const NID_BASIC_INC_BASE: u32 = 92; // 92..=103 (12 sliders +)
pub const NID_BASIC_SLIDER_BASE: u32 = 170; // 170..=181 (12 Role::Slider controls)

// Curve & HSL Tab Controls (110..=126) & Sliders (182..=186)
pub const NID_CURVE_DEC_BASE: u32 = 110; // 110..=112
pub const NID_CURVE_INC_BASE: u32 = 113; // 113..=115
pub const NID_HSL_BAND_BASE: u32 = 116; // 116..=121 (6 bands)
pub const NID_HSL_HUE_DEC: u32 = 122;
pub const NID_HSL_HUE_INC: u32 = 123;
pub const NID_HSL_SAT_DEC: u32 = 124;
pub const NID_HSL_SAT_INC: u32 = 125;
pub const NID_RESET_CURVE_HSL: u32 = 126;
pub const NID_CURVE_SLIDER_BASE: u32 = 182; // 182..=184 (3 Curve Role::Slider controls)
pub const NID_HSL_HUE_SLIDER: u32 = 185;
pub const NID_HSL_SAT_SLIDER: u32 = 186;

// Files & XMP Tab Controls (129..=138)
pub const NID_FILES_SCROLL: u32 = 129;
pub const NID_SCAN_HOME: u32 = 130;
pub const NID_SAVE_ALL_XMP: u32 = 131;
pub const NID_FILE_ITEM_BASE: u32 = 132; // 132..=138 (7 files, parent = NID_FILES_SCROLL)

// Bottom Filmstrip (149..=157)
pub const NID_FILMSTRIP_SCROLL: u32 = 149;
pub const NID_FILM_PREV: u32 = 150;
pub const NID_FILM_SLOT_BASE: u32 = 151; // 151..=156 (6 visible thumbnails, parent = NID_FILMSTRIP_SCROLL)
pub const NID_FILM_NEXT: u32 = 157;

// Status Bar (160)
pub const NID_STATUS: u32 = 160;

/// Complete declarative Semantic Control v3 command surface exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tab",
        args: "<basic|curve|files>",
        summary: "Switch right develop inspector tab",
    },
    CommandSpec {
        verb: "slider",
        args: "<name> <+N|-N|=N|N|inc|dec|min|max>",
        summary: "Adjust any Basic develop slider",
    },
    CommandSpec {
        verb: "curve",
        args: "<shadows|midtones|highlights> <+N|-N|=N|inc|dec>",
        summary: "Adjust 3-point tone curve zone",
    },
    CommandSpec {
        verb: "hsl",
        args: "<red|yellow|green|cyan|blue|magenta> [hue=<D>] [sat=<D>]",
        summary: "Select HSL band and adjust hue/saturation",
    },
    CommandSpec {
        verb: "hsl.reset",
        args: "",
        summary: "Reset tone curve and 6-channel HSL",
    },
    CommandSpec {
        verb: "preset",
        args: "<natural|vivid|cinematic|golden|bw|film|reset>",
        summary: "Apply creative develop preset or Reset",
    },
    CommandSpec {
        verb: "split",
        args: "<on|off|toggle|5..95|+N|-N>",
        summary: "Control Before/After split compare",
    },
    CommandSpec {
        verb: "photo",
        args: "<idx|next|prev>",
        summary: "Select catalog photo or step filmstrip",
    },
    CommandSpec {
        verb: "filter",
        args: "<all|picked|rated3>",
        summary: "Filter catalog filmstrip view",
    },
    CommandSpec {
        verb: "rate",
        args: "<0..5>",
        summary: "Set star rating on active photo",
    },
    CommandSpec {
        verb: "flag",
        args: "<pick|reject|unflag>",
        summary: "Set Pick/Reject/Unflagged status",
    },
    CommandSpec {
        verb: "label",
        args: "<none|red|yellow|green|blue|purple|next>",
        summary: "Set or cycle photo color label",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last develop edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone develop edit",
    },
    CommandSpec {
        verb: "copy",
        args: "",
        summary: "Copy active develop settings",
    },
    CommandSpec {
        verb: "paste",
        args: "",
        summary: "Paste copied develop settings",
    },
    CommandSpec {
        verb: "reset",
        args: "",
        summary: "Reset active photo develop settings",
    },
    CommandSpec {
        verb: "histogram",
        args: "",
        summary: "Report RGB/Luma histogram & clipping",
    },
    CommandSpec {
        verb: "xmp.save",
        args: "[all]",
        summary: "Save XMP sidecar for active photo or all",
    },
    CommandSpec {
        verb: "xmp.load",
        args: "[path]",
        summary: "Load XMP sidecar for active photo or path",
    },
    CommandSpec {
        verb: "export",
        args: "<png|bmp|ppm|pdf>",
        summary: "Export developed image or PDF sheet",
    },
    CommandSpec {
        verb: "scan",
        args: "[import]",
        summary: "Scan /home media or scan & import",
    },
    CommandSpec {
        verb: "open",
        args: "<slot|path>",
        summary: "Open listed /home media or XMP path",
    },
    CommandSpec {
        verb: "scroll",
        args: "<filmstrip|files> <up|down|top|bottom|+N|-N>",
        summary: "Scroll filmstrip or /home files list",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available LightStudio commands",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh photo, develop & histogram status",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for LightStudio Pro.
pub fn schema_json(state: &AppState, l: &Layout) -> String {
    let tree = build_semantic_tree(state, l);
    format_schema_json("lightstudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge entries recorded into a temporary `SemanticLogger` back into `dst`
/// (bridges `dispatch_semantic_act_logged` with `AppState.sem_log`).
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

/// Build the complete, deterministic OS-native Semantic Control v3 tree for LightStudio Pro.
pub fn build_semantic_tree(state: &AppState, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let active = state.active();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`, `Role::Command`)
    let ctl_summary = format!(
        "{} ({}/{}) | {} {} | EV {} {}K | {}",
        active.title,
        state.active_idx + 1,
        state.photos.len(),
        stars_ascii(active.rating),
        active.flag.badge(),
        fmt_ev_hundredths(active.settings.exposure),
        active.settings.kelvin(),
        active.preset_label
    );
    tree.app_control(l.app_control, "LightStudio Control", &ctl_summary);

    // 1. Row 1: Main Toolbar (12 controls)
    tree.button(NID_OPEN_HOME, l.btn_open_home, "Open /home", true, false);
    tree.button(NID_SAVE_XMP, l.btn_save_xmp, "Save XMP", true, false);
    tree.button(NID_LOAD_XMP, l.btn_load_xmp, "Load XMP", true, false);
    tree.button(NID_EXP_PNG, l.btn_exp_png, "Export PNG", true, false);
    tree.button(NID_EXP_BMP, l.btn_exp_bmp, "Export BMP", true, false);
    tree.button(NID_EXP_PPM, l.btn_exp_ppm, "Export PPM", true, false);
    tree.button(
        NID_EXP_PDF,
        l.btn_exp_pdf,
        "Export PDF Sheet",
        true,
        false,
    );
    tree.button(
        NID_UNDO,
        l.btn_undo,
        "Undo",
        !active.undo_stack.is_empty(),
        false,
    );
    tree.button(
        NID_REDO,
        l.btn_redo,
        "Redo",
        !active.redo_stack.is_empty(),
        false,
    );
    tree.button(NID_COPY_SET, l.btn_copy_set, "Copy Settings", true, false);
    tree.button(
        NID_PASTE_SET,
        l.btn_paste_set,
        "Paste Settings",
        state.clipboard_settings.is_some(),
        false,
    );
    {
        let mut st = ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_TOGGLE
            | CAP_ADJUST
            | CAP_SET_VALUE;
        if state.split_compare {
            st |= ST_CHECKED;
        }
        let split_val = if state.split_compare {
            format!("{}%", state.split_pct)
        } else {
            String::from("off")
        };
        tree.push(
            NID_SPLIT_TOGGLE,
            Role::Checkbox,
            st,
            l.btn_split,
            "Before/After Split",
            &split_val,
        );
    }

    // 2. Row 2: Filter, Star Ratings, Flags, Color Label, Reset (14 controls)
    tree.button(
        NID_FILTER_ALL,
        l.btn_filter_all,
        "Filter All",
        true,
        state.filter == CatalogFilter::All,
    );
    tree.button(
        NID_FILTER_PICKED,
        l.btn_filter_picked,
        "Filter Picked",
        true,
        state.filter == CatalogFilter::Picked,
    );
    tree.button(
        NID_FILTER_RATED3,
        l.btn_filter_rated,
        "Filter Rated >= 3",
        true,
        state.filter == CatalogFilter::Rated3Plus,
    );
    for star in 0..=5u8 {
        let lbl = if star == 0 {
            String::from("Rate 0 Stars")
        } else {
            format!("Rate {} Stars", star)
        };
        tree.button(
            NID_STAR_BASE + star as u32,
            l.btn_stars[star as usize],
            &lbl,
            true,
            active.rating == star,
        );
    }
    tree.button(
        NID_FLAG_PICK,
        l.btn_flag_pick,
        "Pick Photo",
        true,
        active.flag == Flag::Picked,
    );
    tree.button(
        NID_FLAG_REJECT,
        l.btn_flag_reject,
        "Reject Photo",
        true,
        active.flag == Flag::Rejected,
    );
    tree.button(
        NID_FLAG_UNFLAG,
        l.btn_flag_unflag,
        "Unflag Photo",
        true,
        active.flag == Flag::Unflagged,
    );
    tree.push(
        NID_COLOR_LABEL,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SET_VALUE,
        l.btn_color_label,
        "Color Label",
        active.color_label.label(),
    );
    tree.button(
        NID_RESET_DEV,
        l.btn_reset_dev,
        "Reset Develop",
        !active.settings.is_identity(),
        false,
    );

    // 3. Left Rail: 6 Curated Presets + EXIF Card
    for (i, &(preset, rect)) in l.preset_btns.iter().enumerate() {
        tree.button(
            NID_PRESET_BASE + i as u32,
            rect,
            &format!("Preset: {}", preset.label()),
            true,
            active.preset_label == preset.label(),
        );
    }
    let exif_val = format!(
        "{} | {} | {}",
        active.exif.camera, active.exif.lens, active.exif.exposure_line
    );
    tree.label_val(NID_EXIF_CARD, l.exif_card, "EXIF Metadata", &exif_val);

    // 4. Center Photo Develop Viewport (`Role::Canvas`) + Histogram Child
    {
        let split_txt = if state.split_compare {
            format!("Split {}%", state.split_pct)
        } else {
            String::from("Single")
        };
        let val = format!(
            "{} ({}x{}) | {} {} | EV {} {}K | {} | RGB {}/{}/{}",
            active.title,
            active.original.width,
            active.original.height,
            stars_ascii(active.rating),
            active.flag.badge(),
            fmt_ev_hundredths(active.settings.exposure),
            active.settings.kelvin(),
            split_txt,
            state.histogram.mean_r,
            state.histogram.mean_g,
            state.histogram.mean_b,
        );
        tree.push(
            NID_VIEWPORT,
            Role::Canvas,
            ST_VISIBLE
                | ST_ENABLED
                | ST_INTERACTIVE
                | ST_FOCUSED
                | CAP_COMMAND
                | CAP_SET_VALUE
                | CAP_SCROLL
                | CAP_ADJUST,
            l.viewport,
            "Develop Viewport",
            &val,
        );
        tree.push_child(
            NID_HISTOGRAM,
            NID_VIEWPORT,
            Role::Label,
            ST_VISIBLE,
            l.hist_pill,
            "RGB Histogram",
            &state.histogram_summary(),
        );
    }

    // 5. Right Inspector Tabs (3 tabs)
    tree.tab(
        NID_TAB_BASIC,
        l.tab_basic,
        "Basic Develop",
        state.inspector_tab == InspectorTab::Basic,
        false,
    );
    tree.tab(
        NID_TAB_CURVE_HSL,
        l.tab_curve_hsl,
        "Curve & HSL",
        state.inspector_tab == InspectorTab::CurveHsl,
        false,
    );
    tree.tab(
        NID_TAB_FILES,
        l.tab_files,
        "Files & XMP",
        state.inspector_tab == InspectorTab::FilesXmp,
        false,
    );

    // 6. Active Inspector Tab Controls
    match state.inspector_tab {
        InspectorTab::Basic => {
            for (i, &(slider, _row, bar, minus, plus)) in l.basic_rows.iter().enumerate() {
                let v = active.settings.get_basic(slider);
                let val_str = format_basic_value(slider, v);
                tree.slider(
                    NID_BASIC_SLIDER_BASE + i as u32,
                    bar,
                    slider.label(),
                    &val_str,
                    true,
                    false,
                );
                tree.push(
                    NID_BASIC_DEC_BASE + i as u32,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
                    minus,
                    &format!("{} -", slider.short_label()),
                    &val_str,
                );
                tree.push(
                    NID_BASIC_INC_BASE + i as u32,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
                    plus,
                    &format!("{} +", slider.short_label()),
                    &val_str,
                );
            }
        }
        InspectorTab::CurveHsl => {
            for (i, &(pt, row, minus, plus)) in l.curve_rows.iter().enumerate() {
                let v = active.settings.get_curve(pt);
                let val_str = format!("{:+}", v);
                let slider_rect = Rect::new(row.left, row.top, minus.left - 4, row.bottom);
                tree.slider(
                    NID_CURVE_SLIDER_BASE + i as u32,
                    slider_rect,
                    pt.label(),
                    &val_str,
                    true,
                    false,
                );
                tree.push(
                    NID_CURVE_DEC_BASE + i as u32,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
                    minus,
                    &format!("{} -", pt.short_label()),
                    &val_str,
                );
                tree.push(
                    NID_CURVE_INC_BASE + i as u32,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
                    plus,
                    &format!("{} +", pt.short_label()),
                    &val_str,
                );
            }
            for (i, &(band, rect)) in l.hsl_band_btns.iter().enumerate() {
                let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT;
                if state.active_hsl_band == band {
                    st |= ST_SELECTED;
                }
                tree.push(
                    NID_HSL_BAND_BASE + i as u32,
                    Role::Button,
                    st,
                    rect,
                    &format!("HSL {}", band.label()),
                    "",
                );
            }
            let bi = state.active_hsl_band.index();
            let hue_val = format!("{:+} deg", active.settings.hsl_hue[bi]);
            let sat_val = format!("{:+}", active.settings.hsl_sat[bi]);
            let hue_slider_rect = Rect::new(
                l.hsl_hue_row.0.left,
                l.hsl_hue_row.0.top,
                l.hsl_hue_row.1.left - 4,
                l.hsl_hue_row.0.bottom,
            );
            let sat_slider_rect = Rect::new(
                l.hsl_sat_row.0.left,
                l.hsl_sat_row.0.top,
                l.hsl_sat_row.1.left - 4,
                l.hsl_sat_row.0.bottom,
            );
            tree.slider(
                NID_HSL_HUE_SLIDER,
                hue_slider_rect,
                &format!("HSL {} Hue", state.active_hsl_band.label()),
                &hue_val,
                true,
                false,
            );
            tree.push(
                NID_HSL_HUE_DEC,
                Role::Button,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
                l.hsl_hue_row.1,
                "HSL Hue -",
                &hue_val,
            );
            tree.push(
                NID_HSL_HUE_INC,
                Role::Button,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
                l.hsl_hue_row.2,
                "HSL Hue +",
                &hue_val,
            );
            tree.slider(
                NID_HSL_SAT_SLIDER,
                sat_slider_rect,
                &format!("HSL {} Sat", state.active_hsl_band.label()),
                &sat_val,
                true,
                false,
            );
            tree.push(
                NID_HSL_SAT_DEC,
                Role::Button,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
                l.hsl_sat_row.1,
                "HSL Sat -",
                &sat_val,
            );
            tree.push(
                NID_HSL_SAT_INC,
                Role::Button,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
                l.hsl_sat_row.2,
                "HSL Sat +",
                &sat_val,
            );
            tree.button(
                NID_RESET_CURVE_HSL,
                l.btn_reset_curve_hsl,
                "Reset Curve & HSL",
                active.settings.has_curve() || active.settings.has_hsl(),
                false,
            );
        }
        InspectorTab::FilesXmp => {
            tree.button(
                NID_SCAN_HOME,
                l.btn_scan_home,
                "Scan & Import /home",
                true,
                false,
            );
            tree.button(
                NID_SAVE_ALL_XMP,
                l.btn_save_all_xmp,
                "Save All XMP",
                true,
                false,
            );
            let files_val = format!("{}/{}", state.file_scroll, state.home_files.len());
            tree.scrollarea(NID_FILES_SCROLL, l.file_list_rect, "Files List", &files_val);
            for slot in 0..FILES_VISIBLE {
                let idx = state.file_scroll + slot;
                let Some(entry) = state.home_files.get(idx) else {
                    break;
                };
                let val = format!("{} {} B", entry.badge, entry.size);
                tree.list_item_in(
                    NID_FILE_ITEM_BASE + slot as u32,
                    NID_FILES_SCROLL,
                    l.file_rows[slot],
                    &entry.name,
                    &val,
                    false,
                );
            }
        }
    }

    // 7. Bottom Filmstrip (`Role::ScrollArea` parent + Prev + up to 6 Photo Cards + Next)
    let filtered_len = state.filtered_indices().len();
    let film_val = format!("{}/{}", state.filmstrip_scroll, filtered_len);
    tree.scrollarea(
        NID_FILMSTRIP_SCROLL,
        l.filmstrip,
        "Catalog Filmstrip",
        &film_val,
    );
    tree.button(
        NID_FILM_PREV,
        l.btn_film_prev,
        "Previous Photo",
        filtered_len > 1,
        false,
    );
    for slot in 0..FILMSTRIP_VISIBLE {
        let Some(photo_idx) = state.filmstrip_photo_index(slot) else {
            break;
        };
        let p = &state.photos[photo_idx];
        let val = format!(
            "{} {} {} ({})",
            stars_ascii(p.rating),
            p.flag.badge(),
            p.color_label.label(),
            p.preset_label
        );
        tree.list_item_in(
            NID_FILM_SLOT_BASE + slot as u32,
            NID_FILMSTRIP_SCROLL,
            l.film_slots[slot],
            &p.title,
            &val,
            photo_idx == state.active_idx,
        );
    }
    tree.button(
        NID_FILM_NEXT,
        l.btn_film_next,
        "Next Photo",
        filtered_len > 1,
        false,
    );

    // 8. Status Bar
    tree.label_val(NID_STATUS, l.status_bar, "Status", &state.status);
    tree
}

fn parse_basic_slider(name: &str) -> Option<BasicSlider> {
    match name.trim().to_ascii_lowercase().as_str() {
        "temp" | "temperature" | "wb" => Some(BasicSlider::Temperature),
        "tint" => Some(BasicSlider::Tint),
        "exp" | "exposure" | "ev" => Some(BasicSlider::Exposure),
        "contrast" | "contr" => Some(BasicSlider::Contrast),
        "highlights" | "high" | "highl" => Some(BasicSlider::Highlights),
        "shadows" | "shad" | "shadw" => Some(BasicSlider::Shadows),
        "whites" | "white" => Some(BasicSlider::Whites),
        "blacks" | "black" => Some(BasicSlider::Blacks),
        "vibrance" | "vibr" => Some(BasicSlider::Vibrance),
        "saturation" | "sat" | "satur" => Some(BasicSlider::Saturation),
        "clarity" | "clar" => Some(BasicSlider::Clarity),
        "vignette" | "vign" => Some(BasicSlider::Vignette),
        _ => None,
    }
}

fn parse_curve_point(name: &str) -> Option<CurvePoint> {
    match name.trim().to_ascii_lowercase().as_str() {
        "shadows" | "shadow" | "shad" => Some(CurvePoint::Shadows),
        "midtones" | "midtone" | "mid" => Some(CurvePoint::Midtones),
        "highlights" | "highlight" | "high" => Some(CurvePoint::Highlights),
        _ => None,
    }
}

fn parse_hsl_band(name: &str) -> Option<HslBand> {
    match name.trim().to_ascii_lowercase().as_str() {
        "red" | "r" => Some(HslBand::Red),
        "yellow" | "yel" | "y" => Some(HslBand::Yellow),
        "green" | "grn" | "g" => Some(HslBand::Green),
        "cyan" | "cyn" | "c" => Some(HslBand::Cyan),
        "blue" | "blu" | "b" => Some(HslBand::Blue),
        "magenta" | "mag" | "m" => Some(HslBand::Magenta),
        _ => None,
    }
}

fn parse_preset(name: &str) -> Option<Preset> {
    match name.trim().to_ascii_lowercase().as_str() {
        "natural" | "0" => Some(Preset::Natural),
        "vivid" | "vivid_landscape" | "landscape" | "1" => Some(Preset::VividLandscape),
        "cinematic" | "cinematic_matte" | "matte" | "2" => Some(Preset::CinematicMatte),
        "golden" | "golden_hour" | "3" => Some(Preset::GoldenHour),
        "bw" | "mono" | "bw_high_contrast" | "4" => Some(Preset::BwHighContrast),
        "film" | "film_fade" | "fade" | "5" => Some(Preset::FilmFade),
        "reset" => Some(Preset::Reset),
        _ => None,
    }
}

fn parse_color_label(name: &str) -> Option<ColorLabel> {
    match name.trim().to_ascii_lowercase().as_str() {
        "none" | "clear" => Some(ColorLabel::None),
        "red" => Some(ColorLabel::Red),
        "yellow" => Some(ColorLabel::Yellow),
        "green" => Some(ColorLabel::Green),
        "blue" => Some(ColorLabel::Blue),
        "purple" => Some(ColorLabel::Purple),
        _ => None,
    }
}

fn apply_scroll_filmstrip(state: &mut AppState, arg: &str) -> bool {
    let s = arg.trim();
    if s.is_empty() {
        return false;
    }
    let max_s = state.filtered_indices().len().saturating_sub(FILMSTRIP_VISIBLE);
    if s.eq_ignore_ascii_case("up")
        || s.eq_ignore_ascii_case("left")
        || s.eq_ignore_ascii_case("prev")
    {
        state.step_filmstrip(-1);
        return true;
    }
    if s.eq_ignore_ascii_case("down")
        || s.eq_ignore_ascii_case("right")
        || s.eq_ignore_ascii_case("next")
    {
        state.step_filmstrip(1);
        return true;
    }
    if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("start") {
        state.filmstrip_scroll = 0;
        let filtered = state.filtered_indices();
        if let Some(&first) = filtered.first() {
            state.select_photo(first);
        }
        return true;
    }
    if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") {
        state.filmstrip_scroll = max_s;
        let filtered = state.filtered_indices();
        if let Some(&last) = filtered.last() {
            state.select_photo(last);
        }
        return true;
    }
    if let Some(next) = parse_adjust_delta(s, state.filmstrip_scroll as i32, 1, 0, max_s as i32) {
        state.filmstrip_scroll = next as usize;
        return true;
    }
    false
}

fn apply_scroll_files(state: &mut AppState, arg: &str) -> bool {
    let s = arg.trim();
    if s.is_empty() {
        return false;
    }
    let max_s = state.home_files.len().saturating_sub(FILES_VISIBLE);
    if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("prev") {
        state.scroll_files(-1);
        return true;
    }
    if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("next") {
        state.scroll_files(1);
        return true;
    }
    if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("start") {
        state.file_scroll = 0;
        return true;
    }
    if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") {
        state.file_scroll = max_s;
        return true;
    }
    if let Some(next) = parse_adjust_delta(s, state.file_scroll as i32, 1, 0, max_s as i32) {
        state.file_scroll = next as usize;
        return true;
    }
    false
}

fn apply_split_arg(state: &mut AppState, arg: &str) -> bool {
    let s = arg.trim();
    if s.eq_ignore_ascii_case("toggle") {
        state.toggle_split();
        return true;
    }
    if s.eq_ignore_ascii_case("on") {
        state.split_compare = true;
        state.status = format!("Before / After Split ON ({}%)", state.split_pct);
        return true;
    }
    if s.eq_ignore_ascii_case("off") {
        state.split_compare = false;
        state.status = String::from("Before / After Split OFF");
        return true;
    }
    if let Some(pct) = parse_adjust_delta(s, state.split_pct, 5, 5, 95) {
        state.set_split_pct(pct);
        state.status = format!("Before / After Split ON ({}%)", state.split_pct);
        return true;
    }
    false
}

/// Execute a declarative Semantic Control v3 command on `NID_APP_CTL`.
pub fn execute_app_command(
    state: &mut AppState,
    fs: &mut impl FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    let ok = if verb_eq(verb, "tab") {
        match args.trim().to_ascii_lowercase().as_str() {
            "basic" => {
                state.inspector_tab = InspectorTab::Basic;
                state.status = String::from("Inspector tab -> Basic Develop");
                true
            }
            "curve" | "hsl" | "curve_hsl" => {
                state.inspector_tab = InspectorTab::CurveHsl;
                state.status = String::from("Inspector tab -> Curve & HSL");
                true
            }
            "files" | "xmp" | "files_xmp" => {
                state.inspector_tab = InspectorTab::FilesXmp;
                state.scan_home_files(fs);
                state.status = String::from("Inspector tab -> Files & XMP");
                true
            }
            _ => false,
        }
    } else if verb_eq(verb, "slider") {
        let (name, delta_str) = parse_command_line(args);
        if let Some(slider) = parse_basic_slider(name) {
            let cur = state.active().settings.get_basic(slider) as i32;
            let (lo, hi) = slider.range();
            if let Some(next) =
                parse_adjust_delta(delta_str, cur, slider.step() as i32, lo as i32, hi as i32)
            {
                state.set_basic_exact(slider, next as i16);
                true
            } else {
                false
            }
        } else {
            false
        }
    } else if verb_eq(verb, "curve") {
        let (name, delta_str) = parse_command_line(args);
        if let Some(pt) = parse_curve_point(name) {
            let cur = state.active().settings.get_curve(pt) as i32;
            if let Some(next) = parse_adjust_delta(delta_str, cur, 5, -50, 50) {
                state.set_curve_exact(pt, next as i16);
                true
            } else {
                false
            }
        } else {
            false
        }
    } else if verb_eq(verb, "hsl") {
        let (band_tok, rest) = parse_command_line(args);
        let Some(band) = parse_hsl_band(band_tok) else {
            return SemanticOutcome::Unsupported;
        };
        state.active_hsl_band = band;
        let mut touched = false;
        if let Some(h_arg) = parse_kv_arg(rest, "hue") {
            let cur = state.active().settings.hsl_hue[band.index()] as i32;
            let Some(next) = parse_adjust_delta(h_arg, cur, 6, -60, 60) else {
                return SemanticOutcome::Unsupported;
            };
            state.set_hsl_hue_exact(next as i16);
            touched = true;
        }
        if let Some(s_arg) = parse_kv_arg(rest, "sat") {
            let cur = state.active().settings.hsl_sat[band.index()] as i32;
            let Some(next) = parse_adjust_delta(s_arg, cur, 10, -100, 100) else {
                return SemanticOutcome::Unsupported;
            };
            state.set_hsl_sat_exact(next as i16);
            touched = true;
        }
        if !touched {
            if !rest.is_empty() {
                return SemanticOutcome::Unsupported;
            }
            state.status = format!("HSL Channel: {}", band.label());
        }
        true
    } else if verb_eq(verb, "hsl.reset") {
        state.reset_curve_and_hsl();
        true
    } else if verb_eq(verb, "preset") {
        if let Some(p) = parse_preset(args) {
            state.apply_preset(p);
            true
        } else {
            false
        }
    } else if verb_eq(verb, "split") {
        apply_split_arg(state, args)
    } else if verb_eq(verb, "photo") {
        let tok = args.trim();
        if tok.eq_ignore_ascii_case("next") {
            state.step_filmstrip(1);
            true
        } else if tok.eq_ignore_ascii_case("prev") {
            state.step_filmstrip(-1);
            true
        } else if let Ok(idx) = tok.parse::<usize>() {
            if idx < state.photos.len() {
                state.select_photo(idx);
                true
            } else {
                false
            }
        } else {
            false
        }
    } else if verb_eq(verb, "filter") {
        match args.trim().to_ascii_lowercase().as_str() {
            "all" => {
                state.set_filter(CatalogFilter::All);
                true
            }
            "picked" | "pick" => {
                state.set_filter(CatalogFilter::Picked);
                true
            }
            "rated3" | "rated" | "3+" => {
                state.set_filter(CatalogFilter::Rated3Plus);
                true
            }
            _ => false,
        }
    } else if verb_eq(verb, "rate") {
        if let Ok(r) = args.trim().parse::<u8>() {
            if r <= 5 {
                state.set_rating(r);
                true
            } else {
                false
            }
        } else {
            false
        }
    } else if verb_eq(verb, "flag") {
        match args.trim().to_ascii_lowercase().as_str() {
            "pick" | "picked" => {
                state.set_flag(Flag::Picked);
                true
            }
            "reject" | "rejected" => {
                state.set_flag(Flag::Rejected);
                true
            }
            "unflag" | "unflagged" | "none" => {
                state.set_flag(Flag::Unflagged);
                true
            }
            _ => false,
        }
    } else if verb_eq(verb, "label") {
        let tok = args.trim();
        if tok.is_empty() || tok.eq_ignore_ascii_case("next") || tok.eq_ignore_ascii_case("cycle") {
            state.cycle_color_label();
            true
        } else if let Some(lbl) = parse_color_label(tok) {
            state.set_color_label(lbl);
            true
        } else {
            false
        }
    } else if verb_eq(verb, "undo") {
        state.undo();
        true
    } else if verb_eq(verb, "redo") {
        state.redo();
        true
    } else if verb_eq(verb, "copy") {
        state.copy_settings();
        true
    } else if verb_eq(verb, "paste") {
        state.paste_settings();
        true
    } else if verb_eq(verb, "reset") {
        state.apply_preset(Preset::Reset);
        true
    } else if verb_eq(verb, "histogram") {
        let h = state.histogram_summary();
        state.status = format!("Histogram: {}", h);
        true
    } else if verb_eq(verb, "xmp.save") {
        if args.trim().eq_ignore_ascii_case("all") {
            if let Err(e) = state.save_all_xmp(fs) {
                state.status = format!("Save all XMP failed: {}", e);
            }
        } else if let Err(e) = state.save_active_xmp(fs) {
            state.status = format!("Save XMP failed: {}", e);
        }
        true
    } else if verb_eq(verb, "xmp.load") {
        let path = args.trim();
        if path.is_empty() {
            if let Err(e) = state.load_active_xmp(fs) {
                state.status = format!("Load XMP failed: {}", e);
            }
        } else if let Err(e) = state.load_xmp_from_path(path, fs) {
            state.status = format!("Load XMP failed: {}", e);
        }
        true
    } else if verb_eq(verb, "export") {
        match args.trim().to_ascii_lowercase().as_str() {
            "png" => {
                if let Err(e) = state.export_png(fs) {
                    state.status = format!("Export PNG failed: {}", e);
                }
                true
            }
            "bmp" => {
                if let Err(e) = state.export_bmp(fs) {
                    state.status = format!("Export BMP failed: {}", e);
                }
                true
            }
            "ppm" => {
                if let Err(e) = state.export_ppm(fs) {
                    state.status = format!("Export PPM failed: {}", e);
                }
                true
            }
            "pdf" | "contact_sheet" => {
                if let Err(e) = state.export_contact_sheet_pdf(fs) {
                    state.status = format!("Export PDF failed: {}", e);
                }
                true
            }
            _ => false,
        }
    } else if verb_eq(verb, "scan") {
        if args.trim().eq_ignore_ascii_case("import") {
            state.scan_and_import_home(fs);
        } else {
            state.scan_home_files(fs);
            state.status = format!("Scanned /home: {} media/XMP files", state.home_files.len());
        }
        true
    } else if verb_eq(verb, "open") {
        let tok = args.trim();
        if tok.is_empty() {
            false
        } else if let Ok(slot) = tok.parse::<usize>() {
            if state.file_scroll + slot < state.home_files.len() {
                state.open_home_entry(slot, fs);
                true
            } else {
                false
            }
        } else if tok.ends_with(".xmp") || tok.ends_with(".XMP") {
            if let Err(e) = state.load_xmp_from_path(tok, fs) {
                state.status = format!("Load XMP failed: {}", e);
            }
            true
        } else {
            let fname = tok.rsplit('/').next().unwrap_or(tok);
            match state.import_image_path(tok, fname, fs) {
                Ok(idx) => {
                    state.select_photo(idx);
                    true
                }
                Err(e) => {
                    state.status = format!("Import failed: {}", e);
                    true
                }
            }
        }
    } else if verb_eq(verb, "scroll") {
        let (target, dir) = parse_command_line(args);
        if target.eq_ignore_ascii_case("filmstrip") || target.eq_ignore_ascii_case("film") {
            apply_scroll_filmstrip(state, dir)
        } else if target.eq_ignore_ascii_case("files") || target.eq_ignore_ascii_case("home") {
            apply_scroll_files(state, dir)
        } else {
            false
        }
    } else if verb_eq(verb, "help") {
        state.status = format!(
            "Commands ({}): tab, slider, curve, hsl, preset, split, photo, filter, rate, flag, label, undo, redo, copy, paste, reset, histogram, xmp.save, xmp.load, export, scan, open, scroll, status, schema",
            COMMANDS.len()
        );
        true
    } else if verb_eq(verb, "schema") {
        let l = crate::engine::layout();
        let js = schema_json(state, &l);
        state.status = format!(
            "Schema v3: lightstudio v{} | {} cmds | {} B JSON",
            env!("CARGO_PKG_VERSION"),
            COMMANDS.len(),
            js.len()
        );
        true
    } else if verb_eq(verb, "status") {
        let a = state.active();
        state.status = format!(
            "{} ({}/{}) | {} {} {} | EV {} {}K | {} | {}",
            a.title,
            state.active_idx + 1,
            state.photos.len(),
            stars_ascii(a.rating),
            a.flag.badge(),
            a.color_label.label(),
            fmt_ev_hundredths(a.settings.exposure),
            a.settings.kelvin(),
            a.preset_label,
            state.histogram_summary()
        );
        true
    } else {
        false
    };

    if ok {
        state
            .sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, verb, "lightstudio", args);
        SemanticOutcome::Ok
    } else {
        SemanticOutcome::Unsupported
    }
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` action directly against `AppState` and `FsBackend`.
/// Handles ALL 8 `SemanticAction` variants (`Invoke`, `SetValue`, `Toggle`, `Select`,
/// `Focus`, `Scroll`, `Adjust`, `Command`).
pub fn handle_semantic_act(
    state: &mut AppState,
    fs: &mut impl FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_app_command(state, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_OPEN_HOME => match action {
            SemanticAction::Invoke => {
                state.scan_and_import_home(fs);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE_XMP => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.save_active_xmp(fs) {
                    state.status = format!("Save XMP failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOAD_XMP => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.load_active_xmp(fs) {
                    state.status = format!("Load XMP failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_PNG => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_png(fs) {
                    state.status = format!("Export PNG failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_BMP => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_bmp(fs) {
                    state.status = format!("Export BMP failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_PPM => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_ppm(fs) {
                    state.status = format!("Export PPM failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_PDF => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_contact_sheet_pdf(fs) {
                    state.status = format!("Export PDF failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_UNDO => match action {
            SemanticAction::Invoke => {
                state.undo();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_REDO => match action {
            SemanticAction::Invoke => {
                state.redo();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_COPY_SET => match action {
            SemanticAction::Invoke => {
                state.copy_settings();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_PASTE_SET => match action {
            SemanticAction::Invoke => {
                state.paste_settings();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_SPLIT_TOGGLE => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_split();
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                if apply_split_arg(state, arg) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILTER_ALL => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_filter(CatalogFilter::All);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILTER_PICKED => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_filter(CatalogFilter::Picked);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILTER_RATED3 => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_filter(CatalogFilter::Rated3Plus);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_STAR_BASE..=NID_STAR_BASE + 5).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_rating((id - NID_STAR_BASE) as u8);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_FLAG_PICK => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_flag(Flag::Picked);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_FLAG_REJECT => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_flag(Flag::Rejected);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_FLAG_UNFLAG => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_flag(Flag::Unflagged);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_COLOR_LABEL => match action {
            SemanticAction::Invoke => {
                state.cycle_color_label();
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                if let Some(lbl) = parse_color_label(val) {
                    state.set_color_label(lbl);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_RESET_DEV => match action {
            SemanticAction::Invoke => {
                state.apply_preset(Preset::Reset);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_PRESET_BASE..NID_PRESET_BASE + 6).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_PRESET_BASE) as usize;
                state.apply_preset(Preset::CREATIVE[idx]);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_VIEWPORT => match action {
            SemanticAction::Focus | SemanticAction::Invoke => SemanticOutcome::Ok,
            SemanticAction::SetValue(cmd) => {
                if state.execute_viewport_command(cmd) {
                    SemanticOutcome::Ok
                } else {
                    execute_app_command(state, fs, cmd)
                }
            }
            SemanticAction::Command(cmd) => {
                let res = execute_app_command(state, fs, cmd);
                if res == SemanticOutcome::Ok {
                    SemanticOutcome::Ok
                } else if state.execute_viewport_command(cmd) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Scroll(arg) => {
                if apply_scroll_filmstrip(state, arg) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Adjust(arg) => {
                if apply_split_arg(state, arg) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TAB_BASIC => match action {
            SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                state.inspector_tab = InspectorTab::Basic;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TAB_CURVE_HSL => match action {
            SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                state.inspector_tab = InspectorTab::CurveHsl;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TAB_FILES => match action {
            SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                state.inspector_tab = InspectorTab::FilesXmp;
                state.scan_home_files(fs);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if state.inspector_tab == InspectorTab::Basic
            && (NID_BASIC_SLIDER_BASE..NID_BASIC_SLIDER_BASE + 12).contains(&id) =>
        {
            let slider = BasicSlider::ALL[(id - NID_BASIC_SLIDER_BASE) as usize];
            match action {
                SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                    let cur = state.active().settings.get_basic(slider) as i32;
                    let (lo, hi) = slider.range();
                    if let Some(next) = parse_adjust_delta(
                        arg,
                        cur,
                        slider.step() as i32,
                        lo as i32,
                        hi as i32,
                    ) {
                        state.set_basic_exact(slider, next as i16);
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if state.inspector_tab == InspectorTab::Basic
            && (NID_BASIC_DEC_BASE..NID_BASIC_DEC_BASE + 12).contains(&id) =>
        {
            match action {
                SemanticAction::Invoke => {
                    let slider = BasicSlider::ALL[(id - NID_BASIC_DEC_BASE) as usize];
                    state.step_basic(slider, -slider.step());
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if state.inspector_tab == InspectorTab::Basic
            && (NID_BASIC_INC_BASE..NID_BASIC_INC_BASE + 12).contains(&id) =>
        {
            match action {
                SemanticAction::Invoke => {
                    let slider = BasicSlider::ALL[(id - NID_BASIC_INC_BASE) as usize];
                    state.step_basic(slider, slider.step());
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if state.inspector_tab == InspectorTab::CurveHsl
            && (NID_CURVE_SLIDER_BASE..NID_CURVE_SLIDER_BASE + 3).contains(&id) =>
        {
            let pt = CurvePoint::ALL[(id - NID_CURVE_SLIDER_BASE) as usize];
            match action {
                SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                    let cur = state.active().settings.get_curve(pt) as i32;
                    if let Some(next) = parse_adjust_delta(arg, cur, 5, -50, 50) {
                        state.set_curve_exact(pt, next as i16);
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if state.inspector_tab == InspectorTab::CurveHsl
            && (NID_CURVE_DEC_BASE..NID_CURVE_DEC_BASE + 3).contains(&id) =>
        {
            match action {
                SemanticAction::Invoke => {
                    let pt = CurvePoint::ALL[(id - NID_CURVE_DEC_BASE) as usize];
                    state.step_curve(pt, -5);
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if state.inspector_tab == InspectorTab::CurveHsl
            && (NID_CURVE_INC_BASE..NID_CURVE_INC_BASE + 3).contains(&id) =>
        {
            match action {
                SemanticAction::Invoke => {
                    let pt = CurvePoint::ALL[(id - NID_CURVE_INC_BASE) as usize];
                    state.step_curve(pt, 5);
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if state.inspector_tab == InspectorTab::CurveHsl
            && (NID_HSL_BAND_BASE..NID_HSL_BAND_BASE + 6).contains(&id) =>
        {
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.active_hsl_band = HslBand::ALL[(id - NID_HSL_BAND_BASE) as usize];
                    state.status = format!("HSL Channel: {}", state.active_hsl_band.label());
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_HSL_HUE_SLIDER if state.inspector_tab == InspectorTab::CurveHsl => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let cur = state.active().settings.hsl_hue[state.active_hsl_band.index()] as i32;
                if let Some(next) = parse_adjust_delta(arg, cur, 6, -60, 60) {
                    state.set_hsl_hue_exact(next as i16);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_HSL_HUE_DEC if state.inspector_tab == InspectorTab::CurveHsl => match action {
            SemanticAction::Invoke => {
                state.step_hsl_hue(-6);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_HSL_HUE_INC if state.inspector_tab == InspectorTab::CurveHsl => match action {
            SemanticAction::Invoke => {
                state.step_hsl_hue(6);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_HSL_SAT_SLIDER if state.inspector_tab == InspectorTab::CurveHsl => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let cur = state.active().settings.hsl_sat[state.active_hsl_band.index()] as i32;
                if let Some(next) = parse_adjust_delta(arg, cur, 10, -100, 100) {
                    state.set_hsl_sat_exact(next as i16);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_HSL_SAT_DEC if state.inspector_tab == InspectorTab::CurveHsl => match action {
            SemanticAction::Invoke => {
                state.step_hsl_sat(-10);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_HSL_SAT_INC if state.inspector_tab == InspectorTab::CurveHsl => match action {
            SemanticAction::Invoke => {
                state.step_hsl_sat(10);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_RESET_CURVE_HSL if state.inspector_tab == InspectorTab::CurveHsl => match action {
            SemanticAction::Invoke => {
                state.reset_curve_and_hsl();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILES_SCROLL if state.inspector_tab == InspectorTab::FilesXmp => match action {
            SemanticAction::Scroll(arg) => {
                if apply_scroll_files(state, arg) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_SCAN_HOME if state.inspector_tab == InspectorTab::FilesXmp => match action {
            SemanticAction::Invoke => {
                state.scan_and_import_home(fs);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE_ALL_XMP if state.inspector_tab == InspectorTab::FilesXmp => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.save_all_xmp(fs) {
                    state.status = format!("Save all XMP failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if state.inspector_tab == InspectorTab::FilesXmp
            && (NID_FILE_ITEM_BASE..NID_FILE_ITEM_BASE + FILES_VISIBLE as u32).contains(&id) =>
        {
            let slot = (id - NID_FILE_ITEM_BASE) as usize;
            if state.file_scroll + slot >= state.home_files.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.open_home_entry(slot, fs);
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_FILMSTRIP_SCROLL => match action {
            SemanticAction::Scroll(arg) => {
                if apply_scroll_filmstrip(state, arg) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILM_PREV => match action {
            SemanticAction::Invoke => {
                state.step_filmstrip(-1);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILM_NEXT => match action {
            SemanticAction::Invoke => {
                state.step_filmstrip(1);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_FILM_SLOT_BASE..NID_FILM_SLOT_BASE + FILMSTRIP_VISIBLE as u32).contains(&id) => {
            let slot = (id - NID_FILM_SLOT_BASE) as usize;
            let Some(photo_idx) = state.filmstrip_photo_index(slot) else {
                return SemanticOutcome::NotFound;
            };
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    state.select_photo(photo_idx);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        _ => SemanticOutcome::NotFound,
    }
}
