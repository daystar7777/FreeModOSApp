//! TextureStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! 3D PBR & Seamless 2D UV Texture Painting Studio.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod math;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod mesh3d;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod pbr;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;

    use app_semantic::{is_alt_f4, SemanticAction, SemanticOutcome};
    use gui_core::Font8x16;
    use studio_io::NativeFs;
    use uitk::{vk_to_ascii, GuiClient, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MK_RBUTTON, MK_SHIFT, MOD_ALT, MOD_CTRL,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
        VK_ESCAPE, VK_RETURN, WS_VISIBLE,
    };

    use crate::engine::{
        hit_test, layout, AppState, FocusArea, Hit, ALBEDO_SWATCHES, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::pbr::Channel;
    use crate::semantic::{build_semantic_tree, handle_semantic_act};
    use crate::ui::draw_app;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DragMode {
        Window(i32, i32),
        Orbit3D(i32, i32),
        Light3D(i32, i32),
        Paint2D(i32, i32),
    }

    fn handle_click(state: &mut AppState, hit: Hit, fs: &mut NativeFs) -> bool {
        if hit != Hit::PrefixBox {
            if state.focus == FocusArea::PrefixBox {
                state.focus = FocusArea::Canvas2D;
            }
        }
        match hit {
            Hit::ResetStarter => state.reset_starter(),
            Hit::NewBlank => state.new_blank(),
            Hit::Undo => { state.undo(); }
            Hit::Redo => { state.redo(); }
            Hit::Mesh(m) => state.set_mesh(m),
            Hit::OrbLeft | Hit::YawMinus => state.orbit(-15, 0),
            Hit::OrbRight | Hit::YawPlus => state.orbit(15, 0),
            Hit::PitchMinus => state.orbit(0, -12),
            Hit::PitchPlus => state.orbit(0, 12),
            Hit::LitLeft | Hit::LightAzMinus => state.rotate_light(-20, 0),
            Hit::LitRight | Hit::LightAzPlus => state.rotate_light(20, 0),
            Hit::CamReset | Hit::Reset3DView => state.reset_camera(),
            Hit::ExportPbr => {
                if let Err(e) = state.export_pbr_pngs(fs) {
                    state.status = format!("Export PBR failed: {}", e);
                }
            }
            Hit::ExportObj => {
                if let Err(e) = state.export_obj_mtl(fs) {
                    state.status = format!("Export OBJ/MTL failed: {}", e);
                }
            }
            Hit::ExportAll => {
                if let Err(e) = state.export_full_pack(fs) {
                    state.status = format!("Export Pack failed: {}", e);
                }
            }
            Hit::Channel(ch) => state.set_channel(ch),
            Hit::GenEdgeWear => state.run_edge_wear(),
            Hit::GenGrime => state.run_grime_noise(),
            Hit::GenPanelGrid => state.run_panel_grid(),
            Hit::GenBakeNormal => state.run_bake_normal(),
            Hit::NormalStrengthCycle => state.cycle_normal_strength(),
            Hit::WrapToggle => state.toggle_wrap(),
            Hit::UvGridToggle => state.toggle_uv_grid(),
            Hit::Material(mat) => state.set_material(mat),
            Hit::BrushMinus => state.adjust_brush_size(-2),
            Hit::BrushPlus => state.adjust_brush_size(2),
            Hit::HardnessToggle => state.toggle_hardness(),
            Hit::Tile2x2Toggle => state.toggle_tile_2x2(),
            Hit::ValMinus => state.adjust_channel_value(-16),
            Hit::ValPlus => state.adjust_channel_value(16),
            Hit::Swatch(i) => {
                if let Some(&col) = ALBEDO_SWATCHES.get(i) {
                    state.custom_albedo = col;
                    state.channel = Channel::Albedo;
                    state.status = format!("Selected Albedo swatch #{}", i + 1);
                }
            }
            Hit::PrefixBox => state.focus = FocusArea::PrefixBox,
            Hit::MiniMap(i) => {
                let ch = match i {
                    0 => Channel::Albedo,
                    1 => Channel::Roughness,
                    2 => Channel::Metallic,
                    _ => Channel::HeightNormal,
                };
                state.set_channel(ch);
            }
            Hit::Viewport3D => state.focus = FocusArea::Viewport3D,
            Hit::LightRigCycle => state.cycle_light_rig(),
            Hit::TurntableStep => state.orbit(30, 0),
            Hit::Checker3DToggle => state.toggle_3d_checker(),
            Hit::Canvas2D => state.focus = FocusArea::Canvas2D,
            Hit::FillChannel => state.fill_active_channel(),
            Hit::InvertHeight => state.invert_height(),
            Hit::SmoothHeight => state.smooth_height(),
            Hit::SharpenAlbedo => state.sharpen_albedo(),
            Hit::ShiftWrapHalf => state.shift_wrap_half(),
        }
        true
    }

    fn handle_key(state: &mut AppState, vk: u16, mods: u32, fs: &mut NativeFs) -> bool {
        if (mods & MOD_ALT) != 0 {
            return false;
        }
        if (mods & MOD_CTRL) != 0 {
            let Some(ch) = vk_to_ascii(vk, mods & !MOD_CTRL) else {
                return false;
            };
            match ch.to_ascii_lowercase() {
                b'z' => { state.undo(); return true; }
                b'y' => { state.redo(); return true; }
                b'e' | b's' => {
                    if let Err(e) = state.export_full_pack(fs) {
                        state.status = format!("Export failed: {}", e);
                    }
                    return true;
                }
                b'r' => { state.reset_starter(); return true; }
                _ => return false,
            }
        }

        if state.focus == FocusArea::PrefixBox {
            match vk {
                VK_ESCAPE | VK_RETURN => {
                    state.focus = FocusArea::Canvas2D;
                    return true;
                }
                VK_BACK => {
                    state.pop_prefix_char();
                    return true;
                }
                _ => {
                    if let Some(b) = vk_to_ascii(vk, mods) {
                        state.push_prefix_char(b as char);
                        return true;
                    }
                    return false;
                }
            }
        }

        let Some(ch) = vk_to_ascii(vk, mods) else {
            return false;
        };
        match ch.to_ascii_lowercase() {
            b'1' => state.set_channel(Channel::AllPbr),
            b'2' => state.set_channel(Channel::Albedo),
            b'3' => state.set_channel(Channel::Roughness),
            b'4' => state.set_channel(Channel::Metallic),
            b'5' => state.set_channel(Channel::HeightNormal),
            b'm' => state.cycle_mesh(),
            b'w' => state.toggle_wrap(),
            b't' => state.toggle_tile_2x2(),
            b'g' => state.toggle_uv_grid(),
            b'[' => state.adjust_brush_size(-2),
            b']' => state.adjust_brush_size(2),
            b'h' => state.toggle_hardness(),
            b'r' => state.reset_camera(),
            b'l' => state.rotate_light(20, 0),
            _ => return false,
        }
        true
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
        else {
            return 1;
        };
        let Ok(mut win) = client.create_window(
            WIN_X,
            WIN_Y,
            WIN_W as u32,
            WIN_H as u32,
            WS_VISIBLE,
            0,
            "TextureStudio Pro",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let l = layout();
        let mut fs = NativeFs::new();
        let mut state = AppState::new();

        let mut hovered: Option<Hit> = None;
        let mut drag: Option<DragMode> = None;
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);

        draw_app(&mut client, &mut win, &font, &state, &l, hovered);
        build_semantic_tree(&state, &l).commit_if_changed(&mut client, &win, &mut semantic_hash);

        loop {
            let mut redraw = false;
            for ev in client.drain_events() {
                let (prev_active, prev_focused) = (win.active, win.focused);
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => return 0,
                    UiEvent::CloseRequest(_) => {
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            drag = None;
                            hovered = None;
                        }
                        if (win.active, win.focused) != (prev_active, prev_focused) {
                            redraw = true;
                        }
                    }
                    UiEvent::SemanticAct(act) => {
                        if act.wid != win.wid {
                            let _ = client.reply_semantic_act(
                                act.act_id,
                                act.wid,
                                winproto::SEM_ACT_STATUS_NOT_FOUND,
                                winproto::SEM_ACT_RES_FALLBACK_RECOMMENDED,
                            );
                        } else {
                            let arg_len = (act.arg_len as usize).min(act.arg.len());
                            let arg_str = core::str::from_utf8(&act.arg[..arg_len]).unwrap_or("");
                            let parsed = match act.action {
                                winproto::SEM_ACT_INVOKE => Some(SemanticAction::Invoke),
                                winproto::SEM_ACT_SET_VALUE => Some(SemanticAction::SetValue(arg_str)),
                                winproto::SEM_ACT_TOGGLE => Some(SemanticAction::Toggle),
                                winproto::SEM_ACT_SELECT => Some(SemanticAction::Select),
                                winproto::SEM_ACT_FOCUS => Some(SemanticAction::Focus),
                                _ => None,
                            };
                            let outcome = match parsed {
                                Some(a) => handle_semantic_act(&mut state, &l, &mut fs, act.node_id, a),
                                None => SemanticOutcome::Unsupported,
                            };
                            let (status, flags, mutated) = match outcome {
                                SemanticOutcome::Ok => (
                                    winproto::SEM_ACT_STATUS_OK,
                                    winproto::SEM_ACT_RES_WIN32_NATIVE,
                                    true,
                                ),
                                SemanticOutcome::Unsupported => (
                                    winproto::SEM_ACT_STATUS_UNSUPPORTED,
                                    winproto::SEM_ACT_RES_FALLBACK_RECOMMENDED,
                                    false,
                                ),
                                SemanticOutcome::NotFound => (
                                    winproto::SEM_ACT_STATUS_NOT_FOUND,
                                    winproto::SEM_ACT_RES_FALLBACK_RECOMMENDED,
                                    false,
                                ),
                            };
                            if mutated {
                                state.flush_preview_3d();
                                draw_app(&mut client, &mut win, &font, &state, &l, hovered);
                                last_win_pos = (win.x, win.y);
                                build_semantic_tree(&state, &l).commit_if_changed(
                                    &mut client,
                                    &win,
                                    &mut semantic_hash,
                                );
                            }
                            let _ = client.reply_semantic_act(act.act_id, act.wid, status, flags);
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if is_alt_f4(k.vk, k.modifiers) {
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        if k.vk == VK_ESCAPE && drag.is_some() {
                            drag = None;
                            redraw = true;
                        } else {
                            redraw |= handle_key(&mut state, k.vk, k.modifiers, &mut fs);
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if (p.buttons & (MK_LBUTTON | MK_RBUTTON)) != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if let Some(hit) = hit_test(&l, p.x, p.y) {
                                match hit {
                                    Hit::Viewport3D => {
                                        state.focus = FocusArea::Viewport3D;
                                        let is_light = (p.buttons & (MK_RBUTTON | MK_SHIFT)) != 0;
                                        drag = Some(if is_light {
                                            DragMode::Light3D(p.x, p.y)
                                        } else {
                                            DragMode::Orbit3D(p.x, p.y)
                                        });
                                        redraw = true;
                                    }
                                    Hit::Canvas2D if (p.buttons & MK_LBUTTON) != 0 => {
                                        state.focus = FocusArea::Canvas2D;
                                        if let Some((u, v)) = state.screen_to_uv(p.x, p.y, l.canvas_2d) {
                                            state.maps.push_undo();
                                            state.paint_stroke(u, v, u, v);
                                            state.hover_uv = Some((u as usize, v as usize));
                                            drag = Some(DragMode::Paint2D(u, v));
                                            redraw = true;
                                        }
                                    }
                                    other if (p.buttons & MK_LBUTTON) != 0 => {
                                        drag = None;
                                        redraw |= handle_click(&mut state, other, &mut fs);
                                    }
                                    _ => {}
                                }
                            } else if (p.buttons & MK_LBUTTON) != 0 && win.is_in_titlebar(p.x, p.y) {
                                drag = Some(DragMode::Window(p.x, p.y));
                            }
                        }
                        POINTER_KIND_MOVE => {
                            state.hover_uv = state
                                .screen_to_uv(p.x, p.y, l.canvas_2d)
                                .map(|(u, v)| (u as usize, v as usize));
                            match drag {
                                Some(DragMode::Window(dx, dy)) => {
                                    let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                    if (nx, ny) != (win.x, win.y) {
                                        let _ = client.move_window(&mut win, nx, ny);
                                    }
                                }
                                Some(DragMode::Orbit3D(lx, ly)) => {
                                    let dx = p.x - lx;
                                    let dy = p.y - ly;
                                    if dx.abs() >= 3 || dy.abs() >= 3 {
                                        state.orbit(dx, dy);
                                        drag = Some(DragMode::Orbit3D(p.x, p.y));
                                        redraw = true;
                                    }
                                }
                                Some(DragMode::Light3D(lx, ly)) => {
                                    let dx = p.x - lx;
                                    let dy = p.y - ly;
                                    if dx.abs() >= 3 || dy.abs() >= 3 {
                                        state.rotate_light(dx * 2, -dy);
                                        drag = Some(DragMode::Light3D(p.x, p.y));
                                        redraw = true;
                                    }
                                }
                                Some(DragMode::Paint2D(lu, lv)) => {
                                    let (u, v) = state.screen_to_uv_clamped(p.x, p.y, l.canvas_2d);
                                    if (u, v) != (lu, lv) {
                                        // Shortest wrap delta if dragging across canvas seam in wrap mode
                                        let (mut dx, mut dy) = (u - lu, v - lv);
                                        if state.wrap_mode {
                                            if dx > 128 { dx -= 256; } else if dx < -128 { dx += 256; }
                                            if dy > 128 { dy -= 256; } else if dy < -128 { dy += 256; }
                                        }
                                        state.paint_stroke(lu, lv, lu + dx, lv + dy);
                                        drag = Some(DragMode::Paint2D(u, v));
                                        redraw = true;
                                    }
                                }
                                None => {
                                    let next_h = hit_test(&l, p.x, p.y);
                                    if next_h != hovered || l.canvas_2d.contains_point(p.x, p.y) {
                                        hovered = next_h;
                                        redraw = true;
                                    }
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            if l.canvas_2d.contains_point(p.x, p.y) {
                                state.adjust_brush_size(if p.wheel > 0 { 2 } else { -2 });
                                redraw = true;
                            } else if l.viewport_3d.contains_point(p.x, p.y) {
                                state.rotate_light(if p.wheel > 0 { 15 } else { -15 }, 0);
                                redraw = true;
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            if redraw {
                state.flush_preview_3d();
                draw_app(&mut client, &mut win, &font, &state, &l, hovered);
            }
            if redraw || (win.x, win.y) != last_win_pos {
                last_win_pos = (win.x, win.y);
                build_semantic_tree(&state, &l).commit_if_changed(
                    &mut client,
                    &win,
                    &mut semantic_hash,
                );
            }
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(all(test, not(target_os = "none")))]
mod tests;
