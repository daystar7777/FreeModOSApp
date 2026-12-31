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
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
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
    use crate::semantic::{
        self, FocusZone, PendingIo, UiState, NID_APP_CTL, NODE_CANVAS, NODE_CLEAR, NODE_EXP_BMP,
        NODE_EXP_PPM, NODE_FLIP, NODE_FPS_DOWN, NODE_FPS_UP, NODE_FRAME_ADD, NODE_FRAME_BASE,
        NODE_FRAME_DEL, NODE_FRAME_DUP, NODE_FRAME_LEFT, NODE_FRAME_RIGHT, NODE_HEX_INPUT,
        NODE_LOAD, NODE_NEXT_FRAME, NODE_OPT_GRID, NODE_OPT_MIRROR, NODE_OPT_ONION,
        NODE_PALETTE_STUDIO, NODE_PLAY_TOGGLE, NODE_PRESET_KNIGHT, NODE_PRESET_SHIP,
        NODE_PRESET_SLIME, NODE_PREV_FRAME, NODE_REDO, NODE_SAVE, NODE_SIZE_16, NODE_SIZE_24,
        NODE_SWAP_COLORS, NODE_SWATCH_BASE, NODE_TOOL_BASE, NODE_UNDO, NODE_ZOOM_IN,
        NODE_ZOOM_OUT,
    };
    use crate::storage;

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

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
            let ts = now_ms();
            let mut engine = SpriteEngine::new();
            // Load saved project if present; ignore missing dirs/files cleanly.
            if let Some(blob) = storage::read_bytes(storage::PROJECT_PATH) {
                if engine.decode_project(&blob) {
                    let detail = format!("{}x{} {}f", engine.width, engine.height, engine.frames.len());
                    engine.sem_log.log_file(
                        ts,
                        LogActor::App,
                        "project.load",
                        storage::PROJECT_PATH,
                        &detail,
                    );
                } else {
                    engine.sem_log.log_error(
                        ts,
                        NODE_LOAD,
                        "project.load",
                        storage::PROJECT_PATH,
                        "corrupt or invalid project.spr",
                    );
                }
            }
            let start_detail = format!(
                "{} {}x{} {}f",
                engine.project_name,
                engine.width,
                engine.height,
                engine.frames.len()
            );
            engine.sem_log.record(
                ts,
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::App,
                false,
                true,
                "app.start",
                "spritepad",
                &start_detail,
            );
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

        fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
            self.engine.sem_log.record(
                now_ms(),
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::Human,
                false,
                true,
                "app.exit",
                "spritepad",
                reason,
            );
            let _ = self.engine.sem_log.flush_to_os(client, wid);
        }

        fn save_project(&mut self, actor: LogActor) {
            let ts = now_ms();
            let blob = self.engine.encode_project();
            match storage::write_bytes(storage::PROJECT_PATH, &blob) {
                Ok(n) => {
                    self.engine.modified = false;
                    self.engine.status = format!("Saved {} B to {}", n, storage::PROJECT_PATH);
                    self.engine.sem_log.log_file(
                        ts,
                        actor,
                        "project.save",
                        storage::PROJECT_PATH,
                        &format!("{}B {}f", n, self.engine.frames.len()),
                    );
                }
                Err(_) => {
                    self.engine.status = String::from("Could not write project.spr (check home-files)");
                    self.engine.sem_log.log_error(
                        ts,
                        NODE_SAVE,
                        "project.save",
                        storage::PROJECT_PATH,
                        "write failed",
                    );
                }
            }
        }

        fn load_project(&mut self, actor: LogActor) {
            let ts = now_ms();
            match storage::read_bytes(storage::PROJECT_PATH) {
                Some(blob) => {
                    if self.engine.decode_project(&blob) {
                        self.ui.sync_hex_from_engine(&self.engine);
                        self.ui.sync_palette_cursor(&self.engine);
                        let detail = format!(
                            "{}x{} {}f",
                            self.engine.width,
                            self.engine.height,
                            self.engine.frames.len()
                        );
                        self.engine.sem_log.log_file(
                            ts,
                            actor,
                            "project.load",
                            storage::PROJECT_PATH,
                            &detail,
                        );
                    } else {
                        self.engine.status = String::from("Saved project.spr is invalid or corrupted");
                        self.engine.sem_log.log_error(
                            ts,
                            NODE_LOAD,
                            "project.load",
                            storage::PROJECT_PATH,
                            "invalid project.spr",
                        );
                    }
                }
                None => {
                    self.engine.status = String::from("No saved project.spr found yet (click Save first)");
                    self.engine.sem_log.log_error(
                        ts,
                        NODE_LOAD,
                        "project.load",
                        storage::PROJECT_PATH,
                        "not found",
                    );
                }
            }
        }

        fn export_png(&mut self, actor: LogActor) {
            let ts = now_ms();
            let (w, h, bytes) = self.engine.export_spritesheet_png();
            match storage::write_bytes(storage::PNG_PATH, &bytes) {
                Ok(n) => {
                    self.engine.status =
                        format!("Exported PNG {}x{} ({} B) -> {}", w, h, n, storage::PNG_PATH);
                    self.engine.sem_log.log_file(
                        ts,
                        actor,
                        "png.export",
                        storage::PNG_PATH,
                        &format!("{}x{} {}B", w, h, n),
                    );
                }
                Err(_) => {
                    self.engine.status = String::from("Could not write spritesheet.png");
                    self.engine.sem_log.log_error(
                        ts,
                        NID_APP_CTL,
                        "png.export",
                        storage::PNG_PATH,
                        "write failed",
                    );
                }
            }
        }

        fn export_bmp(&mut self, actor: LogActor) {
            let ts = now_ms();
            let Some((w, h, bytes)) = self.engine.export_spritesheet_bmp() else {
                self.engine.status = String::from("BMP encode failed");
                self.engine.sem_log.log_error(
                    ts,
                    NODE_EXP_BMP,
                    "bmp.export",
                    storage::BMP_PATH,
                    "encode failed",
                );
                return;
            };
            match storage::write_bytes(storage::BMP_PATH, &bytes) {
                Ok(n) => {
                    self.engine.status =
                        format!("Exported BMP {}x{} ({} B) -> {}", w, h, n, storage::BMP_PATH);
                    self.engine.sem_log.log_file(
                        ts,
                        actor,
                        "bmp.export",
                        storage::BMP_PATH,
                        &format!("{}x{} {}B", w, h, n),
                    );
                }
                Err(_) => {
                    self.engine.status = String::from("Could not write spritesheet.bmp");
                    self.engine.sem_log.log_error(
                        ts,
                        NODE_EXP_BMP,
                        "bmp.export",
                        storage::BMP_PATH,
                        "write failed",
                    );
                }
            }
        }

        fn export_ppm(&mut self, actor: LogActor) {
            let ts = now_ms();
            let (w, h, bytes) = self.engine.export_spritesheet_ppm();
            match storage::write_bytes(storage::PPM_PATH, &bytes) {
                Ok(n) => {
                    self.engine.status =
                        format!("Exported PPM {}x{} ({} B) -> {}", w, h, n, storage::PPM_PATH);
                    self.engine.sem_log.log_file(
                        ts,
                        actor,
                        "ppm.export",
                        storage::PPM_PATH,
                        &format!("{}x{} {}B", w, h, n),
                    );
                }
                Err(_) => {
                    self.engine.status = String::from("Could not write spritesheet.ppm");
                    self.engine.sem_log.log_error(
                        ts,
                        NODE_EXP_PPM,
                        "ppm.export",
                        storage::PPM_PATH,
                        "write failed",
                    );
                }
            }
        }

        fn reset_anim_clock(&mut self) {
            let now = syscall::clock_ns();
            let interval = 1_000_000_000u64 / (self.engine.fps.max(1) as u64);
            self.next_frame_ns = now.saturating_add(interval);
        }

        fn flush_pending(&mut self, actor: LogActor) {
            if let Some(op) = self.ui.pending_io.take() {
                match op {
                    PendingIo::SaveProject => self.save_project(actor),
                    PendingIo::LoadProject => self.load_project(actor),
                    PendingIo::ExportPng => self.export_png(actor),
                    PendingIo::ExportBmp => self.export_bmp(actor),
                    PendingIo::ExportPpm => self.export_ppm(actor),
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
            let ts = now_ms();
            // Clicking outside HexInput commits valid draft and exits text editing.
            if !matches!(hit, HitTarget::HexInput | HitTarget::SwatchFg) {
                self.ui.leave_hex_if_focused(&mut self.engine);
            }

            match hit {
                HitTarget::Preset(idx) => {
                    let (kind, nid) = match idx {
                        1 => (PresetKind::Slime, NODE_PRESET_SLIME),
                        2 => (PresetKind::Ship, NODE_PRESET_SHIP),
                        _ => (PresetKind::Knight, NODE_PRESET_KNIGHT),
                    };
                    self.engine.load_preset(kind);
                    self.ui.focus = FocusZone::Canvas;
                    self.ui.sync_hex_from_engine(&self.engine);
                    self.ui.sync_palette_cursor(&self.engine);
                    self.engine.sem_log.log_human(ts, nid, "preset", kind.label(), "load");
                    true
                }
                HitTarget::Size16 => {
                    self.engine.resize_canvas(16);
                    self.ui.focus = FocusZone::Canvas;
                    self.engine.sem_log.log_human(ts, NODE_SIZE_16, "size", "Canvas", "16x16");
                    true
                }
                HitTarget::Size24 => {
                    self.engine.resize_canvas(24);
                    self.ui.focus = FocusZone::Canvas;
                    self.engine.sem_log.log_human(ts, NODE_SIZE_24, "size", "Canvas", "24x24");
                    true
                }
                HitTarget::Undo => {
                    let _ = self.engine.undo();
                    let st = self.engine.status.clone();
                    self.engine.sem_log.log_human(ts, NODE_UNDO, "undo", "Sprite Canvas", &st);
                    true
                }
                HitTarget::Redo => {
                    let _ = self.engine.redo();
                    let st = self.engine.status.clone();
                    self.engine.sem_log.log_human(ts, NODE_REDO, "redo", "Sprite Canvas", &st);
                    true
                }
                HitTarget::Flip => {
                    self.engine.flip_current_frame();
                    self.engine.sem_log.log_human(ts, NODE_FLIP, "flip", "Frame", "horizontal");
                    true
                }
                HitTarget::Clear => {
                    self.engine.clear_current_frame();
                    self.engine.sem_log.log_human(ts, NODE_CLEAR, "clear", "Frame", "cleared");
                    true
                }
                HitTarget::Save => {
                    self.save_project(LogActor::Human);
                    true
                }
                HitTarget::Load => {
                    self.load_project(LogActor::Human);
                    true
                }
                HitTarget::ExportBmp => {
                    self.export_bmp(LogActor::Human);
                    true
                }
                HitTarget::ExportPpm => {
                    self.export_ppm(LogActor::Human);
                    true
                }
                HitTarget::Tool(i) => {
                    let tool = Tool::from_index(i);
                    self.engine.set_tool(tool);
                    self.ui.focus = FocusZone::Tools;
                    self.engine.sem_log.log_human(
                        ts,
                        NODE_TOOL_BASE + (i as u32),
                        "tool",
                        tool.name(),
                        "select",
                    );
                    true
                }
                HitTarget::Mirror => {
                    self.engine.toggle_mirror();
                    let v = if self.engine.mirror_x { "on" } else { "off" };
                    self.engine.sem_log.log_human(ts, NODE_OPT_MIRROR, "toggle", "Mirror X", v);
                    true
                }
                HitTarget::Onion => {
                    self.engine.toggle_onion();
                    let v = if self.engine.onion_skin { "on" } else { "off" };
                    self.engine.sem_log.log_human(ts, NODE_OPT_ONION, "toggle", "Onion Skin", v);
                    true
                }
                HitTarget::Grid => {
                    self.engine.toggle_grid();
                    let v = if self.engine.show_grid { "on" } else { "off" };
                    self.engine.sem_log.log_human(ts, NODE_OPT_GRID, "toggle", "Pixel Grid", v);
                    true
                }
                HitTarget::ZoomOut => {
                    self.engine.zoom_out();
                    let d = format!("{}px", self.engine.cell_px);
                    self.engine.sem_log.log_human(ts, NODE_ZOOM_OUT, "zoom", "Zoom Level", &d);
                    true
                }
                HitTarget::ZoomIn => {
                    self.engine.zoom_in();
                    let d = format!("{}px", self.engine.cell_px);
                    self.engine.sem_log.log_human(ts, NODE_ZOOM_IN, "zoom", "Zoom Level", &d);
                    true
                }
                HitTarget::PlayToggle => {
                    self.engine.toggle_play();
                    if self.engine.playing {
                        self.reset_anim_clock();
                    }
                    let v = if self.engine.playing { "play" } else { "pause" };
                    self.engine.sem_log.log_human(ts, NODE_PLAY_TOGGLE, "play", "Animation", v);
                    true
                }
                HitTarget::FpsDown => {
                    self.engine.set_fps_delta(-1);
                    if self.engine.playing {
                        self.reset_anim_clock();
                    }
                    let d = format!("{} FPS", self.engine.fps);
                    self.engine.sem_log.log_human(ts, NODE_FPS_DOWN, "fps", "Animation FPS", &d);
                    true
                }
                HitTarget::FpsUp => {
                    self.engine.set_fps_delta(1);
                    if self.engine.playing {
                        self.reset_anim_clock();
                    }
                    let d = format!("{} FPS", self.engine.fps);
                    self.engine.sem_log.log_human(ts, NODE_FPS_UP, "fps", "Animation FPS", &d);
                    true
                }
                HitTarget::PrevFrame => {
                    self.engine.step_frame(-1);
                    let d = format!("F{}/{}", self.engine.active_frame + 1, self.engine.frames.len());
                    self.engine.sem_log.log_human(ts, NODE_PREV_FRAME, "frame.prev", "Timeline", &d);
                    true
                }
                HitTarget::NextFrame => {
                    self.engine.step_frame(1);
                    let d = format!("F{}/{}", self.engine.active_frame + 1, self.engine.frames.len());
                    self.engine.sem_log.log_human(ts, NODE_NEXT_FRAME, "frame.next", "Timeline", &d);
                    true
                }
                HitTarget::SwatchFg | HitTarget::HexInput => {
                    self.ui.begin_hex_edit(&mut self.engine);
                    self.engine.sem_log.log_human(ts, NODE_HEX_INPUT, "focus", "FG Color Hex", "edit");
                    true
                }
                HitTarget::SwatchBg | HitTarget::SwapColors => {
                    self.engine.swap_colors();
                    self.ui.sync_hex_from_engine(&self.engine);
                    self.ui.sync_palette_cursor(&self.engine);
                    let hex = self.engine.fg_hex_string();
                    self.engine.sem_log.log_human(ts, NODE_SWAP_COLORS, "color.swap", "Colors", &hex);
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
                        let hex = format!("#{:06X}", c & 0x00FF_FFFF);
                        self.engine.sem_log.log_human(
                            ts,
                            NODE_SWATCH_BASE + (i as u32),
                            if secondary { "color.bg" } else { "color.fg" },
                            "Palette",
                            &hex,
                        );
                        return true;
                    }
                    false
                }
                HitTarget::PaletteTab(i) => {
                    let kind = PaletteKind::from_index(i);
                    self.engine.set_palette(kind);
                    self.ui.focus = FocusZone::Palette;
                    self.ui.sync_palette_cursor(&self.engine);
                    self.engine.sem_log.log_human(
                        ts,
                        NODE_PALETTE_STUDIO + (i as u32),
                        "palette",
                        kind.name(),
                        "select",
                    );
                    true
                }
                HitTarget::FrameAdd | HitTarget::EmptyFrameSlot(_) => {
                    self.ui.focus = FocusZone::Timeline;
                    let _ = self.engine.add_blank_frame();
                    let d = format!("count={}", self.engine.frames.len());
                    self.engine.sem_log.log_human(ts, NODE_FRAME_ADD, "frame.add", "Timeline", &d);
                    true
                }
                HitTarget::FrameDup => {
                    self.ui.focus = FocusZone::Timeline;
                    let _ = self.engine.duplicate_frame();
                    let d = format!("count={}", self.engine.frames.len());
                    self.engine.sem_log.log_human(ts, NODE_FRAME_DUP, "frame.dup", "Timeline", &d);
                    true
                }
                HitTarget::FrameDel => {
                    self.ui.focus = FocusZone::Timeline;
                    let _ = self.engine.delete_frame();
                    let d = format!("count={}", self.engine.frames.len());
                    self.engine.sem_log.log_human(ts, NODE_FRAME_DEL, "frame.del", "Timeline", &d);
                    true
                }
                HitTarget::FrameMoveLeft => {
                    self.ui.focus = FocusZone::Timeline;
                    let _ = self.engine.move_frame(-1);
                    let d = format!("idx={}", self.engine.active_frame);
                    self.engine.sem_log.log_human(ts, NODE_FRAME_LEFT, "frame.left", "Timeline", &d);
                    true
                }
                HitTarget::FrameMoveRight => {
                    self.ui.focus = FocusZone::Timeline;
                    let _ = self.engine.move_frame(1);
                    let d = format!("idx={}", self.engine.active_frame);
                    self.engine.sem_log.log_human(ts, NODE_FRAME_RIGHT, "frame.right", "Timeline", &d);
                    true
                }
                HitTarget::FrameCard(i) => {
                    self.ui.focus = FocusZone::Timeline;
                    self.engine.select_frame(i);
                    let d = format!("F{}/{}", self.engine.active_frame + 1, self.engine.frames.len());
                    self.engine.sem_log.log_human(
                        ts,
                        NODE_FRAME_BASE + (i as u32),
                        "frame.select",
                        "Timeline",
                        &d,
                    );
                    true
                }
                HitTarget::Canvas(cx, cy) => {
                    self.ui.focus = FocusZone::Canvas;
                    self.painting_canvas = true;
                    let tool_name = self.engine.tool.name();
                    let changed = self.engine.canvas_down(cx, cy, secondary);
                    self.ui.sync_hex_from_engine(&self.engine);
                    if changed {
                        let d = format!("({},{})", cx, cy);
                        self.engine.sem_log.log_human(ts, NODE_CANVAS, "canvas.draw", tool_name, &d);
                    }
                    changed
                }
            }
        }

        fn handle_hex_key(&mut self, vk: u16, mods: u32) -> bool {
            let ts = now_ms();
            match vk {
                VK_RETURN => {
                    let ok = self.ui.commit_hex_edit(&mut self.engine, true);
                    let hex = self.engine.fg_hex_string();
                    if ok {
                        self.engine.sem_log.log_human(ts, NODE_HEX_INPUT, "hex.commit", "FG Color Hex", &hex);
                    } else {
                        self.engine.sem_log.log_error(ts, NODE_HEX_INPUT, "hex.commit", "FG Color Hex", "invalid hex");
                    }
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
            let ts = now_ms();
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
                self.engine.sem_log.log_human(ts, NID_APP_CTL, "key.focus", next.label(), "tab");
                return true;
            }

            if ctrl {
                return match vk {
                    0x5A if shift => {
                        let _ = self.engine.redo();
                        let st = self.engine.status.clone();
                        self.engine.sem_log.log_human(ts, NODE_REDO, "key.redo", "Sprite Canvas", &st);
                        true
                    }
                    0x5A => {
                        let _ = self.engine.undo();
                        let st = self.engine.status.clone();
                        self.engine.sem_log.log_human(ts, NODE_UNDO, "key.undo", "Sprite Canvas", &st);
                        true
                    }
                    0x59 => {
                        let _ = self.engine.redo();
                        let st = self.engine.status.clone();
                        self.engine.sem_log.log_human(ts, NODE_REDO, "key.redo", "Sprite Canvas", &st);
                        true
                    }
                    0x53 => {
                        self.ui.leave_hex_if_focused(&mut self.engine);
                        self.save_project(LogActor::Human);
                        true
                    }
                    0x4F => {
                        self.ui.leave_hex_if_focused(&mut self.engine);
                        self.load_project(LogActor::Human);
                        true
                    }
                    0x46 => {
                        self.ui.begin_hex_edit(&mut self.engine);
                        self.engine.sem_log.log_human(ts, NODE_HEX_INPUT, "key.focus", "FG Color Hex", "ctrl+f");
                        true
                    }
                    _ => false,
                };
            }

            if self.ui.focus == FocusZone::HexInput {
                return self.handle_hex_key(vk, mods);
            }

            match self.ui.focus {
                FocusZone::Tools => match vk {
                    VK_UP => {
                        self.engine.step_tool(-1);
                        let n = self.engine.tool.name();
                        self.engine.sem_log.log_human(ts, NODE_TOOL_BASE, "key.tool", n, "prev");
                        return true;
                    }
                    VK_DOWN => {
                        self.engine.step_tool(1);
                        let n = self.engine.tool.name();
                        self.engine.sem_log.log_human(ts, NODE_TOOL_BASE, "key.tool", n, "next");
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
                        let hex = format!("#{:06X}", color & 0x00FF_FFFF);
                        self.engine.sem_log.log_human(ts, NODE_SWATCH_BASE + next as u32, "key.swatch", "Palette", &hex);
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
                        let d = format!("F{}", self.engine.active_frame + 1);
                        self.engine.sem_log.log_human(ts, NODE_PREV_FRAME, "key.frame", "Timeline", &d);
                        return true;
                    }
                    VK_RIGHT => {
                        self.engine.step_frame(1);
                        let d = format!("F{}", self.engine.active_frame + 1);
                        self.engine.sem_log.log_human(ts, NODE_NEXT_FRAME, "key.frame", "Timeline", &d);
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

            match vk {
                VK_SPACE | VK_RETURN => {
                    self.engine.toggle_play();
                    if self.engine.playing {
                        self.reset_anim_clock();
                    }
                    let v = if self.engine.playing { "play" } else { "pause" };
                    self.engine.sem_log.log_human(ts, NODE_PLAY_TOGGLE, "key.play", "Animation", v);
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
                    self.engine.sem_log.log_human(ts, NODE_CLEAR, "key.clear", "Frame", "cleared");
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
                b'b' => { self.engine.set_tool(Tool::Pencil); self.engine.sem_log.log_human(ts, NODE_TOOL_BASE, "key.tool", "Pencil", "b"); true }
                b'e' => { self.engine.set_tool(Tool::Eraser); self.engine.sem_log.log_human(ts, NODE_TOOL_BASE + 1, "key.tool", "Eraser", "e"); true }
                b'g' => { self.engine.set_tool(Tool::Bucket); self.engine.sem_log.log_human(ts, NODE_TOOL_BASE + 2, "key.tool", "Bucket", "g"); true }
                b'i' => { self.engine.set_tool(Tool::Eyedropper); self.engine.sem_log.log_human(ts, NODE_TOOL_BASE + 3, "key.tool", "Eyedropper", "i"); true }
                b'l' => { self.engine.set_tool(Tool::Line); self.engine.sem_log.log_human(ts, NODE_TOOL_BASE + 4, "key.tool", "Line", "l"); true }
                b'r' => { self.engine.set_tool(Tool::Rect); self.engine.sem_log.log_human(ts, NODE_TOOL_BASE + 5, "key.tool", "Rect", "r"); true }
                b'm' => { self.engine.toggle_mirror(); self.engine.sem_log.log_human(ts, NODE_OPT_MIRROR, "key.mirror", "Mirror X", if self.engine.mirror_x { "on" } else { "off" }); true }
                b'o' => { self.engine.toggle_onion(); self.engine.sem_log.log_human(ts, NODE_OPT_ONION, "key.onion", "Onion Skin", if self.engine.onion_skin { "on" } else { "off" }); true }
                b'h' => { self.engine.toggle_grid(); self.engine.sem_log.log_human(ts, NODE_OPT_GRID, "key.grid", "Pixel Grid", if self.engine.show_grid { "on" } else { "off" }); true }
                b'x' => {
                    self.engine.swap_colors();
                    self.ui.sync_hex_from_engine(&self.engine);
                    self.ui.sync_palette_cursor(&self.engine);
                    let hex = self.engine.fg_hex_string();
                    self.engine.sem_log.log_human(ts, NODE_SWAP_COLORS, "key.swap", "Colors", &hex);
                    true
                }
                b'f' => { self.engine.flip_current_frame(); self.engine.sem_log.log_human(ts, NODE_FLIP, "key.flip", "Frame", "horizontal"); true }
                b'z' => { let _ = self.engine.undo(); let st = self.engine.status.clone(); self.engine.sem_log.log_human(ts, NODE_UNDO, "key.undo", "Canvas", &st); true }
                b'y' => { let _ = self.engine.redo(); let st = self.engine.status.clone(); self.engine.sem_log.log_human(ts, NODE_REDO, "key.redo", "Canvas", &st); true }
                b'n' => { let _ = self.engine.add_blank_frame(); self.engine.sem_log.log_human(ts, NODE_FRAME_ADD, "key.frame_add", "Timeline", "new"); true }
                b'd' => { let _ = self.engine.duplicate_frame(); self.engine.sem_log.log_human(ts, NODE_FRAME_DUP, "key.frame_dup", "Timeline", "dup"); true }
                b'1' => {
                    self.engine.load_preset(PresetKind::Knight);
                    self.ui.sync_hex_from_engine(&self.engine);
                    self.ui.sync_palette_cursor(&self.engine);
                    self.engine.sem_log.log_human(ts, NODE_PRESET_KNIGHT, "key.preset", "Knight", "1");
                    true
                }
                b'2' => {
                    self.engine.load_preset(PresetKind::Slime);
                    self.ui.sync_hex_from_engine(&self.engine);
                    self.ui.sync_palette_cursor(&self.engine);
                    self.engine.sem_log.log_human(ts, NODE_PRESET_SLIME, "key.preset", "Slime", "2");
                    true
                }
                b'3' => {
                    self.engine.load_preset(PresetKind::Ship);
                    self.ui.sync_hex_from_engine(&self.engine);
                    self.ui.sync_palette_cursor(&self.engine);
                    self.engine.sem_log.log_human(ts, NODE_PRESET_SHIP, "key.preset", "Ship", "3");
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
                b'-' => {
                    self.engine.zoom_out();
                    let d = format!("{}px", self.engine.cell_px);
                    self.engine.sem_log.log_human(ts, NODE_ZOOM_OUT, "key.zoom", "Zoom Level", &d);
                    true
                }
                b'=' | b'+' => {
                    self.engine.zoom_in();
                    let d = format!("{}px", self.engine.cell_px);
                    self.engine.sem_log.log_human(ts, NODE_ZOOM_IN, "key.zoom", "Zoom Level", &d);
                    true
                }
                b's' => { self.save_project(LogActor::Human); true }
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
        let _ = app.engine.sem_log.flush_to_os(&mut client, win.wid);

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
                        app.log_exit(&mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts = now_ms();
                        let act_id = act.act_id;
                        let pre_tree = semantic::build_semantic_tree(&app.engine, &app.ui);
                        let mut log_for_dispatch = core::mem::replace(
                            &mut app.engine.sem_log,
                            SemanticLogger::new("spritepad"),
                        );
                        let acted = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                semantic::handle_semantic_act(
                                    &mut app.engine,
                                    &mut app.ui,
                                    nid,
                                    action,
                                )
                            },
                        );
                        let inner_logs =
                            core::mem::replace(&mut app.engine.sem_log, log_for_dispatch);
                        for e in inner_logs.entries() {
                            app.engine.sem_log.record(
                                if e.ts_ms != 0 { e.ts_ms } else { ts },
                                e.node_id,
                                if e.act_id != 0 { e.act_id } else { act_id },
                                e.kind,
                                e.level,
                                e.actor,
                                e.sensitive,
                                e.no_coalesce,
                                &e.verb,
                                &e.target,
                                &e.detail,
                            );
                        }
                        if acted {
                            app.flush_pending(LogActor::Agent);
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
                            app.log_exit(&mut client, win.wid, "alt_f4");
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
                                app.log_exit(&mut client, win.wid, "close_button");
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
                                if app.engine.canvas_up() {
                                    let tool_name = app.engine.tool.name();
                                    let d = format!(
                                        "F{} {}px",
                                        app.engine.active_frame + 1,
                                        app.engine.current_frame().non_empty_count()
                                    );
                                    app.engine.sem_log.log_human(
                                        now_ms(),
                                        NODE_CANVAS,
                                        "canvas.commit",
                                        tool_name,
                                        &d,
                                    );
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_WHEEL => {
                            if layout::CANVAS_VIEWPORT.contains_point(p.x, p.y) {
                                let ts = now_ms();
                                if p.wheel > 0 {
                                    app.engine.zoom_in();
                                    let d = format!("{}px", app.engine.cell_px);
                                    app.engine.sem_log.log_human(ts, NODE_CANVAS, "wheel.zoom", "Sprite Canvas", &d);
                                    redraw = true;
                                } else if p.wheel < 0 {
                                    app.engine.zoom_out();
                                    let d = format!("{}px", app.engine.cell_px);
                                    app.engine.sem_log.log_human(ts, NODE_CANVAS, "wheel.zoom", "Sprite Canvas", &d);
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
            let _ = app.engine.sem_log.flush_to_os(&mut client, win.wid);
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
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let engine = engine::SpriteEngine::new();
        let ui = semantic::UiState::new(&engine);
        println!("{}", semantic::schema_json(&engine, &ui));
    }
}
