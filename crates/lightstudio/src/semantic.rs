//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for LightStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).
//! Guarantees <= 96 semantic nodes (55–68 labeled interactive controls per tab), unique non-zero
//! IDs, strictly in-bounds rectangles, and complete headless/agentic control over catalog
//! selection, star ratings, Pick/Reject flags, Color Labels, Before/After split, all Develop
//! sliders (WB/Tone/Presence/Curve/HSL), Presets, Copy/Paste settings, Save/Load XMP, Export
//! PNG/BMP/PPM/PDF Contact Sheet, and `/home` import.

use alloc::format;
use alloc::string::String;

use app_semantic::{
    Role, SemanticAction, SemanticOutcome, SemanticTree, ST_ENABLED, ST_INTERACTIVE, ST_SELECTED,
    ST_VISIBLE,
};
use studio_io::FsBackend;

use crate::catalog::{CatalogFilter, Flag};
use crate::develop::{BasicSlider, CurvePoint, HslBand, Preset};
use crate::engine::{
    format_basic_value, stars_ascii, AppState, InspectorTab, Layout, FILES_VISIBLE,
    FILMSTRIP_VISIBLE,
};
use crate::xmp::fmt_ev_hundredths;

// ============================================================================
// Stable Semantic Node IDs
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

// Center Viewport Document (60)
pub const NID_VIEWPORT: u32 = 60;

// Right Inspector Tabs (70..=72)
pub const NID_TAB_BASIC: u32 = 70;
pub const NID_TAB_CURVE_HSL: u32 = 71;
pub const NID_TAB_FILES: u32 = 72;

// Basic Tab Sliders (80..=103)
pub const NID_BASIC_DEC_BASE: u32 = 80; // 80..=91 (12 sliders -)
pub const NID_BASIC_INC_BASE: u32 = 92; // 92..=103 (12 sliders +)

// Curve & HSL Tab Controls (110..=126)
pub const NID_CURVE_DEC_BASE: u32 = 110; // 110..=112
pub const NID_CURVE_INC_BASE: u32 = 113; // 113..=115
pub const NID_HSL_BAND_BASE: u32 = 116;  // 116..=121 (6 bands)
pub const NID_HSL_HUE_DEC: u32 = 122;
pub const NID_HSL_HUE_INC: u32 = 123;
pub const NID_HSL_SAT_DEC: u32 = 124;
pub const NID_HSL_SAT_INC: u32 = 125;
pub const NID_RESET_CURVE_HSL: u32 = 126;

// Files & XMP Tab Controls (130..=139)
pub const NID_SCAN_HOME: u32 = 130;
pub const NID_SAVE_ALL_XMP: u32 = 131;
pub const NID_FILE_ITEM_BASE: u32 = 132; // 132..=138 (7 files)

// Bottom Filmstrip (150..=157)
pub const NID_FILM_PREV: u32 = 150;
pub const NID_FILM_SLOT_BASE: u32 = 151; // 151..=156 (6 visible thumbnails)
pub const NID_FILM_NEXT: u32 = 157;

// Status Bar (160)
pub const NID_STATUS: u32 = 160;

