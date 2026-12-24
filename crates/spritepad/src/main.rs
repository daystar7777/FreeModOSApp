//! SpritePad: native FreeModOS `uitk` pixel art & multi-frame sprite animation editor.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod layout;
mod presets;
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
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MK_RBUTTON, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_DELETE, VK_ESCAPE, VK_LEFT,
        VK_RIGHT, VK_SPACE, WS_VISIBLE,
    };

    use crate::engine::{SpriteEngine, Tool};
    use crate::layout::{self, HitTarget, WIN_H, WIN_W, WIN_X, WIN_Y};
    use crate::presets::{PaletteKind, PresetKind};
    use crate::render;
    use crate::storage;

    struct App {
        engine: SpriteEngine,
        hover: Option<HitTarget>,
        drag_win: Option<(i32, i32)>,
        painting_canvas: bool,
        next_frame_ns: u64,
    }

    impl App {
        fn new() -> Self {
            let mut engine = SpriteEngine::new();
            // Load saved project if present; ignore missing dirs/files cleanly.
            if let Some(blob) = storage::read_bytes(storage::PROJECT_PATH) {
                let _ = engine.decode_project(&blob);
            }
            Self {
                engine,
                hover: None,
                drag_win: None,
                painting_canvas: false,
                next_frame_ns: 0,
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
                    if !self.engine.decode_project(&blob) {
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
                    self.engine.status = format!("Exported BMP sheet {}x{} ({} B) -> {}", w, h, n, storage::BMP_PATH);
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
                    self.engine.status = format!("Exported PPM sheet {}x{} ({} B) -> {}", w, h, n, storage::PPM_PATH);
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

        fn handle_hit_click(&mut self, hit: HitTarget, secondary: bool) -> bool {
            match hit {
                HitTarget::Preset(idx) => {
                    let kind = match idx {
                        1 => PresetKind::Slime,
                        2 => PresetKind::Ship,
                        _ => PresetKind::Knight,
                    };
                    self.engine.load_preset(kind);
                    true
                }
                HitTarget::Size16 => {
                    self.engine.resize_canvas(16);
                    true
                }
                HitTarget::Size24 => {
                    self.engine.resize_canvas(24);
                    true
                }
                HitTarget::Undo => self.engine.undo(),
                HitTarget::Redo => self.engine.redo(),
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
                HitTarget::SwapColors => {
                    self.engine.swap_colors();
                    true
                }
                HitTarget::Swatch(i) => {
                    let colors = self.engine.palette_colors();
                    if let Some(&c) = colors.get(i) {
                        if secondary {
                            self.engine.pick_bg(c);
                        } else {
                            self.engine.pick_fg(c);
                        }
                        return true;
                    }
                    false
                }
                HitTarget::PaletteTab(i) => {
                    self.engine.set_palette(PaletteKind::from_index(i));
                    true
                }
                HitTarget::FrameAdd => self.engine.add_blank_frame(),
                HitTarget::FrameDup => self.engine.duplicate_frame(),
                HitTarget::FrameDel => self.engine.delete_frame(),
                HitTarget::FrameMoveLeft => self.engine.move_frame(-1),
                HitTarget::FrameMoveRight => self.engine.move_frame(1),
                HitTarget::FrameCard(i) => {
                    self.engine.select_frame(i);
                    true
                }
                HitTarget::Canvas(cx, cy) => {
                    self.painting_canvas = true;
                    self.engine.canvas_down(cx, cy, secondary)
                }
            }
        }

        fn handle_key(&mut self, vk: u16, mods: u32) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            if ctrl {
                return match vk {
                    0x5A => self.engine.undo(), // Ctrl+Z
                    0x59 => self.engine.redo(), // Ctrl+Y
                    0x53 => {
                        self.save_project(); // Ctrl+S
                        true
                    }
                    _ => false,
                };
            }

            match vk {
                VK_SPACE => {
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
                        return true;
                    }
                    return false;
                }
                _ => {}
            }

            let Some(ch) = vk_to_ascii(vk, mods) else {
                return false;
            };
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
                b'x' => { self.engine.swap_colors(); true }
                b'f' => { self.engine.flip_current_frame(); true }
                b'z' => self.engine.undo(),
                b'y' => self.engine.redo(),
                b'n' => self.engine.add_blank_frame(),
                b'd' => self.engine.duplicate_frame(),
                b'1' => { self.engine.load_preset(PresetKind::Knight); true }
                b'2' => { self.engine.load_preset(PresetKind::Slime); true }
                b'3' => { self.engine.load_preset(PresetKind::Ship); true }
                b'[' => { self.engine.step_frame(-1); true }
                b']' => { self.engine.step_frame(1); true }
                b'-' => { self.engine.zoom_out(); true }
                b'=' | b'+' => { self.engine.zoom_in(); true }
                b's' => { self.save_project(); true }
                _ => false,
            }
        }

        fn draw(&self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let mut surf = client.surface_mut(win);
            render::paint(&mut surf, font, win.active, &self.engine, self.hover);
            drop(surf);
            let _ = client.commit_full(win);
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
                                    // Also allow clicking empty "+" frame slot in timeline to add frame
                                    redraw |= app.handle_hit_click(target, right && !left);
                                } else if left && layout::TIMELINE_PANEL_RECT.contains_point(p.x, p.y) {
                                    // Check if user clicked an empty "+" slot card
                                    let count = app.engine.frames.len();
                                    if count < layout::MAX_FRAMES
                                        && layout::frame_card_rect(count).contains_point(p.x, p.y)
                                    {
                                        redraw |= app.engine.add_blank_frame();
                                    }
                                }
                            }
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = app.drag_win {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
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
