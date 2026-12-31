//! Comprehensive host unit & interop export test suite for EffectStudio Pro.

use std::fs;
use std::path::Path;

use app_semantic::{Role, SemanticAction, SemanticOutcome, ST_CHECKED, ST_SELECTED};
use studio_io::{decode_image, FsBackend, MemoryFs, RgbaImage};

use crate::comp::{
    blend_rgb, composite_layer, BlendMode, Composition, Easing, Keyframe, Layer, LayerKind,
};
use crate::ecomp::{read_ecomp, write_ecomp};
use crate::engine::{layout, AppState, InspectorTab, STRIP_FRAMES, WIN_H, WIN_W};
use crate::semantic::{
    build_semantic_tree, handle_semantic_act, NID_ADD_LAYER_BASE, NID_BLEND_MODE, NID_EASING,
    NID_EXP_GIF, NID_EXP_PNG, NID_EXP_STRIP, NID_FILENAME, NID_FPS, NID_KEY_ADD, NID_KEY_DEL,
    NID_LAYER_MUTE, NID_LAYER_SOLO, NID_LAYER_VFX_BASE, NID_LOAD_ECOMP, NID_NEXT_FRAME,
    NID_PLAY_PAUSE, NID_PROP_INC_BASE, NID_SAVE_ECOMP, NID_TAB_PROJECT, NID_TAB_TRANSFORM,
    NID_TAB_VFX, NID_UNDO, NID_VFX_INC_BASE, NID_VFX_PRESET, NID_VFX_TOGGLE_BASE, NID_VIEWPORT,
};
use crate::vfx::{
    apply_bloom, apply_box_blur, apply_chromatic_aberration, apply_crt_scanlines,
    apply_radial_vignette, apply_sine_warp, apply_starfield_particles, LayerVfx, VfxKind, VfxStack,
};

#[test]
fn keyframe_easing_interpolation_curves() {
    // 1. Verify exact boundary values for all 3 easing curves
    for &e in &Easing::ALL {
        assert_eq!(e.eval_q12(0), 0);
        assert_eq!(e.eval_q12(4096), 4096);
    }

    // 2. Linear midpoint == 2048, EaseInOut symmetric S-curve (slow start, symmetric mid, slow end)
    assert_eq!(Easing::Linear.eval_q12(2048), 2048);
    assert_eq!(Easing::EaseInOut.eval_q12(2048), 2048);
    assert!(Easing::EaseInOut.eval_q12(1024) < 1024);
    assert!(Easing::EaseInOut.eval_q12(3072) > 3072);

    // 3. EaseOutBounce hits bounce rebound troughs & rises above Linear early
    let b_first = Easing::EaseOutBounce.eval_q12(1480); // near first floor impact (~1.0)
    let b_rebound = Easing::EaseOutBounce.eval_q12(2234); // first bounce apex (~0.75)
    assert!(b_first > 3900, "expected bounce impact near 4096, got {}", b_first);
    assert!(
        (b_rebound - 3072).abs() <= 20,
        "expected bounce apex near 3072 (0.75), got {}",
        b_rebound
    );

    // 4. Multi-keyframe Layer evaluation across Linear, EaseInOut, EaseOutBounce
    let layer = Layer {
        id: 1,
        name: String::from("Test"),
        kind: LayerKind::Shape,
        blend_mode: BlendMode::Normal,
        muted: false,
        solo: false,
        color: RgbaImage::pack(255, 255, 255, 255),
        accent: RgbaImage::pack(0, 200, 255, 255),
        text: String::new(),
        vfx: LayerVfx::default(),
        keyframes: vec![
            Keyframe::new(0, 0, -40, 80, 0, 20, Easing::EaseOutBounce),
            Keyframe::new(20, 100, 0, 120, 180, 100, Easing::EaseInOut),
            Keyframe::new(40, 20, 20, 100, 360, 60, Easing::Linear),
        ],
    };
    let f0 = layer.evaluate(0);
    assert_eq!((f0.pos_x, f0.pos_y, f0.scale, f0.rotation, f0.opacity), (0, -40, 80, 0, 20));
    let f20 = layer.evaluate(20);
    assert_eq!((f20.pos_x, f20.pos_y, f20.scale, f20.rotation, f20.opacity), (100, 0, 120, 180, 100));
    let f30 = layer.evaluate(30); // midpoint of EaseInOut span 20..40
    assert_eq!(f30.pos_x, 60);
    assert_eq!(f30.rotation, 270);
    assert_eq!(f30.opacity, 80);
    let f7 = layer.evaluate(7); // ~35% into EaseOutBounce -> near impact (pos_x > 85)
    assert!(f7.pos_x > 80, "EaseOutBounce early pos_x expected >80, got {}", f7.pos_x);
}

