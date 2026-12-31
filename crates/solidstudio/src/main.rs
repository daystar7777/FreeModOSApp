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

    use app_semantic::{
        dispatch_semantic_act_logged, is_alt_f4, LogActor, LogKind, LogLevel, SemanticLogger,
        NID_APP_CTL,
    };
    use gui_core::Font8x16;
    use studio_io::NativeFs;
    use uitk::{vk_to_ascii, GuiClient, UiEvent};
    use userlib::syscall;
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
    use crate::semantic::{
        self, build_semantic_tree, handle_semantic_act, merge_semantic_log,
    };
    use crate::ui::draw_app;

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DragMode {
        Window(i32, i32),
        Orbit(i32, i32),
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
            "solidstudio",
            reason,
        );
        let _ = state.sem_log.flush_to_os(client, wid);
    }

    fn handle_click(state: &mut AppState, hit: Hit, fs: &mut NativeFs) -> bool {
        let ts = now_ms();
        if hit != Hit::FilenameBox {
            state.focus = FocusArea::Viewport;
        }
        match hit {
            Hit::NewScene => {
                state.new_scene();
                state
                    .sem_log
                    .log_human(ts, semantic::NID_NEW, "scene.new", "New Scene", "click");
            }
            Hit::ResetDemo => {
                state.reset_demo();
                state
                    .sem_log
                    .log_human(ts, semantic::NID_DEMO, "scene.demo", "Demo", "click");
            }
            Hit::Undo => {
                state.undo();
                state
                    .sem_log
                    .log_human(ts, semantic::NID_UNDO, "undo", "Scene", &state.status.clone());
            }
            Hit::Redo => {
                state.redo();
                state
                    .sem_log
                    .log_human(ts, semantic::NID_REDO, "redo", "Scene", &state.status.clone());
            }
            Hit::ExportBinStl => {
                if let Err(e) = state.export_stl_binary(fs) {
                    state.status = format!("Export Binary STL failed: {}", e);
                } else {
                    state.sem_log.log_human(
                        ts,
                        semantic::NID_EXP_BIN_STL,
                        "export.stl_bin",
                        &state.filename.clone(),
                        "click",
                    );
                }
            }
            Hit::ExportAsciiStl => {
                if let Err(e) = state.export_stl_ascii(fs) {
                    state.status = format!("Export ASCII STL failed: {}", e);
                } else {
                    state.sem_log.log_human(
                        ts,
                        semantic::NID_EXP_ASC_STL,
                        "export.stl_ascii",
                        &state.filename.clone(),
                        "click",
                    );
                }
            }
            Hit::ExportObj => {
                if let Err(e) = state.export_obj(fs) {
                    state.status = format!("Export OBJ failed: {}", e);
                } else {
                    state.sem_log.log_human(
                        ts,
                        semantic::NID_EXP_OBJ,
                        "export.obj",
                        &state.filename.clone(),
                        "click",
                    );
                }
            }
            Hit::ExportPng => {
                if let Err(e) = state.export_png(fs) {
                    state.status = format!("Export PNG failed: {}", e);
                } else {
                    state.sem_log.log_human(
                        ts,
                        semantic::NID_EXP_PNG,
                        "export.png",
                        &state.filename.clone(),
                        "click",
                    );
                }
            }
            Hit::ImportStl => {
                if let Err(e) = state.import_stl_current(fs) {
                    state.status = format!("Import STL failed: {}", e);
                } else {
                    state.sem_log.log_human(
                        ts,
                        semantic::NID_IMP_STL,
                        "import.stl",
                        &state.filename.clone(),
                        "click",
                    );
                }
            }
            Hit::ImportObj => {
                if let Err(e) = state.import_obj_current(fs) {
                    state.status = format!("Import OBJ failed: {}", e);
                } else {
                    state.sem_log.log_human(
                        ts,
                        semantic::NID_IMP_OBJ,
                        "import.obj",
                        &state.filename.clone(),
                        "click",
                    );
                }
            }
            Hit::AddPrimitive(kind) => {
                state.add_primitive(kind);
                state.sem_log.log_human(
                    ts,
                    semantic::NID_PRIM_BASE,
                    "part.add",
                    kind.label(),
                    "click",
                );
            }
            Hit::CamPreset(preset) => {
                state.set_camera_preset(preset);
                state.sem_log.log_human(
                    ts,
                    semantic::NID_CAM_ISO,
                    "camera.preset",
                    "3D CAD Viewport",
                    &state.status.clone(),
                );
            }
            Hit::ZoomOut => {
                state.zoom_camera(false);
                state.sem_log.log_human(
                    ts,
                    semantic::NID_ZOOM_OUT,
                    "camera.zoom",
                    "Zoom Out",
                    &format!("{}mm", state.camera.distance as i32),
                );
            }
            Hit::ZoomIn => {
                state.zoom_camera(true);
                state.sem_log.log_human(
                    ts,
                    semantic::NID_ZOOM_IN,
                    "camera.zoom",
                    "Zoom In",
                    &format!("{}mm", state.camera.distance as i32),
                );
            }
            Hit::OrbitLeft => {
                state.orbit_camera(-15.0, 0.0);
                state.sem_log.log_human(
                    ts,
                    semantic::NID_ORBIT_LEFT,
                    "camera.orbit",
                    "3D CAD Viewport",
                    "yaw-15",
                );
            }
            Hit::OrbitRight => {
                state.orbit_camera(15.0, 0.0);
                state.sem_log.log_human(
                    ts,
                    semantic::NID_ORBIT_RIGHT,
                    "camera.orbit",
                    "3D CAD Viewport",
                    "yaw+15",
                );
            }
            Hit::OrbitUp => {
                state.orbit_camera(0.0, 12.0);
                state.sem_log.log_human(
                    ts,
                    semantic::NID_ORBIT_UP,
                    "camera.orbit",
                    "3D CAD Viewport",
                    "pitch+12",
                );
            }
            Hit::ShadeMode(mode) => {
                state.set_shading(mode);
                state.sem_log.log_human(
                    ts,
                    semantic::NID_SHADE_BASE,
                    "shade.set",
                    mode.label(),
                    "click",
                );
            }
            Hit::PartEye(slot) => {
                if let Some(idx) = state.part_index_for_slot(slot) {
                    state.toggle_part_visibility(idx);
                    state.sem_log.log_human(
                        ts,
                        semantic::NID_PART_ITEM_BASE + (slot as u32),
                        "part.visibility",
                        &state.scene.parts[idx].name.clone(),
                        if state.scene.parts[idx].visible { "shown" } else { "hidden" },
                    );
                }
            }
            Hit::PartRow(slot) => {
                if let Some(idx) = state.part_index_for_slot(slot) {
                    state.select_part(idx);
                    state.sem_log.log_human(
                        ts,
                        semantic::NID_PART_ITEM_BASE + (slot as u32),
                        "part.select",
                        &state.scene.parts[idx].name.clone(),
                        &format!("idx={}", idx),
                    );
                }
            }
            Hit::PartDup => {
                state.duplicate_selected();
                state.sem_log.log_human(
                    ts,
                    semantic::NID_PART_DUP,
                    "part.duplicate",
                    "Feature Tree",
                    &state.status.clone(),
                );
            }
            Hit::PartMirrorX => {
                state.mirror_selected_x();
                state.sem_log.log_human(
                    ts,
                    semantic::NID_PART_MIRROR_X,
                    "part.mirror",
                    "Feature Tree",
                    &state.status.clone(),
                );
            }
            Hit::PartArray => {
                state.polar_array_selected();
                state.sem_log.log_human(
                    ts,
                    semantic::NID_PART_ARRAY,
                    "part.array",
                    "Feature Tree",
                    &state.status.clone(),
                );
            }
            Hit::PartVisToggle => {
                state.toggle_selected_visibility();
                state.sem_log.log_human(
                    ts,
                    semantic::NID_PART_VIS,
                    "part.visibility",
                    "Feature Tree",
                    &state.status.clone(),
                );
            }
            Hit::PartMatCycle => {
                state.cycle_selected_material();
                state.sem_log.log_human(
                    ts,
                    semantic::NID_PART_MAT_CYCLE,
                    "part.material",
                    "Cycle Material",
                    &state.status.clone(),
                );
            }
            Hit::PartDelete => {
                state.delete_selected();
                state.sem_log.log_human(
                    ts,
                    semantic::NID_PART_DELETE,
                    "part.delete",
                    "Feature Tree",
                    &state.status.clone(),
                );
            }
            Hit::Viewport => {
                state.focus = FocusArea::Viewport;
            }
            Hit::TabParams => {
                state.inspector_tab = InspectorTab::Parameters;
                state
                    .sem_log
                    .log_human(ts, semantic::NID_TAB_PARAMS, "tab.select", "Parameters", "click");
            }
            Hit::TabFiles => {
                state.inspector_tab = InspectorTab::Files;
                state.refresh_home_files(fs);
                state
                    .sem_log
                    .log_human(ts, semantic::NID_TAB_FILES, "tab.select", "Files (/home)", "click");
            }
            Hit::FilenameBox => {
                state.focus = FocusArea::Filename;
                state
                    .sem_log
                    .log_human(ts, semantic::NID_FILENAME, "focus", "Filename", "click");
            }
            Hit::ParamDec(field) => {
                state.step_param(field, -1);
                state.sem_log.log_human(
                    ts,
                    semantic::NID_PARAM_DEC_BASE,
                    "param.step",
                    field.short_name(),
                    "-1",
                );
            }
            Hit::ParamInc(field) => {
                state.step_param(field, 1);
                state.sem_log.log_human(
                    ts,
                    semantic::NID_PARAM_INC_BASE,
                    "param.step",
                    field.short_name(),
                    "+1",
                );
            }
            Hit::MaterialSwatch(idx) => {
                state.set_selected_material(idx);
                state.sem_log.log_human(
                    ts,
                    semantic::NID_MATERIAL_BASE + (idx as u32),
                    "part.material",
                    "Material",
                    &state.status.clone(),
                );
            }
            Hit::ScanFiles => {
                state.refresh_home_files(fs);
                state.sem_log.log_human(
                    ts,
                    semantic::NID_SCAN_FILES,
                    "files.scan",
                    "/home",
                    &format!("{} files", state.home_files.len()),
                );
            }
            Hit::FileRow(slot) => {
                let idx = state.file_scroll + slot;
                if let Some(entry) = state.home_files.get(idx).cloned() {
                    if let Err(e) = state.open_cad_path(&entry.path, fs) {
                        state.status = format!("Import failed: {}", e);
                    } else {
                        state.sem_log.log_human(
                            ts,
                            semantic::NID_FILE_ITEM_BASE + (slot as u32),
                            "file.open",
                            &entry.name,
                            "click",
                        );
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
        let ts = now_ms();

        if ctrl {
            let Some(ch) = vk_to_ascii(vk, mods & !MOD_CTRL) else {
                return false;
            };
            match ch.to_ascii_lowercase() {
                b'z' => {
                    state.undo();
                    state
                        .sem_log
                        .log_human(ts, semantic::NID_UNDO, "shortcut", "Undo", "Ctrl+Z");
                    return true;
                }
                b'y' => {
                    state.redo();
                    state
                        .sem_log
                        .log_human(ts, semantic::NID_REDO, "shortcut", "Redo", "Ctrl+Y");
                    return true;
                }
                b'd' => {
                    state.duplicate_selected();
                    state.sem_log.log_human(
                        ts,
                        semantic::NID_PART_DUP,
                        "shortcut",
                        "Duplicate",
                        "Ctrl+D",
                    );
                    return true;
                }
                b'n' => {
                    state.new_scene();
                    state
                        .sem_log
                        .log_human(ts, semantic::NID_NEW, "shortcut", "New Scene", "Ctrl+N");
                    return true;
                }
                b's' => {
                    if let Err(e) = state.export_stl_binary(fs) {
                        state.status = format!("Export Binary STL failed: {}", e);
                    }
                    state.sem_log.log_human(
                        ts,
                        semantic::NID_EXP_BIN_STL,
                        "shortcut",
                        "Export STL",
                        "Ctrl+S",
                    );
                    return true;
                }
                b'o' => {
                    if let Err(e) = state.export_obj(fs) {
                        state.status = format!("Export OBJ failed: {}", e);
                    }
                    state.sem_log.log_human(
                        ts,
                        semantic::NID_EXP_OBJ,
                        "shortcut",
                        "Export OBJ",
                        "Ctrl+O",
                    );
                    return true;
                }
                b'e' => {
                    if let Err(e) = state.export_png(fs) {
                        state.status = format!("Export PNG failed: {}", e);
                    }
                    state.sem_log.log_human(
                        ts,
                        semantic::NID_EXP_PNG,
                        "shortcut",
                        "Export PNG",
                        "Ctrl+E",
                    );
                    return true;
                }
                _ => return false,
            }
        }

        if state.focus == FocusArea::Filename {
            match vk {
                VK_ESCAPE | VK_RETURN => {
                    state.focus = FocusArea::Viewport;
                    state.sem_log.log_human(
                        ts,
                        semantic::NID_FILENAME,
                        "filename.commit",
                        &state.filename.clone(),
                        "key",
                    );
                    return true;
                }
                VK_BACK => {
                    state.pop_filename_char();
                    state.sem_log.log_human(
                        ts,
                        semantic::NID_FILENAME,
                        "filename.edit",
                        "Filename",
                        "backspace",
                    );
                    return true;
                }
                _ => {
                    if let Some(b) = vk_to_ascii(vk, mods) {
                        state.push_filename_char(b as char);
                        state.sem_log.log_human(
                            ts,
                            semantic::NID_FILENAME,
                            "filename.edit",
                            "Filename",
                            "type",
                        );
                        return true;
                    }
                    return false;
                }
            }
        }

        if vk == VK_DELETE {
            state.delete_selected();
            state
                .sem_log
                .log_human(ts, semantic::NID_PART_DELETE, "key.delete", "Part", "Del");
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
        state.sem_log.log_human(
            ts,
            semantic::NID_VIEWPORT,
            "key.viewport",
            "3D CAD Viewport",
            &state.status.clone(),
        );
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
        let _ = state.sem_log.flush_to_os(&mut client, win.wid);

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
                        log_exit(&mut state, &mut client, win.wid, "close_request");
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
                        let pre_tree = build_semantic_tree(&state, &l);
                        let mut outer_log = core::mem::replace(
                            &mut state.sem_log,
                            SemanticLogger::new("solidstudio"),
                        );
                        let mutated = dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut outer_log,
                            now_ms(),
                            Some(&pre_tree),
                            |nid, action| handle_semantic_act(&mut state, &l, &mut fs, nid, action),
                        );
                        merge_semantic_log(&mut outer_log, &state.sem_log);
                        state.sem_log = outer_log;
                        let _ = state.sem_log.flush_to_os(&mut client, win.wid);
                        if mutated {
                            draw_app(&mut client, &mut win, &font, &state, &l, hovered);
                            last_win_pos = (win.x, win.y);
                            build_semantic_tree(&state, &l).commit_if_changed(
                                &mut client,
                                &win,
                                &mut semantic_hash,
                            );
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if is_alt_f4(k.vk, k.modifiers) {
                            log_exit(&mut state, &mut client, win.wid, "alt_f4");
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
                                log_exit(&mut state, &mut client, win.wid, "close_button");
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
                            if matches!(drag, Some(DragMode::Orbit(_, _))) {
                                state.sem_log.log_human(
                                    now_ms(),
                                    semantic::NID_VIEWPORT,
                                    "camera.orbit",
                                    "3D CAD Viewport",
                                    &format!(
                                        "yaw={} pitch={}",
                                        state.camera.yaw_deg as i32, state.camera.pitch_deg as i32
                                    ),
                                );
                            }
                            drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            let ts = now_ms();
                            if l.viewport.contains_point(p.x, p.y) {
                                if p.wheel > 0 {
                                    state.zoom_camera(true);
                                } else if p.wheel < 0 {
                                    state.zoom_camera(false);
                                }
                                state.sem_log.log_human(
                                    ts,
                                    semantic::NID_VIEWPORT,
                                    "wheel.zoom",
                                    "3D CAD Viewport",
                                    &format!("{}mm", state.camera.distance as i32),
                                );
                                redraw = true;
                            } else if l.part_list_rect.contains_point(p.x, p.y) {
                                let max_s = state.scene.parts.len().saturating_sub(PARTS_VISIBLE);
                                if p.wheel > 0 {
                                    state.part_scroll = state.part_scroll.saturating_sub(1);
                                } else if p.wheel < 0 {
                                    state.part_scroll = (state.part_scroll + 1).min(max_s);
                                }
                                state.sem_log.log_human(
                                    ts,
                                    semantic::NID_PART_LIST,
                                    "wheel.scroll",
                                    "Feature Tree",
                                    &format!("offset={}", state.part_scroll),
                                );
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
                                state.sem_log.log_human(
                                    ts,
                                    semantic::NID_FILE_LIST,
                                    "wheel.scroll",
                                    "Home CAD Files",
                                    &format!("offset={}", state.file_scroll),
                                );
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
        let l = engine::layout();
        let st = engine::AppState::new();
        println!("{}", semantic::schema_json(&st, &l));
    }
}

#[cfg(all(test, not(target_os = "none")))]
mod tests;
