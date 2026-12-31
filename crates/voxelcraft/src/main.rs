//! VoxelCraft — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! 3D voxel modeling studio (MagicaVoxel style, pure integer fixed-point engine).
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod formats;
mod layout;
mod model;
mod presets;
mod renderer;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = engine::VoxelDocument::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use app_semantic::{SemanticAction, SemanticOutcome, ST_INTERACTIVE};
    use studio_io::{decode_image, FsBackend, MemoryFs};

    use crate::engine::{
        VoxelDocument, DEFAULT_JSON_PATH, DEFAULT_MTL_PATH, DEFAULT_OBJ_PATH, DEFAULT_PNG_PATH,
        DEFAULT_VOX_PATH, MAX_UNDO,
    };
    use crate::formats::{
        decode_project_json, decode_vox, encode_project_json, encode_vox, export_obj_mtl,
        VoxelProjectJson,
    };
    use crate::layout::{hit_ui, UiTarget, VIEWPORT_H, VIEWPORT_W, WIN_H, WIN_W};
    use crate::model::{
        DEFAULT_PALETTE, EMISSIVE_GOLD_IDX, Face, GRID_DIM, PALETTE_LEN, Pitch, Preset, Tool,
        VoxelGrid, Zoom,
    };
    use crate::presets::build_preset;
    use crate::renderer::{render_scene, RenderBuffers, RenderOptions};
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, NID_AO_SHADING, NID_CLEAR_GRID, NID_EXPORT_OBJ,
        NID_EXPORT_PNG, NID_EXPORT_VOX, NID_FLIP_X, NID_FLIP_Z, NID_GRID, NID_INSP_IMPORT_VOX,
        NID_LOAD, NID_PATH_INPUT, NID_PITCH_ISO, NID_PITCH_LOW, NID_PITCH_TOP, NID_PRESET_BASE,
        NID_REDO, NID_RESET_CAM, NID_ROTATE_MODEL, NID_SAVE, NID_SLICE_DEC, NID_SLICE_GUIDE,
        NID_SLICE_INC, NID_SWATCH_BASE, NID_SYM_X, NID_SYM_Z, NID_TOOL_BASE, NID_UNDO,
        NID_VIEWPORT, NID_YAW_LEFT, NID_YAW_RIGHT, NID_ZOOM_1X, NID_ZOOM_2X,
    };

    #[test]
    fn showcase_watchtower_and_all_presets_are_rich_and_distinct() {
        let doc = VoxelDocument::new();
        assert_eq!(doc.active_preset, Preset::CastleTower);
        assert_eq!(doc.yaw_idx, 1, "must start at 45 deg classic isometric 3/4 view");
        assert_eq!(doc.pitch, Pitch::Iso);
        assert_eq!(doc.zoom, Zoom::X1);
        assert!(doc.ao_shading);
        assert!(doc.show_grid);
        assert!(doc.show_slice_guide);
        assert!(!doc.render_dirty, "initial showcase must be pre-rendered in cache");

        let tower_count = doc.grid.voxel_count();
        assert!(
            tower_count >= 500 && tower_count <= 2500,
            "Fantasy Watchtower Island should be detailed ({tower_count} voxels)"
        );
        // Must contain glowing gold window, pine foliage, waterfall cyan/water, and battlements
        assert!(doc.grid.cells.contains(&EMISSIVE_GOLD_IDX), "missing glowing gold window");
        assert!(doc.grid.cells.contains(&9), "missing emerald moss/pine");
        assert!(doc.grid.cells.contains(&12), "missing sky-cyan waterfall");
        assert!(doc.grid.cells.contains(&15), "missing crimson banner");

        let mech = build_preset(Preset::CyberMech);
        let tree = build_preset(Preset::FloatingTree);
        let blank = build_preset(Preset::BlankGrid);
        assert!(mech.voxel_count() >= 300, "Cyber Mech too sparse: {}", mech.voxel_count());
        assert!(tree.voxel_count() >= 250, "Floating Tree too sparse: {}", tree.voxel_count());
        assert_eq!(blank.voxel_count(), 0);
        assert_ne!(doc.grid.cells, mech.cells);
        assert_ne!(doc.grid.cells, tree.cells);
    }

    #[test]
    fn attach_erase_paint_symmetry_box_fill_layer_fill_and_24_level_undo_redo() {
        let mut doc = VoxelDocument::new();
        doc.load_preset(Preset::BlankGrid);
        assert_eq!(doc.grid.voxel_count(), 0);

        // Mirror X + Mirror Z 4-way symmetry attach
        doc.toggle_sym_x();
        doc.toggle_sym_z();
        doc.set_swatch(13); // Glow Gold (#14)
        doc.push_undo();
        let added = doc.set_voxel_sym(2, 3, 4, doc.active_color_u8());
        assert_eq!(added, 4);
        assert_eq!(doc.grid.get(2, 3, 4), 14);
        assert_eq!(doc.grid.get(13, 3, 4), 14);
        assert_eq!(doc.grid.get(2, 3, 11), 14);
        assert_eq!(doc.grid.get(13, 3, 11), 14);

        // Paint existing voxels with symmetry
        doc.push_undo();
        let painted = doc.paint_voxel_sym(2, 3, 4, 15);
        assert_eq!(painted, 4);
        assert_eq!(doc.grid.get(13, 3, 11), 15);
        // Painting empty cell does nothing
        assert_eq!(doc.paint_voxel_sym(0, 0, 0, 15), 0);

        // Erase with symmetry
        doc.push_undo();
        let erased = doc.set_voxel_sym(2, 3, 4, 0);
        assert_eq!(erased, 4);
        assert_eq!(doc.grid.voxel_count(), 0);

        // Disable symmetry, test Box Fill and Layer Fill
        doc.toggle_sym_x();
        doc.toggle_sym_z();
        let box_n = doc.apply_box_fill(1, 0, 1, 3, 1, 3, 2);
        assert_eq!(box_n, 3 * 2 * 3); // 18 voxels
        assert_eq!(doc.grid.voxel_count(), 18);

        // Layer Fill on Y=0 inside the 3x3 slab changes all 9 connected stone cells to moss (#9)
        let layer_n = doc.apply_layer_fill(2, 0, 2, 9);
        assert_eq!(layer_n, 9);
        assert_eq!(doc.grid.get(1, 0, 1), 9);
        assert_eq!(doc.grid.get(1, 1, 1), 2, "Y=1 layer must remain untouched");

        // Undo & Redo restore exact states
        assert!(doc.undo());
        assert_eq!(doc.grid.get(1, 0, 1), 2);
        assert!(doc.redo());
        assert_eq!(doc.grid.get(1, 0, 1), 9);

        // Verify 24-level undo cap
        for i in 0..(MAX_UNDO + 6) {
            doc.push_undo();
            doc.grid.set((i % GRID_DIM) as i32, 8, 8, ((i % PALETTE_LEN) + 1) as u8);
        }
        let mut undone = 0;
        while doc.undo() {
            undone += 1;
        }
        assert_eq!(undone, MAX_UNDO, "undo history must cap cleanly at {MAX_UNDO} levels");
    }

    #[test]
    fn pure_integer_3d_renderer_picking_buffer_and_direct_viewport_clicks() {
        let mut doc = VoxelDocument::new();
        doc.ensure_rendered();
        assert_eq!(doc.buffers.image.width, VIEWPORT_W);
        assert_eq!(doc.buffers.image.height, VIEWPORT_H);

        // Verify substantial solid voxel coverage in picking buffer for Fantasy Watchtower Island
        let voxel_pixels = doc
            .buffers
            .pick
            .iter()
            .filter(|&&raw| crate::renderer::PickHit::unpack(raw).is_some_and(|h| h.is_voxel))
            .count();
        assert!(
            voxel_pixels > 15_000,
            "3D Watchtower should occupy substantial viewport pixels (got {voxel_pixels})"
        );

        // Render across all 8 yaw angles, all 3 pitches, 2 zooms, and AO ON vs Flat
        let mut buffers = RenderBuffers::new(VIEWPORT_W, VIEWPORT_H);
        let mut hashes = BTreeSet::new();
        for yaw in 0..8u8 {
            for pitch in [Pitch::Low, Pitch::Iso, Pitch::TopDown] {
                let opts = RenderOptions {
                    yaw_idx: yaw,
                    pitch,
                    zoom: Zoom::X1,
                    y_slice: 4,
                    show_grid: true,
                    show_slice_guide: true,
                    ao_shading: true,
                    draw_gizmo: true,
                    box_anchor: None,
                };
                render_scene(&doc.grid, &doc.palette, opts, &mut buffers);
                // Sample deterministic fingerprint of rendered image
                let mut h: u64 = 0xcbf2_9ce4_8422_2325;
                for &px in buffers.image.pixels.iter().step_by(37) {
                    h ^= px as u64;
                    h = h.wrapping_mul(0x0000_0100_0000_01b3);
                }
                hashes.insert(h);
            }
        }
        assert_eq!(
            hashes.len(),
            24,
            "all 8 yaw x 3 pitch camera angles must produce visually distinct renders"
        );

        // Verify AO Shading ON vs Flat produces distinct shaded pixels
        let mut ao_buf = RenderBuffers::new(VIEWPORT_W, VIEWPORT_H);
        let mut flat_buf = RenderBuffers::new(VIEWPORT_W, VIEWPORT_H);
        render_scene(&doc.grid, &doc.palette, doc.render_options(), &mut ao_buf);
        let mut flat_opts = doc.render_options();
        flat_opts.ao_shading = false;
        render_scene(&doc.grid, &doc.palette, flat_opts, &mut flat_buf);
        assert_ne!(ao_buf.image.pixels, flat_buf.image.pixels);

        // Test clicking directly on an empty Blank Grid floor via picking buffer
        doc.load_preset(Preset::BlankGrid);
        doc.set_y_slice(2);
        doc.ensure_rendered();
        let center_pt = doc.last_proj.project_corner(8, 2, 8);
        let before = doc.grid.voxel_count();
        doc.set_tool(Tool::Attach);
        doc.set_swatch(11); // Sky Cyan (#12)
        assert!(
            doc.click_viewport(center_pt.0, center_pt.1, false),
            "clicking Y-slice grid should attach a voxel"
        );
        assert_eq!(doc.grid.voxel_count(), before + 1);
        doc.ensure_rendered();

        // Find the rendered solid pixel of the newly placed voxel and test Paint, Eyedropper, Erase
        let (sx, sy) = doc
            .buffers
            .pick
            .iter()
            .enumerate()
            .find_map(|(idx, &raw)| {
                let hit = crate::renderer::PickHit::unpack(raw)?;
                if hit.is_voxel {
                    Some(((idx % VIEWPORT_W as usize) as i32, (idx / VIEWPORT_W as usize) as i32))
                } else {
                    None
                }
            })
            .expect("newly attached voxel must appear in picking buffer");

        doc.set_tool(Tool::Paint);
        doc.set_swatch(14); // Crimson (#15)
        assert!(doc.click_viewport(sx, sy, false));
        doc.set_swatch(0);
        doc.set_tool(Tool::Eyedropper);
        assert!(doc.click_viewport(sx, sy, false));
        assert_eq!(doc.active_swatch, 14, "Eyedropper must sample painted Crimson swatch");

        // Right-click quick erase removes the voxel
        assert!(doc.click_viewport(sx, sy, true));
        assert_eq!(doc.grid.voxel_count(), 0);
    }

    #[test]
    fn magicavoxel_vox_v150_binary_encode_decode_lossless_roundtrip() {
        let doc = VoxelDocument::new();
        let bytes = encode_vox(&doc.grid, &doc.palette);

        // Verify authentic MagicaVoxel v150 binary header & chunk tags
        assert_eq!(&bytes[0..4], b"VOX ");
        assert_eq!(u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]), 150);
        assert_eq!(&bytes[8..12], b"MAIN");
        assert!(bytes.windows(4).any(|w| w == b"SIZE"));
        assert!(bytes.windows(4).any(|w| w == b"XYZI"));
        assert!(bytes.windows(4).any(|w| w == b"RGBA"));

        // Lossless decode round-trip of all 4096 cells AND all 16 RGB palette colors
        let decoded = decode_vox(&bytes).expect("valid vox decode");
        assert_eq!(decoded.src_dims, (16, 16, 16));
        assert_eq!(decoded.voxel_count, doc.grid.voxel_count());
        assert_eq!(decoded.grid, doc.grid, ".vox voxel grid round-trip must be 100% lossless");
        for i in 0..PALETTE_LEN {
            assert_eq!(
                (decoded.palette[i].r, decoded.palette[i].g, decoded.palette[i].b),
                (doc.palette[i].r, doc.palette[i].g, doc.palette[i].b),
                "palette entry {i} RGB mismatch"
            );
        }

        // Verify MemoryFs export/import workflow
        let mut fs = MemoryFs::new();
        let mut doc2 = VoxelDocument::new();
        let written = doc2.export_vox_to_fs(&mut fs).expect("export .vox");
        assert_eq!(written, bytes.len());
        let saved_vox = fs.read_file(DEFAULT_VOX_PATH, 2 * 1024 * 1024).unwrap();
        assert_eq!(saved_vox, bytes);
        doc2.load_preset(Preset::BlankGrid);
        assert_eq!(doc2.grid.voxel_count(), 0);
        let imported = doc2.import_vox_from_fs(&fs).expect("import .vox");
        assert_eq!(imported, doc.grid.voxel_count());
        assert_eq!(doc2.grid, doc.grid);
    }

    #[test]
    fn wavefront_obj_mtl_face_culling_and_png_and_json_roundtrip_via_memory_fs() {
        // 1. Exact face-culling verification on a 2x1x1 pair of adjacent voxels:
        //    2 cubes have 12 faces total, 2 internal shared faces culled -> EXACTLY 10 exposed quads!
        let mut pair = VoxelGrid::new_empty();
        pair.set(4, 4, 4, 2);
        pair.set(5, 4, 4, 14);
        assert_eq!(pair.exposed_face_count(), 10);
        let obj_pair = export_obj_mtl(&pair, &DEFAULT_PALETTE, "model.mtl");
        assert_eq!(obj_pair.quad_count, 10, "shared internal face must be culled");
        assert_eq!(obj_pair.vertex_count, 12, "deduplicated vertices for 2x1x1 block = 12");
        assert!(obj_pair.obj_text.contains("mtllib model.mtl"));
        assert!(obj_pair.obj_text.contains("vn 0 1 0"));
        assert!(obj_pair.obj_text.contains("usemtl mat_2"));
        assert!(obj_pair.obj_text.contains("usemtl mat_14"));
        assert!(obj_pair.mtl_text.contains("newmtl mat_2"));
        assert!(obj_pair.mtl_text.contains("newmtl mat_14"));

        // 2. Full Watchtower OBJ+MTL, High-Res PNG, and .voxel.json round-trip via MemoryFs
        let mut doc = VoxelDocument::new();
        let mut fs = MemoryFs::new();

        let (verts, quads) = doc.export_obj_to_fs(&mut fs).expect("export .obj+.mtl");
        assert_eq!(quads, doc.grid.exposed_face_count());
        assert!(verts > 200 && quads > 400);
        let obj_bytes = fs.read_file(DEFAULT_OBJ_PATH, 4 * 1024 * 1024).unwrap();
        let mtl_bytes = fs.read_file(DEFAULT_MTL_PATH, 1024 * 1024).unwrap();
        assert!(core::str::from_utf8(&obj_bytes).unwrap().contains("usemtl mat_"));
        assert!(core::str::from_utf8(&mtl_bytes).unwrap().contains("Kd "));

        let png_len = doc.export_png_to_fs(&mut fs).expect("export PNG");
        assert!(png_len > 2000);
        let png_bytes = fs.read_file(DEFAULT_PNG_PATH, 4 * 1024 * 1024).unwrap();
        let dec_img = decode_image(&png_bytes).expect("PNG must decode cleanly");
        assert_eq!((dec_img.width, dec_img.height), (400, 350));

        // JSON save/load lossless round-trip
        doc.orbit_yaw(2);
        doc.set_pitch(Pitch::TopDown);
        doc.set_zoom(Zoom::X2);
        doc.toggle_sym_x();
        let orig_grid = doc.grid.clone();
        let json_len = doc.save_json_to_fs(&mut fs).expect("save .voxel.json");
        assert!(json_len > 500);
        let json_raw = fs.read_file(DEFAULT_JSON_PATH, 2 * 1024 * 1024).unwrap();
        let parsed = decode_project_json(core::str::from_utf8(&json_raw).unwrap()).unwrap();
        assert_eq!(parsed.grid, orig_grid);
        assert_eq!(parsed.yaw_idx, 3);
        assert_eq!(parsed.pitch, Pitch::TopDown);
        assert_eq!(parsed.zoom, Zoom::X2);
        assert!(parsed.sym_x);

        // Reload via doc.load_json_from_fs
        doc.load_preset(Preset::BlankGrid);
        assert_eq!(doc.grid.voxel_count(), 0);
        doc.load_json_from_fs(&fs).expect("load .voxel.json");
        assert_eq!(doc.grid, orig_grid);
        assert_eq!(doc.yaw_idx, 3);

        // Also test standalone encode_project_json
        let txt = encode_project_json(&VoxelProjectJson {
            grid: pair.clone(),
            palette: DEFAULT_PALETTE,
            yaw_idx: 0,
            pitch: Pitch::Low,
            zoom: Zoom::X1,
            y_slice: 2,
            sym_x: false,
            sym_z: true,
            show_grid: true,
            show_slice_guide: false,
            ao_shading: true,
        });
        let back = decode_project_json(&txt).unwrap();
        assert_eq!(back.grid, pair);
        assert!(back.sym_z);
        assert!(!back.show_slice_guide);
    }

    #[test]
    fn semantic_tree_invariants_and_full_action_dispatch() {
        let mut doc = VoxelDocument::new();
        let mut fs = MemoryFs::new();
        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);

        let total_nodes = tree.len();
        let interactive_nodes = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            total_nodes <= 96,
            "semantic tree must stay <= 96 nodes (got {total_nodes})"
        );
        assert!(
            (35..=80).contains(&interactive_nodes),
            "interactive controls must be in 35..=80 (got {interactive_nodes})"
        );

        // Verify no two toolbar/rail/inspector button rects overlap
        let buttons: Vec<_> = tree
            .nodes()
            .iter()
            .filter(|n| n.id != NID_VIEWPORT && n.id != crate::semantic::NID_STATUS && n.id != crate::semantic::NID_STATS)
            .collect();
        for i in 0..buttons.len() {
            for j in (i + 1)..buttons.len() {
                assert!(
                    buttons[i].rect.intersect(buttons[j].rect).is_empty(),
                    "overlapping semantic rects: {} ('{}') {:?} vs {} ('{}') {:?}",
                    buttons[i].id,
                    buttons[i].label,
                    buttons[i].rect,
                    buttons[j].id,
                    buttons[j].label,
                    buttons[j].rect
                );
            }
        }

        // Exercise semantic actions across camera, tools, presets, symmetry, viewport commands, and I/O
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_YAW_RIGHT, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.yaw_idx, 2);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_YAW_LEFT, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.yaw_idx, 1);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PITCH_TOP, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.pitch, Pitch::TopDown);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PITCH_LOW, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.pitch, Pitch::Low);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PITCH_ISO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.pitch, Pitch::Iso);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_2X, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.zoom, Zoom::X2);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_1X, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.zoom, Zoom::X1);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SYM_X, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(doc.sym_x);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SYM_Z, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(doc.sym_z);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_GRID, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!doc.show_grid);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SLICE_GUIDE, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!doc.show_slice_guide);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_AO_SHADING, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!doc.ao_shading);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TOOL_BASE + 2, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.tool, Tool::Paint);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SLICE_INC, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.y_slice, 5);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SLICE_DEC, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.y_slice, 4);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SWATCH_BASE + 15, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.active_swatch, 15);

        // Presets + model ops + clear + undo/redo
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PRESET_BASE + 1, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.active_preset, Preset::CyberMech);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ROTATE_MODEL, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_FLIP_X, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_FLIP_Z, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CLEAR_GRID, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.grid.voxel_count(), 0);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert!(doc.grid.voxel_count() > 200);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.grid.voxel_count(), 0);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_RESET_CAM, SemanticAction::Invoke), SemanticOutcome::Ok);

        // Direct viewport semantic scripting commands
        doc.sym_x = false;
        doc.sym_z = false;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_VIEWPORT, SemanticAction::SetValue("box 2 0 2 4 2 4 14")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.grid.voxel_count(), 27);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_VIEWPORT, SemanticAction::SetValue("erase 3 1 3")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.grid.voxel_count(), 26);

        // Semantic I/O round-trips
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PATH_INPUT, SemanticAction::SetValue("/home/test.voxel.json")),
            SemanticOutcome::Ok
        );
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SAVE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_VOX, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_OBJ, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PNG, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CLEAR_GRID, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_INSP_IMPORT_VOX, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.grid.voxel_count(), 26);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LOAD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.grid.voxel_count(), 26);

        // Hit-test sanity on viewport & toolbar
        assert_eq!(hit_ui(400, 300), Some(UiTarget::Viewport));
        assert_eq!(hit_ui(120, 48), Some(UiTarget::ExportVox));
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, 9999, SemanticAction::Invoke), SemanticOutcome::NotFound);

        // Verify Face::ALL normal symmetry
        assert_eq!(Face::PosY.normal(), (0, 1, 0));
    }

    #[test]
    fn model_transforms_box_fill_two_click_and_error_handling() {
        let mut doc = VoxelDocument::new();
        let orig = doc.grid.clone();

        // 4 x 90-degree Y rotations return exact original grid
        for _ in 0..4 {
            doc.rotate_model_y();
        }
        assert_eq!(doc.grid, orig, "4x rotate_y_90 must be identity");

        // Double Flip X and Double Flip Z return exact original grid
        doc.flip_model_x();
        assert_ne!(doc.grid, orig);
        doc.flip_model_x();
        assert_eq!(doc.grid, orig);
        doc.flip_model_z();
        assert_ne!(doc.grid, orig);
        doc.flip_model_z();
        assert_eq!(doc.grid, orig);

        // Two-click Box Fill workflow on Blank Grid via picking buffer
        doc.load_preset(Preset::BlankGrid);
        doc.set_y_slice(1);
        doc.set_tool(Tool::BoxFill);
        doc.set_swatch(12); // Amber Gold (#13)
        doc.ensure_rendered();
        let p1 = doc.last_proj.project_corner(6, 1, 6);
        let p2 = doc.last_proj.project_corner(9, 1, 9);
        assert!(doc.click_viewport(p1.0, p1.1, false));
        assert!(doc.box_anchor.is_some(), "first click must set Box Fill anchor");
        assert!(doc.click_viewport(p2.0, p2.1, false));
        assert!(doc.box_anchor.is_none(), "second click must commit Box Fill");
        assert!(doc.grid.voxel_count() >= 4);

        // Viewport semantic slice command + malformed .vox error handling
        assert!(doc.exec_viewport_command("slice 7").is_ok());
        assert_eq!(doc.y_slice, 7);
        assert!(decode_vox(b"NOT_A_VOX_FILE").is_err());
        assert!(decode_project_json("{}").is_err());
    }
}