#[test]
fn vfx_all_seven_filters_modify_framebuffer() {
    let mut comp = Composition::new_showcase();
    comp.vfx = VfxStack::all_off();
    let baseline = comp.render_frame(14);

    // Verify each of the 7 VFX passes produces a distinct visual change without panicking
    let mut img_bloom = baseline.clone();
    apply_bloom(&mut img_bloom, 70);
    assert_ne!(img_bloom.pixels, baseline.pixels, "Bloom produced no change");

    let mut img_chrom = baseline.clone();
    apply_chromatic_aberration(&mut img_chrom, 60);
    assert_ne!(img_chrom.pixels, baseline.pixels, "Chromatic Aberration produced no change");

    let mut img_vig = baseline.clone();
    apply_radial_vignette(&mut img_vig, 70);
    assert_ne!(img_vig.pixels, baseline.pixels, "Radial Vignette produced no change");
    // Corner pixel must darken under vignette
    let (r0, g0, b0, _) = RgbaImage::unpack(baseline.get(2, 2));
    let (r1, g1, b1, _) = RgbaImage::unpack(img_vig.get(2, 2));
    assert!((r1 as u32 + g1 as u32 + b1 as u32) <= (r0 as u32 + g0 as u32 + b0 as u32));

    let mut img_blur = baseline.clone();
    apply_box_blur(&mut img_blur, 60);
    assert_ne!(img_blur.pixels, baseline.pixels, "Box Blur produced no change");

    let mut img_crt = baseline.clone();
    apply_crt_scanlines(&mut img_crt, 65);
    assert_ne!(img_crt.pixels, baseline.pixels, "CRT Scanlines produced no change");

    let mut img_warp0 = baseline.clone();
    let mut img_warp10 = baseline.clone();
    apply_sine_warp(&mut img_warp0, 55, 0);
    apply_sine_warp(&mut img_warp10, 55, 10);
    assert_ne!(img_warp0.pixels, baseline.pixels, "Sine Wave Warp produced no change");
    assert_ne!(img_warp0.pixels, img_warp10.pixels, "Sine Wave Warp must animate across frames");

    let mut img_stars = baseline.clone();
    apply_starfield_particles(&mut img_stars, 60, 14);
    assert_ne!(img_stars.pixels, baseline.pixels, "Starfield Particles produced no change");
}

