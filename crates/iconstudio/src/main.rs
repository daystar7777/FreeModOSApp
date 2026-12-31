//! IconStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! multi-resolution App Icon & Favicon Designer (`64x64` master, live 7-size preview strip,
//! 5 platform masks, 10 emblem stamps, Symmetry X/Y, 24-level Undo/Redo, and real binary
//! Windows `.ico`, macOS `.icns`, Scalable `.svg`, High-Res `.png`, and `.icon.json` exports).

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod emblems;
mod engine;
mod export;
mod layout;
mod model;
mod render_icon;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = engine::IconDocument::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use crate::engine::IconDocument;
    use crate::export::{parse_icns_container, parse_ico_directory};
    use crate::layout::{WIN_H, WIN_W};
    use crate::model::{
        palette_rgba, BgPreset, EmblemKind, MaskShape, Tool, CANVAS_SIZE, ICO_SIZES, PREVIEW_SIZES,
    };
    use crate::render_icon::{render_icon_at_size, resample_area_box};
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, merge_semantic_log, schema_json, COMMANDS,
        NID_APP_CTL, NID_BADGE, NID_BG_PRESET_BASE, NID_BORDER, NID_BRUSH_SIZE_BASE,
        NID_BRUSH_SLIDER, NID_CANVAS, NID_CLEAR, NID_EMBLEM_BASE, NID_EMBLEM_LIST,
        NID_EXPORT_ICNS, NID_EXPORT_ICO, NID_EXPORT_PACK, NID_EXPORT_PNG256, NID_EXPORT_SVG,
        NID_GRID, NID_LOAD, NID_MASK_BASE, NID_PALETTE_LIST, NID_PATH_INPUT, NID_PREVIEW_STRIP,
        NID_REDO, NID_SAVE, NID_SHADOW, NID_SWATCH_BASE, NID_SYM_X, NID_SYM_Y, NID_TOOL_BASE,
        NID_UNDO,
    };
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, CAP_COMMAND, CAP_SET_VALUE, SCHEMA_JSON_MAX,
        ST_INTERACTIVE,
    };
    use studio_io::{decode_png, parse_xml, FsBackend, MemoryFs, RgbaImage};

    #[test]
    fn multi_resolution_area_box_resampling_preserves_color_and_antialiasing() {
        // 1) Uniform RGBA image must resample identically across all 7 preview sizes
        let uniform_px = RgbaImage::pack(72, 164, 240, 220);
        let uniform = RgbaImage::new(64, 64, uniform_px).unwrap();
        for &sz in &PREVIEW_SIZES {
            let out = resample_area_box(&uniform, sz, sz);
            assert_eq!((out.width, out.height), (sz, sz));
            assert_eq!(out.get(0, 0), uniform_px);
            assert_eq!(out.get(sz / 2, sz / 2), uniform_px);
            assert_eq!(out.get(sz - 1, sz - 1), uniform_px);
        }

        // 2) 2x2 black/white checkerboard downsampled 64 -> 32 averages cleanly to 50% gray
        let mut chk = RgbaImage::new(64, 64, 0).unwrap();
        for y in 0..64 {
            for x in 0..64 {
                let v = if ((x ^ y) & 1) == 0 { 255u8 } else { 0u8 };
                chk.set(x, y, RgbaImage::pack(v, v, v, 255));
            }
        }
        let down32 = resample_area_box(&chk, 32, 32);
        let (r, g, b, a) = RgbaImage::unpack(down32.get(10, 10));
        assert!((126..=129).contains(&r) && r == g && g == b && a == 255);

        // 3) Premultiplied alpha check: pure white + pure transparent pixels must NOT darken RGB
        let mut half_alpha = RgbaImage::new(64, 64, 0).unwrap();
        for y in 0..64 {
            for x in 0..32 {
                half_alpha.set(x, y, RgbaImage::pack(255, 255, 255, 255));
            }
        }
        let down16 = resample_area_box(&half_alpha, 16, 16);
        let (wr, wg, wb, wa) = RgbaImage::unpack(down16.get(0, 0));
        assert_eq!((wr, wg, wb, wa), (255, 255, 255, 255));
        assert_eq!(down16.get(15, 15), 0);

        // 4) Non-integer ratio downsampling (64 -> 48 and 64 -> 24) on showcase icon
        let doc = IconDocument::new();
        for &sz in &PREVIEW_SIZES {
            let rendered = render_icon_at_size(&doc.canvas, &doc.style(), sz);
            assert_eq!((rendered.width, rendered.height), (sz, sz));
            let opaque = rendered.pixels.iter().filter(|&&p| (p >> 24) > 200).count();
            assert!(opaque > (sz as usize * sz as usize) / 2, "size {sz} must have solid icon body");
        }
    }

    #[test]
    fn real_ico_binary_directory_header_and_five_embedded_png_frames() {
        let doc = IconDocument::new();
        let ico = doc.render_ico_bytes();
        assert!(ico.len() > 2000, "5-frame ICO should contain real PNG payloads");

        let entries = parse_ico_directory(&ico).expect("valid ICO directory");
        assert_eq!(entries.len(), 5, "ICO must contain 5 frames");

        let widths: Vec<u32> = entries.iter().map(|e| e.width).collect();
        let heights: Vec<u32> = entries.iter().map(|e| e.height).collect();
        assert_eq!(widths, ICO_SIZES.to_vec());
        assert_eq!(heights, ICO_SIZES.to_vec());

        // Verify every single embedded PNG frame decodes cleanly via studio_io::decode_png
        for e in &entries {
            assert_eq!(e.bpp, 32);
            let slice = &ico[e.offset..e.offset + e.size];
            assert!(slice.starts_with(b"\x89PNG\r\n\x1a\n"), "ICO frame must be PNG");
            let img = decode_png(slice).expect("decode ICO embedded PNG");
            assert_eq!((img.width, img.height), (e.width, e.height));
        }
    }

    #[test]
    fn real_icns_big_endian_container_and_five_png_chunks() {
        let doc = IconDocument::new();
        let icns = doc.render_icns_bytes();
        assert!(icns.starts_with(b"icns"), "must start with big-endian 'icns' magic");

        let chunks = parse_icns_container(&icns).expect("parse ICNS chunks");
        assert_eq!(chunks.len(), 5, "ICNS must contain 5 resolution chunks");

        let expected: [(&[u8; 4], u32); 5] = [
            (b"icp4", 16),
            (b"icp5", 32),
            (b"icp6", 64),
            (b"ic07", 128),
            (b"ic08", 256),
        ];
        for (chunk, (tag, dim)) in chunks.iter().zip(expected.iter()) {
            assert_eq!(&chunk.tag, *tag);
            let png = &icns[chunk.payload_offset..chunk.payload_offset + chunk.payload_len];
            assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
            let img = decode_png(png).expect("decode ICNS chunk PNG");
            assert_eq!((img.width, img.height), (*dim, *dim));
        }
    }

    #[test]
    fn scalable_svg_export_validates_strict_xml_across_masks_and_presets() {
        let mut doc = IconDocument::new();
        let svg = doc.render_svg_string();
        assert!(svg.starts_with("<?xml version=\"1.0\""));
        assert!(svg.contains("xmlns=\"http://www.w3.org/2000/svg\""));
        assert!(svg.contains("viewBox=\"0 0 64 64\""));

        let root = parse_xml(&svg).expect("parse SVG as strict XML");
        assert_eq!(root.local(), "svg");
        assert!(!root.find_all("clipPath").is_empty());
        assert!(!root.find_all("linearGradient").is_empty());
        assert!(root.find_all("rect").len() >= 15, "RLE artwork should emit crisp pixel rects");
        assert!(!root.find_all("circle").is_empty(), "accent badge vector circles present");

        // Switch to Circle + Radial Glow + no badge and re-validate XML
        doc.set_mask(MaskShape::Circle);
        doc.set_bg_preset(BgPreset::RadialGlow);
        doc.toggle_badge();
        let svg2 = doc.render_svg_string();
        let root2 = parse_xml(&svg2).expect("parse Circle/RadialGlow SVG");
        assert!(!root2.find_all("radialGradient").is_empty());
        assert!(root2.find_all("circle").len() >= 2);
    }

    #[test]
    fn platform_masks_and_backdrop_presets_produce_distinct_renders() {
        let mut doc = IconDocument::new();
        let mut renders = Vec::new();
        for mask in MaskShape::ALL {
            doc.set_mask(mask);
            doc.refresh_previews();
            renders.push(doc.previews.img_64.pixels.clone());
        }
        for i in 0..renders.len() {
            for j in (i + 1)..renders.len() {
                assert_ne!(renders[i], renders[j], "masks {i} and {j} must render distinctly");
            }
        }

        // Transparent preset must leave corners outside artwork transparent
        doc.set_mask(MaskShape::RawSquare);
        doc.set_bg_preset(BgPreset::Transparent);
        doc.clear_canvas_layer();
        doc.badge_enabled = false;
        doc.border_enabled = false;
        doc.shadow_enabled = false;
        doc.refresh_previews();
        assert_eq!(doc.previews.img_64.get(32, 32), 0);
    }

    #[test]
    fn emblem_library_stamps_all_ten_distinct_crisp_icons() {
        let mut doc = IconDocument::new();
        doc.set_swatch(9); // Sky Cyan
        let mut stamped = Vec::new();
        for kind in EmblemKind::ALL {
            doc.stamp_emblem_kind(kind);
            let count = doc.canvas.non_transparent_count();
            assert!(
                count >= 120,
                "emblem {:?} should cover >=120 pixels, got {count}",
                kind
            );
            stamped.push(doc.canvas.pixels.clone());
        }
        assert_eq!(stamped.len(), 10);
        for i in 0..stamped.len() {
            for j in (i + 1)..stamped.len() {
                assert_ne!(stamped[i], stamped[j], "emblems {i} and {j} must be distinct");
            }
        }
    }

    #[test]
    fn drawing_tools_symmetry_xy_transforms_and_24_level_undo_redo() {
        let mut doc = IconDocument::new();
        doc.new_blank_icon();
        assert_eq!(doc.canvas.non_transparent_count(), 0);

        // 1) Brush + 4-way X & Y symmetry
        doc.set_tool(Tool::Brush);
        doc.set_brush_size(1);
        doc.set_swatch(4); // Coral Red
        doc.toggle_sym_x();
        doc.toggle_sym_y();
        let coral = palette_rgba(4);
        doc.begin_canvas_press(10, 12);
        doc.finish_canvas_drag();
        assert_eq!(doc.canvas.get(10, 12), coral);
        assert_eq!(doc.canvas.get(53, 12), coral); // 63 - 10
        assert_eq!(doc.canvas.get(10, 51), coral); // 63 - 12
        assert_eq!(doc.canvas.get(53, 51), coral);

        // 2) Eraser removes mirrored points
        doc.set_tool(Tool::Eraser);
        doc.begin_canvas_press(10, 12);
        doc.finish_canvas_drag();
        assert_eq!(doc.canvas.get(10, 12), 0);
        assert_eq!(doc.canvas.get(53, 51), 0);

        // 3) Rect outline + Flood Fill inside rect (without symmetry)
        doc.toggle_sym_x();
        doc.toggle_sym_y();
        doc.fill_shapes = false;
        doc.set_tool(Tool::Rect);
        doc.set_swatch(7); // Emerald
        doc.begin_canvas_press(20, 20);
        doc.update_canvas_drag(40, 40);
        assert!(doc.finish_canvas_drag());
        assert_eq!(doc.canvas.get(20, 20), palette_rgba(7));
        assert_eq!(doc.canvas.get(30, 30), 0);

        doc.set_tool(Tool::FloodFill);
        doc.set_swatch(6); // Amber Gold
        doc.begin_canvas_press(30, 30);
        assert_eq!(doc.canvas.get(30, 30), palette_rgba(6));
        assert_eq!(doc.canvas.get(5, 5), 0);

        // 4) Line & Ellipse
        doc.set_tool(Tool::Line);
        doc.set_brush_size(2);
        doc.begin_canvas_press(4, 4);
        doc.update_canvas_drag(16, 16);
        assert!(doc.finish_canvas_drag());
        assert_ne!(doc.canvas.get(10, 10), 0);

        doc.fill_shapes = true;
        doc.set_tool(Tool::Ellipse);
        doc.begin_canvas_press(44, 44);
        doc.update_canvas_drag(56, 56);
        assert!(doc.finish_canvas_drag());
        assert_ne!(doc.canvas.get(50, 50), 0);

        // 5) Flip H, Flip V, Rotate 90 CW + Undo/Redo
        let before_rot = doc.canvas.pixels.clone();
        doc.rotate_90_cw();
        assert_ne!(doc.canvas.pixels, before_rot);
        assert!(doc.undo());
        assert_eq!(doc.canvas.pixels, before_rot);
        assert!(doc.redo());
        assert_ne!(doc.canvas.pixels, before_rot);

        // 6) Exact 24-level Undo stack cap
        for i in 0..30 {
            doc.set_swatch(i % 16);
            doc.set_tool(Tool::Brush);
            doc.set_brush_size(1);
            doc.begin_canvas_press((i as i32) % (CANVAS_SIZE as i32), 2);
            doc.finish_canvas_drag();
        }
        let mut undo_steps = 0usize;
        while doc.undo() {
            undo_steps += 1;
        }
        assert_eq!(undo_steps, 24, "must retain exactly 24 undo levels");
    }

    #[test]
    fn lossless_icon_json_roundtrip_preserves_pixels_and_style() {
        let mut doc = IconDocument::new();
        doc.set_mask(MaskShape::MacOsSquircle);
        doc.set_bg_preset(BgPreset::RadialGlow);
        doc.bg_primary = 0x1E1B4B;
        doc.bg_secondary = 0xEC4899;
        doc.border_enabled = false;
        doc.shadow_enabled = true;
        doc.badge_enabled = false;
        doc.grid_enabled = false;
        doc.sym_x = true;
        doc.sym_y = true;
        doc.fill_shapes = false;
        doc.set_brush_size(4);
        doc.set_swatch(11);
        doc.stamp_emblem_kind(EmblemKind::Shield);

        let json = doc.serialize_project_json();
        assert!(json.contains("\"format\": \"iconstudio-v1\""));
        assert!(json.contains("\"mask\": \"macos_squircle\""));

        let mut loaded = IconDocument::new();
        loaded.new_blank_icon();
        loaded.load_project_json_str(&json).expect("load .icon.json");

        assert_eq!(loaded.canvas.pixels, doc.canvas.pixels);
        assert_eq!(loaded.mask, MaskShape::MacOsSquircle);
        assert_eq!(loaded.bg_preset, BgPreset::RadialGlow);
        assert_eq!(loaded.bg_primary, 0x1E1B4B);
        assert_eq!(loaded.bg_secondary, 0xEC4899);
        assert!(!loaded.border_enabled);
        assert!(loaded.shadow_enabled);
        assert!(!loaded.badge_enabled);
        assert!(!loaded.grid_enabled);
        assert!(loaded.sym_x && loaded.sym_y);
        assert!(!loaded.fill_shapes);
        assert_eq!(loaded.brush_size, 4);
        assert_eq!(loaded.swatch_idx, 11);
    }

    #[test]
    fn semantic_tree_invariants_and_full_agent_workflow() {
        let mut doc = IconDocument::new();
        let mut fs = MemoryFs::new();

        let tree = build_semantic_tree(&doc);
        tree.assert_valid(WIN_W, WIN_H);
        let interactive_count = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            interactive_count >= 50,
            "expected >= 50 labeled interactive controls, got {interactive_count}"
        );
        assert!(tree.len() <= app_semantic::MAX_NODES);

        // Exercise tools, brush size, swatches, emblems, masks, presets, toggles, undo/redo
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TOOL_BASE + 3, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.tool, Tool::Line);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_BRUSH_SIZE_BASE + 2, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.brush_size, 4);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SWATCH_BASE + 6, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.swatch_idx, 6);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EMBLEM_BASE + 4, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.last_emblem, Some(EmblemKind::Star));
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_MASK_BASE + 1, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.mask, MaskShape::MacOsSquircle);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_BG_PRESET_BASE + 2, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.bg_preset, BgPreset::RadialGlow);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SYM_X, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SYM_Y, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_GRID, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_BORDER, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SHADOW, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_BADGE, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CLEAR, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);

        // Set path + Save + Export ICO, ICNS, SVG, PNG 256, 7-size PNG pack + Load
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_PATH_INPUT,
                SemanticAction::SetValue("/home/brand/icon.icon.json")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SAVE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_ICO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_ICNS, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_SVG, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PNG256, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PACK, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LOAD, SemanticAction::Invoke), SemanticOutcome::Ok);

        assert!(fs.read_file("/home/brand/icon.icon.json", 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/brand/app.ico", 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/brand/app.icns", 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/brand/icon.svg", 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/brand/icon_256.png", 1024 * 1024).is_ok());
        for &sz in &PREVIEW_SIZES {
            let p = alloc::format!("/home/brand/icon_{sz}.png");
            assert!(fs.read_file(&p, 1024 * 1024).is_ok(), "missing pack file {p}");
        }

        build_semantic_tree(&doc).assert_valid(WIN_W, WIN_H);
    }

    #[test]
    fn write_verified_v06_interop_artifacts() {
        let doc = IconDocument::new();
        let dir = std::path::Path::new("/tmp/fmos_interop_v06/iconstudio");
        std::fs::create_dir_all(dir).expect("create interop output dir");

        let ico = doc.render_ico_bytes();
        let icns = doc.render_icns_bytes();
        let svg = doc.render_svg_string();
        let png256 = doc.render_png_256_bytes();
        let proj = doc.serialize_project_json();

        std::fs::write(dir.join("app.ico"), &ico).expect("write app.ico");
        std::fs::write(dir.join("app.icns"), &icns).expect("write app.icns");
        std::fs::write(dir.join("icon.svg"), svg.as_bytes()).expect("write icon.svg");
        std::fs::write(dir.join("icon_256.png"), &png256).expect("write icon_256.png");
        std::fs::write(dir.join("icon.icon.json"), proj.as_bytes()).expect("write icon.icon.json");

        assert!(dir.join("app.ico").is_file());
        assert!(dir.join("app.icns").is_file());
        assert!(dir.join("icon.svg").is_file());
        assert!(dir.join("icon_256.png").is_file());
        assert!(dir.join("icon.icon.json").is_file());
    }

    #[test]
    fn semantic_v3_tree_commands_set_value_fallback_scroll_and_adjust() {
        let mut doc = IconDocument::new();
        let mut fs = MemoryFs::new();

        // 1. Validate Semantic Control v3 invariants & roles/parent links
        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        let ctl = tree.find(NID_APP_CTL).expect("NID_APP_CTL missing");
        assert_eq!(ctl.role, Role::Command);
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        assert_ne!(ctl.states & CAP_SET_VALUE, 0);
        assert_eq!(tree.find(NID_CANVAS).unwrap().role, Role::Canvas);
        assert_eq!(tree.find(NID_BRUSH_SLIDER).unwrap().role, Role::Slider);
        assert_eq!(tree.find(NID_PREVIEW_STRIP).unwrap().role, Role::ScrollArea);
        assert_eq!(tree.find(NID_SWATCH_BASE).unwrap().parent_id, NID_PALETTE_LIST);
        assert_eq!(tree.find(NID_EMBLEM_BASE).unwrap().parent_id, NID_EMBLEM_LIST);

        // 2. Pixel, shape, flood-fill, color, brush, emblem, mask, backdrop, theme, transforms
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("new")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.canvas.non_transparent_count(), 0);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("brush 1")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.brush_size, 1);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("pixel x=10 y=12 color=4")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.canvas.get(10, 12), palette_rgba(4));

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::SetValue("draw rect x1=20 y1=20 x2=36 y2=36 color=7")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.canvas.get(28, 28), palette_rgba(7));

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("fill.flood x=28 y=28")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("emblem shield")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.last_emblem, Some(EmblemKind::Shield));
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("mask circle")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.mask, MaskShape::Circle);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("backdrop radial")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.bg_preset, BgPreset::RadialGlow);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("theme 2")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.theme_idx, 2);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("transform rot90")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("nudge dx=2 dy=-1")
            ),
            SemanticOutcome::Ok
        );

        // Toggle flags via commands
        for cmd in [
            "grid off",
            "sym_x on",
            "sym_y on",
            "fill_shapes off",
            "border off",
            "shadow off",
            "badge off",
            "bg.primary 9",
            "bg.secondary 13",
            "bg.swap",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "command failed: {cmd}"
            );
        }

        // Scroll & Adjust on NID_BRUSH_SLIDER, NID_CANVAS, NID_PREVIEW_STRIP
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BRUSH_SLIDER, SemanticAction::Adjust("inc")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.brush_size, 2);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BRUSH_SLIDER, SemanticAction::Adjust("max")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.brush_size, 4);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::Scroll("right")),
            SemanticOutcome::Ok
        );
        let prev_mask = doc.mask;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PREVIEW_STRIP, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_ne!(doc.mask, prev_mask);
        let prev_theme = doc.theme_idx;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PREVIEW_STRIP, SemanticAction::Adjust("inc")),
            SemanticOutcome::Ok
        );
        assert_ne!(doc.theme_idx, prev_theme);

        // Save, Load, Export ICO/ICNS/SVG/PNG256/pack via NID_APP_CTL
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("save /home/v3_icon.icon.json")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("load /home/v3_icon.icon.json")
            ),
            SemanticOutcome::Ok
        );
        for fmt in ["ico", "icns", "svg", "png256", "pack"] {
            assert_eq!(
                handle_semantic_act(
                    &mut doc,
                    &mut fs,
                    NID_APP_CTL,
                    SemanticAction::Command(&format!("export {fmt}"))
                ),
                SemanticOutcome::Ok
            );
        }
        assert!(fs.read_file("/home/app.ico", 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/app.icns", 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/icon.svg", 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/icon_256.png", 1024 * 1024).is_ok());

        // help, schema, status & malformed commands
        for verb in ["help", "schema", "status"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(verb)),
                SemanticOutcome::Ok
            );
        }
        for bad in [
            "",
            "unknown_verb",
            "pixel x=99 y=99",
            "tool laser",
            "mask hexagon",
            "backdrop neon",
            "export bmp",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {bad:?}"
            );
        }

        build_semantic_tree(&doc).assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_logger_bounded_redacted_and_dispatch_logged() {
        let mut doc = IconDocument::new();
        let mut fs = MemoryFs::new();
        assert!(
            doc.sem_log.entries().iter().any(|e| e.verb == "app.start"),
            "app.start lifecycle log must be recorded on startup"
        );
        let tree = build_semantic_tree(&doc);
        let mut dispatch_log =
            core::mem::replace(&mut doc.sem_log, SemanticLogger::new("iconstudio"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            55,
            Some(SemanticAction::SetValue("emblem bolt")),
            &mut dispatch_log,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        let inner = core::mem::replace(&mut doc.sem_log, dispatch_log);
        merge_semantic_log(&mut doc.sem_log, &inner, 55);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.last_emblem, Some(EmblemKind::Bolt));
        assert!(doc.sem_log.entries().iter().any(|e| e.kind == LogKind::Cmd));

        assert_logger_bounded_and_redacted(&mut doc.sem_log);
    }

    #[test]
    fn semantic_schema_json_valid_bounded_and_synced() {
        let doc = IconDocument::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"iconstudio\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "missing command verb {}", cmd.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&IconDocument::new())"
        );
    }
}
