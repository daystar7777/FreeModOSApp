//! InkStudio Pro — OS-Native Semantic UI (`app-semantic`) tree builder & action router.
//! Exposes 72 total nodes (71 labeled interactive controls, `<= 96` max) with unique
//! non-zero IDs, strictly in-bounds `Rect`s, and direct canvas stroke commands.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::InkDocument;
use crate::layout::{self, CANVAS_RECT, STATUS_RECT};
use crate::model::{
    BrushKind, FocusField, PanelPreset, SymmetryMode, CANVAS_H, CANVAS_W, LAYER_COUNT,
    MAX_BRUSH_OPACITY, MAX_BRUSH_SIZE, MAX_STABILIZER, MIN_BRUSH_OPACITY, MIN_BRUSH_SIZE,
    PALETTE_SLOTS,
};

// Stable unique non-zero semantic node IDs
pub const NID_NEW: u32 = 10;
pub const NID_SAVE: u32 = 11;
pub const NID_LOAD: u32 = 12;
pub const NID_IMPORT_PNG: u32 = 13;
pub const NID_EXPORT_PNG: u32 = 14;
pub const NID_EXPORT_BMP: u32 = 15;
pub const NID_EXPORT_PDF: u32 = 16;
pub const NID_UNDO: u32 = 17;
pub const NID_REDO: u32 = 18;
pub const NID_FLIP_H: u32 = 19;
pub const NID_CLEAR_LAYER: u32 = 20;
pub const NID_RELOAD_DEMO: u32 = 21;
pub const NID_SYM_OFF: u32 = 22;
pub const NID_SYM_MIRROR: u32 = 23;
pub const NID_SYM_RADIAL: u32 = 24;
pub const NID_TONE_PATTERN: u32 = 25;

pub const NID_BRUSH_BASE: u32 = 30; // 30..=35 (6 brushes)
pub const NID_SIZE_DEC: u32 = 36;
pub const NID_SIZE_INC: u32 = 37;
pub const NID_OPACITY_DEC: u32 = 38;
pub const NID_OPACITY_INC: u32 = 39;
pub const NID_STAB_BASE: u32 = 40; // 40..=45 (stabilizer 0..=5)
pub const NID_SWAP_COLOR: u32 = 46;
pub const NID_SWATCH_BASE: u32 = 50; // 50..=65 (16 swatches)

pub const NID_PANEL_BASE: u32 = 70; // 70..=73 (4 manga panel presets)
pub const NID_LAYER_VIS_BASE: u32 = 76; // 76..=79
pub const NID_LAYER_SEL_BASE: u32 = 80; // 80..=83
pub const NID_LAYER_BLEND_BASE: u32 = 84; // 84..=87
pub const NID_LAYER_OPACITY_BASE: u32 = 88; // 88..=91
pub const NID_PATH_INPUT: u32 = 95;

pub const NID_CANVAS: u32 = 100;
pub const NID_STATUS: u32 = 101;