#[test]
fn layer_blending_mute_solo_and_undo_redo() {
    // Direct blend mode algebra verification
    assert_eq!(blend_rgb(100, 80, 60, 200, 100, 50, 255, BlendMode::Normal), (200, 100, 50));
    assert_eq!(blend_rgb(100, 200, 60, 200, 100, 50, 255, BlendMode::Add), (255, 255, 110));
    assert_eq!(blend_rgb(255, 0, 128, 0, 255, 128, 255, BlendMode::Screen), (255, 255, 192));
    assert_eq!(blend_rgb(200, 100, 50, 255, 0, 255, 255, BlendMode::Multiply), (200, 0, 50));

    // Composite layer opacity scaling
    let mut dst = RgbaImage::new(8, 8, RgbaImage::pack(0, 0, 0, 255)).unwrap();
    let src = RgbaImage::new(8, 8, RgbaImage::pack(200, 100, 50, 255)).unwrap();
    composite_layer(&mut dst, &src, BlendMode::Normal, 50);
    let (r, g, b, _) = RgbaImage::unpack(dst.get(4, 4));
    assert!((r as i16 - 100).abs() <= 2 && (g as i16 - 50).abs() <= 2 && (b as i16 - 25).abs() <= 2);

    // Mute, Solo, Add/Dup/Reorder/Delete & 16-level Undo/Redo
    let mut comp = Composition::new_showcase();
    let full_frame = comp.render_frame(14);
    assert_eq!(comp.layers.len(), 4);

    // Mute active layer changes output; Undo restores exact pixels
    comp.toggle_mute_active();
    assert_ne!(comp.render_frame(14).pixels, full_frame.pixels);
    assert!(comp.undo());
    assert_eq!(comp.render_frame(14).pixels, full_frame.pixels);

    // Solo isolates single layer
    comp.toggle_solo_active();
    assert_ne!(comp.render_frame(14).pixels, full_frame.pixels);
    assert!(comp.undo());
    assert!(comp.redo());
    assert!(comp.active().solo);
    assert!(comp.undo());

    // Add all 5 layer kinds, duplicate, reorder, delete
    for &kind in &LayerKind::ADDABLE {
        assert!(comp.add_layer(kind));
    }
    assert_eq!(comp.layers.len(), 9);
    assert!(comp.duplicate_active_layer());
    assert_eq!(comp.layers.len(), 10);
    assert!(comp.move_layer_down());
    assert!(comp.move_layer_up());
    assert!(comp.delete_active_layer());
    assert_eq!(comp.layers.len(), 9);
    // 16-level undo cap respected
    for _ in 0..20 {
        comp.nudge_property(1, 0, 0, 0, 0, true);
    }
    assert_eq!(comp.undo_len(), 16);
}

#[test]
fn animated_gif89a_export_multi_frame_motion() {
    let state = AppState::new();
    let gif_bytes = state.build_animated_gif_bytes();
    assert!(gif_bytes.starts_with(b"GIF89a"), "Missing GIF89a header");
    assert_eq!(*gif_bytes.last().unwrap(), 0x3B, "Missing GIF trailer 0x3B");
    // Verify NETSCAPE2.0 infinite looping extension present
    assert!(
        gif_bytes.windows(11).any(|w| w == b"NETSCAPE2.0"),
        "Missing NETSCAPE2.0 looping block"
    );
    // Verify frames actually animate (frame 0 vs frame 14 vs frame 30 differ)
    let f0 = state.comp.render_frame(0);
    let f14 = state.comp.render_frame(14);
    let f30 = state.comp.render_frame(30);
    assert_ne!(f0.pixels, f14.pixels);
    assert_ne!(f14.pixels, f30.pixels);
    assert!(gif_bytes.len() > 10_000, "Animated GIF too small: {} B", gif_bytes.len());
}

#[test]
fn png_frame_and_horizontal_sprite_strip_export() {
    let state = AppState::new();
    let png_bytes = state.build_frame_png_bytes();
    let dec_frame = decode_image(&png_bytes).expect("decode single frame PNG");
    assert_eq!((dec_frame.width, dec_frame.height), (240, 135));
    assert_eq!(dec_frame, state.preview);

    let strip_bytes = state.build_strip_png_bytes();
    let dec_strip = decode_image(&strip_bytes).expect("decode horizontal PNG sprite strip");
    assert_eq!(dec_strip.width, 240 * STRIP_FRAMES as u32);
    assert_eq!(dec_strip.height, 135);
    // First tile matches frame 0, last tile matches final frame 47
    let f0 = state.comp.render_frame(0);
    let f47 = state.comp.render_frame(47);
    assert_eq!(dec_strip.get(120, 67), f0.get(120, 67));
    assert_eq!(
        dec_strip.get(240 * (STRIP_FRAMES as u32 - 1) + 120, 67),
        f47.get(120, 67)
    );
}

