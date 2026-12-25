//! OS-Native Semantic UI tree builder & `OP_SEMANTIC_ACT` router for IconStudio Pro.
//! Exposes 72 labeled interactive controls (74 total nodes <= 96 MAX_NODES), validated
//! against `assert_valid(900, 600)` on host and atomically committed on FreeModOS.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::IconDocument;
use crate::layout::{self, CANVAS_RECT, PREVIEW_STRIP_RECT, STATUS_RECT};
use crate::model::{
    palette_name, BgPreset, EmblemKind, FocusField, MaskShape, Tool, BACKDROP_THEMES, PALETTE_COUNT,
};

// Stable unique non-zero semantic node IDs
pub const NID_NEW: u32 = 10;
pub const NID_DEMO: u32 = 11;
pub const NID_SAVE: u32 = 12;
pub const NID_LOAD: u32 = 13;
pub const NID_EXPORT_ICO: u32 = 14;
pub const NID_EXPORT_ICNS: u32 = 15;
pub const NID_EXPORT_SVG: u32 = 16;
pub const NID_EXPORT_PNG256: u32 = 17;
pub const NID_EXPORT_PACK: u32 = 18;
pub const NID_UNDO: u32 = 19;
pub const NID_REDO: u32 = 20;
pub const NID_CLEAR: u32 = 21;
pub const NID_GRID: u32 = 22;
pub const NID_SYM_X: u32 = 23;
pub const NID_SYM_Y: u32 = 24;
pub const NID_FILL_SHAPES: u32 = 25;
pub const NID_BADGE: u32 = 26;

pub const NID_TOOL_BASE: u32 = 30; // 30..=35 (6 tools)
pub const NID_BRUSH_SIZE_BASE: u32 = 37; // 37..=39 (1px, 2px, 4px)
pub const NID_SWATCH_BASE: u32 = 40; // 40..=55 (16 palette swatches)
pub const NID_EMBLEM_BASE: u32 = 60; // 60..=69 (10 emblem stamps)

pub const NID_FLIP_H: u32 = 70;
pub const NID_FLIP_V: u32 = 71;
pub const NID_ROT_90: u32 = 72;
pub const NID_SWAP_BG: u32 = 73;

pub const NID_MASK_BASE: u32 = 75; // 75..=79 (5 platform masks)
pub const NID_BG_PRESET_BASE: u32 = 80; // 80..=83 (4 backdrop presets)
pub const NID_BORDER: u32 = 84;
pub const NID_SHADOW: u32 = 85;
pub const NID_THEME_CYCLE: u32 = 86;
pub const NID_SET_BG_PRIMARY: u32 = 87;
pub const NID_SET_BG_SECONDARY: u32 = 88;

pub const NID_PATH_INPUT: u32 = 90;
pub const NID_CANVAS: u32 = 91;
pub const NID_PREVIEW_STRIP: u32 = 92;
pub const NID_STATUS: u32 = 93;

const BRUSH_SIZES: [u32; 3] = [1, 2, 4];

