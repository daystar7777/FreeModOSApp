//! ColorGrade OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` router.
//! Exposes 79 bounded semantic nodes (`<= 96`, 78 interactive controls) covering every
//! toolbar action, film preset, 5-point tone curve control, video scope mode, 3-way
//! color wheel + steppers, 7 primary sliders + steppers, path input, and cinema viewport.

use alloc::{format, string::String};
use app_semantic::{
    Role, SemanticAction, SemanticOutcome, SemanticTree, ST_ENABLED, ST_INTERACTIVE, ST_VISIBLE,
};
use studio_io::FsBackend;

use crate::engine::ColorGradeDoc;
use crate::layout::{self, IMAGE_FRAME_RECT, STATUS_RECT};
use crate::model::{
    FocusField, PresetId, PrimaryParam, ScopeMode, WheelId, CURVE_LABELS, CURVE_POINTS,
    PRESET_COUNT, PRIMARY_COUNT,
};

// Stable unique non-zero semantic node IDs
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
pub const NID_CURVE_PT_BASE: u32 = 40; // 40..=44 (5 curve points)
pub const NID_CURVE_DEC: u32 = 45;
pub const NID_CURVE_INC: u32 = 46;
pub const NID_CURVE_RESET: u32 = 47;
pub const NID_PATH_INPUT: u32 = 48;

pub const NID_SCOPE_BASE: u32 = 50; // 50..=53 (4 scope modes)

// 3-Way Color Wheels (stride 10 per wheel: Lift=60..67, Gamma=70..77, Gain=80..87)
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

// 7 Primary Controls (stride 4 per primary: 90..=116)
pub const NID_PRIMARY_BASE: u32 = 90;
pub const PRIMARY_STRIDE: u32 = 4;
pub const PRIM_OFF_DEC: u32 = 0;
pub const PRIM_OFF_SLIDER: u32 = 1;
pub const PRIM_OFF_INC: u32 = 2;

pub const NID_VIEWPORT: u32 = 120;
pub const NID_STATUS: u32 = 121;

pub const fn wheel_nid(wheel_idx: usize, offset: u32) -> u32 {
    NID_WHEEL_GROUP_BASE + (wheel_idx as u32) * WHEEL_STRIDE + offset
}

pub const fn primary_nid(prim_idx: usize, offset: u32) -> u32 {
    NID_PRIMARY_BASE + (prim_idx as u32) * PRIMARY_STRIDE + offset
}

