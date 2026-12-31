//! PhotoStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust layered raster
//! & Adobe `.psd` photo editor.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod canvas;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod psd;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use alloc::string::String;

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
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_ESCAPE, VK_RETURN,
        WS_VISIBLE,
    };

    use crate::canvas::{SelectionRect, Tool};
    use crate::engine::{
        hit_test, layout, AdjField, AppState, FocusArea, Hit, InspectorTab, Layout, SWATCH_COLORS,
        WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, NID_ADJ_RESET, NID_BLEND_MODE, NID_BRUSH_MINUS,
        NID_BRUSH_PLUS, NID_CANVAS, NID_CLEAR_SEL, NID_CROP, NID_DEMO, NID_EXP_BMP, NID_EXP_PDF,
        NID_EXP_PNG, NID_FILENAME, NID_FILE_LIST, NID_FLATTEN, NID_HARDNESS, NID_LAYER_ADD,
        NID_LAYER_DEL, NID_LAYER_DOWN, NID_LAYER_DUP, NID_LAYER_LIST, NID_LAYER_MERGE,
        NID_LAYER_UP, NID_LOCK_TOGGLE, NID_MASK_CLEAR, NID_MASK_TOGGLE, NID_NEW,
        NID_OPACITY_MINUS, NID_OPACITY_PLUS, NID_OPEN, NID_REDO, NID_SAVE_PSD,
        NID_SHAPE_FILL, NID_SWAP_COLORS, NID_TAB_ADJUST, NID_TAB_LAYERS, NID_UNDO, NID_ZOOM_FIT,
        NID_ZOOM_IN, NID_ZOOM_OUT,
    };
    use crate::ui::draw_app;

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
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
            "photostudio",
            reason,
        );
        let _ = state.sem_log.flush_to_os(client, wid);
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DragMode {
        Window(i32, i32),
        Stroke(i32, i32),
        Shape(Tool, i32, i32, i32, i32),
        MoveLayer(i32, i32),
    }

    fn handle_click(state: &mut AppState, hit: Hit, l: &Layout, fs: &mut NativeFs) -> bool {
        let ts = now_ms();
        if hit != Hit::FilenameBox {
            state.focus = FocusArea::Canvas;
        }
        match hit {
            Hit::NewDoc => {
                state.new_blank_doc();
                state.sem_log.log_human(ts, NID_NEW, "doc.new", "New Canvas", "320x240");
            }
            Hit::OpenHome => {
                state.refresh_home_files(fs);
                state.inspector_tab = InspectorTab::AdjustFiles;
                state.sem_log.log_human(
                    ts,
                    NID_OPEN,
                    "open",
                    "Home Files",
                    &format!("{} files", state.home_files.len()),
                );
            }
            Hit::SavePsd => match state.save_psd(fs) {
                Ok(path) => state.sem_log.log_file(
                    ts,
                    LogActor::Human,
                    "psd.save",
                    &path,
                    &format!("{} layers", state.doc.layers.len()),
                ),
                Err(e) => {
                    state.status = format!("Save PSD failed: {}", e);
                    state.sem_log.log_error(ts, NID_SAVE_PSD, "psd.save", &state.filename.clone(), &e);
                }
            },
            Hit::ExportPng => match state.export_png(fs) {
                Ok(path) => state.sem_log.log_file(
                    ts,
                    LogActor::Human,
                    "png.export",
                    &path,
                    &format!("{}x{}", state.doc.width, state.doc.height),
                ),
                Err(e) => {
                    state.status = format!("Export PNG failed: {}", e);
                    state.sem_log.log_error(ts, NID_EXP_PNG, "png.export", &state.filename.clone(), &e);
                }
            },
            Hit::ExportPdf => match state.export_pdf(fs) {
                Ok(path) => state.sem_log.log_file(ts, LogActor::Human, "pdf.export", &path, "1 page"),
                Err(e) => {
                    state.status = format!("Export PDF failed: {}", e);
                    state.sem_log.log_error(ts, NID_EXP_PDF, "pdf.export", &state.filename.clone(), &e);
                }
            },
            Hit::Undo => {
                state.undo();
                let st = state.status.clone();
                state.sem_log.log_human(ts, NID_UNDO, "undo", "Canvas", &st);
            }
            Hit::Redo => {
                state.redo();
                let st = state.status.clone();
                state.sem_log.log_human(ts, NID_REDO, "redo", "Canvas", &st);
            }
            Hit::ZoomOut => {
                state.zoom_out(l.canvas);
                state.sem_log.log_human(
                    ts,
                    NID_ZOOM_OUT,
                    "zoom",
                    "Zoom Level",
                    &format!("{}%", state.effective_zoom_pct(l.canvas)),
                );
            }
            Hit::ZoomFit => {
                state.zoom_to_fit();
                state.sem_log.log_human(ts, NID_ZOOM_FIT, "zoom", "Zoom Level", "fit");
            }
            Hit::ZoomIn => {
                state.zoom_in(l.canvas);
                state.sem_log.log_human(
                    ts,
                    NID_ZOOM_IN,
                    "zoom",
                    "Zoom Level",
                    &format!("{}%", state.effective_zoom_pct(l.canvas)),
                );
            }
            Hit::CropSel => {
                state.crop_to_selection();
                let st = state.status.clone();
                state.sem_log.log_human(ts, NID_CROP, "crop", "Canvas", &st);
            }
            Hit::ClearSel => {
                state.clear_selection();
                state.sem_log.log_human(ts, NID_CLEAR_SEL, "select.clear", "Canvas", "cleared");
            }
            Hit::Filter(kind) => {
                state.apply_filter(kind);
                state.sem_log.log_human(ts, NID_CANVAS, "filter", kind.label(), "applied");
            }
            Hit::Flatten => {
                if state.doc.flatten_all() {
                    state.recomposite();
                    state.status = String::from("Flattened all layers");
                    state.sem_log.log_human(ts, NID_FLATTEN, "doc.flatten", "Layers", "1 layer");
                }
            }
            Hit::ResetDemo => {
                state.reset_showcase_doc();
                state.sem_log.log_human(ts, NID_DEMO, "doc.demo", "Showcase", "4 layers");
            }
            Hit::Tool(t) => {
                state.set_tool(t);
                state.sem_log.log_human(ts, NID_CANVAS, "tool", t.label(), "selected");
            }
            Hit::ShapeFillToggle => {
                state.shape_filled = !state.shape_filled;
                state.status = if state.shape_filled {
                    String::from("Shapes: Filled")
                } else {
                    String::from("Shapes: Outlined")
                };
                state.sem_log.log_human(
                    ts,
                    NID_SHAPE_FILL,
                    "toggle",
                    "Shape Filled",
                    if state.shape_filled { "on" } else { "off" },
                );
            }
            Hit::BrushMinus => {
                state.adjust_brush_size(-2);
                state.sem_log.log_human(
                    ts,
                    NID_BRUSH_MINUS,
                    "brush.size",
                    "Brush Size",
                    &format!("{}px", state.brush_size),
                );
            }
            Hit::BrushPlus => {
                state.adjust_brush_size(2);
                state.sem_log.log_human(
                    ts,
                    NID_BRUSH_PLUS,
                    "brush.size",
                    "Brush Size",
                    &format!("{}px", state.brush_size),
                );
            }
            Hit::HardnessToggle => {
                state.toggle_hardness();
                state.sem_log.log_human(
                    ts,
                    NID_HARDNESS,
                    "toggle",
                    "Hard Brush",
                    if state.brush_hard { "hard" } else { "soft" },
                );
            }
            Hit::SwapColors => {
                state.swap_colors();
                let st = state.status.clone();
                state.sem_log.log_human(ts, NID_SWAP_COLORS, "color.swap", "FG/BG", &st);
            }
            Hit::Swatch(i) => {
                if let Some(&col) = SWATCH_COLORS.get(i) {
                    state.fg_color = col;
                    state.status = format!("Selected swatch #{}", i + 1);
                    state.sem_log.log_human(
                        ts,
                        NID_SWAP_COLORS,
                        "color.swatch",
                        "Swatch",
                        &format!("#{}", i + 1),
                    );
                }
            }
            Hit::Canvas => {
                state.focus = FocusArea::Canvas;
            }
            Hit::TabLayers => {
                state.inspector_tab = InspectorTab::Layers;
                state.sem_log.log_human(ts, NID_TAB_LAYERS, "tab", "Layers", "active");
            }
            Hit::TabAdjustFiles => {
                state.inspector_tab = InspectorTab::AdjustFiles;
                state.refresh_home_files(fs);
                state.sem_log.log_human(ts, NID_TAB_ADJUST, "tab", "Adjust & Files", "active");
            }
            Hit::FilenameBox => {
                state.focus = FocusArea::Filename;
                state.sem_log.log_human(ts, NID_FILENAME, "focus", "Filename", "editing");
            }
            Hit::BlendCycle => {
                state.cycle_blend_mode();
                let lbl = state.doc.active().blend_mode.label();
                state.sem_log.log_human(ts, NID_BLEND_MODE, "layer.blend", "Blend Mode", lbl);
            }
            Hit::OpacityMinus => {
                state.step_opacity(-10);
                let op = state.doc.active().opacity;
                state.sem_log.log_human(ts, NID_OPACITY_MINUS, "layer.opacity", "Opacity", &format!("{}%", op));
            }
            Hit::OpacityPlus => {
                state.step_opacity(10);
                let op = state.doc.active().opacity;
                state.sem_log.log_human(ts, NID_OPACITY_PLUS, "layer.opacity", "Opacity", &format!("{}%", op));
            }
            Hit::MaskToggle => {
                let msg = state.doc.toggle_or_add_mask();
                state.recomposite();
                state.status = String::from(msg);
                state.sem_log.log_human(ts, NID_MASK_TOGGLE, "layer.mask", "Mask", msg);
            }
            Hit::MaskClear => {
                if state.doc.apply_or_clear_mask(false) {
                    state.recomposite();
                    state.status = String::from("Cleared layer mask");
                    state.sem_log.log_human(ts, NID_MASK_CLEAR, "layer.mask", "Mask", "cleared");
                }
            }
            Hit::LockToggle => {
                let locked = !state.doc.active().locked;
                state.doc.active_mut().locked = locked;
                state.status = if locked {
                    String::from("Layer locked")
                } else {
                    String::from("Layer unlocked")
                };
                state.sem_log.log_human(
                    ts,
                    NID_LOCK_TOGGLE,
                    "layer.lock",
                    "Lock Layer",
                    if locked { "locked" } else { "unlocked" },
                );
            }
            Hit::LayerEye(slot) => {
                if let Some(idx) = state.layer_index_for_slot(slot) {
                    state.toggle_layer_visibility(idx);
                    let st = state.status.clone();
                    state.sem_log.log_human(ts, NID_LAYER_LIST, "layer.visible", "Layer Stack", &st);
                }
            }
            Hit::LayerRow(slot) => {
                if let Some(idx) = state.layer_index_for_slot(slot) {
                    state.select_layer_idx(idx);
                    let name = state.doc.active().name.clone();
                    state.sem_log.log_human(ts, NID_LAYER_LIST, "layer.select", &name, &format!("idx={}", idx));
                }
            }
            Hit::LayerAdd => {
                if state.doc.add_layer(None) {
                    state.ensure_active_layer_visible();
                    state.recomposite();
                    let name = state.doc.active().name.clone();
                    state.status = format!("Added '{}'", name);
                    state.sem_log.log_human(ts, NID_LAYER_ADD, "layer.add", &name, "added");
                }
            }
            Hit::LayerDup => {
                if state.doc.duplicate_active_layer() {
                    state.ensure_active_layer_visible();
                    state.recomposite();
                    let name = state.doc.active().name.clone();
                    state.status = format!("Duplicated '{}'", name);
                    state.sem_log.log_human(ts, NID_LAYER_DUP, "layer.dup", &name, "duplicated");
                }
            }
            Hit::LayerMerge => {
                if state.doc.merge_down() {
                    state.ensure_active_layer_visible();
                    state.recomposite();
                    state.status = String::from("Merged active layer down");
                    state.sem_log.log_human(ts, NID_LAYER_MERGE, "layer.merge", "Layer Stack", "merged down");
                }
            }
            Hit::LayerUp => {
                if state.doc.move_layer_up() {
                    state.ensure_active_layer_visible();
                    state.recomposite();
                    state.status = String::from("Moved layer up");
                    state.sem_log.log_human(ts, NID_LAYER_UP, "layer.up", "Layer Stack", "up");
                }
            }
            Hit::LayerDown => {
                if state.doc.move_layer_down() {
                    state.ensure_active_layer_visible();
                    state.recomposite();
                    state.status = String::from("Moved layer down");
                    state.sem_log.log_human(ts, NID_LAYER_DOWN, "layer.down", "Layer Stack", "down");
                }
            }
            Hit::LayerDel => {
                if state.doc.delete_active_layer() {
                    state.ensure_active_layer_visible();
                    state.recomposite();
                    state.status = String::from("Deleted layer");
                    state.sem_log.log_human(ts, NID_LAYER_DEL, "layer.del", "Layer Stack", "deleted");
                }
            }
            Hit::AdjReset => {
                state.reset_adjustments();
                state.sem_log.log_human(ts, NID_ADJ_RESET, "adjust.reset", "Adjustments", "reset");
            }
            Hit::AdjDec(field) => {
                let step = match field {
                    AdjField::Hue => -15,
                    _ => -10,
                };
                state.step_adjustment(field, step);
                let st = state.status.clone();
                state.sem_log.log_human(ts, NID_TAB_ADJUST, "adjust", "Tone", &st);
            }
            Hit::AdjInc(field) => {
                let step = match field {
                    AdjField::Hue => 15,
                    _ => 10,
                };
                state.step_adjustment(field, step);
                let st = state.status.clone();
                state.sem_log.log_human(ts, NID_TAB_ADJUST, "adjust", "Tone", &st);
            }
            Hit::RefreshFiles => {
                state.refresh_home_files(fs);
                state.sem_log.log_file(
                    ts,
                    LogActor::Human,
                    "files.refresh",
                    "/home",
                    &format!("{} files", state.home_files.len()),
                );
            }
            Hit::ExportBmp => match state.export_bmp(fs) {
                Ok(path) => state.sem_log.log_file(
                    ts,
                    LogActor::Human,
                    "bmp.export",
                    &path,
                    &format!("{}x{}", state.doc.width, state.doc.height),
                ),
                Err(e) => {
                    state.status = format!("Export BMP failed: {}", e);
                    state.sem_log.log_error(ts, NID_EXP_BMP, "bmp.export", &state.filename.clone(), &e);
                }
            },
            Hit::FileRow(slot) => {
                let idx = state.file_scroll + slot;
                if let Some(entry) = state.home_files.get(idx).cloned() {
                    match state.open_path(&entry.path, fs) {
                        Ok(()) => state.sem_log.log_file(
                            ts,
                            LogActor::Human,
                            "file.open",
                            &entry.path,
                            &format!("{}x{}", state.doc.width, state.doc.height),
                        ),
                        Err(e) => {
                            state.status = format!("Open failed: {}", e);
                            state.sem_log.log_error(ts, NID_FILE_LIST, "file.open", &entry.path, &e);
                        }
                    }
                }
            }
        }
        true
    }

    fn handle_key(
        state: &mut AppState,
        vk: u16,
        mods: u32,
        l: &Layout,
        fs: &mut NativeFs,
    ) -> bool {
        let ts = now_ms();
        let alt = (mods & MOD_ALT) != 0;
        let ctrl = (mods & MOD_CTRL) != 0;
        if alt {
            return false;
        }

        // Ctrl shortcuts work regardless of focus
        if ctrl {
            let Some(ch) = vk_to_ascii(vk, mods & !MOD_CTRL) else {
                return false;
            };
            match ch.to_ascii_lowercase() {
                b'z' => {
                    state.undo();
                    state.sem_log.log_human(ts, NID_UNDO, "key.undo", "Canvas", "ctrl+z");
                    return true;
                }
                b'y' => {
                    state.redo();
                    state.sem_log.log_human(ts, NID_REDO, "key.redo", "Canvas", "ctrl+y");
                    return true;
                }
                b's' => {
                    match state.save_psd(fs) {
                        Ok(path) => state.sem_log.log_file(ts, LogActor::Human, "psd.save", &path, "ctrl+s"),
                        Err(e) => {
                            state.status = format!("Save PSD failed: {}", e);
                            state.sem_log.log_error(ts, NID_SAVE_PSD, "psd.save", &state.filename.clone(), &e);
                        }
                    }
                    return true;
                }
                b'e' => {
                    match state.export_png(fs) {
                        Ok(path) => state.sem_log.log_file(ts, LogActor::Human, "png.export", &path, "ctrl+e"),
                        Err(e) => {
                            state.status = format!("Export PNG failed: {}", e);
                            state.sem_log.log_error(ts, NID_EXP_PNG, "png.export", &state.filename.clone(), &e);
                        }
                    }
                    return true;
                }
                b'n' => {
                    state.new_blank_doc();
                    state.sem_log.log_human(ts, NID_NEW, "key.new", "Canvas", "ctrl+n");
                    return true;
                }
                b'd' => {
                    state.clear_selection();
                    state.sem_log.log_human(ts, NID_CLEAR_SEL, "key.clear_sel", "Canvas", "ctrl+d");
                    return true;
                }
                _ => return false,
            }
        }

        // Filename textbox editing
        if state.focus == FocusArea::Filename {
            match vk {
                VK_ESCAPE | VK_RETURN => {
                    state.focus = FocusArea::Canvas;
                    let fname = state.filename.clone();
                    state.sem_log.log_human(ts, NID_FILENAME, "filename.commit", "Filename", &fname);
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

        if vk == VK_ESCAPE {
            state.clear_selection();
            return true;
        }

        let Some(ch) = vk_to_ascii(vk, mods) else {
            return false;
        };
        match ch.to_ascii_lowercase() {
            b'b' => state.set_tool(Tool::Brush),
            b'e' => state.set_tool(Tool::Eraser),
            b'g' => state.set_tool(Tool::Fill),
            b'i' => state.set_tool(Tool::Eyedropper),
            b'u' => state.set_tool(Tool::Rect),
            b'o' => state.set_tool(Tool::Ellipse),
            b'l' => state.set_tool(Tool::Line),
            b'm' => state.set_tool(Tool::SelectRect),
            b'v' => state.set_tool(Tool::Move),
            b'[' => state.adjust_brush_size(-2),
            b']' => state.adjust_brush_size(2),
            b'x' => state.swap_colors(),
            b'+' | b'=' => state.zoom_in(l.canvas),
            b'-' | b'_' => state.zoom_out(l.canvas),
            b'0' => state.zoom_to_fit(),
            _ => return false,
        }
        let st = state.status.clone();
        state.sem_log.log_human(ts, NID_CANVAS, "key.shortcut", "PhotoStudio", &st);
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
            "PhotoStudio Pro",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let l = layout();
        let mut fs = NativeFs::new();
        let mut state = AppState::new();
        state.refresh_home_files(&fs);
        state.status = String::from("Ready — 4-layer showcase loaded (320x240)");
        state.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "photostudio",
            &format!(
                "{}x{} layers={} files={}",
                state.doc.width,
                state.doc.height,
                state.doc.layers.len(),
                state.home_files.len()
            ),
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
                            state.shape_preview = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let pre_tree = build_semantic_tree(&state, &l);
                        let mut sem_log = core::mem::replace(
                            &mut state.sem_log,
                            SemanticLogger::new("photostudio"),
                        );
                        let mutated = dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut sem_log,
                            now_ms(),
                            Some(&pre_tree),
                            |nid, action| handle_semantic_act(&mut state, &l, &mut fs, nid, action),
                        );
                        state.sem_log = sem_log;
                        if mutated {
                            redraw = true;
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
                            state.shape_preview = None;
                            redraw = true;
                        } else {
                            redraw |= handle_key(&mut state, k.vk, k.modifiers, &l, &mut fs);
                        }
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
                                if hit == Hit::Canvas {
                                    state.focus = FocusArea::Canvas;
                                    if let Some((cx, cy)) = state.screen_to_canvas(p.x, p.y, l.canvas) {
                                        match state.tool {
                                            Tool::Brush | Tool::Eraser => {
                                                let erase = state.tool == Tool::Eraser;
                                                state.doc.push_undo_active_layer();
                                                state.doc.stroke_segment(
                                                    cx,
                                                    cy,
                                                    cx,
                                                    cy,
                                                    state.fg_color,
                                                    state.brush_size,
                                                    state.brush_hard,
                                                    erase,
                                                );
                                                state.recomposite();
                                                drag = Some(DragMode::Stroke(cx, cy));
                                                redraw = true;
                                            }
                                            Tool::Fill => {
                                                if state.doc.flood_fill(cx as u32, cy as u32, state.fg_color, 18) {
                                                    state.recomposite();
                                                    state.status = format!("Filled at ({},{})", cx, cy);
                                                    state.sem_log.log_human(
                                                        ts,
                                                        NID_CANVAS,
                                                        "paint.fill",
                                                        "PhotoStudio Canvas",
                                                        &format!("({},{})", cx, cy),
                                                    );
                                                    redraw = true;
                                                }
                                            }
                                            Tool::Eyedropper => {
                                                state.pick_color_at(cx as u32, cy as u32);
                                                let st = state.status.clone();
                                                state.sem_log.log_human(
                                                    ts,
                                                    NID_CANVAS,
                                                    "color.pick",
                                                    "PhotoStudio Canvas",
                                                    &st,
                                                );
                                                redraw = true;
                                            }
                                            Tool::Rect | Tool::Ellipse | Tool::Line | Tool::SelectRect => {
                                                let t = state.tool;
                                                drag = Some(DragMode::Shape(t, cx, cy, cx, cy));
                                                state.shape_preview = Some((t, cx, cy, cx, cy));
                                                redraw = true;
                                            }
                                            Tool::Move => {
                                                state.doc.push_undo_active_layer();
                                                drag = Some(DragMode::MoveLayer(cx, cy));
                                                redraw = true;
                                            }
                                        }
                                    }
                                } else {
                                    drag = None;
                                    redraw |= handle_click(&mut state, hit, &l, &mut fs);
                                }
                            } else if win.is_in_titlebar(p.x, p.y) {
                                drag = Some(DragMode::Window(p.x, p.y));
                            }
                        }
                        POINTER_KIND_MOVE => {
                            state.update_hover_cursor(p.x, p.y, l.canvas);
                            match drag {
                                Some(DragMode::Window(dx, dy)) => {
                                    let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                    if (nx, ny) != (win.x, win.y) {
                                        let _ = client.move_window(&mut win, nx, ny);
                                    }
                                }
                                Some(DragMode::Stroke(lx, ly)) => {
                                    let (cx, cy) = state.screen_to_canvas_clamped(p.x, p.y, l.canvas);
                                    if (cx, cy) != (lx, ly) {
                                        let erase = state.tool == Tool::Eraser;
                                        state.doc.stroke_segment(
                                            lx,
                                            ly,
                                            cx,
                                            cy,
                                            state.fg_color,
                                            state.brush_size,
                                            state.brush_hard,
                                            erase,
                                        );
                                        state.recomposite();
                                        drag = Some(DragMode::Stroke(cx, cy));
                                        redraw = true;
                                    }
                                }
                                Some(DragMode::Shape(t, x0, y0, _, _)) => {
                                    let (cx, cy) = state.screen_to_canvas_clamped(p.x, p.y, l.canvas);
                                    drag = Some(DragMode::Shape(t, x0, y0, cx, cy));
                                    state.shape_preview = Some((t, x0, y0, cx, cy));
                                    redraw = true;
                                }
                                Some(DragMode::MoveLayer(lx, ly)) => {
                                    let (cx, cy) = state.screen_to_canvas_clamped(p.x, p.y, l.canvas);
                                    let dx = cx - lx;
                                    let dy = cy - ly;
                                    if dx != 0 || dy != 0 {
                                        state.doc.offset_active_layer(dx, dy);
                                        state.recomposite();
                                        drag = Some(DragMode::MoveLayer(cx, cy));
                                        redraw = true;
                                    }
                                }
                                None => {
                                    let next_h = hit_test(&l, &state, p.x, p.y);
                                    if next_h != hovered || l.canvas.contains_point(p.x, p.y) {
                                        hovered = next_h;
                                        redraw = true;
                                    }
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            let ts = now_ms();
                            match drag.take() {
                                Some(DragMode::Shape(t, x0, y0, x1, y1)) => {
                                    state.shape_preview = None;
                                    match t {
                                        Tool::Rect => {
                                            state.doc.draw_rect_shape(
                                                x0,
                                                y0,
                                                x1,
                                                y1,
                                                state.fg_color,
                                                state.shape_filled,
                                                state.brush_size,
                                            );
                                            state.recomposite();
                                            state.status = format!("Drew Rect ({},{})->({},{})", x0, y0, x1, y1);
                                            state.sem_log.log_human(
                                                ts,
                                                NID_CANVAS,
                                                "paint.rect",
                                                "PhotoStudio Canvas",
                                                &format!("({},{})->({},{})", x0, y0, x1, y1),
                                            );
                                        }
                                        Tool::Ellipse => {
                                            state.doc.draw_ellipse_shape(
                                                x0,
                                                y0,
                                                x1,
                                                y1,
                                                state.fg_color,
                                                state.shape_filled,
                                                state.brush_size,
                                            );
                                            state.recomposite();
                                            state.status = format!("Drew Ellipse ({},{})->({},{})", x0, y0, x1, y1);
                                            state.sem_log.log_human(
                                                ts,
                                                NID_CANVAS,
                                                "paint.ellipse",
                                                "PhotoStudio Canvas",
                                                &format!("({},{})->({},{})", x0, y0, x1, y1),
                                            );
                                        }
                                        Tool::Line => {
                                            state.doc.draw_line_shape(
                                                x0,
                                                y0,
                                                x1,
                                                y1,
                                                state.fg_color,
                                                state.brush_size,
                                                state.brush_hard,
                                            );
                                            state.recomposite();
                                            state.status = format!("Drew Line ({},{})->({},{})", x0, y0, x1, y1);
                                            state.sem_log.log_human(
                                                ts,
                                                NID_CANVAS,
                                                "paint.line",
                                                "PhotoStudio Canvas",
                                                &format!("({},{})->({},{})", x0, y0, x1, y1),
                                            );
                                        }
                                        Tool::SelectRect => {
                                            state.doc.selection = SelectionRect::from_points(
                                                x0,
                                                y0,
                                                x1,
                                                y1,
                                                state.doc.width,
                                                state.doc.height,
                                            );
                                            if let Some(s) = state.doc.selection {
                                                state.status = format!("Selected {}x{} at ({},{})", s.w, s.h, s.x, s.y);
                                            } else {
                                                state.status = String::from("Selection cleared");
                                            }
                                            let st = state.status.clone();
                                            state.sem_log.log_human(ts, NID_CANVAS, "select", "PhotoStudio Canvas", &st);
                                        }
                                        _ => {}
                                    }
                                    redraw = true;
                                }
                                Some(DragMode::Stroke(x, y)) => {
                                    state.sem_log.log_human(
                                        ts,
                                        NID_CANVAS,
                                        if state.tool == Tool::Eraser {
                                            "paint.eraser"
                                        } else {
                                            "paint.brush"
                                        },
                                        "PhotoStudio Canvas",
                                        &format!("end=({},{}) {}px", x, y, state.brush_size),
                                    );
                                }
                                Some(DragMode::MoveLayer(x, y)) => {
                                    state.sem_log.log_human(
                                        ts,
                                        NID_CANVAS,
                                        "layer.move",
                                        "PhotoStudio Canvas",
                                        &format!("end=({},{})", x, y),
                                    );
                                }
                                _ => {}
                            }
                        }
                        POINTER_KIND_WHEEL => {
                            let ts = now_ms();
                            if l.canvas.contains_point(p.x, p.y) {
                                if p.wheel > 0 {
                                    state.zoom_in(l.canvas);
                                } else if p.wheel < 0 {
                                    state.zoom_out(l.canvas);
                                }
                                state.sem_log.log_human(
                                    ts,
                                    NID_CANVAS,
                                    "wheel.zoom",
                                    "PhotoStudio Canvas",
                                    &format!("{}%", state.effective_zoom_pct(l.canvas)),
                                );
                                redraw = true;
                            } else if state.inspector_tab == InspectorTab::Layers
                                && l.layer_list_rect.contains_point(p.x, p.y)
                            {
                                let max_s = state.doc.layers.len().saturating_sub(crate::engine::LAYERS_VISIBLE);
                                if p.wheel > 0 {
                                    state.layer_scroll = state.layer_scroll.saturating_sub(1);
                                } else if p.wheel < 0 {
                                    state.layer_scroll = (state.layer_scroll + 1).min(max_s);
                                }
                                state.sem_log.log_human(
                                    ts,
                                    NID_LAYER_LIST,
                                    "wheel.scroll",
                                    "Layer Stack",
                                    &format!("offset={}", state.layer_scroll),
                                );
                                redraw = true;
                            } else if state.inspector_tab == InspectorTab::AdjustFiles
                                && l.file_list_rect.contains_point(p.x, p.y)
                            {
                                let max_s = state.home_files.len().saturating_sub(crate::engine::FILES_VISIBLE);
                                if p.wheel > 0 {
                                    state.file_scroll = state.file_scroll.saturating_sub(1);
                                } else if p.wheel < 0 {
                                    state.file_scroll = (state.file_scroll + 1).min(max_s);
                                }
                                state.sem_log.log_human(
                                    ts,
                                    NID_FILE_LIST,
                                    "wheel.scroll",
                                    "Home Files",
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
        let state = engine::AppState::new();
        let l = engine::layout();
        println!("{}", semantic::schema_json(&state, &l));
    }
}

#[cfg(all(test, not(target_os = "none")))]
mod tests;