/// Build the complete bounded (`<= 96` nodes, 72 interactive labeled controls) semantic tree.
pub fn build_semantic_tree(doc: &IconDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top Toolbar (17 interactive controls)
    tree.button(NID_NEW, layout::new_btn_rect(), "New Blank Icon", true, false);
    tree.button(NID_DEMO, layout::demo_btn_rect(), "Reset Showcase Demo", true, false);
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Project (.icon.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Project (.icon.json)", true, false);
    tree.button(NID_EXPORT_ICO, layout::export_ico_rect(), "Export Windows ICO (5 sizes)", true, false);
    tree.button(NID_EXPORT_ICNS, layout::export_icns_rect(), "Export macOS ICNS (5 chunks)", true, false);
    tree.button(NID_EXPORT_SVG, layout::export_svg_rect(), "Export Scalable SVG", true, false);
    tree.button(NID_EXPORT_PNG256, layout::export_png256_rect(), "Export High-Res PNG 256x256", true, false);
    tree.button(NID_EXPORT_PACK, layout::export_pack_rect(), "Export 7-Size PNG Pack", true, false);
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.button(NID_CLEAR, layout::clear_rect(), "Clear Artwork Layer", true, false);
    tree.checkbox(NID_GRID, layout::grid_rect(), "Pixel Grid Overlay", doc.grid_enabled, true);
    tree.checkbox(NID_SYM_X, layout::sym_x_rect(), "Horizontal Symmetry X", doc.sym_x, true);
    tree.checkbox(NID_SYM_Y, layout::sym_y_rect(), "Vertical Symmetry Y", doc.sym_y, true);
    tree.checkbox(NID_FILL_SHAPES, layout::fill_rect(), "Fill Geometric Shapes", doc.fill_shapes, true);
    tree.checkbox(NID_BADGE, layout::badge_rect(), "Accent Badge Overlay", doc.badge_enabled, true);

    // 2. Left Rail: Tools (6) + Brush Sizes (3) + 16 Palette Swatches + 10 Emblems + 4 Ops = 39 controls
    for (i, tool) in Tool::ALL.iter().copied().enumerate() {
        let lbl = format!("Tool: {} ({})", tool.name(), tool.shortcut());
        tree.button(NID_TOOL_BASE + i as u32, layout::tool_rect(i), &lbl, true, doc.tool == tool);
    }

    for (i, &sz) in BRUSH_SIZES.iter().enumerate() {
        let lbl = format!("Brush Size: {sz}px");
        tree.button(
            NID_BRUSH_SIZE_BASE + i as u32,
            layout::brush_size_rect(i),
            &lbl,
            true,
            doc.brush_size == sz,
        );
    }

    for i in 0..PALETTE_COUNT {
        let lbl = format!("Color Swatch: {}", palette_name(i));
        tree.button(
            NID_SWATCH_BASE + i as u32,
            layout::swatch_rect(i),
            &lbl,
            true,
            doc.swatch_idx == i,
        );
    }

    for (i, kind) in EmblemKind::ALL.iter().copied().enumerate() {
        let lbl = format!("Emblem Stamp: {}", kind.full_name());
        tree.button(
            NID_EMBLEM_BASE + i as u32,
            layout::emblem_rect(i),
            &lbl,
            true,
            doc.last_emblem == Some(kind),
        );
    }

    tree.button(NID_FLIP_H, layout::flip_h_rect(), "Flip Artwork Horizontal", true, false);
    tree.button(NID_FLIP_V, layout::flip_v_rect(), "Flip Artwork Vertical", true, false);
    tree.button(NID_ROT_90, layout::rot90_rect(), "Rotate Artwork 90 CW", true, false);
    tree.button(NID_SWAP_BG, layout::swap_bg_rect(), "Swap Backdrop Colors", true, false);

    // 3. Right Panel: Live Preview Info + 5 Platform Masks + 4 Backdrops + 5 Effects/Colors = 14 interactive + 1 info
    let preview_val = format!(
        "16,24,32,48,64,128,256px | {} | {}",
        doc.mask.short_label(),
        doc.bg_preset.label()
    );
    tree.panel(NID_PREVIEW_STRIP, PREVIEW_STRIP_RECT, "Live Multi-Size Preview Strip", &preview_val);

    for (i, mask) in MaskShape::ALL.iter().copied().enumerate() {
        let lbl = format!("Platform Mask: {}", mask.full_name());
        tree.button(NID_MASK_BASE + i as u32, layout::mask_rect(i), &lbl, true, doc.mask == mask);
    }

    for (i, preset) in BgPreset::ALL.iter().copied().enumerate() {
        let lbl = format!("Backdrop Preset: {}", preset.label());
        tree.button(
            NID_BG_PRESET_BASE + i as u32,
            layout::bg_preset_rect(i),
            &lbl,
            true,
            doc.bg_preset == preset,
        );
    }

    tree.checkbox(NID_BORDER, layout::border_toggle_rect(), "Icon Border Rim", doc.border_enabled, true);
    tree.checkbox(NID_SHADOW, layout::shadow_toggle_rect(), "Icon Drop Shadow", doc.shadow_enabled, true);
    let theme_lbl = format!("Backdrop Theme: {}", BACKDROP_THEMES[doc.theme_idx].0);
    tree.button(NID_THEME_CYCLE, layout::theme_cycle_rect(), &theme_lbl, true, false);
    tree.button(
        NID_SET_BG_PRIMARY,
        layout::set_bg_primary_rect(),
        "Set Backdrop Primary Color",
        true,
        false,
    );
    tree.button(
        NID_SET_BG_SECONDARY,
        layout::set_bg_secondary_rect(),
        "Set Backdrop Accent Color",
        true,
        false,
    );

    // 4. Center Panel: Path Textbox + Master 64x64 Canvas Document + Status Label
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Project & Export File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );

    let canvas_val = format!(
        "64x64 | {}px art | Tool:{} {}px | Sym:{}/{} | Undo:{}/{}",
        doc.canvas.non_transparent_count(),
        doc.tool.name(),
        doc.brush_size,
        if doc.sym_x { "X" } else { "-" },
        if doc.sym_y { "Y" } else { "-" },
        doc.undo_stack.len(),
        doc.redo_stack.len()
    );
    tree.document(
        NID_CANVAS,
        CANVAS_RECT,
        "64x64 Master Icon Canvas",
        &canvas_val,
        doc.focus == FocusField::Canvas,
    );

    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Dispatch a zero-coordinate `OP_SEMANTIC_ACT` request onto `IconDocument` & `FsBackend`.
pub fn handle_semantic_act<F: FsBackend>(
    doc: &mut IconDocument,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_NEW => match action {
            SemanticAction::Invoke => {
                doc.new_blank_icon();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DEMO => match action {
            SemanticAction::Invoke => {
                doc.reset_showcase_demo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.save_project_to_fs(fs) {
                    doc.status = format!("Save failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOAD => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.load_project_from_fs(fs) {
                    doc.status = format!("Load failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_ICO => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_ico_to_fs(fs) {
                    doc.status = format!("ICO export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_ICNS => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_icns_to_fs(fs) {
                    doc.status = format!("ICNS export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_SVG => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_svg_to_fs(fs) {
                    doc.status = format!("SVG export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_PNG256 => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_png256_to_fs(fs) {
                    doc.status = format!("PNG export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_PACK => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_png_pack_to_fs(fs) {
                    doc.status = format!("PNG pack failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_UNDO => match action {
            SemanticAction::Invoke => {
                doc.undo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REDO => match action {
            SemanticAction::Invoke => {
                doc.redo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CLEAR => match action {
            SemanticAction::Invoke => {
                doc.clear_canvas_layer();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_GRID => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_grid();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SYM_X => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_sym_x();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SYM_Y => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_sym_y();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILL_SHAPES => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_fill_shapes();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_BADGE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_badge();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_TOOL_BASE..NID_TOOL_BASE + 6).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.set_tool(Tool::from_index((id - NID_TOOL_BASE) as usize));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_BRUSH_SIZE_BASE..NID_BRUSH_SIZE_BASE + 3).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let sz = BRUSH_SIZES[(id - NID_BRUSH_SIZE_BASE) as usize];
                doc.set_brush_size(sz);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_SWATCH_BASE..NID_SWATCH_BASE + PALETTE_COUNT as u32).contains(&id) => {
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    doc.set_swatch((id - NID_SWATCH_BASE) as usize);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_EMBLEM_BASE..NID_EMBLEM_BASE + 10).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let kind = EmblemKind::from_index((id - NID_EMBLEM_BASE) as usize);
                doc.stamp_emblem_kind(kind);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FLIP_H => match action {
            SemanticAction::Invoke => {
                doc.flip_horizontal();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FLIP_V => match action {
            SemanticAction::Invoke => {
                doc.flip_vertical();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ROT_90 => match action {
            SemanticAction::Invoke => {
                doc.rotate_90_cw();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SWAP_BG => match action {
            SemanticAction::Invoke => {
                doc.swap_backdrop_colors();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_MASK_BASE..NID_MASK_BASE + 5).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.set_mask(MaskShape::from_index((id - NID_MASK_BASE) as usize));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_BG_PRESET_BASE..NID_BG_PRESET_BASE + 4).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.set_bg_preset(BgPreset::from_index((id - NID_BG_PRESET_BASE) as usize));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_BORDER => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_border();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SHADOW => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_shadow();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_THEME_CYCLE => match action {
            SemanticAction::Invoke => {
                doc.cycle_backdrop_theme();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SET_BG_PRIMARY => match action {
            SemanticAction::Invoke => {
                doc.apply_swatch_to_bg_primary();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SET_BG_SECONDARY => match action {
            SemanticAction::Invoke => {
                doc.apply_swatch_to_bg_secondary();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PATH_INPUT => match action {
            SemanticAction::Focus => {
                doc.focus = FocusField::FilePath;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                let mut clean = String::new();
                for ch in val.chars().take(96) {
                    if !ch.is_control() {
                        clean.push(ch);
                    }
                }
                if !clean.is_empty() {
                    doc.file_path = clean;
                    doc.status = format!("Path set: {}", doc.file_path);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CANVAS => match action {
            SemanticAction::Focus => {
                doc.focus = FocusField::Canvas;
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke => {
                doc.apply_semantic_canvas_action();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PREVIEW_STRIP | NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