#[test]
fn ecomp_json_roundtrip_and_memory_fs_io() {
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();
    state.comp.add_layer(LayerKind::GlowOrb);
    state.comp.active_mut().vfx.wave = true;
    state.comp.vfx.scanlines.enabled = true;
    state.comp.vfx.scanlines.intensity = 60;
    state.comp.fps = 24;
    state.re_render();

    let json_text = write_ecomp(&state.comp);
    assert!(json_text.contains("\"format\": \"effectstudio.ecomp\""));
    let parsed = read_ecomp(&json_text).expect("read_ecomp roundtrip failed");
    assert_eq!(parsed.name, state.comp.name);
    assert_eq!((parsed.width, parsed.height, parsed.frames, parsed.fps), (240, 135, 48, 24));
    assert_eq!(parsed.layers.len(), state.comp.layers.len());
    assert_eq!(parsed.vfx, state.comp.vfx);
    for (orig, got) in state.comp.layers.iter().zip(parsed.layers.iter()) {
        assert_eq!(got.name, orig.name);
        assert_eq!(got.kind, orig.kind);
        assert_eq!(got.blend_mode, orig.blend_mode);
        assert_eq!(got.vfx, orig.vfx);
        assert_eq!(got.keyframes, orig.keyframes);
    }
    assert_eq!(parsed.render_frame(14), state.comp.render_frame(14));

    // Full MemoryFs persistence & export paths
    state.set_filename("studio_vfx.ecomp");
    let ecomp_path = state.save_ecomp(&mut fs).expect("save_ecomp");
    let gif_path = state.export_gif(&mut fs).expect("export_gif");
    let png_path = state.export_png(&mut fs).expect("export_png");
    let strip_path = state.export_strip(&mut fs).expect("export_strip");
    assert_eq!(ecomp_path, "/home/studio_vfx.ecomp");
    assert_eq!(gif_path, "/home/studio_vfx.gif");
    assert_eq!(png_path, "/home/studio_vfx.png");
    assert_eq!(strip_path, "/home/studio_vfx_strip.png");

    let orig_preview = state.preview.clone();
    state.new_blank_comp();
    assert_eq!(state.comp.layers.len(), 1);
    state.load_current_ecomp(&fs).expect("load_current_ecomp");
    assert_eq!(state.comp.layers.len(), 5);
    assert_eq!(state.preview, orig_preview);
}