/// Build the bounded (`72` nodes, `71` interactive controls, `<= 96` max) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &InkDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top Toolbar (16 interactive controls)
    tree.button(NID_NEW, layout::new_btn_rect(), "New Blank Manga Page", true, false);
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Project (.ink.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Project (.ink.json)", true, false);
    tree.button(NID_IMPORT_PNG, layout::import_png_rect(), "Import PNG/BMP Image", true, false);
    tree.button(NID_EXPORT_PNG, layout::export_png_rect(), "Export PNG Artwork", true, false);
    tree.button(NID_EXPORT_BMP, layout::export_bmp_rect(), "Export BMP Artwork", true, false);
    tree.button(NID_EXPORT_PDF, layout::export_pdf_rect(), "Export Print-Ready Manga PDF", true, false);

    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.checkbox(NID_FLIP_H, layout::flip_h_rect(), "Flip Canvas Horizontal (H)", doc.flipped_h, true);
    tree.button(NID_CLEAR_LAYER, layout::clear_layer_rect(), "Clear Active Layer", true, false);
    tree.button(NID_RELOAD_DEMO, layout::reload_demo_rect(), "Reload Skyward Ch.01 Showcase", true, false);

    tree.button(
        NID_SYM_OFF,
        layout::sym_off_rect(),
        "Symmetry Ruler: Off",
        true,
        doc.symmetry == SymmetryMode::Off,
    );
    tree.button(
        NID_SYM_MIRROR,
        layout::sym_mirror_rect(),
        "Symmetry Ruler: Vertical Mirror",
        true,
        doc.symmetry == SymmetryMode::VerticalMirror,
    );
    tree.button(
        NID_SYM_RADIAL,
        layout::sym_radial_rect(),
        "Symmetry Ruler: Radial 4-Way",
        true,
        doc.symmetry == SymmetryMode::Radial4Way,
    );
    let tone_lbl = format!("Screentone Pattern: {}", doc.tone_pattern.label());
    tree.button(NID_TONE_PATTERN, layout::tone_pattern_rect(), &tone_lbl, true, false);

    // 2. Left Studio Rail (33 interactive controls)
    for (i, brush) in BrushKind::ALL.iter().copied().enumerate() {
        let lbl = format!("Brush: {} ({})", brush.name(), brush.shortcut());
        tree.button(
            NID_BRUSH_BASE + i as u32,
            layout::brush_rect(i),
            &lbl,
            true,
            doc.brush == brush,
        );
    }

    let size_dec_lbl = format!("Decrease Brush Size ({}px)", doc.brush_size);
    let size_inc_lbl = format!("Increase Brush Size ({}px)", doc.brush_size);
    tree.button(
        NID_SIZE_DEC,
        layout::size_dec_rect(),
        &size_dec_lbl,
        doc.brush_size > MIN_BRUSH_SIZE,
        false,
    );
    tree.button(
        NID_SIZE_INC,
        layout::size_inc_rect(),
        &size_inc_lbl,
        doc.brush_size < MAX_BRUSH_SIZE,
        false,
    );

    let op_dec_lbl = format!("Decrease Brush Opacity ({}%)", doc.brush_opacity);
    let op_inc_lbl = format!("Increase Brush Opacity ({}%)", doc.brush_opacity);
    tree.button(
        NID_OPACITY_DEC,
        layout::opacity_dec_rect(),
        &op_dec_lbl,
        doc.brush_opacity > MIN_BRUSH_OPACITY,
        false,
    );
    tree.button(
        NID_OPACITY_INC,
        layout::opacity_inc_rect(),
        &op_inc_lbl,
        doc.brush_opacity < MAX_BRUSH_OPACITY,
        false,
    );

    for lv in 0..=MAX_STABILIZER {
        let lbl = format!("Stroke Stabilizer Level {lv}");
        tree.button(
            NID_STAB_BASE + lv as u32,
            layout::stabilizer_rect(lv),
            &lbl,
            true,
            doc.stabilizer == lv,
        );
    }

    tree.button(
        NID_SWAP_COLOR,
        layout::swap_color_rect(),
        "Swap Foreground/Background Color (X)",
        true,
        false,
    );

    for i in 0..PALETTE_SLOTS {
        let sw = doc.palette[i];
        let lbl = format!("Swatch {}: {} (#{})", i + 1, sw.name, sw.hex_string());
        tree.button(
            NID_SWATCH_BASE + i as u32,
            layout::swatch_rect(i),
            &lbl,
            true,
            doc.fg_idx == i && doc.fg_color == sw.to_argb(),
        );
    }

    // 3. Right Studio Inspector (21 interactive controls)
    for (i, preset) in PanelPreset::ALL.iter().copied().enumerate() {
        let lbl = format!("Manga Panel Layout: {}", preset.name());
        tree.button(
            NID_PANEL_BASE + i as u32,
            layout::panel_preset_rect(i),
            &lbl,
            true,
            doc.panel_preset == preset,
        );
    }

    for li in (0..LAYER_COUNT).rev() {
        let layer = &doc.layers[li];
        let vis_lbl = format!("Toggle Layer Visibility: {}", layer.name);
        tree.checkbox(
            NID_LAYER_VIS_BASE + li as u32,
            layout::layer_vis_rect(li),
            &vis_lbl,
            layer.visible,
            true,
        );
        let sel_val = format!(
            "{} {}%{}",
            layer.blend.name(),
            layer.opacity,
            if layer.visible { "" } else { " (hidden)" }
        );
        tree.list_item(
            NID_LAYER_SEL_BASE + li as u32,
            layout::layer_select_rect(li),
            &layer.name,
            &sel_val,
            doc.active_layer == li,
        );
        let blend_lbl = format!("Layer {} Blend Mode: {}", layer.name, layer.blend.name());
        tree.button(
            NID_LAYER_BLEND_BASE + li as u32,
            layout::layer_blend_rect(li),
            &blend_lbl,
            true,
            false,
        );
        let op_lbl = format!("Layer {} Opacity: {}%", layer.name, layer.opacity);
        tree.button(
            NID_LAYER_OPACITY_BASE + li as u32,
            layout::layer_opacity_rect(li),
            &op_lbl,
            true,
            false,
        );
    }

    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Project / Image File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );

    // 4. Center Illustration Canvas Document & Status Bar
    let canvas_val = format!(
        "{}x{} | {} {}px {}% | Stab:{} | Sym:{} | L:{} | Pnl:{}",
        CANVAS_W,
        CANVAS_H,
        doc.brush.name(),
        doc.brush_size,
        doc.brush_opacity,
        doc.stabilizer,
        doc.symmetry.short_label(),
        doc.layers[doc.active_layer].name,
        doc.panel_preset.short_label(),
    );
    tree.document(
        NID_CANVAS,
        CANVAS_RECT,
        "Illustration & Manga Canvas",
        &canvas_val,
        doc.focus == FocusField::None,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `InkDocument` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut InkDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_NEW if is_click => {
            doc.new_blank_page();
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
        NID_IMPORT_PNG if is_click => {
            if let Err(e) = doc.import_png_from_fs(fs) {
                doc.status = format!("Import failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PNG if is_click => {
            if let Err(e) = doc.export_png_to_fs(fs) {
                doc.status = format!("PNG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_BMP if is_click => {
            if let Err(e) = doc.export_bmp_to_fs(fs) {
                doc.status = format!("BMP export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PDF if is_click => {
            if let Err(e) = doc.export_pdf_to_fs(fs) {
                doc.status = format!("PDF export failed: {e}");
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
        NID_FLIP_H if is_toggle => {
            doc.flip_canvas_horizontal();
            SemanticOutcome::Ok
        }
        NID_CLEAR_LAYER if is_click => {
            doc.clear_active_layer();
            SemanticOutcome::Ok
        }
        NID_RELOAD_DEMO if is_click => {
            doc.reload_showcase();
            SemanticOutcome::Ok
        }
        NID_SYM_OFF if is_click => {
            doc.set_symmetry(SymmetryMode::Off);
            SemanticOutcome::Ok
        }
        NID_SYM_MIRROR if is_click => {
            doc.set_symmetry(SymmetryMode::VerticalMirror);
            SemanticOutcome::Ok
        }
        NID_SYM_RADIAL if is_click => {
            doc.set_symmetry(SymmetryMode::Radial4Way);
            SemanticOutcome::Ok
        }
        NID_TONE_PATTERN if is_click => {
            doc.cycle_tone_pattern();
            SemanticOutcome::Ok
        }
        id if (NID_BRUSH_BASE..NID_BRUSH_BASE + BrushKind::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            doc.set_brush(BrushKind::from_index((id - NID_BRUSH_BASE) as usize));
            SemanticOutcome::Ok
        }
        NID_SIZE_DEC if is_click => {
            doc.adjust_brush_size(-2);
            SemanticOutcome::Ok
        }
        NID_SIZE_INC if is_click => {
            doc.adjust_brush_size(2);
            SemanticOutcome::Ok
        }
        NID_OPACITY_DEC if is_click => {
            doc.adjust_brush_opacity(-15);
            SemanticOutcome::Ok
        }
        NID_OPACITY_INC if is_click => {
            doc.adjust_brush_opacity(15);
            SemanticOutcome::Ok
        }
        id if (NID_STAB_BASE..=NID_STAB_BASE + MAX_STABILIZER as u32).contains(&id)
            && is_click =>
        {
            doc.set_stabilizer((id - NID_STAB_BASE) as u8);
            SemanticOutcome::Ok
        }
        NID_SWAP_COLOR if is_click => {
            doc.swap_fg_bg();
            SemanticOutcome::Ok
        }
        id if (NID_SWATCH_BASE..NID_SWATCH_BASE + PALETTE_SLOTS as u32).contains(&id)
            && is_click =>
        {
            doc.set_swatch((id - NID_SWATCH_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_PANEL_BASE..NID_PANEL_BASE + PanelPreset::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            doc.set_panel_preset(PanelPreset::from_index((id - NID_PANEL_BASE) as usize));
            SemanticOutcome::Ok
        }
        id if (NID_LAYER_VIS_BASE..NID_LAYER_VIS_BASE + LAYER_COUNT as u32).contains(&id)
            && is_toggle =>
        {
            doc.toggle_layer_visible((id - NID_LAYER_VIS_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_LAYER_SEL_BASE..NID_LAYER_SEL_BASE + LAYER_COUNT as u32).contains(&id)
            && is_click =>
        {
            doc.select_layer((id - NID_LAYER_SEL_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_LAYER_BLEND_BASE..NID_LAYER_BLEND_BASE + LAYER_COUNT as u32).contains(&id)
            && is_click =>
        {
            doc.cycle_layer_blend((id - NID_LAYER_BLEND_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_LAYER_OPACITY_BASE..NID_LAYER_OPACITY_BASE + LAYER_COUNT as u32).contains(&id)
            && is_click =>
        {
            doc.cycle_layer_opacity((id - NID_LAYER_OPACITY_BASE) as usize);
            SemanticOutcome::Ok
        }
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.file_path = String::from(v.trim());
                doc.status = format!("Path set: {}", doc.file_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::FilePath;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CANVAS => match action {
            SemanticAction::SetValue(cmd) => match doc.exec_canvas_command(cmd) {
                Ok(()) => SemanticOutcome::Ok,
                Err(e) => {
                    doc.status = format!("Canvas cmd error: {e}");
                    SemanticOutcome::Unsupported
                }
            },
            SemanticAction::Invoke => {
                let (cx, cy) = doc.cursor_px;
                let x0 = (cx - 12).max(0);
                let x1 = (cx + 12).min(CANVAS_W as i32 - 1);
                doc.draw_direct_stroke(x0, cy, x1, cy);
                doc.status = format!("Sample stroke at ({cx},{cy})");
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        _ => SemanticOutcome::NotFound,
    }
}
