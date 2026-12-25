//! MaterialStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! node-based procedural PBR material designer.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod graph;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod math;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod mgraph;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod pbr;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod proc_eval;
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
        POINTER_KIND_MOVE, POINTER_KIND_UP, VK_BACK, VK_DELETE, VK_ESCAPE, VK_RETURN, VK_TAB,
        WS_VISIBLE,
    };

    use crate::engine::{
        hit_test, layout, AppState, FocusArea, Hit, Layout, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::graph::PresetKind;
    use crate::semantic::{build_semantic_tree, handle_semantic_act};
    use crate::ui::draw_app;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DragMode {
        Window(i32, i32),
        Node(u32, i32, i32, bool), // (node_id, grab_dx, grab_dy, pushed_undo)
        Wire(u32),                 // from_node_id
        SphereLight(i32),          // last_x
    }

    fn handle_click(state: &mut AppState, hit: Hit, fs: &mut NativeFs) -> bool {
        if hit != Hit::FilenameBox {
            state.focus = FocusArea::Graph;
        }
        match hit {
            Hit::SaveGraph => {
                if let Err(e) = state.save_mgraph(fs) {
                    state.status = format!("Save failed: {}", e);
                }
            }
            Hit::LoadGraph => {
                if let Err(e) = state.load_mgraph(fs) {
                    state.status = format!("Load failed: {}", e);
                }
            }
            Hit::ExportPbrPack => {
                if let Err(e) = state.export_pbr_png_pack(fs) {
                    state.status = format!("Export failed: {}", e);
                }
            }
            Hit::Undo => { state.undo(); }
            Hit::Redo => { state.redo(); }
            Hit::AutoLayout => state.auto_layout(),
            Hit::ToggleRes => state.toggle_resolution(),
            Hit::FilenameBox => state.focus = FocusArea::Filename,
            Hit::Preset(p) => state.load_preset(p),
            Hit::DeleteNode => { state.delete_selected_node(); }
            Hit::ClearWires => { state.clear_selected_wires(); }
            Hit::AddGenerator(k) => { state.add_node(k); }
            Hit::AddFilter(k) => { state.add_node(k); }
            Hit::WireToOutput => { state.wire_selected_to_output(); }
            Hit::SelectNextNode => state.select_next_node(),
            Hit::CycleMode => state.cycle_mode(),
            Hit::CyclePalette => state.cycle_palette(),
            Hit::ParamDec(f) => state.step_param(f, -1),
            Hit::ParamInc(f) => state.step_param(f, 1),
            Hit::LightYawDec => state.step_light_yaw(-25),
            Hit::LightYawInc => state.step_light_yaw(25),
            Hit::Channel(ch) => state.set_channel(ch),
            Hit::ToggleTile2x2 => state.toggle_tile_2x2(),
            Hit::GraphCanvas => {
                state.pending_wire_from = None;
                state.drag_wire_cursor = None;
            }
            Hit::NodeBody(_) | Hit::NodeOutputPin(_) | Hit::NodeInputPin(_, _) | Hit::SphereViewport => {}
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
                b's' => {
                    if let Err(e) = state.save_mgraph(fs) {
                        state.status = format!("Save failed: {}", e);
                    }
                    return true;
                }
                b'o' => {
                    if let Err(e) = state.load_mgraph(fs) {
                        state.status = format!("Load failed: {}", e);
                    }
                    return true;
                }
                b'e' => {
                    if let Err(e) = state.export_pbr_png_pack(fs) {
                        state.status = format!("Export failed: {}", e);
                    }
                    return true;
                }
                _ => return false,
            }
        }

        if state.focus == FocusArea::Filename {
            match vk {
                VK_ESCAPE | VK_RETURN => {
                    state.focus = FocusArea::Graph;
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

        match vk {
            VK_ESCAPE => {
                state.pending_wire_from = None;
                state.drag_wire_cursor = None;
                return true;
            }
            VK_TAB => {
                state.select_next_node();
                return true;
            }
            VK_DELETE | VK_BACK => {
                state.delete_selected_node();
                return true;
            }
            _ => {}
        }

        let Some(ch) = vk_to_ascii(vk, mods) else {
            return false;
        };
        match ch.to_ascii_lowercase() {
            b'1' => state.load_preset(PresetKind::BrushedSteel),
            b'2' => state.load_preset(PresetKind::RedBrickWall),
            b'3' => state.load_preset(PresetKind::OakWoodPlanks),
            b'4' => state.load_preset(PresetKind::CarraraMarble),
            b'5' => state.load_preset(PresetKind::CarbonFiberWeave),
            b'6' => state.load_preset(PresetKind::SciFiVoronoiArmor),
            b't' => state.toggle_tile_2x2(),
            b'l' => state.auto_layout(),
            b'[' => state.step_light_yaw(-20),
            b']' => state.step_light_yaw(20),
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
            "MaterialStudio Pro",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let l: Layout = layout();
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
                let prev_active = win.active;
                let prev_focused = win.focused;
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
                            state.pending_wire_from = None;
                            state.drag_wire_cursor = None;
                        }
                        if win.active != prev_active || win.focused != prev_focused {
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
                            let (status, flags) = match outcome {
                                SemanticOutcome::Ok => {
                                    // Commit updated pixels + semantic tree BEFORE replying so
                                    // callers immediately observe updated 256px/state frames!
                                    draw_app(&mut client, &mut win, &font, &state, &l, hovered);
                                    last_win_pos = (win.x, win.y);
                                    build_semantic_tree(&state, &l).commit_if_changed(
                                        &mut client,
                                        &win,
                                        &mut semantic_hash,
                                    );
                                    redraw = false;
                                    (
                                        winproto::SEM_ACT_STATUS_OK,
                                        winproto::SEM_ACT_RES_WIN32_NATIVE,
                                    )
                                }
                                SemanticOutcome::Unsupported => (
                                    winproto::SEM_ACT_STATUS_UNSUPPORTED,
                                    winproto::SEM_ACT_RES_FALLBACK_RECOMMENDED,
                                ),
                                SemanticOutcome::NotFound => (
                                    winproto::SEM_ACT_STATUS_NOT_FOUND,
                                    winproto::SEM_ACT_RES_FALLBACK_RECOMMENDED,
                                ),
                            };
                            let _ = client.reply_semantic_act(act.act_id, act.wid, status, flags);
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if is_alt_f4(k.vk, k.modifiers) {
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= handle_key(&mut state, k.vk, k.modifiers, &mut fs);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if let Some(hit) = hit_test(&l, &state, p.x, p.y) {
                                match hit {
                                    Hit::NodeOutputPin(from_id) => {
                                        state.focus = FocusArea::Graph;
                                        state.select_node(from_id);
                                        state.pending_wire_from = Some(from_id);
                                        state.drag_wire_cursor = Some((p.x, p.y));
                                        drag = Some(DragMode::Wire(from_id));
                                        redraw = true;
                                    }
                                    Hit::NodeInputPin(to_id, pin) => {
                                        state.focus = FocusArea::Graph;
                                        if let Some(from_id) = state.pending_wire_from.take() {
                                            state.drag_wire_cursor = None;
                                            state.connect_pins(from_id, to_id, pin);
                                        } else {
                                            state.push_undo();
                                            if state.graph.disconnect_input(to_id, pin) {
                                                state.reevaluate();
                                                state.status = format!("Disconnected #{} pin {}", to_id, pin);
                                            }
                                        }
                                        redraw = true;
                                    }
                                    Hit::NodeBody(nid) => {
                                        state.focus = FocusArea::Graph;
                                        state.pending_wire_from = None;
                                        state.drag_wire_cursor = None;
                                        state.select_node(nid);
                                        if let Some(n) = state.graph.find_node(nid) {
                                            let gx = p.x - l.graph_canvas.left;
                                            let gy = p.y - l.graph_canvas.top;
                                            drag = Some(DragMode::Node(nid, gx - n.x, gy - n.y, false));
                                        }
                                        redraw = true;
                                    }
                                    Hit::SphereViewport => {
                                        state.focus = FocusArea::Graph;
                                        drag = Some(DragMode::SphereLight(p.x));
                                        redraw = true;
                                    }
                                    other => {
                                        drag = None;
                                        redraw |= handle_click(&mut state, other, &mut fs);
                                    }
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
                            Some(DragMode::Node(nid, dx, dy, pushed)) => {
                                if !pushed {
                                    state.push_undo();
                                    drag = Some(DragMode::Node(nid, dx, dy, true));
                                }
                                let gx = p.x - l.graph_canvas.left - dx;
                                let gy = p.y - l.graph_canvas.top - dy;
                                state.graph.move_node(nid, gx, gy);
                                redraw = true;
                            }
                            Some(DragMode::Wire(_)) => {
                                state.drag_wire_cursor = Some((p.x, p.y));
                                redraw = true;
                            }
                            Some(DragMode::SphereLight(lx)) => {
                                let delta = p.x - lx;
                                if delta.abs() >= 4 {
                                    state.step_light_yaw(delta * 2);
                                    drag = Some(DragMode::SphereLight(p.x));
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
                            if let Some(DragMode::Wire(from_id)) = drag.take() {
                                if let Some(Hit::NodeInputPin(to_id, pin)) =
                                    hit_test(&l, &state, p.x, p.y)
                                {
                                    state.connect_pins(from_id, to_id, pin);
                                    state.pending_wire_from = None;
                                }
                                state.drag_wire_cursor = None;
                                redraw = true;
                            } else {
                                drag = None;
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
