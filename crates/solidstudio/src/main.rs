//! SolidStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! parametric 3D solid CAD modeler with real-time software-shaded 3D viewport and
//! industry-standard Binary/ASCII STL & Wavefront OBJ import/export.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod formats;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod math3d;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod model;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod render3d;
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
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_ESCAPE,
        VK_RETURN, WS_VISIBLE,
    };

    use crate::engine::{
        hit_test, layout, AppState, FocusArea, Hit, InspectorTab, Layout, FILES_VISIBLE,
        PARTS_VISIBLE, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::render3d::{CameraPreset, ShadingMode};
    use crate::semantic::{build_semantic_tree, handle_semantic_act};
    use crate::ui::draw_app;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DragMode {
        Window(i32, i32),
        Orbit(i32, i32),
    }

    fn handle_click(state: &mut AppState, hit: Hit, fs: &mut NativeFs) -> bool {
        if hit != Hit::FilenameBox {
            state.focus = FocusArea::Viewport;
        }
        match hit {
            Hit::NewScene => state.new_scene(),
            Hit::ResetDemo => state.reset_demo(),
            Hit::Undo => { state.undo(); }
            Hit::Redo => { state.redo(); }
            Hit::ExportBinStl => {
                if let Err(e) = state.export_stl_binary(fs) {
                    state.status = format!("Export Binary STL failed: {}", e);
                }
            }
            Hit::ExportAsciiStl => {
                if let Err(e) = state.export_stl_ascii(fs) {
                    state.status = format!("Export ASCII STL failed: {}", e);
                }
            }
            Hit::ExportObj => {
                if let Err(e) = state.export_obj(fs) {
                    state.status = format!("Export OBJ failed: {}", e);
                }
            }
            Hit::ExportPng => {
                if let Err(e) = state.export_png(fs) {
                    state.status = format!("Export PNG failed: {}", e);
                }
            }
            Hit::ImportStl => {
                if let Err(e) = state.import_stl_current(fs) {
                    state.status = format!("Import STL failed: {}", e);
                }
            }
            Hit::ImportObj => {
                if let Err(e) = state.import_obj_current(fs) {
                    state.status = format!("Import OBJ failed: {}", e);
                }
            }
            Hit::AddPrimitive(kind) => state.add_primitive(kind),
            Hit::CamPreset(preset) => state.set_camera_preset(preset),
            Hit::ZoomOut => state.zoom_camera(false),
            Hit::ZoomIn => state.zoom_camera(true),
            Hit::OrbitLeft => state.orbit_camera(-15.0, 0.0),
            Hit::OrbitRight => state.orbit_camera(15.0, 0.0),
            Hit::OrbitUp => state.orbit_camera(0.0, 12.0),
            Hit::ShadeMode(mode) => state.set_shading(mode),
            Hit::PartEye(slot) => {
                if let Some(idx) = state.part_index_for_slot(slot) {
                    state.toggle_part_visibility(idx);
                }
            }
            Hit::PartRow(slot) => {
                if let Some(idx) = state.part_index_for_slot(slot) {
                    state.select_part(idx);
                }
            }
            Hit::PartDup => state.duplicate_selected(),
            Hit::PartMirrorX => state.mirror_selected_x(),
            Hit::PartArray => state.polar_array_selected(),
            Hit::PartVisToggle => state.toggle_selected_visibility(),
            Hit::PartMatCycle => state.cycle_selected_material(),
            Hit::PartDelete => state.delete_selected(),
            Hit::Viewport => {
                state.focus = FocusArea::Viewport;
            }
            Hit::TabParams => state.inspector_tab = InspectorTab::Parameters,
            Hit::TabFiles => {
                state.inspector_tab = InspectorTab::Files;
                state.refresh_home_files(fs);
            }
            Hit::FilenameBox => {
                state.focus = FocusArea::Filename;
            }
            Hit::ParamDec(field) => state.step_param(field, -1),
            Hit::ParamInc(field) => state.step_param(field, 1),
            Hit::MaterialSwatch(idx) => state.set_selected_material(idx),
            Hit::ScanFiles => state.refresh_home_files(fs),
            Hit::FileRow(slot) => {
                let idx = state.file_scroll + slot;
                if let Some(entry) = state.home_files.get(idx).cloned() {
                    if let Err(e) = state.open_cad_path(&entry.path, fs) {
                        state.status = format!("Import failed: {}", e);
                    }
                }
            }
        }
        true
    }

    fn handle_key(state: &mut AppState, vk: u16, mods: u32, fs: &mut NativeFs) -> bool {
        let alt = (mods & MOD_ALT) != 0;
        let ctrl = (mods & MOD_CTRL) != 0;
        if alt {
            return false;
        }

        if ctrl {
            let Some(ch) = vk_to_ascii(vk, mods & !MOD_CTRL) else {
                return false;
            };
            match ch.to_ascii_lowercase() {
                b'z' => { state.undo(); return true; }
                b'y' => { state.redo(); return true; }
                b'd' => { state.duplicate_selected(); return true; }
                b'n' => { state.new_scene(); return true; }
                b's' => {
                    if let Err(e) = state.export_stl_binary(fs) {
                        state.status = format!("Export Binary STL failed: {}", e);
                    }
                    return true;
                }
                b'o' => {
                    if let Err(e) = state.export_obj(fs) {
                        state.status = format!("Export OBJ failed: {}", e);
                    }
                    return true;
                }
                b'e' => {
                    if let Err(e) = state.export_png(fs) {
                        state.status = format!("Export PNG failed: {}", e);
                    }
                    return true;
                }
                _ => return false,
            }
        }

        if state.focus == FocusArea::Filename {
            match vk {
                VK_ESCAPE | VK_RETURN => {
                    state.focus = FocusArea::Viewport;
                    return true;
                }
                VK_BACK => {
                    state.pop_filename_char();
                    return true;
                }
                _ => {
                    if let Some(b) = vk_to_ascii(vk, mods) {
                        state.push_filename_char(b as char);
                        return true;
                    }
                    return false;
                }
            }
        }

        if vk == VK_DELETE {
            state.delete_selected();
            return true;
        }

        let Some(ch) = vk_to_ascii(vk, mods) else {
            return false;
        };
        match ch.to_ascii_lowercase() {
            b'1' => state.set_camera_preset(CameraPreset::Iso),
            b'2' => state.set_camera_preset(CameraPreset::Front),
            b'3' => state.set_camera_preset(CameraPreset::Top),
            b'4' => state.set_camera_preset(CameraPreset::Right),
            b'r' | b'0' => state.set_camera_preset(CameraPreset::Reset),
            b'e' => state.set_shading(ShadingMode::ShadedEdges),
            b's' => state.set_shading(ShadingMode::SolidPhong),
            b'w' => state.set_shading(ShadingMode::Wireframe),
            b'x' => state.set_shading(ShadingMode::XRay),
            b'+' | b'=' => state.zoom_camera(true),
            b'-' | b'_' => state.zoom_camera(false),
            b'q' => state.orbit_camera(-15.0, 0.0),
            b'a' => state.orbit_camera(15.0, 0.0),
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
            "SolidStudio Pro",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let l: Layout = layout();
        let mut fs = NativeFs::new();
        let mut state = AppState::new();
        state.refresh_home_files(&fs);
        state.status = format!(
            "Ready — Mechanical Flange Assembly ({} parts, {} tris)",
            state.mass.visible_parts, state.mass.triangle_count
        );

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
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if let Some(hit) = hit_test(&l, &state, p.x, p.y) {
                                if hit == Hit::Viewport {
                                    state.focus = FocusArea::Viewport;
                                    drag = Some(DragMode::Orbit(p.x, p.y));
                                    redraw = true;
                                } else {
                                    drag = None;
                                    redraw |= handle_click(&mut state, hit, &mut fs);
                                }
                            } else if win.is_in_titlebar(p.x, p.y) {
                                drag = Some(DragMode::Window(p.x, p.y));
                            }
                        }
                        POINTER_KIND_MOVE => match drag {
                            Some(DragMode::Window(dx, dy)) => {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            }
                            Some(DragMode::Orbit(lx, ly)) => {
                                let dx = p.x - lx;
                                let dy = p.y - ly;
                                if dx != 0 || dy != 0 {
                                    state.orbit_camera(-(dx as f32) * 0.7, (dy as f32) * 0.55);
                                    drag = Some(DragMode::Orbit(p.x, p.y));
                                    redraw = true;
                                }
                            }
                            None => {
                                let next_h = hit_test(&l, &state, p.x, p.y);
                                if next_h != hovered {
                                    hovered = next_h;
                                    redraw = true;
                                }
                            }
                        },
                        POINTER_KIND_UP => {
                            drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            if l.viewport.contains_point(p.x, p.y) {
                                if p.wheel > 0 {
                                    state.zoom_camera(true);
                                } else if p.wheel < 0 {
                                    state.zoom_camera(false);
                                }
                                redraw = true;
                            } else if l.part_list_rect.contains_point(p.x, p.y) {
                                let max_s = state.scene.parts.len().saturating_sub(PARTS_VISIBLE);
                                if p.wheel > 0 {
                                    state.part_scroll = state.part_scroll.saturating_sub(1);
                                } else if p.wheel < 0 {
                                    state.part_scroll = (state.part_scroll + 1).min(max_s);
                                }
                                redraw = true;
                            } else if state.inspector_tab == InspectorTab::Files
                                && l.file_list_rect.contains_point(p.x, p.y)
                            {
                                let max_s = state.home_files.len().saturating_sub(FILES_VISIBLE);
                                if p.wheel > 0 {
                                    state.file_scroll = state.file_scroll.saturating_sub(1);
                                } else if p.wheel < 0 {
                                    state.file_scroll = (state.file_scroll + 1).min(max_s);
                                }
                                redraw = true;
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            if redraw {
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