/// Build the complete, deterministic OS-native `SemanticTree` for LightStudio Pro (<= 96 nodes).
pub fn build_semantic_tree(state: &AppState, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let active = state.active();

    // 1. Row 1: Main Toolbar (12 controls)
    tree.button(NID_OPEN_HOME, l.btn_open_home, "Open /home", true, false);
    tree.button(NID_SAVE_XMP, l.btn_save_xmp, "Save XMP", true, false);
    tree.button(NID_LOAD_XMP, l.btn_load_xmp, "Load XMP", true, false);
    tree.button(NID_EXP_PNG, l.btn_exp_png, "Export PNG", true, false);
    tree.button(NID_EXP_BMP, l.btn_exp_bmp, "Export BMP", true, false);
    tree.button(NID_EXP_PPM, l.btn_exp_ppm, "Export PPM", true, false);
    tree.button(NID_EXP_PDF, l.btn_exp_pdf, "Export PDF Contact Sheet", true, false);
    tree.button(NID_UNDO, l.btn_undo, "Undo", !active.undo_stack.is_empty(), false);
    tree.button(NID_REDO, l.btn_redo, "Redo", !active.redo_stack.is_empty(), false);
    tree.button(NID_COPY_SET, l.btn_copy_set, "Copy Settings", true, false);
    tree.button(NID_PASTE_SET, l.btn_paste_set, "Paste Settings", state.clipboard_settings.is_some(), false);
    tree.checkbox(NID_SPLIT_TOGGLE, l.btn_split, "Before/After Split", state.split_compare, true);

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
    tree.button(NID_FLAG_PICK, l.btn_flag_pick, "Pick Photo", true, active.flag == Flag::Picked);
    tree.button(NID_FLAG_REJECT, l.btn_flag_reject, "Reject Photo", true, active.flag == Flag::Rejected);
    tree.button(NID_FLAG_UNFLAG, l.btn_flag_unflag, "Unflag Photo", true, active.flag == Flag::Unflagged);
    tree.push(
        NID_COLOR_LABEL,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
        l.btn_color_label,
        "Color Label",
        active.color_label.label(),
    );
    tree.button(NID_RESET_DEV, l.btn_reset_dev, "Reset Develop", !active.settings.is_identity(), false);

    // 3. Left Rail: 6 Curated Presets
    for (i, &(preset, rect)) in l.preset_btns.iter().enumerate() {
        tree.button(
            NID_PRESET_BASE + i as u32,
            rect,
            &format!("Preset: {}", preset.label()),
            true,
            active.preset_label == preset.label(),
        );
    }

    // 4. Center Photo Develop Viewport Document
    {
        let split_txt = if state.split_compare {
            format!("Split {}%", state.split_pct)
        } else {
            String::from("Single")
        };
        let val = format!(
            "{} ({}x{}) | {} {} | EV {} WB {}K | {} | RGB {}/{}/{}",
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
        tree.document(NID_VIEWPORT, l.viewport, "Develop Viewport", &val, true);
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
            for (i, &(slider, _row, _bar, minus, plus)) in l.basic_rows.iter().enumerate() {
                let v = active.settings.get_basic(slider);
                let val_str = format_basic_value(slider, v);
                tree.push(
                    NID_BASIC_DEC_BASE + i as u32,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
                    minus,
                    &format!("{} -", slider.label()),
                    &val_str,
                );
                tree.push(
                    NID_BASIC_INC_BASE + i as u32,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
                    plus,
                    &format!("{} +", slider.label()),
                    &val_str,
                );
            }
        }
        InspectorTab::CurveHsl => {
            for (i, &(pt, _row, minus, plus)) in l.curve_rows.iter().enumerate() {
                let v = active.settings.get_curve(pt);
                let val_str = format!("{:+}", v);
                tree.push(
                    NID_CURVE_DEC_BASE + i as u32,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
                    minus,
                    &format!("{} -", pt.label()),
                    &val_str,
                );
                tree.push(
                    NID_CURVE_INC_BASE + i as u32,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
                    plus,
                    &format!("{} +", pt.label()),
                    &val_str,
                );
            }
            for (i, &(band, rect)) in l.hsl_band_btns.iter().enumerate() {
                tree.button(
                    NID_HSL_BAND_BASE + i as u32,
                    rect,
                    &format!("HSL {}", band.label()),
                    true,
                    state.active_hsl_band == band,
                );
            }
            let bi = state.active_hsl_band.index();
            let hue_val = format!("{:+} deg", active.settings.hsl_hue[bi]);
            let sat_val = format!("{:+}", active.settings.hsl_sat[bi]);
            tree.push(
                NID_HSL_HUE_DEC,
                Role::Button,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
                l.hsl_hue_row.1,
                "HSL Hue -",
                &hue_val,
            );
            tree.push(
                NID_HSL_HUE_INC,
                Role::Button,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
                l.hsl_hue_row.2,
                "HSL Hue +",
                &hue_val,
            );
            tree.push(
                NID_HSL_SAT_DEC,
                Role::Button,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
                l.hsl_sat_row.1,
                "HSL Saturation -",
                &sat_val,
            );
            tree.push(
                NID_HSL_SAT_INC,
                Role::Button,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
                l.hsl_sat_row.2,
                "HSL Saturation +",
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
            tree.button(NID_SCAN_HOME, l.btn_scan_home, "Scan & Import /home", true, false);
            tree.button(NID_SAVE_ALL_XMP, l.btn_save_all_xmp, "Save All XMP", true, false);
            for slot in 0..FILES_VISIBLE {
                let idx = state.file_scroll + slot;
                let Some(entry) = state.home_files.get(idx) else {
                    break;
                };
                let val = format!("{} {} B", entry.badge, entry.size);
                tree.list_item(
                    NID_FILE_ITEM_BASE + slot as u32,
                    l.file_rows[slot],
                    &entry.name,
                    &val,
                    false,
                );
            }
        }
    }

    // 7. Bottom Filmstrip (Prev + up to 6 Photo Cards + Next)
    let filtered_len = state.filtered_indices().len();
    tree.button(NID_FILM_PREV, l.btn_film_prev, "Previous Photo", filtered_len > 1, false);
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
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
        if photo_idx == state.active_idx {
            st |= ST_SELECTED;
        }
        tree.push(
            NID_FILM_SLOT_BASE + slot as u32,
            Role::ListItem,
            st,
            l.film_slots[slot],
            &p.title,
            &val,
        );
    }
    tree.button(NID_FILM_NEXT, l.btn_film_next, "Next Photo", filtered_len > 1, false);

    // 8. Status Bar
    tree.label_val(NID_STATUS, l.status_bar, "Status", &state.status);
    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` action directly against `AppState` and `FsBackend`.
pub fn handle_semantic_act(
    state: &mut AppState,
    fs: &mut impl FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_OPEN_HOME => match action {
            SemanticAction::Invoke => {
                state.scan_and_import_home(fs);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE_XMP => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.save_active_xmp(fs) {
                    state.status = format!("Save XMP failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOAD_XMP => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.load_active_xmp(fs) {
                    state.status = format!("Load XMP failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_PNG => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_png(fs) {
                    state.status = format!("Export PNG failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_BMP => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_bmp(fs) {
                    state.status = format!("Export BMP failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_PPM => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_ppm(fs) {
                    state.status = format!("Export PPM failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_PDF => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_contact_sheet_pdf(fs) {
                    state.status = format!("Export PDF failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_UNDO => match action {
            SemanticAction::Invoke => { state.undo(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REDO => match action {
            SemanticAction::Invoke => { state.redo(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_COPY_SET => match action {
            SemanticAction::Invoke => { state.copy_settings(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PASTE_SET => match action {
            SemanticAction::Invoke => { state.paste_settings(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SPLIT_TOGGLE => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_split();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILTER_ALL => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_filter(CatalogFilter::All);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILTER_PICKED => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_filter(CatalogFilter::Picked);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILTER_RATED3 => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_filter(CatalogFilter::Rated3Plus);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_STAR_BASE..=NID_STAR_BASE + 5).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_rating((id - NID_STAR_BASE) as u8);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FLAG_PICK => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_flag(Flag::Picked);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FLAG_REJECT => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_flag(Flag::Rejected);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FLAG_UNFLAG => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_flag(Flag::Unflagged);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_COLOR_LABEL => match action {
            SemanticAction::Invoke => {
                state.cycle_color_label();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_RESET_DEV => match action {
            SemanticAction::Invoke => {
                state.apply_preset(Preset::Reset);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_PRESET_BASE..NID_PRESET_BASE + 6).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_PRESET_BASE) as usize;
                state.apply_preset(Preset::CREATIVE[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_VIEWPORT => match action {
            SemanticAction::Focus | SemanticAction::Invoke => SemanticOutcome::Ok,
            SemanticAction::SetValue(cmd) => {
                if state.execute_viewport_command(cmd) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TAB_BASIC => match action {
            SemanticAction::Select | SemanticAction::Invoke => {
                state.inspector_tab = InspectorTab::Basic;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TAB_CURVE_HSL => match action {
            SemanticAction::Select | SemanticAction::Invoke => {
                state.inspector_tab = InspectorTab::CurveHsl;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TAB_FILES => match action {
            SemanticAction::Select | SemanticAction::Invoke => {
                state.inspector_tab = InspectorTab::FilesXmp;
                state.scan_home_files(fs);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if state.inspector_tab == InspectorTab::Basic
            && (NID_BASIC_DEC_BASE..NID_BASIC_DEC_BASE + 12).contains(&id) =>
        {
            match action {
                SemanticAction::Invoke => {
                    let slider = BasicSlider::ALL[(id - NID_BASIC_DEC_BASE) as usize];
                    state.step_basic(slider, -slider.step());
                    SemanticOutcome::Ok
                }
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
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_HSL_HUE_DEC if state.inspector_tab == InspectorTab::CurveHsl => match action {
            SemanticAction::Invoke => { state.step_hsl_hue(-6); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_HSL_HUE_INC if state.inspector_tab == InspectorTab::CurveHsl => match action {
            SemanticAction::Invoke => { state.step_hsl_hue(6); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_HSL_SAT_DEC if state.inspector_tab == InspectorTab::CurveHsl => match action {
            SemanticAction::Invoke => { state.step_hsl_sat(-10); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_HSL_SAT_INC if state.inspector_tab == InspectorTab::CurveHsl => match action {
            SemanticAction::Invoke => { state.step_hsl_sat(10); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_RESET_CURVE_HSL if state.inspector_tab == InspectorTab::CurveHsl => match action {
            SemanticAction::Invoke => { state.reset_curve_and_hsl(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SCAN_HOME if state.inspector_tab == InspectorTab::FilesXmp => match action {
            SemanticAction::Invoke => { state.scan_and_import_home(fs); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE_ALL_XMP if state.inspector_tab == InspectorTab::FilesXmp => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.save_all_xmp(fs) {
                    state.status = format!("Save all XMP failed: {}", e);
                }
                SemanticOutcome::Ok
            }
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
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_FILM_PREV => match action {
            SemanticAction::Invoke => { state.step_filmstrip(-1); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILM_NEXT => match action {
            SemanticAction::Invoke => { state.step_filmstrip(1); SemanticOutcome::Ok }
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