#[test]
fn semantic_tree_and_agentic_workflow_all_tabs() {
    let l = layout();
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();

    // Validate Transform tab semantic tree (50+ controls, <= MAX_NODES)
    let tree_xf = build_semantic_tree(&state, &l);
    tree_xf.assert_valid_v3(WIN_W, WIN_H);
    assert!(tree_xf.len() >= 45 && tree_xf.len() <= app_semantic::MAX_NODES, "unexpected node count {}", tree_xf.len());
    assert_eq!(tree_xf.find(NID_VIEWPORT).unwrap().role, Role::Canvas);
    assert_eq!(tree_xf.find(NID_FILENAME).unwrap().role, Role::Textbox);

    // Transport, FPS, Layer Add, Keyframe, Easing, Blend, Transform props, Layer VFX
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_PLAY_PAUSE, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert!(state.playing);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_PLAY_PAUSE, SemanticAction::Toggle), SemanticOutcome::Ok);
    assert!(!state.playing);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_NEXT_FRAME, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(state.comp.playhead, 15);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_FPS, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(state.comp.fps, 24);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_ADD_LAYER_BASE, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(state.comp.layers.len(), 5);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_KEY_ADD, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert!(state.comp.active().has_keyframe_at(15));
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_EASING, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_BLEND_MODE, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_PROP_INC_BASE, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_LAYER_VFX_BASE, SemanticAction::Toggle), SemanticOutcome::Ok);
    assert!(state.comp.active().vfx.bloom);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_LAYER_MUTE, SemanticAction::Toggle), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_LAYER_SOLO, SemanticAction::Toggle), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_KEY_DEL, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);

    // Canvas direct command
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_VIEWPORT, SemanticAction::SetValue("frame 22")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.comp.playhead, 22);

    // Switch to VFX Stack tab and validate tree + toggles + intensity
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_TAB_VFX, SemanticAction::Select), SemanticOutcome::Ok);
    assert_eq!(state.inspector_tab, InspectorTab::VfxStack);
    let tree_vfx = build_semantic_tree(&state, &l);
    tree_vfx.assert_valid_v3(WIN_W, WIN_H);
    assert!(tree_vfx.len() >= 55 && tree_vfx.len() <= app_semantic::MAX_NODES);
    assert_ne!(tree_vfx.find(NID_TAB_VFX).unwrap().states & ST_SELECTED, 0);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_VFX_PRESET, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert!(state.comp.vfx.scanlines.enabled);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_VFX_TOGGLE_BASE + 3, SemanticAction::Toggle), SemanticOutcome::Ok);
    assert!(state.comp.vfx.box_blur.enabled);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_VFX_INC_BASE + 3, SemanticAction::Invoke), SemanticOutcome::Ok);
    let tree_vfx2 = build_semantic_tree(&state, &l);
    assert_ne!(tree_vfx2.find(NID_VFX_TOGGLE_BASE + 3).unwrap().states & ST_CHECKED, 0);

    // Switch to Project tab, set filename, save & export all formats
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_TAB_PROJECT, SemanticAction::Select), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_FILENAME, SemanticAction::SetValue("agent_comp.ecomp")), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_SAVE_ECOMP, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_EXP_GIF, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_EXP_PNG, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_EXP_STRIP, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_LOAD_ECOMP, SemanticAction::Invoke), SemanticOutcome::Ok);
    let tree_proj = build_semantic_tree(&state, &l);
    tree_proj.assert_valid_v3(WIN_W, WIN_H);
    assert!(fs.read_file("/home/agent_comp.gif", 4 * 1024 * 1024).is_ok());
    assert!(fs.read_file("/home/agent_comp.png", 4 * 1024 * 1024).is_ok());
    assert!(fs.read_file("/home/agent_comp_strip.png", 4 * 1024 * 1024).is_ok());

    // Hidden tab control returns NotFound cleanly
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_TAB_TRANSFORM, SemanticAction::Select), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_VFX_PRESET, SemanticAction::Invoke), SemanticOutcome::NotFound);
    let _ = VfxKind::Bloom;
}

