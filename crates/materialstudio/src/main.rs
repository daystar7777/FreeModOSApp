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

    use app_semantic::{
        dispatch_semantic_act_logged, is_alt_f4, LogActor, LogKind, LogLevel, SemanticLogger,
    };
    use gui_core::Font8x16;
    use studio_io::NativeFs;
    use uitk::{vk_to_ascii, GuiClient, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, VK_BACK, VK_DELETE, VK_ESCAPE, VK_RETURN, VK_TAB,
        WS_VISIBLE,
    };

    use crate::engine::{
        hit_test, layout, now_ms, AppState, FocusArea, Hit, Layout, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::graph::{NodeKind, ParamField, PresetKind};
    use crate::proc_eval::PbrChannel;
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, merge_semantic_log, NID_ADD_FLT_BASE,
        NID_ADD_GEN_BASE, NID_APP_CTL, NID_AUTO_LAYOUT, NID_CHANNEL_BASE, NID_CLEAR_WIRES,
        NID_CYCLE_MODE, NID_CYCLE_PALETTE, NID_DEL_NODE, NID_FILENAME, NID_GRAPH, NID_LIGHT_DEC,
        NID_LIGHT_INC, NID_NEXT_NODE, NID_PARAM_DEC_BASE, NID_PARAM_INC_BASE, NID_PRESET_BASE,
        NID_REDO, NID_SPHERE_PREVIEW, NID_TILE_2X2, NID_TOGGLE_RES, NID_UNDO, NID_WIRE_TO_OUT,
    };
    use crate::ui::draw_app;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DragMode {
        Window(i32, i32),
        Node(u32, i32, i32, bool), // (node_id, grab_dx, grab_dy, pushed_undo)
        Wire(u32),                 // from_node_id
        SphereLight(i32),          // last_x
    }

    fn param_idx(field: ParamField) -> u32 {
        match field {
            ParamField::Scale => 0,
            ParamField::Octaves => 1,
            ParamField::Seed => 2,
            ParamField::Contrast => 3,
            ParamField::Roughness => 4,
            ParamField::Metallic => 5,
            ParamField::NormalStrength => 6,
        }
    }

    fn log_exit(state: &mut AppState, client: &mut GuiClient, wid: u32, reason: &str) {
        state.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "materialstudio",
            reason,
        );
        let _ = state.sem_log.flush_to_os(client, wid);
    }

    fn handle_click(state: &mut AppState, hit: Hit, fs: &mut NativeFs) -> bool {
        let ts = now_ms();
        if hit != Hit::FilenameBox {
            if state.focus == FocusArea::Filename {
                let name = state.filename.clone();
                state
                    .sem_log
                    .log_human(ts, NID_FILENAME, "name.commit", "Material Name", &name);
            }
            state.focus = FocusArea::Graph;
        }
        match hit {
            Hit::SaveGraph => {
                if let Err(e) = state.save_mgraph_as(fs, LogActor::Human) {
                    state.status = format!("Save failed: {}", e);
                }
            }
            Hit::LoadGraph => {
                if let Err(e) = state.load_mgraph_as(fs, LogActor::Human) {
                    state.status = format!("Load failed: {}", e);
                }
            }
            Hit::ExportPbrPack => {
                if let Err(e) = state.export_pbr_png_pack_as(fs, LogActor::Human) {
                    state.status = format!("Export failed: {}", e);
                }
            }
            Hit::Undo => {
                state.undo();
                let st = state.status.clone();
                state.sem_log.log_human(ts, NID_UNDO, "undo", "Graph", &st);
            }
            Hit::Redo => {
                state.redo();
                let st = state.status.clone();
                state.sem_log.log_human(ts, NID_REDO, "redo", "Graph", &st);
            }
            Hit::AutoLayout => {
                state.auto_layout();
                state
                    .sem_log
                    .log_human(ts, NID_AUTO_LAYOUT, "layout", "Graph", "auto");
            }
            Hit::ToggleRes => {
                state.toggle_resolution();
                let detail = format!("{}x{}", state.graph.map_size, state.graph.map_size);
                state
                    .sem_log
                    .log_human(ts, NID_TOGGLE_RES, "res", "Resolution", &detail);
            }
            Hit::FilenameBox => {
                state.focus = FocusArea::Filename;
                state
                    .sem_log
                    .log_human(ts, NID_FILENAME, "focus", "Material Name", "edit");
            }
            Hit::Preset(p) => {
                state.load_preset(p);
                let idx = PresetKind::ALL
                    .iter()
                    .position(|&x| x == p)
                    .unwrap_or(0) as u32;
                state
                    .sem_log
                    .log_human(ts, NID_PRESET_BASE + idx, "preset", p.label(), "load");
            }
            Hit::DeleteNode => {
                state.delete_selected_node();
                let st = state.status.clone();
                state
                    .sem_log
                    .log_human(ts, NID_DEL_NODE, "node.delete", "Graph", &st);
            }
            Hit::ClearWires => {
                state.clear_selected_wires();
                let st = state.status.clone();
                state
                    .sem_log
                    .log_human(ts, NID_CLEAR_WIRES, "wire.clear", "Graph", &st);
            }
            Hit::AddGenerator(k) => {
                state.add_node(k);
                let idx = NodeKind::GENERATORS
                    .iter()
                    .position(|&x| x == k)
                    .unwrap_or(0) as u32;
                let st = state.status.clone();
                state
                    .sem_log
                    .log_human(ts, NID_ADD_GEN_BASE + idx, "node.add", k.label(), &st);
            }
            Hit::AddFilter(k) => {
                state.add_node(k);
                let idx = NodeKind::FILTERS
                    .iter()
                    .position(|&x| x == k)
                    .unwrap_or(0) as u32;
                let st = state.status.clone();
                state
                    .sem_log
                    .log_human(ts, NID_ADD_FLT_BASE + idx, "node.add", k.label(), &st);
            }
            Hit::WireToOutput => {
                state.wire_selected_to_output();
                let st = state.status.clone();
                state
                    .sem_log
                    .log_human(ts, NID_WIRE_TO_OUT, "wire.output", "PBR Output", &st);
            }
            Hit::SelectNextNode => {
                state.select_next_node();
                let st = state.status.clone();
                state
                    .sem_log
                    .log_human(ts, NID_NEXT_NODE, "node.select", "Next Node", &st);
            }
            Hit::CycleMode => {
                state.cycle_mode();
                let st = state.status.clone();
                state
                    .sem_log
                    .log_human(ts, NID_CYCLE_MODE, "mode", "Selected Node", &st);
            }
            Hit::CyclePalette => {
                state.cycle_palette();
                let st = state.status.clone();
                state
                    .sem_log
                    .log_human(ts, NID_CYCLE_PALETTE, "palette", "ColorRamp", &st);
            }
            Hit::ParamDec(f) => {
                state.step_param(f, -1);
                let st = state.status.clone();
                state.sem_log.log_human(
                    ts,
                    NID_PARAM_DEC_BASE + param_idx(f),
                    "param.dec",
                    "Param",
                    &st,
                );
            }
            Hit::ParamInc(f) => {
                state.step_param(f, 1);
                let st = state.status.clone();
                state.sem_log.log_human(
                    ts,
                    NID_PARAM_INC_BASE + param_idx(f),
                    "param.inc",
                    "Param",
                    &st,
                );
            }
            Hit::LightYawDec => {
                state.step_light_yaw(-25);
                let d = format!("{} deg", state.light_yaw_deg);
                state
                    .sem_log
                    .log_human(ts, NID_LIGHT_DEC, "light.dec", "Light Yaw", &d);
            }
            Hit::LightYawInc => {
                state.step_light_yaw(25);
                let d = format!("{} deg", state.light_yaw_deg);
                state
                    .sem_log
                    .log_human(ts, NID_LIGHT_INC, "light.inc", "Light Yaw", &d);
            }
            Hit::Channel(ch) => {
                state.set_channel(ch);
                let idx = PbrChannel::ALL
                    .iter()
                    .position(|&x| x == ch)
                    .unwrap_or(0) as u32;
                state
                    .sem_log
                    .log_human(ts, NID_CHANNEL_BASE + idx, "channel", ch.label(), "select");
            }
            Hit::ToggleTile2x2 => {
                state.toggle_tile_2x2();
                state.sem_log.log_human(
                    ts,
                    NID_TILE_2X2,
                    "tile",
                    "2x2 Tile Check",
                    if state.tile_2x2 { "on" } else { "off" },
                );
            }
            Hit::GraphCanvas => {
                state.pending_wire_from = None;
                state.drag_wire_cursor = None;
            }
            Hit::NodeBody(_) | Hit::NodeOutputPin(_) | Hit::NodeInputPin(_, _) | Hit::SphereViewport => {}
        }
        true
    }

    fn handle_key(state: &mut AppState, vk: u16, mods: u32, fs: &mut NativeFs) -> bool {
        let ts = now_ms();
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
                b'z' => {
                    state.undo();
                    state
                        .sem_log
                        .log_human(ts, NID_UNDO, "key.undo", "Shortcut", "Ctrl+Z");
                    return true;
                }
                b'y' => {
                    state.redo();
                    state
                        .sem_log
                        .log_human(ts, NID_REDO, "key.redo", "Shortcut", "Ctrl+Y");
                    return true;
                }
                b's' => {
                    if let Err(e) = state.save_mgraph_as(fs, LogActor::Human) {
                        state.status = format!("Save failed: {}", e);
                    }
                    return true;
                }
                b'o' => {
                    if let Err(e) = state.load_mgraph_as(fs, LogActor::Human) {
                        state.status = format!("Load failed: {}", e);
                    }
                    return true;
                }
                b'e' => {
                    if let Err(e) = state.export_pbr_png_pack_as(fs, LogActor::Human) {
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
                    let name = state.filename.clone();
                    state
                        .sem_log
                        .log_human(ts, NID_FILENAME, "name.commit", "Material Name", &name);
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
                let st = state.status.clone();
                state
                    .sem_log
                    .log_human(ts, NID_NEXT_NODE, "key.next", "Node", &st);
                return true;
            }
            VK_DELETE | VK_BACK => {
                state.delete_selected_node();
                let st = state.status.clone();
                state
                    .sem_log
                    .log_human(ts, NID_DEL_NODE, "key.delete", "Node", &st);
                return true;
            }
            _ => {}
        }

        let Some(ch) = vk_to_ascii(vk, mods) else {
            return false;
        };
        match ch.to_ascii_lowercase() {
            b'1' => {
                state.load_preset(PresetKind::BrushedSteel);
                state
                    .sem_log
                    .log_human(ts, NID_PRESET_BASE, "key.preset", "Brushed Steel", "1");
            }
            b'2' => {
                state.load_preset(PresetKind::RedBrickWall);
                state
                    .sem_log
                    .log_human(ts, NID_PRESET_BASE + 1, "key.preset", "Red Brick Wall", "2");
            }
            b'3' => {
                state.load_preset(PresetKind::OakWoodPlanks);
                state
                    .sem_log
                    .log_human(ts, NID_PRESET_BASE + 2, "key.preset", "Oak Wood Planks", "3");
            }
            b'4' => {
                state.load_preset(PresetKind::CarraraMarble);
                state
                    .sem_log
                    .log_human(ts, NID_PRESET_BASE + 3, "key.preset", "Carrara Marble", "4");
            }
            b'5' => {
                state.load_preset(PresetKind::CarbonFiberWeave);
                state
                    .sem_log
                    .log_human(ts, NID_PRESET_BASE + 4, "key.preset", "Carbon Fiber", "5");
            }
            b'6' => {
                state.load_preset(PresetKind::SciFiVoronoiArmor);
                state
                    .sem_log
                    .log_human(ts, NID_PRESET_BASE + 5, "key.preset", "Sci-Fi Armor", "6");
            }
            b't' => {
                state.toggle_tile_2x2();
                state.sem_log.log_human(
                    ts,
                    NID_TILE_2X2,
                    "key.tile",
                    "2x2 Tile Check",
                    if state.tile_2x2 { "on" } else { "off" },
                );
            }
            b'l' => {
                state.auto_layout();
                state
                    .sem_log
                    .log_human(ts, NID_AUTO_LAYOUT, "key.layout", "Graph", "auto");
            }
            b'[' => {
                state.step_light_yaw(-20);
                let d = format!("{} deg", state.light_yaw_deg);
                state
                    .sem_log
                    .log_human(ts, NID_LIGHT_DEC, "key.light", "Light Yaw", &d);
            }
            b']' => {
                state.step_light_yaw(20);
                let d = format!("{} deg", state.light_yaw_deg);
                state
                    .sem_log
                    .log_human(ts, NID_LIGHT_INC, "key.light", "Light Yaw", &d);
            }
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
        let _ = state.sem_log.flush_to_os(&mut client, win.wid);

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
                        log_exit(&mut state, &mut client, win.wid, "close_request");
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
                        let ts = now_ms();
                        let pre_tree = build_semantic_tree(&state, &l);
                        let act_id = act.act_id;
                        let mut log_for_dispatch = core::mem::replace(
                            &mut state.sem_log,
                            SemanticLogger::new("materialstudio"),
                        );
                        let mutated = dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&pre_tree),
                            |nid, action| handle_semantic_act(&mut state, &l, &mut fs, nid, action),
                        );
                        let inner_logs = core::mem::replace(&mut state.sem_log, log_for_dispatch);
                        merge_semantic_log(&mut state.sem_log, &inner_logs, act_id);
                        if mutated {
                            draw_app(&mut client, &mut win, &font, &state, &l, hovered);
                            last_win_pos = (win.x, win.y);
                            build_semantic_tree(&state, &l).commit_if_changed(
                                &mut client,
                                &win,
                                &mut semantic_hash,
                            );
                            redraw = false;
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if is_alt_f4(k.vk, k.modifiers) {
                            log_exit(&mut state, &mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= handle_key(&mut state, k.vk, k.modifiers, &mut fs);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            let ts = now_ms();
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                log_exit(&mut state, &mut client, win.wid, "close_button");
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
                                            if state.connect_pins(from_id, to_id, pin) {
                                                state.sem_log.log_human(
                                                    ts,
                                                    NID_GRAPH,
                                                    "wire.connect",
                                                    "Graph",
                                                    &format!("#{}->#{} p{}", from_id, to_id, pin),
                                                );
                                            }
                                        } else {
                                            state.push_undo();
                                            if state.graph.disconnect_input(to_id, pin) {
                                                state.reevaluate();
                                                state.status =
                                                    format!("Disconnected #{} pin {}", to_id, pin);
                                                state.sem_log.log_human(
                                                    ts,
                                                    NID_GRAPH,
                                                    "wire.disconnect",
                                                    "Graph",
                                                    &format!("#{} p{}", to_id, pin),
                                                );
                                            }
                                        }
                                        redraw = true;
                                    }
                                    Hit::NodeBody(nid) => {
                                        state.focus = FocusArea::Graph;
                                        state.pending_wire_from = None;
                                        state.drag_wire_cursor = None;
                                        state.select_node(nid);
                                        state.sem_log.log_human(
                                            ts,
                                            NID_GRAPH,
                                            "node.select",
                                            "Graph",
                                            &format!("id={}", nid),
                                        );
                                        if let Some(n) = state.graph.find_node(nid) {
                                            let gx = p.x - l.graph_canvas.left;
                                            let gy = p.y - l.graph_canvas.top;
                                            drag = Some(DragMode::Node(
                                                nid,
                                                gx - n.x,
                                                gy - n.y,
                                                false,
                                            ));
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
                                    state.sem_log.log_human(
                                        now_ms(),
                                        NID_SPHERE_PREVIEW,
                                        "light.drag",
                                        "3D PBR Sphere",
                                        &format!("{} deg", state.light_yaw_deg),
                                    );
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
                            let ts = now_ms();
                            match drag.take() {
                                Some(DragMode::Wire(from_id)) => {
                                    if let Some(Hit::NodeInputPin(to_id, pin)) =
                                        hit_test(&l, &state, p.x, p.y)
                                    {
                                        if state.connect_pins(from_id, to_id, pin) {
                                            state.sem_log.log_human(
                                                ts,
                                                NID_GRAPH,
                                                "wire.connect",
                                                "Graph",
                                                &format!("#{}->#{} p{}", from_id, to_id, pin),
                                            );
                                        }
                                        state.pending_wire_from = None;
                                    }
                                    state.drag_wire_cursor = None;
                                    redraw = true;
                                }
                                Some(DragMode::Node(nid, _, _, true)) => {
                                    if let Some(n) = state.graph.find_node(nid) {
                                        state.sem_log.log_human(
                                            ts,
                                            NID_GRAPH,
                                            "node.move",
                                            &n.name,
                                            &format!("id={} ({},{})", nid, n.x, n.y),
                                        );
                                    }
                                }
                                _ => {}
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
            let _ = state.sem_log.flush_to_os(&mut client, win.wid);
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let state = engine::AppState::new();
        let l = engine::layout();
        println!("{}", semantic::schema_json(&state, &l));
    }
}

#[cfg(all(test, not(target_os = "none")))]
mod tests;