/// Build the bounded (`79 <= 96` nodes, `78` interactive controls) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &ColorGradeDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top Toolbar (13 interactive controls)
    tree.button(NID_OPEN_IMG, layout::open_img_rect(), "Open Image (PNG/BMP/PPM/JPEG)", true, false);
    tree.button(NID_EXPORT_PNG, layout::export_png_rect(), "Export Graded PNG", true, false);
    tree.button(NID_EXPORT_CUBE, layout::export_cube_rect(), "Export 3D LUT (.cube)", true, false);
    tree.button(NID_IMPORT_CUBE, layout::import_cube_rect(), "Import 3D LUT (.cube)", true, false);
    tree.button(NID_SAVE_PROJ, layout::save_proj_rect(), "Save Project (.grade.json)", true, false);
    tree.button(NID_LOAD_PROJ, layout::load_proj_rect(), "Load Project (.grade.json)", true, false);
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.button(NID_RESET_ALL, layout::reset_rect(), "Reset Grade to Neutral", true, false);
    tree.checkbox(NID_WIPE_TOGGLE, layout::wipe_rect(), "Before/After Split Wipe (W)", doc.wipe_enabled, true);
    tree.checkbox(
        NID_LUT_TOGGLE,
        layout::lut_toggle_rect(),
        "Enable Imported 3D LUT",
        doc.lut_enabled,
        doc.active_lut.is_some(),
    );
    tree.checkbox(NID_BYPASS_TOGGLE, layout::bypass_rect(), "Bypass Grade (B)", doc.bypass, true);
    tree.button(NID_RELOAD_DEMO, layout::demo_rect(), "Reload Cinema Still Showcase", true, false);

    // 2. Left Panel: 6 Presets + 5 Curve Points + 3 Curve Actions + Path Input (15 interactive controls)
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

    for i in 0..CURVE_POINTS {
        let lbl = format!("Curve Point: {}", CURVE_LABELS[i]);
        let val = format!("{:+}", doc.grade.curve[i]);
        tree.list_item(
            NID_CURVE_PT_BASE + i as u32,
            layout::curve_pt_btn_rect(i),
            &lbl,
            &val,
            doc.selected_curve_pt == i,
        );
    }
    tree.button(NID_CURVE_DEC, layout::curve_dec_rect(), "Decrease Selected Curve Point", true, false);
    tree.button(NID_CURVE_INC, layout::curve_inc_rect(), "Increase Selected Curve Point", true, false);
    tree.button(NID_CURVE_RESET, layout::curve_reset_rect(), "Reset Tone Curve Flat", true, false);
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "File Path (Image / .cube / .grade.json)",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );

    // 3. Right Panel: 4 Live Video Scope Tabs (4 interactive controls)
    for (i, &mode) in ScopeMode::ALL.iter().enumerate() {
        let lbl = format!("Scope: {}", mode.full_name());
        tree.tab(
            NID_SCOPE_BASE + i as u32,
            layout::scope_tab_rect(i),
            &lbl,
            doc.scope_mode == mode,
            false,
        );
    }

    // 4. Bottom Left: 3-Way Color Wheels (Lift, Gamma, Gain — 8 interactive controls each = 24)
    for (i, &wid) in WheelId::ALL.iter().enumerate() {
        let w = doc.grade.wheel(wid);
        let disc_lbl = format!("{} ({}) Color Wheel", wid.title(), wid.subtitle());
        let disc_val = format!("x:{:+} y:{:+} L:{:+}", w.x, w.y, w.luma);
        tree.push(
            wheel_nid(i, WHEEL_OFF_DISC),
            Role::Button,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
            layout::wheel_disc_rect(i),
            &disc_lbl,
            &disc_val,
        );
        tree.button(
            wheel_nid(i, WHEEL_OFF_RESET),
            layout::wheel_reset_rect(i),
            &format!("Reset {} Wheel", wid.title()),
            true,
            false,
        );
        tree.button(
            wheel_nid(i, WHEEL_OFF_XM),
            layout::wheel_xm_rect(i),
            &format!("{} Cyan/Cool (X-)", wid.title()),
            true,
            false,
        );
        tree.button(
            wheel_nid(i, WHEEL_OFF_XP),
            layout::wheel_xp_rect(i),
            &format!("{} Red/Warm (X+)", wid.title()),
            true,
            false,
        );
        tree.button(
            wheel_nid(i, WHEEL_OFF_YM),
            layout::wheel_ym_rect(i),
            &format!("{} Blue/Magenta (Y-)", wid.title()),
            true,
            false,
        );
        tree.button(
            wheel_nid(i, WHEEL_OFF_YP),
            layout::wheel_yp_rect(i),
            &format!("{} Yellow/Green (Y+)", wid.title()),
            true,
            false,
        );
        tree.button(
            wheel_nid(i, WHEEL_OFF_LM),
            layout::wheel_lm_rect(i),
            &format!("{} Master Luma -", wid.title()),
            true,
            false,
        );
        tree.button(
            wheel_nid(i, WHEEL_OFF_LP),
            layout::wheel_lp_rect(i),
            &format!("{} Master Luma +", wid.title()),
            true,
            false,
        );
    }

    // 5. Bottom Right: 7 Primary Controls (`-`, slider, `+` = 21 interactive controls)
    for (i, &param) in PrimaryParam::ALL.iter().enumerate() {
        let cur = doc.grade.primary(param);
        tree.button(
            primary_nid(i, PRIM_OFF_DEC),
            layout::primary_dec_rect(i),
            &format!("Decrease {}", param.label()),
            cur > -100,
            false,
        );
        let slider_val = format!("{cur:+}");
        tree.push(
            primary_nid(i, PRIM_OFF_SLIDER),
            Role::Button,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
            layout::primary_slider_rect(i),
            &format!("{} Slider (-100..+100)", param.label()),
            &slider_val,
        );
        tree.button(
            primary_nid(i, PRIM_OFF_INC),
            layout::primary_inc_rect(i),
            &format!("Increase {}", param.label()),
            cur < 100,
            false,
        );
    }

    // 6. Center Cinema Viewport + Status Bar (2 nodes: 1 interactive Document + 1 Label)
    let vp_val = format!(
        "{} {}x{} | Look:{} | Wipe:{}{} | Scope:{} | Y:{} RGB({},{},{})",
        doc.source_name,
        doc.source_full.width,
        doc.source_full.height,
        if doc.bypass { "BYPASS" } else { doc.grade.preset_label() },
        if doc.wipe_enabled { "ON " } else { "OFF" },
        if doc.wipe_enabled { format!("{}%", doc.wipe_pct) } else { String::new() },
        doc.scope_mode.label(),
        doc.scopes.mean_luma,
        doc.scopes.mean_rgb.0,
        doc.scopes.mean_rgb.1,
        doc.scopes.mean_rgb.2,
    );
    tree.document(
        NID_VIEWPORT,
        IMAGE_FRAME_RECT,
        "Cinema Preview Viewport",
        &vp_val,
        doc.focus == FocusField::None,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `ColorGradeDoc` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut ColorGradeDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_OPEN_IMG if is_click => {
            if let Err(e) = doc.open_image_from_fs(fs) {
                doc.status = format!("Open image failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PNG if is_click => {
            if let Err(e) = doc.export_png_to_fs(fs) {
                doc.status = format!("PNG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_CUBE if is_click => {
            if let Err(e) = doc.export_cube_to_fs(fs) {
                doc.status = format!(".cube export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_IMPORT_CUBE if is_click => {
            if let Err(e) = doc.import_cube_from_fs(fs) {
                doc.status = format!(".cube import failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_SAVE_PROJ if is_click => {
            if let Err(e) = doc.save_project_to_fs(fs) {
                doc.status = format!("Save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD_PROJ if is_click => {
            if let Err(e) = doc.load_project_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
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
        NID_WIPE_TOGGLE if is_toggle => {
            doc.toggle_wipe();
            SemanticOutcome::Ok
        }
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

        // Tone Curve points (Select/Invoke selects point; SetValue sets offset -100..=100)
        id if (NID_CURVE_PT_BASE..NID_CURVE_PT_BASE + CURVE_POINTS as u32).contains(&id) => {
            let idx = (id - NID_CURVE_PT_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    doc.select_curve_point(idx);
                    SemanticOutcome::Ok
                }
                SemanticAction::SetValue(s) => {
                    if let Ok(v) = s.trim().parse::<i16>() {
                        doc.set_curve_point(idx, v, true);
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

        // Scope Mode Tabs
        id if (NID_SCOPE_BASE..NID_SCOPE_BASE + ScopeMode::ALL.len() as u32).contains(&id) => {
            if is_click {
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
                    SemanticAction::Invoke | SemanticAction::Select => {
                        doc.reset_wheel(wid);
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
                    SemanticAction::SetValue(s) => {
                        if let Ok(v) = s.trim().parse::<i16>() {
                            doc.set_primary(param, v, true);
                            SemanticOutcome::Ok
                        } else {
                            SemanticOutcome::Unsupported
                        }
                    }
                    SemanticAction::Invoke | SemanticAction::Select => {
                        doc.set_primary(param, 0, true);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                },
                _ => SemanticOutcome::Unsupported,
            }
        }

        // Cinema Preview Viewport (Invoke toggles wipe; SetValue("wipe=60") sets split)
        NID_VIEWPORT => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_wipe();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(s) => {
                let t = s.trim();
                let num = t.strip_prefix("wipe=").unwrap_or(t);
                if let Ok(pct) = num.parse::<i32>() {
                    doc.set_wipe_pct(pct);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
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