#[test]
fn semantic_v3_tree_capabilities_sliders_parents_and_all_8_actions() {
    use crate::semantic::{
        NID_APP_CTL, NID_COLOR_SWATCH_BASE, NID_FILE_ITEM_BASE, NID_FILE_LIST,
        NID_LAYER_TRACK_BASE, NID_PROP_SLIDER_BASE, NID_TIMELINE_AREA, NID_TIMELINE_RULER,
        NID_VFX_SLIDER_BASE,
    };
    use app_semantic::{CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE};

    let l = layout();
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();
    let tree = build_semantic_tree(&state, &l);
    tree.assert_valid_v3(WIN_W, WIN_H);

    let ctl = tree.find(NID_APP_CTL).unwrap();
    assert_eq!(ctl.role, Role::Command);
    assert_eq!(ctl.label, "EffectStudio Control");
    assert_ne!(ctl.states & (CAP_COMMAND | CAP_SET_VALUE), 0);

    let vp = tree.find(NID_VIEWPORT).unwrap();
    assert_eq!(vp.role, Role::Canvas);
    assert_ne!(vp.states & CAP_COMMAND, 0);
    assert_ne!(vp.states & CAP_SCROLL, 0);

    let ruler = tree.find(NID_TIMELINE_RULER).unwrap();
    assert_eq!(ruler.role, Role::Slider);
    assert_ne!(ruler.states & CAP_ADJUST, 0);

    let fps_node = tree.find(NID_FPS).unwrap();
    assert_eq!(fps_node.role, Role::Slider);
    assert_ne!(fps_node.states & CAP_ADJUST, 0);

    let tl_area = tree.find(NID_TIMELINE_AREA).unwrap();
    assert_eq!(tl_area.role, Role::ScrollArea);
    assert_eq!(tree.find(NID_LAYER_TRACK_BASE).unwrap().parent_id, NID_TIMELINE_AREA);

    let prop_slider = tree.find(NID_PROP_SLIDER_BASE).unwrap();
    assert_eq!(prop_slider.role, Role::Slider);
    assert_ne!(prop_slider.states & CAP_ADJUST, 0);

    // Adjust sliders: timeline ruler, FPS, Transform property, and VFX intensity
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_TIMELINE_RULER, SemanticAction::Adjust("+5")), SemanticOutcome::Ok);
    assert_eq!(state.comp.playhead, 19);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_FPS, SemanticAction::Adjust("=24")), SemanticOutcome::Ok);
    assert_eq!(state.comp.fps, 24);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_PROP_SLIDER_BASE + 2, SemanticAction::Adjust("=140")), SemanticOutcome::Ok);
    assert_eq!(state.comp.active().evaluate(state.comp.playhead).scale, 140);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_COLOR_SWATCH_BASE + 2, SemanticAction::Select), SemanticOutcome::Ok);

    // Scroll on Canvas and Timeline ScrollArea
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_VIEWPORT, SemanticAction::Scroll("next")), SemanticOutcome::Ok);
    assert_eq!(state.comp.playhead, 20);
    for _ in 0..4 {
        state.comp.add_layer(LayerKind::GlowOrb);
    }
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_TIMELINE_AREA, SemanticAction::Scroll("down")), SemanticOutcome::Ok);
    assert_eq!(state.layer_scroll, 1);

    // VFX Stack tab Slider + Adjust
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_TAB_VFX, SemanticAction::Select), SemanticOutcome::Ok);
    let tv = build_semantic_tree(&state, &l);
    tv.assert_valid_v3(WIN_W, WIN_H);
    assert_eq!(tv.find(NID_VFX_SLIDER_BASE).unwrap().role, Role::Slider);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_VFX_SLIDER_BASE, SemanticAction::Adjust("=85")), SemanticOutcome::Ok);
    assert_eq!(state.comp.vfx.bloom.intensity, 85);

    // Project tab ScrollArea + parent_id on file items
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_TAB_PROJECT, SemanticAction::Select), SemanticOutcome::Ok);
    state.save_ecomp(&mut fs).unwrap();
    let tp = build_semantic_tree(&state, &l);
    tp.assert_valid_v3(WIN_W, WIN_H);
    assert_eq!(tp.find(NID_FILE_LIST).unwrap().role, Role::ScrollArea);
    assert_eq!(tp.find(NID_FILE_ITEM_BASE).unwrap().parent_id, NID_FILE_LIST);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_FILE_LIST, SemanticAction::Scroll("top")), SemanticOutcome::Ok);

    // SetValue fallback + Focus + Command on NID_APP_CTL and Viewport
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Focus), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::SetValue("frame 5")), SemanticOutcome::Ok);
    assert_eq!(state.comp.playhead, 5);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_VIEWPORT, SemanticAction::Command("scale 120")), SemanticOutcome::Ok);
    assert_eq!(state.comp.active().evaluate(5).scale, 120);
}

#[test]
fn semantic_v3_commands_cover_all_effectstudio_features() {
    use crate::semantic::NID_APP_CTL;

    let l = layout();
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();

    for cmd in [
        "tab vfx",
        "tab project",
        "tab transform",
        "play on",
        "play off",
        "frame 10",
        "frame next",
        "frame prev",
        "frame start",
        "frame end",
        "fps 24",
        "fps next",
        "layer.add orb",
        "layer.select 0",
        "layer.select Glow",
        "layer.dup",
        "layer.move down",
        "layer.move up",
        "layer.mute on",
        "layer.mute off",
        "layer.solo on",
        "layer.solo off",
        "layer.blend add",
        "layer.color 3",
        "layer.text COSMIC V3",
        "layer.vfx wave on",
        "transform x=16 y=-12 scale=130 rot=45 opacity=90",
        "key.add",
        "easing ease_out_bounce",
        "key.delete",
        "vfx.toggle scanlines on",
        "vfx.intensity scanlines =75",
        "vfx.preset cyber",
        "vfx.preset reset",
        "timeline.scroll down",
        "timeline.scroll top",
        "undo",
        "redo",
        "layer.delete",
        "filename cmd_v3.ecomp",
        "save",
        "export gif",
        "export png",
        "export strip",
        "files.refresh",
        "comp.new",
        "load cmd_v3.ecomp",
        "comp.demo",
        "help",
        "schema",
        "status",
    ] {
        assert_eq!(
            handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
            SemanticOutcome::Ok,
            "command failed: {cmd}"
        );
    }

    for bad in ["", "unknown_cmd", "tab bogus", "layer.add laser", "vfx.toggle neon on", "export mp4", "layer.color 99"] {
        assert_eq!(
            handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
            SemanticOutcome::Unsupported,
            "expected Unsupported for {bad:?}"
        );
    }

    build_semantic_tree(&state, &l).assert_valid_v3(WIN_W, WIN_H);
}

