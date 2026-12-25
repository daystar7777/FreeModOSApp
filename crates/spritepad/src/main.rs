//! SpritePad: native FreeModOS `uitk` pixel art & multi-frame sprite animation editor.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod layout;
mod presets;
mod semantic;
#[cfg(target_os = "none")]
mod render;
#[cfg(target_os = "none")]
mod storage;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use alloc::string::String;
    use gui_core::Font8x16;
    use uitk::{vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MK_RBUTTON, MOD_CTRL, MOD_SHIFT,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
        VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP,
        WS_VISIBLE,
    };

    use crate::engine::{SpriteEngine, Tool};
    use crate::layout::{self, HitTarget, WIN_H, WIN_W, WIN_X, WIN_Y};
    use crate::presets::{PaletteKind, PresetKind};
    use crate::render;
    use crate::semantic::{self, FocusZone, PendingIo, UiState};
    use crate::storage;

    struct App {
        engine: SpriteEngine,
        ui: UiState,
        hover: Option<HitTarget>,
        drag_win: Option<(i32, i32)>,
        painting_canvas: bool,
        next_frame_ns: u64,
        semantic_hash: u64,
        last_win_pos: (i32, i32),
    }

    impl App {
        fn new() -> Self {
            let mut engine = SpriteEngine::new();
            // Load saved project if present; ignore missing dirs/files cleanly.
            if let Some(blob) = storage::read_bytes(storage::PROJECT_PATH) {
                let _ = engine.decode_project(&blob);
            }
            let ui = UiState::new(&engine);
            Self {
                engine,
                ui,
                hover: None,
                drag_win: None,
                painting_canvas: false,
                next_frame_ns: 0,
                semantic_hash: 0,
                last_win_pos: (WIN_X, WIN_Y),
            }
        }

        fn save_project(&mut self) {
            let blob = self.engine.encode_project();
            match storage::write_bytes(storage::PROJECT_PATH, &blob) {
                Ok(n) => {
                    self.engine.modified = false;
                    self.engine.status = format!("Saved {} B to {}", n, storage::PROJECT_PATH);
                }
                Err(_) => {
                    self.engine.status = String::from("Could not write project.spr (check home-files)");
                }
            }
        }

        fn load_project(&mut self) {
            match storage::read_bytes(storage::PROJECT_PATH) {
                Some(blob) => {
                    if self.engine.decode_project(&blob) {
                        self.ui.sync_hex_from_engine(&self.engine);
                        self.ui.sync_palette_cursor(&self.engine);
                    } else {
                        self.engine.status = String::from("Saved project.spr is invalid or corrupted");
                    }
                }
                None => {
                    self.engine.status = String::from("No saved project.spr found yet (click Save first)");
                }
            }
        }

        fn export_bmp(&mut self) {
            let Some((w, h, bytes)) = self.engine.export_spritesheet_bmp() else {
                self.engine.status = String::from("BMP encode failed");
                return;
            };
            match storage::write_bytes(storage::BMP_PATH, &bytes) {
                Ok(n) => {
                    self.engine.status = format!("Exported BMP {}x{} ({} B) -> {}", w, h, n, storage::BMP_PATH);
                }
                Err(_) => {
                    self.engine.status = String::from("Could not write spritesheet.bmp");
                }
            }
        }

        fn export_ppm(&mut self) {
            let (w, h, bytes) = self.engine.export_spritesheet_ppm();
            match storage::write_bytes(storage::PPM_PATH, &bytes) {
                Ok(n) => {
                    self.engine.status = format!("Exported PPM {}x{} ({} B) -> {}", w, h, n, storage::PPM_PATH);
                }
                Err(_) => {
                    self.engine.status = String::from("Could not write spritesheet.ppm");
                }
            }
        }

        fn reset_anim_clock(&mut self) {
            let now = syscall::clock_ns();
            let interval = 1_000_000_000u64 / (self.engine.fps.max(1) as u64);
            self.next_frame_ns = now.saturating_add(interval);
        }

        fn flush_pending(&mut self) {
            if let Some(op) = self.ui.pending_io.take() {
                match op {
                    PendingIo::SaveProject => self.save_project(),
                    PendingIo::LoadProject => self.load_project(),
                    PendingIo::ExportBmp => self.export_bmp(),
                    PendingIo::ExportPpm => self.export_ppm(),
                }
            }
            if self.ui.anim_clock_dirty {
                self.ui.anim_clock_dirty = false;
                if self.engine.playing {
                    self.reset_anim_clock();
                }
            }
        }

        fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            let tree = semantic::build_semantic_tree(&self.engine, &self.ui);
            let _ = tree.commit_if_changed(client, win, &mut self.semantic_hash);
            self.last_win_pos = (win.x, win.y);
        }

        fn handle_hit_click(&mut self, hit: HitTarget, secondary: bool) -> bool {
            // Clicking outside HexInput commits valid draft and exits text editing.
            if !matches!(hit, HitTarget::HexInput | HitTarget::SwatchFg) {
                self.ui.leave_hex_if_focused(&mut self.engine);
            }

            match hit {
                HitTarget::Preset(idx) => {
                    let kind = match idx {
                        1 => PresetKind::Slime,
                        2 => PresetKind::Ship,
                        _ => PresetKind::Knight,
                    };
                    self.engine.load_preset(kind);
                    self.ui.focus = FocusZone::Canvas;
                    self.ui.sync_hex_from_engine(&self.engine);
                    self.ui.sync_palette_cursor(&self.engine);
                    true
                }
                HitTarget::Size16 => {
                    self.engine.resize_canvas(16);
                    self.ui.focus = FocusZone::Canvas;
                    true
                }
                HitTarget::Size24 => {
                    self.engine.resize_canvas(24);
                    self.ui.focus = FocusZone::Canvas;
                    true
                }
                HitTarget::Undo => {
                    let _ = self.engine.undo();
                    true
                }
                HitTarget::Redo => {
                    let _ = self.engine.redo();
                    true
                }
                HitTarget::Flip => {
                    self.engine.flip_current_frame();
                    true
                }
                HitTarget::Clear => {
                    self.engine.clear_current_frame();
                    true
                }
                HitTarget::Save => {
                    self.save_project();
                    true
                }
                HitTarget::Load => {
                    self.load_project();
                    true
                }
                HitTarget::ExportBmp => {
                    self.export_bmp();
                    true
                }
                HitTarget::ExportPpm => {
                    self.export_ppm();
                    true
                }
                HitTarget::Tool(i) => {
                    self.engine.set_tool(Tool::from_index(i));
                    self.ui.focus = FocusZone::Tools;
                    true
                }
                HitTarget::Mirror => {
                    self.engine.toggle_mirror();
                    true
                }
                HitTarget::Onion => {
                    self.engine.toggle_onion();
                    true
                }
                HitTarget::Grid => {
                    self.engine.toggle_grid();
                    true
                }
                HitTarget::ZoomOut => {
                    self.engine.zoom_out();
                    true
                }
                HitTarget::ZoomIn => {
                    self.engine.zoom_in();
                    true
                }
                HitTarget::PlayToggle => {
                    self.engine.toggle_play();
                    if self.engine.playing {
                        self.reset_anim_clock();
                    }
                    true
                }
                HitTarget::FpsDown => {
                    self.engine.set_fps_delta(-1);
                    if self.engine.playing {
                        self.reset_anim_clock();
                    }
                    true
                }
                HitTarget::FpsUp => {
                    self.engine.set_fps_delta(1);
                    if self.engine.playing {
                        self.reset_anim_clock();
                    }
                    true
                }
                HitTarget::PrevFrame => {
                    self.engine.step_frame(-1);
                    true
                }
                HitTarget::NextFrame => {
                    self.engine.step_frame(1);
                    true
                }
                HitTarget::SwatchFg | HitTarget::HexInput => {
                    self.ui.begin_hex_edit(&mut self.engine);
                    true
                }
                HitTarget::SwatchBg | HitTarget::SwapColors => {
                    self.engine.swap_colors();
                    self.ui.sync_hex_from_engine(&self.engine);
                    self.ui.sync_palette_cursor(&self.engine);
                    true
                }
                HitTarget::Swatch(i) => {
                    let colors = self.engine.palette_colors();
                    if let Some(&c) = colors.get(i) {
                        self.ui.palette_cursor = i;
                        self.ui.focus = FocusZone::Palette;
                        if secondary {
                            self.engine.pick_bg(c);
                        } else {
                            self.engine.pick_fg(c);
                            self.ui.sync_hex_from_engine(&self.engine);
                        }
                        return true;
                    }
                    false
                }
                HitTarget::PaletteTab(i) => {
                    self.engine.set_palette(PaletteKind::from_index(i));
                    self.ui.focus = FocusZone::Palette;
                    self.ui.sync_palette_cursor(&self.engine);
                    true
                }
                HitTarget::FrameAdd | HitTarget::EmptyFrameSlot(_) => {
                    self.ui.focus = FocusZone::Timeline;
                    let _ = self.engine.add_blank_frame();
                    true
                }
                HitTarget::FrameDup => {
                    self.ui.focus = FocusZone::Timeline;
                    let _ = self.engine.duplicate_frame();
                    true
                }
                HitTarget::FrameDel => {
                    self.ui.focus = FocusZone::Timeline;
                    let _ = self.engine.delete_frame();
                    true
                }
                HitTarget::FrameMoveLeft => {
                    self.ui.focus = FocusZone::Timeline;
                    let _ = self.engine.move_frame(-1);
                    true
                }
                HitTarget::FrameMoveRight => {
                    self.ui.focus = FocusZone::Timeline;
                    let _ = self.engine.move_frame(1);
                    true
                }
                HitTarget::FrameCard(i) => {
                    self.ui.focus = FocusZone::Timeline;
                    self.engine.select_frame(i);
                    true
                }
                HitTarget::Canvas(cx, cy) => {
                    self.ui.focus = FocusZone::Canvas;
                    self.painting_canvas = true;
                    let changed = self.engine.canvas_down(cx, cy, secondary);
                    // Eyedropper updates FG color; keep hex box synced.
                    self.ui.sync_hex_from_engine(&self.engine);
                    changed
                }
            }
        }

        fn handle_hex_key(&mut self, vk: u16, mods: u32) -> bool {
            match vk {
                VK_RETURN => {
                    let _ = self.ui.commit_hex_edit(&mut self.engine, true);
                    return true;
                }
                VK_ESCAPE => {
                    self.ui.cancel_hex_edit(&mut self.engine);
                    return true;
                }
                VK_BACK => {
                    self.ui.hex_draft.pop();
                    return true;
                }
                VK_DELETE => {
                    self.ui.hex_draft = String::from("#");
                    return true;
                }
                _ => {}
            }
            let Some(ch) = vk_to_ascii(vk, mods) else {
                return false;
            };
            if ch == b'#' && self.ui.hex_draft.is_empty() {
                self.ui.hex_draft.push('#');
                return true;
            }
            if ch.is_ascii_hexdigit() {
                let max_len = if self.ui.hex_draft.starts_with('#') { 7 } else { 6 };
                if self.ui.hex_draft.len() < max_len {
                    self.ui.hex_draft.push((ch as char).to_ascii_uppercase());
                    return true;
                }
            }
            false
        }

        fn handle_key(&mut self, vk: u16, mods: u32) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let shift = (mods & MOD_SHIFT) != 0;

            // Tab / Shift+Tab cycles focus zones cleanly from anywhere
            if vk == VK_TAB && !ctrl {
                self.ui.leave_hex_if_focused(&mut self.engine);
                let next = if shift {
                    self.ui.focus.prev()
                } else {
                    self.ui.focus.next()
                };
                if next == FocusZone::HexInput {
                    self.ui.begin_hex_edit(&mut self.engine);
                } else {
                    self.ui.focus = next;
                    self.engine.status = format!("Focus: {}", next.label());
                }
                return true;
            }

            if ctrl {
                return match vk {
                    0x5A if shift => {
                        let _ = self.engine.redo(); // Ctrl+Shift+Z
                        true
                    }
                    0x5A => {
                        let _ = self.engine.undo(); // Ctrl+Z
                        true
                    }
                    0x59 => {
                        let _ = self.engine.redo(); // Ctrl+Y
                        true
                    }
                    0x53 => {
                        self.ui.leave_hex_if_focused(&mut self.engine);
                        self.save_project(); // Ctrl+S
                        true
                    }
                    0x4F => {
                        self.ui.leave_hex_if_focused(&mut self.engine);
                        self.load_project(); // Ctrl+O
                        true
                    }
                    0x46 => {
                        self.ui.begin_hex_edit(&mut self.engine); // Ctrl+F -> focus hex color input
                        true
                    }
                    _ => false,
                };
            }

            // Route keys to HexInput textbox while editing color hex
            if self.ui.focus == FocusZone::HexInput {
                return self.handle_hex_key(vk, mods);
            }

            // Zone-specific arrow/Enter/Esc handling
            match self.ui.focus {
                FocusZone::Tools => match vk {
                    VK_UP => {
                        self.engine.step_tool(-1);
                        return true;
                    }
                    VK_DOWN => {
                        self.engine.step_tool(1);
                        return true;
                    }
                    VK_RETURN | VK_ESCAPE => {
                        self.ui.focus = FocusZone::Canvas;
                        self.engine.status = format!("Focus: Canvas (Tool: {})", self.engine.tool.name());
                        return true;
                    }
                    _ => {}
                },
                FocusZone::Palette => match vk {
                    VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => {
                        let cur = self.ui.palette_cursor as isize;
                        let delta = match vk {
                            VK_LEFT => -1,
                            VK_RIGHT => 1,
                            VK_UP => -6,
                            _ => 6,
                        };
                        let next = (cur + delta).rem_euclid(24) as usize;
                        self.ui.palette_cursor = next;
                        let color = self.engine.palette_colors()[next];
                        if shift {
                            self.engine.pick_bg(color);
                        } else {
                            self.engine.pick_fg(color);
                            self.ui.sync_hex_from_engine(&self.engine);
                        }
                        return true;
                    }
                    VK_RETURN => {
                        let color = self.engine.palette_colors()[self.ui.palette_cursor.min(23)];
                        self.engine.pick_fg(color);
                        self.ui.sync_hex_from_engine(&self.engine);
                        self.ui.focus = FocusZone::Canvas;
                        return true;
                    }
                    VK_ESCAPE => {
                        self.ui.focus = FocusZone::Canvas;
                        self.engine.status = String::from("Focus: Canvas");
                        return true;
                    }
                    _ => {}
                },
                FocusZone::Timeline => match vk {
                    VK_LEFT => {
                        self.engine.step_frame(-1);
                        return true;
                    }
                    VK_RIGHT => {
                        self.engine.step_frame(1);
                        return true;
                    }
                    VK_UP => {
                        let _ = self.engine.move_frame(-1);
                        return true;
                    }
                    VK_DOWN => {
                        let _ = self.engine.move_frame(1);
                        return true;
                    }
                    VK_RETURN => {
                        self.engine.toggle_play();
                        if self.engine.playing {
                            self.reset_anim_clock();
                        }
                        return true;
                    }
                    VK_DELETE => {
                        if self.engine.frames.len() > 1 {
                            let _ = self.engine.delete_frame();
                        } else {
                            self.engine.clear_current_frame();
                        }
                        return true;
                    }
                    VK_ESCAPE => {
                        if self.engine.playing {
                            self.engine.toggle_play();
                        } else {
                            self.ui.focus = FocusZone::Canvas;
                            self.engine.status = String::from("Focus: Canvas");
                        }
                        return true;
                    }
                    _ => {}
                },
                FocusZone::Canvas | FocusZone::HexInput => {}
            }

            // Global / Canvas navigation & playback keys
            match vk {
                VK_SPACE | VK_RETURN => {
                    self.engine.toggle_play();
                    if self.engine.playing {
                        self.reset_anim_clock();
                    }
                    return true;
                }
                VK_LEFT => {
                    self.engine.step_frame(-1);
                    return true;
                }
                VK_RIGHT => {
                    self.engine.step_frame(1);
                    return true;
                }
                VK_UP => {
                    self.engine.step_tool(-1);
                    return true;
                }
                VK_DOWN => {
                    self.engine.step_tool(1);
                    return true;
                }
                VK_DELETE => {
                    self.engine.clear_current_frame();
                    return true;
                }
                VK_ESCAPE => {
                    if self.engine.playing {
                        self.engine.toggle_play();
                        return true;
                    }
                    if self.engine.shape_drag.take().is_some() {
                        self.engine.status = String::from("Cancelled shape preview");
                        return true;
                    }
                    return false;
                }
                _ => {}
            }

            let Some(ch) = vk_to_ascii(vk, mods) else {
                return false;
            };
            if ch == b'#' {
                self.ui.begin_hex_edit(&mut self.engine);
                return true;
            }
            match ch.to_ascii_lowercase() {
                b'b' => { self.engine.set_tool(Tool::Pencil); true }
                b'e' => { self.engine.set_tool(Tool::Eraser); true }
                b'g' => { self.engine.set_tool(Tool::Bucket); true }
                b'i' => { self.engine.set_tool(Tool::Eyedropper); true }
                b'l' => { self.engine.set_tool(Tool::Line); true }
                b'r' => { self.engine.set_tool(Tool::Rect); true }
                b'm' => { self.engine.toggle_mirror(); true }
                b'o' => { self.engine.toggle_onion(); true }
                b'h' => { self.engine.toggle_grid(); true }
                b'x' => {
                    self.engine.swap_colors();
                    self.ui.sync_hex_from_engine(&self.engine);
                    self.ui.sync_palette_cursor(&self.engine);
                    true
                }
                b'f' => { self.engine.flip_current_frame(); true }
                b'z' => { let _ = self.engine.undo(); true }
                b'y' => { let _ = self.engine.redo(); true }
                b'n' => { let _ = self.engine.add_blank_frame(); true }
                b'd' => { let _ = self.engine.duplicate_frame(); true }
                b'1' => {
                    self.engine.load_preset(PresetKind::Knight);
                    self.ui.sync_hex_from_engine(&self.engine);
                    self.ui.sync_palette_cursor(&self.engine);
                    true
                }
                b'2' => {
                    self.engine.load_preset(PresetKind::Slime);
                    self.ui.sync_hex_from_engine(&self.engine);
                    self.ui.sync_palette_cursor(&self.engine);
                    true
                }
                b'3' => {
                    self.engine.load_preset(PresetKind::Ship);
                    self.ui.sync_hex_from_engine(&self.engine);
                    self.ui.sync_palette_cursor(&self.engine);
                    true
                }
                b'[' => {
                    if self.ui.focus == FocusZone::Palette {
                        self.engine.cycle_palette(-1);
                        self.ui.sync_palette_cursor(&self.engine);
                    } else {
                        self.engine.step_frame(-1);
                    }
                    true
                }
                b']' => {
                    if self.ui.focus == FocusZone::Palette {
                        self.engine.cycle_palette(1);
                        self.ui.sync_palette_cursor(&self.engine);
                    } else {
                        self.engine.step_frame(1);
                    }
                    true
                }
                b'-' => { self.engine.zoom_out(); true }
                b'=' | b'+' => { self.engine.zoom_in(); true }
                b's' => { self.save_project(); true }
                _ => false,
            }
        }

        fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let mut surf = client.surface_mut(win);
            render::paint(&mut surf, font, win.active, &self.engine, &self.ui, self.hover);
            drop(surf);
            let _ = client.commit_full(win);
            self.publish_semantic(client, win);
        }
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
        else {
            return 1;
        };
        let Ok(mut win) =
            client.create_window(WIN_X, WIN_Y, WIN_W, WIN_H, WS_VISIBLE, 0, "SpritePad")
        else {
            return 2;
        };
        let font = Font8x16::embedded();
        let mut app = App::new();
        app.draw(&mut client, &mut win, &font);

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
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::SemanticAct(act) => {
                        let acted = app_semantic::dispatch_semantic_act(
                            act,
                            &win,
                            &mut client,
                            |nid, action| {
                                semantic::handle_semantic_act(
                                    &mut app.engine,
                                    &mut app.ui,
                                    nid,
                                    action,
                                )
                            },
                        );
                        if acted {
                            app.flush_pending();
                            redraw = true;
                        }
                    }
                    UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            app.drag_win = None;
                            if app.painting_canvas {
                                app.painting_canvas = false;
                                let _ = app.engine.canvas_up();
                            }
                        }
                        redraw = true;
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(k.vk, k.modifiers);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN => {
                            let left = (p.buttons & MK_LBUTTON) != 0;
                            let right = (p.buttons & MK_RBUTTON) != 0;
                            if left && win.close_btn_rect().contains_point(p.x, p.y) {
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if left && win.is_in_titlebar(p.x, p.y) {
                                app.drag_win = Some((p.x, p.y));
                                continue;
                            }
                            if left || right {
                                let hit = layout::hit_test(
                                    p.x,
                                    p.y,
                                    app.engine.width,
                                    app.engine.height,
                                    app.engine.cell_px,
                                    app.engine.frames.len(),
                                );
                                app.hover = hit;
                                if let Some(target) = hit {
                                    redraw |= app.handle_hit_click(target, right && !left);
                                } else if app.ui.focus == FocusZone::HexInput {
                                    app.ui.leave_hex_if_focused(&mut app.engine);
                                    app.ui.focus = FocusZone::Canvas;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = app.drag_win {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                    app.publish_semantic(&mut client, &win);
                                }
                                continue;
                            }
                            let cell = layout::point_to_cell(
                                p.x,
                                p.y,
                                app.engine.width,
                                app.engine.height,
                                app.engine.cell_px,
                            );
                            if app.engine.hover_cell != cell {
                                app.engine.hover_cell = cell;
                                redraw = true;
                            }
                            let hit = layout::hit_test(
                                p.x,
                                p.y,
                                app.engine.width,
                                app.engine.height,
                                app.engine.cell_px,
                                app.engine.frames.len(),
                            );
                            if app.hover != hit {
                                app.hover = hit;
                                redraw = true;
                            }
                            if app.painting_canvas {
                                if let Some((cx, cy)) = cell {
                                    redraw |= app.engine.canvas_move(cx, cy);
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            app.drag_win = None;
                            if app.painting_canvas {
                                app.painting_canvas = false;
                                redraw |= app.engine.canvas_up();
                            }
                        }
                        POINTER_KIND_WHEEL => {
                            if layout::CANVAS_VIEWPORT.contains_point(p.x, p.y) {
                                if p.wheel > 0 {
                                    app.engine.zoom_in();
                                    redraw = true;
                                } else if p.wheel < 0 {
                                    app.engine.zoom_out();
                                    redraw = true;
                                }
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

            if app.engine.playing {
                let now = syscall::clock_ns();
                if now >= app.next_frame_ns {
                    app.engine.step_animation();
                    let interval = 1_000_000_000u64 / (app.engine.fps.max(1) as u64);
                    app.next_frame_ns = now.saturating_add(interval);
                    redraw = true;
                }
            }

            if redraw {
                app.draw(&mut client, &mut win, &font);
            } else if (win.x, win.y) != app.last_win_pos {
                app.publish_semantic(&mut client, &win);
            }
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() {
                return 0;
            }

            let wait_res = if app.engine.playing {
                let now = syscall::clock_ns();
                let remain = app.next_frame_ns.saturating_sub(now).max(2_000_000);
                client.wait_next(&[], remain).map(|_| ())
            } else {
                client.wait_forever()
            };
            if wait_res.is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {}