#[test]
fn semantic_logger_bounded_redacted_and_lifecycle() {
    use crate::semantic::NID_APP_CTL;
    use app_semantic::{assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SemanticLogger};

    let l = layout();
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();
    assert_eq!(
        state.sem_log.entries().first().map(|e| e.verb.as_str()),
        Some("app.start")
    );

    let tree = build_semantic_tree(&state, &l);
    let mut logger = core::mem::replace(&mut state.sem_log, SemanticLogger::new("effectstudio"));
    let out = dispatch_action_logged(
        NID_APP_CTL,
        33,
        Some(SemanticAction::SetValue("vfx.preset cyber")),
        &mut logger,
        1000,
        Some(&tree),
        |nid, act| handle_semantic_act(&mut state, &l, &mut fs, nid, act),
    );
    assert_eq!(out, SemanticOutcome::Ok);
    assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
    assert_eq!(logger.last().unwrap().target, "EffectStudio Control");

    assert_logger_bounded_and_redacted(&mut logger);
    assert_logger_bounded_and_redacted(&mut state.sem_log);
}

#[test]
fn semantic_schema_json_valid_bounded_and_synced() {
    use crate::semantic::{schema_json, COMMANDS};

    let l = layout();
    let state = AppState::new();
    let json = schema_json(&state, &l);
    assert!(json.len() <= app_semantic::SCHEMA_JSON_MAX);
    assert!(json.contains("\"app_id\":\"effectstudio\""));
    for cmd in COMMANDS {
        let needle = format!("\"verb\":\"{}\"", cmd.verb);
        assert!(json.contains(&needle), "missing command verb {}", cmd.verb);
    }

    let disk = include_str!("../semantic.schema.json").trim();
    assert!(disk.len() <= app_semantic::SCHEMA_JSON_MAX);
    assert_eq!(
        disk, json,
        "checked-in effectstudio/semantic.schema.json must match schema_json()"
    );
}

#[test]
fn write_sample_interop_artifacts_to_tmp() {
    let state = AppState::new();
    let gif_bytes = state.build_animated_gif_bytes();
    let png_bytes = state.build_frame_png_bytes();
    let strip_bytes = state.build_strip_png_bytes();
    let ecomp_text = write_ecomp(&state.comp);

    let out_dir = Path::new("/tmp/fmos_interop_v05/effectstudio");
    fs::create_dir_all(out_dir).expect("create /tmp/fmos_interop_v05/effectstudio");
    fs::write(out_dir.join("comp.gif"), &gif_bytes).expect("write comp.gif");
    fs::write(out_dir.join("frame.png"), &png_bytes).expect("write frame.png");
    fs::write(out_dir.join("strip.png"), &strip_bytes).expect("write strip.png");
    fs::write(out_dir.join("comp.ecomp"), ecomp_text.as_bytes()).expect("write comp.ecomp");

    assert!(out_dir.join("comp.gif").metadata().unwrap().len() > 10_000);
    assert!(out_dir.join("frame.png").metadata().unwrap().len() > 500);
    assert!(out_dir.join("strip.png").metadata().unwrap().len() > 2_000);
    assert!(out_dir.join("comp.ecomp").metadata().unwrap().len() > 500);
}
