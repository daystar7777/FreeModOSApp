//! DotStudio Pro — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! bare-metal stack safety, crisp pixel canvas with checkerboard, onion skinning,
//! 3×3 seamless tilemap preview, symmetry guides, live mini-preview, and 3-layer timeline.

use alloc::{boxed::Box, format, string::String};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::{NativeFs, RgbaImage};
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    theme, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use userlib::syscall;
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_CROSS, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN,
    MK_LBUTTON, MK_RBUTTON, MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
    POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE,
    WS_VISIBLE,
};

use crate::engine::{now_ms, DotDocument, MAX_ZOOM, MIN_ZOOM};
use crate::layout::{
    self, UiTarget, INSPECTOR_RECT, STATUS_RECT, TIMELINE_RECT, TOOLBAR_RECT, TOOL_RAIL_RECT,
    VIEWPORT_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{CANVAS_PRESETS, FocusField, LAYER_COUNT, PALETTE_SLOTS, Tool};
use crate::semantic::{
    self, NID_ADD_BLANK_FRAME, NID_APP_CTL, NID_CANVAS, NID_CLEAR_LAYER, NID_DEL_FRAME,
    NID_DUP_FRAME, NID_EXPORT_ATLAS, NID_EXPORT_GIF, NID_EXPORT_GPL, NID_EXPORT_HEX,
    NID_EXPORT_PAL, NID_EXPORT_SHEET, NID_FILL_SHAPES, NID_FIRST_FRAME, NID_FLIP_H, NID_FLIP_V,
    NID_FPS_12, NID_FPS_8, NID_FRAME_CELL_BASE, NID_GRID, NID_IMPORT_PAL, NID_LAST_FRAME,
    NID_LAYER_LOCK_BASE, NID_LAYER_SEL_BASE, NID_LAYER_VIS_BASE, NID_LOAD, NID_LOOP, NID_NEW,
    NID_NEXT_FRAME, NID_ONION_SKIN, NID_PATH_INPUT, NID_PIXEL_PERFECT, NID_PLAY_PAUSE,
    NID_PREV_FRAME, NID_REDO, NID_RELOAD_DEMO, NID_SAVE, NID_SIZE_BASE, NID_SWAP_FG_BG,
    NID_SWATCH_BASE, NID_SYM_X, NID_SYM_Y, NID_TILE_PREVIEW, NID_TIMELINE_NEXT, NID_TIMELINE_PREV,
    NID_TOOL_BASE, NID_TOOL_MODE, NID_UNDO, NID_ZOOM_IN, NID_ZOOM_OUT,
};

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

/// Blend straight-alpha `0xAARRGGBB` pixel onto an opaque `Color` background (pure integer).
#[inline]
fn blend_over_opaque(bg: Color, argb: u32) -> Color {
    let (r, g, b, a) = RgbaImage::unpack(argb);
    if a == 0 {
        return bg;
    }
    if a == 255 {
        return Color::rgb(r, g, b);
    }
    let sa = a as u32;
    let inv = 255 - sa;
    let nr = ((r as u32 * sa + bg.r as u32 * inv + 127) / 255) as u8;
    let ng = ((g as u32 * sa + bg.g as u32 * inv + 127) / 255) as u8;
    let nb = ((b as u32 * sa + bg.b as u32 * inv + 127) / 255) as u8;
    Color::rgb(nr, ng, nb)
}

pub struct App {
    doc: DotDocument,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    hover_cell: Option<(i32, i32)>,
    win_drag: Option<(i32, i32)>,
    next_frame_ns: u64,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        let doc = DotDocument::new();
        let now = syscall::clock_ns();
        let interval = (doc.frames[doc.current_frame].duration_ms as u64) * 1_000_000;
        Self {
            doc,
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            hover_cell: None,
            win_drag: None,
            next_frame_ns: now.saturating_add(interval),
            semantic_hash: 0,
        }
    }

    fn current_interval_ns(&self) -> u64 {
        let ms = self
            .doc
            .frames
            .get(self.doc.current_frame)
            .map(|f| f.duration_ms as u64)
            .unwrap_or(125);
        ms.max(40) * 1_000_000
    }

    fn reset_playback_timer(&mut self) {
        let now = syscall::clock_ns();
        self.next_frame_ns = now.saturating_add(self.current_interval_ns());
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
        self.doc.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "dotstudio",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn handle_ui_click(&mut self, target: UiTarget, secondary: bool) {
        let ts = now_ms();
        match target {
            UiTarget::NewProj => {
                self.doc.new_blank_project();
                self.doc.sem_log.log_human(ts, NID_NEW, "new", "sprite", "blank");
            }
            UiTarget::SaveProj => {
                if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                    self.doc.status = format!("Save failed: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_SAVE, "save", &self.doc.file_path.clone(), &self.doc.status.clone());
            }
            UiTarget::LoadProj => {
                if let Err(e) = self.doc.load_project_from_fs(&self.fs) {
                    self.doc.status = format!("Load failed: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_LOAD, "load", &self.doc.file_path.clone(), &self.doc.status.clone());
            }
            UiTarget::ExportGif => {
                if let Err(e) = self.doc.export_gif_to_fs(&mut self.fs) {
                    self.doc.status = format!("GIF export failed: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_EXPORT_GIF, "export", "gif", &self.doc.status.clone());
            }
            UiTarget::ExportSheet => {
                if let Err(e) = self.doc.export_spritesheet_to_fs(&mut self.fs) {
                    self.doc.status = format!("PNG export failed: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_EXPORT_SHEET, "export", "sheet", &self.doc.status.clone());
            }
            UiTarget::ExportAtlas => {
                if let Err(e) = self.doc.export_atlas_to_fs(&mut self.fs) {
                    self.doc.status = format!("Atlas export failed: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_EXPORT_ATLAS, "export", "atlas", &self.doc.status.clone());
            }
            UiTarget::ExportGpl => {
                if let Err(e) = self.doc.export_gpl_to_fs(&mut self.fs) {
                    self.doc.status = format!("GPL export failed: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_EXPORT_GPL, "export", "gpl", &self.doc.status.clone());
            }
            UiTarget::Undo => {
                self.doc.undo();
                self.doc.sem_log.log_human(ts, NID_UNDO, "undo", "canvas", &self.doc.status.clone());
            }
            UiTarget::Redo => {
                self.doc.redo();
                self.doc.sem_log.log_human(ts, NID_REDO, "redo", "canvas", &self.doc.status.clone());
            }
            UiTarget::SymX => {
                self.doc.toggle_sym_x();
                self.doc.sem_log.log_human(ts, NID_SYM_X, "toggle", "sym_x", if self.doc.sym_x { "on" } else { "off" });
            }
            UiTarget::SymY => {
                self.doc.toggle_sym_y();
                self.doc.sem_log.log_human(ts, NID_SYM_Y, "toggle", "sym_y", if self.doc.sym_y { "on" } else { "off" });
            }
            UiTarget::TilePreview => {
                self.doc.toggle_tile_preview();
                self.doc.sem_log.log_human(ts, NID_TILE_PREVIEW, "toggle", "tile", if self.doc.tile_preview { "on" } else { "off" });
            }
            UiTarget::OnionToggle => {
                self.doc.toggle_onion_skin();
                self.doc.sem_log.log_human(ts, NID_ONION_SKIN, "toggle", "onion", if self.doc.onion_skin { "on" } else { "off" });
            }
            UiTarget::GridToggle => {
                self.doc.toggle_grid();
                self.doc.sem_log.log_human(ts, NID_GRID, "toggle", "grid", if self.doc.grid_visible { "on" } else { "off" });
            }
            UiTarget::ZoomOut => {
                self.doc.adjust_zoom(-1);
                self.doc.sem_log.log_human(ts, NID_ZOOM_OUT, "zoom", "canvas", &format!("{}x", self.doc.zoom));
            }
            UiTarget::ZoomIn => {
                self.doc.adjust_zoom(1);
                self.doc.sem_log.log_human(ts, NID_ZOOM_IN, "zoom", "canvas", &format!("{}x", self.doc.zoom));
            }
            UiTarget::Fps8 => {
                self.doc.set_fps(8);
                self.reset_playback_timer();
                self.doc.sem_log.log_human(ts, NID_FPS_8, "fps", "transport", "8fps");
            }
            UiTarget::Fps12 => {
                self.doc.set_fps(12);
                self.reset_playback_timer();
                self.doc.sem_log.log_human(ts, NID_FPS_12, "fps", "transport", "12fps");
            }
            UiTarget::PlayPause => {
                self.doc.toggle_play();
                if self.doc.playing {
                    self.reset_playback_timer();
                }
                self.doc.sem_log.log_human(ts, NID_PLAY_PAUSE, "play", "transport", if self.doc.playing { "playing" } else { "paused" });
            }
            UiTarget::Tool(i) => {
                self.doc.tool = Tool::from_index(i);
                self.doc.focus = FocusField::None;
                self.doc.status = format!("Tool: {} ({})", self.doc.tool.name(), self.doc.tool.shortcut());
                self.doc.sem_log.log_human(ts, NID_TOOL_BASE + i as u32, "tool", self.doc.tool.name(), "select");
            }
            UiTarget::PixelPerfectToggle => {
                self.doc.toggle_pixel_perfect();
                self.doc.sem_log.log_human(ts, NID_PIXEL_PERFECT, "toggle", "pixel_perfect", if self.doc.pixel_perfect { "on" } else { "off" });
            }
            UiTarget::FillShapesToggle => {
                self.doc.toggle_fill_shapes();
                self.doc.sem_log.log_human(ts, NID_FILL_SHAPES, "toggle", "fill_shapes", if self.doc.fill_shapes { "filled" } else { "outline" });
            }
            UiTarget::ToolModeCycle => {
                self.doc.cycle_tool_mode();
                self.doc.sem_log.log_human(ts, NID_TOOL_MODE, "mode", "tool", &self.doc.status.clone());
            }
            UiTarget::SwapFgBg => {
                self.doc.swap_fg_bg();
                self.doc.sem_log.log_human(ts, NID_SWAP_FG_BG, "swap", "palette", "fg_bg");
            }
            UiTarget::Swatch(i) => {
                if secondary {
                    self.doc.set_bg_swatch(i);
                } else {
                    self.doc.set_swatch(i);
                }
                self.doc.sem_log.log_human(ts, NID_SWATCH_BASE + i as u32, "swatch", &format!("#{i}"), if secondary { "bg" } else { "fg" });
            }
            UiTarget::ImportPalette => {
                self.doc.import_palette_from_fs_or_cycle(&self.fs);
                self.doc.sem_log.log_human(ts, NID_IMPORT_PAL, "palette", "import", &self.doc.status.clone());
            }
            UiTarget::ExportHex => {
                if let Err(e) = self.doc.export_hex_to_fs(&mut self.fs) {
                    self.doc.status = format!("HEX export failed: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_EXPORT_HEX, "export", "hex", &self.doc.status.clone());
            }
            UiTarget::ExportPal => {
                if let Err(e) = self.doc.export_jasc_pal_to_fs(&mut self.fs) {
                    self.doc.status = format!("PAL export failed: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_EXPORT_PAL, "export", "pal", &self.doc.status.clone());
            }
            UiTarget::SizePreset(i) => {
                if let Some(&dim) = CANVAS_PRESETS.get(i) {
                    self.doc.resize_canvas(dim, dim);
                    self.doc.sem_log.log_human(ts, NID_SIZE_BASE + i as u32, "resize", "canvas", &format!("{dim}x{dim}"));
                }
            }
            UiTarget::FlipH => {
                self.doc.flip_active_layer_h();
                self.doc.sem_log.log_human(ts, NID_FLIP_H, "flip", "layer", "horizontal");
            }
            UiTarget::FlipV => {
                self.doc.flip_active_layer_v();
                self.doc.sem_log.log_human(ts, NID_FLIP_V, "flip", "layer", "vertical");
            }
            UiTarget::ClearLayer => {
                self.doc.clear_active_layer();
                self.doc.sem_log.log_human(ts, NID_CLEAR_LAYER, "clear", "layer", &self.doc.layers[self.doc.active_layer].name.clone());
            }
            UiTarget::ReloadDemo => {
                self.doc.reload_showcase();
                self.reset_playback_timer();
                self.doc.sem_log.log_human(ts, NID_RELOAD_DEMO, "demo", "knight_8f", "reload");
            }
            UiTarget::LoopToggle => {
                self.doc.toggle_loop();
                self.doc.sem_log.log_human(ts, NID_LOOP, "toggle", "loop", if self.doc.loop_playback { "on" } else { "off" });
            }
            UiTarget::PathInput => {
                self.doc.focus = FocusField::FilePath;
                self.doc.status = String::from("Editing project path — press Enter to save");
                self.doc.sem_log.log_human(ts, NID_PATH_INPUT, "focus", "path_input", "editing");
            }
            UiTarget::FirstFrame => {
                self.doc.first_frame();
                self.doc.sem_log.log_human(ts, NID_FIRST_FRAME, "frame", "first", "F1");
            }
            UiTarget::PrevFrame => {
                self.doc.prev_frame();
                self.doc.sem_log.log_human(ts, NID_PREV_FRAME, "frame", "prev", &format!("F{}", self.doc.current_frame + 1));
            }
            UiTarget::NextFrame => {
                self.doc.next_frame();
                self.doc.sem_log.log_human(ts, NID_NEXT_FRAME, "frame", "next", &format!("F{}", self.doc.current_frame + 1));
            }
            UiTarget::LastFrame => {
                self.doc.last_frame();
                self.doc.sem_log.log_human(ts, NID_LAST_FRAME, "frame", "last", &format!("F{}", self.doc.current_frame + 1));
            }
            UiTarget::AddBlankFrame => {
                self.doc.insert_blank_frame();
                self.doc.sem_log.log_human(ts, NID_ADD_BLANK_FRAME, "frame.add", "blank", &format!("{}f", self.doc.frames.len()));
            }
            UiTarget::DupFrame => {
                self.doc.duplicate_frame();
                self.doc.sem_log.log_human(ts, NID_DUP_FRAME, "frame.dup", "timeline", &format!("{}f", self.doc.frames.len()));
            }
            UiTarget::DelFrame => {
                self.doc.delete_frame();
                self.doc.sem_log.log_human(ts, NID_DEL_FRAME, "frame.del", "timeline", &format!("{}f", self.doc.frames.len()));
            }
            UiTarget::TimelinePrevPage => {
                self.doc.scroll_timeline(-4);
                self.doc.sem_log.log_human(ts, NID_TIMELINE_PREV, "scroll", "timeline", &format!("offset={}", self.doc.timeline_scroll));
            }
            UiTarget::TimelineNextPage => {
                self.doc.scroll_timeline(4);
                self.doc.sem_log.log_human(ts, NID_TIMELINE_NEXT, "scroll", "timeline", &format!("offset={}", self.doc.timeline_scroll));
            }
            UiTarget::LayerVis(li) => {
                self.doc.toggle_layer_visible(li);
                self.doc.sem_log.log_human(ts, NID_LAYER_VIS_BASE + li as u32, "layer.vis", &self.doc.layers[li].name.clone(), if self.doc.layers[li].visible { "on" } else { "off" });
            }
            UiTarget::LayerLock(li) => {
                self.doc.toggle_layer_locked(li);
                self.doc.sem_log.log_human(ts, NID_LAYER_LOCK_BASE + li as u32, "layer.lock", &self.doc.layers[li].name.clone(), if self.doc.layers[li].locked { "locked" } else { "unlocked" });
            }
            UiTarget::LayerSelect(li) => {
                self.doc.select_layer(li);
                self.doc.sem_log.log_human(ts, NID_LAYER_SEL_BASE + li as u32, "layer.select", &self.doc.layers[li].name.clone(), "active");
            }
            UiTarget::FrameCell(li, col) => {
                if li < LAYER_COUNT {
                    self.doc.active_layer = li;
                }
                let fidx = self.doc.timeline_scroll + col;
                self.doc.select_frame(fidx);
                self.doc.sem_log.log_human(ts, NID_FRAME_CELL_BASE + col as u32, "frame.select", &format!("F{}", fidx + 1), &self.doc.layers[self.doc.active_layer].name.clone());
            }
            UiTarget::Canvas => {}
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;

        // Project path textbox input mode
        if self.doc.focus == FocusField::FilePath && !ctrl {
            match vk {
                VK_ESCAPE => {
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_RETURN => {
                    if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                        self.doc.status = format!("Save failed: {e}");
                    }
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_BACK => {
                    self.doc.file_path.pop();
                    return true;
                }
                _ => {
                    let ch = uitk::key_char(vk, mods, input).or_else(|| {
                        vk_to_ascii(vk, mods).and_then(|b| {
                            if (0x20..=0x7E).contains(&b) {
                                Some(b as char)
                            } else {
                                None
                            }
                        })
                    });
                    if let Some(ch) = ch {
                        if self.doc.file_path.len() < 80 {
                            self.doc.file_path.push(ch);
                        }
                        return true;
                    }
                    return false;
                }
            }
        }

        // Ctrl shortcuts
        let ts = now_ms();
        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'z' => {
                        let ok = self.doc.undo();
                        if ok {
                            self.doc.sem_log.log_human(ts, NID_UNDO, "key.undo", "canvas", &self.doc.status.clone());
                        }
                        return ok;
                    }
                    b'y' => {
                        let ok = self.doc.redo();
                        if ok {
                            self.doc.sem_log.log_human(ts, NID_REDO, "key.redo", "canvas", &self.doc.status.clone());
                        }
                        return ok;
                    }
                    b's' => {
                        if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        }
                        self.doc.sem_log.log_human(ts, NID_SAVE, "key.save", &self.doc.file_path.clone(), &self.doc.status.clone());
                        return true;
                    }
                    b'e' => {
                        if let Err(e) = self.doc.export_gif_to_fs(&mut self.fs) {
                            self.doc.status = format!("GIF export failed: {e}");
                        }
                        self.doc.sem_log.log_human(ts, NID_EXPORT_GIF, "key.export", "gif", &self.doc.status.clone());
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        match vk {
            VK_SPACE => {
                self.doc.toggle_play();
                if self.doc.playing {
                    self.reset_playback_timer();
                }
                self.doc.sem_log.log_human(ts, NID_PLAY_PAUSE, "key.play", "transport", if self.doc.playing { "playing" } else { "paused" });
                return true;
            }
            VK_LEFT => {
                self.doc.prev_frame();
                self.doc.sem_log.log_human(ts, NID_PREV_FRAME, "key.frame", "prev", &format!("F{}", self.doc.current_frame + 1));
                return true;
            }
            VK_RIGHT => {
                self.doc.next_frame();
                self.doc.sem_log.log_human(ts, NID_NEXT_FRAME, "key.frame", "next", &format!("F{}", self.doc.current_frame + 1));
                return true;
            }
            VK_DELETE => {
                self.doc.clear_active_layer();
                self.doc.sem_log.log_human(ts, NID_CLEAR_LAYER, "key.clear", "layer", &self.doc.layers[self.doc.active_layer].name.clone());
                return true;
            }
            VK_ESCAPE => {
                self.doc.drag = None;
                self.doc.focus = FocusField::None;
                return true;
            }
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            let handled = match b.to_ascii_lowercase() {
                b'b' => {
                    self.doc.tool = Tool::Pencil;
                    self.doc.status = String::from("Tool: Pencil (B)");
                    true
                }
                b'e' => {
                    self.doc.tool = Tool::Eraser;
                    self.doc.status = String::from("Tool: Eraser (E)");
                    true
                }
                b'g' => {
                    self.doc.tool = Tool::FloodFill;
                    self.doc.status = String::from("Tool: Flood Fill (G)");
                    true
                }
                b'i' => {
                    self.doc.tool = Tool::Eyedropper;
                    self.doc.status = String::from("Tool: Eyedropper (I)");
                    true
                }
                b'l' => {
                    self.doc.tool = Tool::Line;
                    self.doc.status = String::from("Tool: Line (L)");
                    true
                }
                b'r' => {
                    self.doc.tool = Tool::Rect;
                    self.doc.status = String::from("Tool: Rectangle (R)");
                    true
                }
                b'o' => {
                    self.doc.tool = Tool::Ellipse;
                    self.doc.status = String::from("Tool: Ellipse (O)");
                    true
                }
                b'd' => {
                    self.doc.tool = Tool::Dither;
                    self.doc.status = format!("Tool: Dither Brush ({})", self.doc.dither_pattern.label());
                    true
                }
                b's' => {
                    self.doc.tool = Tool::Shading;
                    self.doc.status = format!("Tool: Shading ({})", self.doc.shade_mode.label());
                    true
                }
                b'x' => {
                    self.doc.toggle_sym_x();
                    true
                }
                b'y' => {
                    self.doc.toggle_sym_y();
                    true
                }
                b't' => {
                    self.doc.toggle_tile_preview();
                    true
                }
                b'n' => {
                    self.doc.toggle_onion_skin();
                    true
                }
                b'p' => {
                    self.doc.toggle_pixel_perfect();
                    true
                }
                b'm' => {
                    self.doc.cycle_tool_mode();
                    true
                }
                b'h' => {
                    self.doc.toggle_grid();
                    true
                }
                b',' => {
                    self.doc.prev_frame();
                    true
                }
                b'.' => {
                    self.doc.next_frame();
                    true
                }
                b'+' | b'=' => {
                    self.doc.adjust_zoom(1);
                    true
                }
                b'-' => {
                    self.doc.adjust_zoom(-1);
                    true
                }
                b'1'..=b'9' => {
                    self.doc.set_swatch((b - b'1') as usize);
                    true
                }
                b'0' => {
                    self.doc.set_swatch(9);
                    true
                }
                _ => false,
            };
            if handled {
                self.doc.sem_log.log_human(ts, NID_CANVAS, "key.shortcut", &format!("{}", b as char), &self.doc.status.clone());
                return true;
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        let hit = layout::hit_ui(
            x,
            y,
            semantic::visible_timeline_cols(&self.doc),
            self.doc.palette.len(),
        );
        match hit {
            Some(UiTarget::PathInput) => CURSOR_IBEAM,
            Some(UiTarget::Canvas) => CURSOR_CROSS,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Rendering
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = if self.doc.dirty {
            "DotStudio Pro - Pixel Art & Sprite Animation Studio *"
        } else {
            "DotStudio Pro - Pixel Art & Sprite Animation Studio"
        };
        widgets::draw_window_frame_themed(&mut surf, &self.font, title, win.active, true, appearance);

        self.draw_toolbar(&mut surf, p);
        self.draw_tool_rail(&mut surf, p);
        self.draw_canvas_viewport(&mut surf);
        self.draw_inspector(&mut surf, p);
        self.draw_timeline(&mut surf, p);
        self.draw_status_bar(&mut surf, p);

        drop(surf);
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pill(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        active: bool,
        enabled: bool,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if active {
            c(p.selection)
        } else if hovered && enabled {
            c(p.raised)
        } else {
            c(p.surface)
        };
        let border = if active || (hovered && enabled) {
            c(p.accent)
        } else {
            c(p.line)
        };
        let ink = if !enabled {
            c(p.muted)
        } else if active {
            c(p.on_selection)
        } else {
            c(p.text)
        };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, border);
        let tw = fonts::text_width(Weight::Regular, 12, label);
        let tx = rect.left + ((rect.width() - tw) / 2).max(2);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, tx, ty, label, ink, rect);
    }

    fn draw_accent_pill(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        bg_col: Color,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if hovered { theme::ACCENT } else { bg_col };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, c(p.accent));
        let tw = fonts::text_width(Weight::Bold, 12, label);
        let tx = rect.left + ((rect.width() - tw) / 2).max(2);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            tx,
            ty,
            label,
            Color::rgb(255, 255, 255),
            rect,
        );
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(TOOLBAR_RECT.left, TOOLBAR_RECT.bottom - 1, TOOLBAR_RECT.right, TOOLBAR_RECT.bottom),
            c(p.line),
        );

        self.draw_pill(surf, layout::new_btn_rect(), "New", false, true, self.hover == Some(UiTarget::NewProj), p);
        self.draw_pill(surf, layout::save_btn_rect(), "Save", false, true, self.hover == Some(UiTarget::SaveProj), p);
        self.draw_pill(surf, layout::load_btn_rect(), "Load", false, true, self.hover == Some(UiTarget::LoadProj), p);

        self.draw_accent_pill(
            surf,
            layout::export_gif_rect(),
            "GIF",
            Color::rgb(79, 70, 229),
            self.hover == Some(UiTarget::ExportGif),
            p,
        );
        self.draw_accent_pill(
            surf,
            layout::export_sheet_rect(),
            "Sheet",
            Color::rgb(13, 148, 136),
            self.hover == Some(UiTarget::ExportSheet),
            p,
        );
        self.draw_pill(surf, layout::export_atlas_rect(), "Atlas", false, true, self.hover == Some(UiTarget::ExportAtlas), p);
        self.draw_pill(surf, layout::export_gpl_rect(), "GPL", false, true, self.hover == Some(UiTarget::ExportGpl), p);

        surf.fill_rect(Rect::from_xywh(324, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::undo_rect(), "Undo", false, self.doc.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::redo_rect(), "Redo", false, self.doc.can_redo(), self.hover == Some(UiTarget::Redo), p);

        surf.fill_rect(Rect::from_xywh(425, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::sym_x_rect(), "SymX", self.doc.sym_x, true, self.hover == Some(UiTarget::SymX), p);
        self.draw_pill(surf, layout::sym_y_rect(), "SymY", self.doc.sym_y, true, self.hover == Some(UiTarget::SymY), p);
        self.draw_pill(surf, layout::tile_rect(), "Tile", self.doc.tile_preview, true, self.hover == Some(UiTarget::TilePreview), p);
        self.draw_pill(surf, layout::onion_rect(), "Onion", self.doc.onion_skin, true, self.hover == Some(UiTarget::OnionToggle), p);
        self.draw_pill(surf, layout::grid_rect(), "Grid", self.doc.grid_visible, true, self.hover == Some(UiTarget::GridToggle), p);

        surf.fill_rect(Rect::from_xywh(673, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::zoom_out_rect(), "-", false, self.doc.zoom > MIN_ZOOM, self.hover == Some(UiTarget::ZoomOut), p);
        self.draw_pill(surf, layout::zoom_in_rect(), "+", false, self.doc.zoom < MAX_ZOOM, self.hover == Some(UiTarget::ZoomIn), p);
        self.draw_pill(surf, layout::fps8_rect(), "8f", self.doc.fps == 8, true, self.hover == Some(UiTarget::Fps8), p);
        self.draw_pill(surf, layout::fps12_rect(), "12f", self.doc.fps == 12, true, self.hover == Some(UiTarget::Fps12), p);

        let play_col = if self.doc.playing {
            Color::rgb(225, 29, 72)
        } else {
            Color::rgb(16, 185, 129)
        };
        let play_lbl = if self.doc.playing { "|| Stop" } else { "> Play" };
        self.draw_accent_pill(
            surf,
            layout::play_rect(),
            play_lbl,
            play_col,
            self.hover == Some(UiTarget::PlayPause),
            p,
        );
    }

    fn draw_tool_rail(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOL_RAIL_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(TOOL_RAIL_RECT.right - 1, TOOL_RAIL_RECT.top, TOOL_RAIL_RECT.right, TOOL_RAIL_RECT.bottom),
            c(p.line),
        );

        for (i, tool) in Tool::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::tool_rect(i),
                tool.short_label(),
                self.doc.tool == tool,
                true,
                self.hover == Some(UiTarget::Tool(i)),
                p,
            );
        }

        // Clean horizontal separator & subtle "OPTS" divider between 9 drawing tools and 3 mode toggles
        let div_y = layout::opts_divider_y();
        let opts_w = fonts::text_width(Weight::Bold, 11, "OPTS");
        let opts_x = TOOL_RAIL_RECT.left + (TOOL_RAIL_RECT.width() - opts_w) / 2;
        surf.fill_rect(Rect::new(6, div_y, (opts_x - 4).max(6), div_y + 1), c(p.line));
        surf.fill_rect(Rect::new((opts_x + opts_w + 4).min(102), div_y, 102, div_y + 1), c(p.line));
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            opts_x,
            div_y - 7,
            "OPTS",
            c(p.muted),
            TOOL_RAIL_RECT,
        );

        self.draw_pill(
            surf,
            layout::pixel_perfect_rect(),
            "PxPf",
            self.doc.pixel_perfect,
            true,
            self.hover == Some(UiTarget::PixelPerfectToggle),
            p,
        );

        let fill_lbl = if self.doc.fill_shapes { "Solid" } else { "Outl" };
        self.draw_pill(
            surf,
            layout::fill_shapes_rect(),
            fill_lbl,
            self.doc.fill_shapes,
            true,
            self.hover == Some(UiTarget::FillShapesToggle),
            p,
        );
        let mode_lbl = if self.doc.tool == Tool::Shading {
            self.doc.shade_mode.label()
        } else {
            self.doc.dither_pattern.label()
        };
        self.draw_pill(
            surf,
            layout::tool_mode_rect(),
            mode_lbl,
            false,
            true,
            self.hover == Some(UiTarget::ToolModeCycle),
            p,
        );

        surf.fill_rect(Rect::new(6, 260, 102, 261), c(p.line));

        // FG & BG color previews + Swap
        let (fr, fg, fb, _) = RgbaImage::unpack(self.doc.fg_color);
        let (br, bg, bb, _) = RgbaImage::unpack(self.doc.bg_color);
        let fgr = layout::fg_preview_rect();
        let bgr = layout::bg_preview_rect();
        surf.fill_rounded_rect(fgr, 3, Color::rgb(fr, fg, fb));
        surf.draw_rounded_outline(fgr, 3, Color::rgb(255, 255, 255));
        surf.fill_rounded_rect(bgr, 3, Color::rgb(br, bg, bb));
        surf.draw_rounded_outline(bgr, 3, c(p.line));
        self.draw_pill(
            surf,
            layout::swap_fg_bg_rect(),
            "Swap",
            false,
            true,
            self.hover == Some(UiTarget::SwapFgBg),
            p,
        );

        // 16-Color Curated Palette Grid (4×4)
        let n = self.doc.palette.len().min(PALETTE_SLOTS);
        for i in 0..n {
            let col = &self.doc.palette[i];
            let r = layout::swatch_rect(i);
            surf.fill_rounded_rect(r, 3, Color::rgb(col.r, col.g, col.b));
            let border = if self.doc.fg_idx == i {
                Color::rgb(255, 255, 255)
            } else if self.doc.bg_idx == i {
                Color::rgb(254, 174, 52)
            } else {
                c(p.line)
            };
            surf.draw_rounded_outline(r, 3, border);
        }

        // Palette Import/Export buttons
        self.draw_pill(
            surf,
            layout::import_pal_rect(),
            "Imp",
            false,
            true,
            self.hover == Some(UiTarget::ImportPalette),
            p,
        );
        self.draw_pill(
            surf,
            layout::export_hex_rect(),
            "HEX",
            false,
            true,
            self.hover == Some(UiTarget::ExportHex),
            p,
        );
        self.draw_pill(
            surf,
            layout::export_pal_rect(),
            "Export .PAL",
            false,
            true,
            self.hover == Some(UiTarget::ExportPal),
            p,
        );
    }

    fn draw_canvas_viewport(&self, surf: &mut SurfaceMut<'_>) {
        // Dark studio canvas surround
        surf.fill_rect(VIEWPORT_RECT, Color::rgb(18, 20, 32));

        let g = layout::canvas_geometry(
            self.doc.width,
            self.doc.height,
            self.doc.zoom,
            self.doc.tile_preview,
        );
        let img = self.doc.render_viewport_image();
        let chk_a = Color::rgb(34, 38, 56);
        let chk_b = Color::rgb(44, 49, 72);

        // Outer frame border
        let outer = Rect::from_xywh(
            g.draw_rect.left - 1,
            g.draw_rect.top - 1,
            g.draw_rect.width() + 2,
            g.draw_rect.height() + 2,
        );
        surf.draw_rect_outline(outer, Color::rgb(78, 92, 128), 1);

        let tiles = if g.tile_mode { 3i32 } else { 1i32 };
        let cell = g.cell_px;
        let wi = self.doc.width as i32;
        let hi = self.doc.height as i32;

        for ty in 0..tiles {
            for tx in 0..tiles {
                let ox = g.draw_rect.left + tx * g.tile_w_px;
                let oy = g.draw_rect.top + ty * g.tile_h_px;
                let is_center = !g.tile_mode || (tx == 1 && ty == 1);

                for y in 0..hi {
                    let py = oy + y * cell;
                    for x in 0..wi {
                        let px = ox + x * cell;
                        let bg = if ((x + y) & 1) == 0 { chk_a } else { chk_b };
                        let argb = img.get(x as u32, y as u32);
                        let mut col = blend_over_opaque(bg, argb);
                        // Slightly dim outer tiles in 3×3 seamless tile preview so center tile pops
                        if !is_center {
                            col = Color::rgb(
                                ((col.r as u32 * 220) / 255) as u8,
                                ((col.g as u32 * 220) / 255) as u8,
                                ((col.b as u32 * 220) / 255) as u8,
                            );
                        }
                        surf.fill_rect(Rect::from_xywh(px, py, cell, cell), col);
                    }
                }
            }
        }

        // Pixel grid overlay (on main canvas when zoom >= 5)
        if self.doc.grid_visible && !g.tile_mode && cell >= 5 {
            let grid_col = Color::rgb(52, 58, 82);
            for x in 1..wi {
                let gx = g.draw_rect.left + x * cell;
                surf.fill_rect(Rect::from_xywh(gx, g.draw_rect.top, 1, g.draw_rect.height()), grid_col);
            }
            for y in 1..hi {
                let gy = g.draw_rect.top + y * cell;
                surf.fill_rect(Rect::from_xywh(g.draw_rect.left, gy, g.draw_rect.width(), 1), grid_col);
            }
        }

        // Highlight center editable tile in 3×3 Tilemap Preview
        if g.tile_mode {
            let center_tile = Rect::from_xywh(
                g.draw_rect.left + g.tile_w_px,
                g.draw_rect.top + g.tile_h_px,
                g.tile_w_px,
                g.tile_h_px,
            );
            surf.draw_rect_outline(center_tile, Color::rgb(44, 232, 245), 1);
        }

        // Symmetry axis guide lines
        if self.doc.sym_x {
            let cx = g.draw_rect.left + g.draw_rect.width() / 2;
            let mut y = g.draw_rect.top;
            while y < g.draw_rect.bottom {
                let seg_h = 6.min(g.draw_rect.bottom - y);
                surf.fill_rect(Rect::from_xywh(cx, y, 2, seg_h), Color::rgb(44, 232, 245));
                y += 10;
            }
        }
        if self.doc.sym_y {
            let cy = g.draw_rect.top + g.draw_rect.height() / 2;
            let mut x = g.draw_rect.left;
            while x < g.draw_rect.right {
                let seg_w = 6.min(g.draw_rect.right - x);
                surf.fill_rect(Rect::from_xywh(x, cy, seg_w, 2), Color::rgb(244, 63, 94));
                x += 10;
            }
        }

        // Hover pixel cursor highlight
        if let Some((hx, hy)) = self.hover_cell {
            if hx >= 0 && hy >= 0 && hx < wi && hy < hi {
                let ox = if g.tile_mode {
                    g.draw_rect.left + g.tile_w_px
                } else {
                    g.draw_rect.left
                };
                let oy = if g.tile_mode {
                    g.draw_rect.top + g.tile_h_px
                } else {
                    g.draw_rect.top
                };
                let hr = Rect::from_xywh(ox + hx * cell, oy + hy * cell, cell, cell);
                surf.draw_rect_outline(hr, Color::rgb(254, 231, 97), 1);
            }
        }
    }

    fn draw_inspector(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(INSPECTOR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(INSPECTOR_RECT.left, INSPECTOR_RECT.top, INSPECTOR_RECT.left + 1, INSPECTOR_RECT.bottom),
            c(p.line),
        );

        // Live 1:1 / 2× Sprite Preview Card
        let card = layout::preview_card_rect();
        surf.fill_rounded_rect(card, 6, c(p.surface));
        surf.draw_rounded_outline(card, 6, c(p.line));

        let pbox = layout::preview_box_rect();
        surf.fill_rect(pbox, Color::rgb(24, 28, 44));
        surf.draw_rect_outline(pbox, c(p.accent), 1);

        let clean = self.doc.render_clean_current_frame();
        let inner = 64i32;
        let max_dim = self.doc.width.max(self.doc.height) as i32;
        let scale = (inner / max_dim).max(1);
        let draw_w = (self.doc.width as i32) * scale;
        let draw_h = (self.doc.height as i32) * scale;
        let ox = pbox.left + (pbox.width() - draw_w) / 2;
        let oy = pbox.top + (pbox.height() - draw_h) / 2;
        let bg = Color::rgb(24, 28, 44);
        for y in 0..(self.doc.height as i32) {
            for x in 0..(self.doc.width as i32) {
                let argb = clean.get(x as u32, y as u32);
                if (argb >> 24) != 0 {
                    let col = blend_over_opaque(bg, argb);
                    surf.fill_rect(
                        Rect::from_xywh(ox + x * scale, oy + y * scale, scale, scale),
                        col,
                    );
                }
            }
        }

        // Preview telemetry text
        let tx = pbox.right + 8;
        let l1 = format!("{}x{} @ {}x", self.doc.width, self.doc.height, self.doc.zoom);
        let l2 = format!("F {}/{} ({}fps)", self.doc.current_frame + 1, self.doc.frames.len(), self.doc.fps);
        let l3 = format!(
            "Sym:{}{} Tile:{}",
            if self.doc.sym_x { "X" } else { "-" },
            if self.doc.sym_y { "Y" } else { "-" },
            if self.doc.tile_preview { "3x3" } else { "1x1" }
        );
        let l4 = format!(
            "Onion:{} Px:{}",
            if self.doc.onion_skin { "ON" } else { "OFF" },
            if self.doc.pixel_perfect { "ON" } else { "OFF" }
        );
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, tx, card.top + 10, &l1, c(p.text), card);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, tx, card.top + 30, &l2, c(p.accent), card);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, tx, card.top + 50, &l3, c(p.muted), card);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, tx, card.top + 70, &l4, c(p.muted), card);

        // Canvas size presets (16, 32, 48, 64)
        for (i, &dim) in CANVAS_PRESETS.iter().enumerate() {
            let lbl = format!("{dim}");
            self.draw_pill(
                surf,
                layout::size_preset_rect(i),
                &lbl,
                self.doc.width == dim && self.doc.height == dim,
                true,
                self.hover == Some(UiTarget::SizePreset(i)),
                p,
            );
        }

        // Layer / Canvas quick actions
        self.draw_pill(surf, layout::flip_h_rect(), "FlipH", false, true, self.hover == Some(UiTarget::FlipH), p);
        self.draw_pill(surf, layout::flip_v_rect(), "FlipV", false, true, self.hover == Some(UiTarget::FlipV), p);
        self.draw_pill(surf, layout::clear_layer_rect(), "Clear", false, true, self.hover == Some(UiTarget::ClearLayer), p);

        self.draw_pill(surf, layout::reload_demo_rect(), "Knight 8f", false, true, self.hover == Some(UiTarget::ReloadDemo), p);
        self.draw_pill(surf, layout::loop_rect(), "Loop", self.doc.loop_playback, true, self.hover == Some(UiTarget::LoopToggle), p);

        // Project Path Textbox
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            688,
            264,
            "Project Path (.dot.json)",
            c(p.muted),
            INSPECTOR_RECT,
        );
        let pr = layout::path_input_rect();
        let focused = self.doc.focus == FocusField::FilePath;
        surf.fill_rounded_rect(pr, 4, c(p.surface));
        surf.draw_rounded_outline(pr, 4, if focused { c(p.accent) } else { c(p.line) });
        let disp_path = if focused {
            format!("{}|", self.doc.file_path)
        } else {
            self.doc.file_path.clone()
        };
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            pr.left + 6,
            pr.top + (pr.height() - FONT_H) / 2,
            &disp_path,
            c(p.text),
            pr,
        );

        // Export & Shortcut Quick Reference Card
        let ec = layout::export_card_rect();
        surf.fill_rounded_rect(ec, 6, c(p.surface));
        surf.draw_rounded_outline(ec, 6, c(p.line));
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, ec.left + 8, ec.top + 8, "Exports & Shortcuts", c(p.text), ec);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, ec.left + 8, ec.top + 28, "GIF89a / PNG Strip / Atlas", c(p.muted), ec);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, ec.left + 8, ec.top + 46, ".gpl / .pal / .hex / .dot.json", c(p.muted), ec);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, ec.left + 8, ec.top + 64, "B/E/G/I/L/R/O/D/S Tools", c(p.accent), ec);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, ec.left + 8, ec.top + 82, "X/Y Sym  T Tile  Space Play", c(p.accent), ec);
    }

    fn draw_timeline(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TIMELINE_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(TIMELINE_RECT.left, TIMELINE_RECT.top, TIMELINE_RECT.right, TIMELINE_RECT.top + 1),
            c(p.line),
        );

        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 8, 433, "Timeline", c(p.text), TIMELINE_RECT);

        self.draw_pill(surf, layout::first_frame_rect(), "|<", false, self.doc.current_frame > 0, self.hover == Some(UiTarget::FirstFrame), p);
        self.draw_pill(surf, layout::prev_frame_rect(), "<", false, self.doc.frames.len() > 1, self.hover == Some(UiTarget::PrevFrame), p);
        self.draw_pill(surf, layout::next_frame_rect(), ">", false, self.doc.frames.len() > 1, self.hover == Some(UiTarget::NextFrame), p);
        self.draw_pill(surf, layout::last_frame_rect(), ">|", false, self.doc.current_frame + 1 < self.doc.frames.len(), self.hover == Some(UiTarget::LastFrame), p);

        self.draw_pill(surf, layout::add_blank_frame_rect(), "+Frame", false, true, self.hover == Some(UiTarget::AddBlankFrame), p);
        self.draw_pill(surf, layout::dup_frame_rect(), "Dup", false, true, self.hover == Some(UiTarget::DupFrame), p);
        self.draw_pill(surf, layout::del_frame_rect(), "DelFr", false, self.doc.frames.len() > 1, self.hover == Some(UiTarget::DelFrame), p);

        let tag_label = if self.doc.frames.len() == 8 {
            if self.doc.current_frame < 4 { "Idle" } else { "Walk" }
        } else {
            "Loop"
        };
        let info = format!(
            "Frame {}/{} ({}ms) | Tag: {} | {}px active",
            self.doc.current_frame + 1,
            self.doc.frames.len(),
            self.doc.frames[self.doc.current_frame].duration_ms,
            tag_label,
            self.doc.frames[self.doc.current_frame].total_opaque_pixels()
        );
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 390, 433, &info, c(p.muted), TIMELINE_RECT);

        let vis_cols = semantic::visible_timeline_cols(&self.doc);
        self.draw_pill(
            surf,
            layout::timeline_prev_page_rect(),
            "<<",
            false,
            self.doc.timeline_scroll > 0,
            self.hover == Some(UiTarget::TimelinePrevPage),
            p,
        );
        self.draw_pill(
            surf,
            layout::timeline_next_page_rect(),
            ">>",
            false,
            self.doc.timeline_scroll + vis_cols < self.doc.frames.len(),
            self.hover == Some(UiTarget::TimelineNextPage),
            p,
        );

        // Onion skin neighbor highlights on ruler
        let prev_onion = if self.doc.onion_skin && self.doc.frames.len() > 1 {
            if self.doc.current_frame > 0 {
                Some(self.doc.current_frame - 1)
            } else if self.doc.loop_playback {
                Some(self.doc.frames.len() - 1)
            } else {
                None
            }
        } else {
            None
        };
        let next_onion = if self.doc.onion_skin && self.doc.frames.len() > 1 {
            if self.doc.current_frame + 1 < self.doc.frames.len() {
                Some(self.doc.current_frame + 1)
            } else if self.doc.loop_playback {
                Some(0)
            } else {
                None
            }
        } else {
            None
        };

        for col in 0..vis_cols {
            let fidx = self.doc.timeline_scroll + col;
            let rr = layout::frame_ruler_rect(col);
            let is_cur = fidx == self.doc.current_frame;
            let bg = if is_cur {
                Color::rgb(14, 165, 233)
            } else if prev_onion == Some(fidx) {
                Color::rgb(159, 18, 57)
            } else if next_onion == Some(fidx) {
                Color::rgb(3, 105, 161)
            } else {
                c(p.surface)
            };
            surf.fill_rounded_rect(rr, 3, bg);
            let num_s = format!("F{}", fidx + 1);
            let tw = fonts::text_width(Weight::Bold, 12, &num_s);
            let ink = if is_cur || prev_onion == Some(fidx) || next_onion == Some(fidx) {
                Color::rgb(255, 255, 255)
            } else {
                c(p.muted)
            };
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                rr.left + (rr.width() - tw) / 2,
                rr.top + 1,
                &num_s,
                ink,
                rr,
            );
        }

        // 3 Layer rows (`Shadow`, `Character`, `Weapon/FX`) & clickable Cel cells
        let layer_dot_colors = [
            Color::rgb(148, 163, 184), // Shadow: slate
            Color::rgb(129, 140, 248), // Character: indigo
            Color::rgb(44, 232, 245),  // Weapon/FX: cyan
        ];

        for li in 0..LAYER_COUNT {
            let lm = &self.doc.layers[li];
            self.draw_pill(
                surf,
                layout::layer_vis_rect(li),
                if lm.visible { "V" } else { "-" },
                lm.visible,
                true,
                self.hover == Some(UiTarget::LayerVis(li)),
                p,
            );
            self.draw_pill(
                surf,
                layout::layer_lock_rect(li),
                if lm.locked { "L" } else { "U" },
                lm.locked,
                true,
                self.hover == Some(UiTarget::LayerLock(li)),
                p,
            );
            self.draw_pill(
                surf,
                layout::layer_select_rect(li),
                &lm.name,
                self.doc.active_layer == li,
                true,
                self.hover == Some(UiTarget::LayerSelect(li)),
                p,
            );

            for col in 0..vis_cols {
                let fidx = self.doc.timeline_scroll + col;
                let cr = layout::frame_cell_rect(li, col);
                let is_cur_frame = fidx == self.doc.current_frame;
                let is_active_cell = is_cur_frame && li == self.doc.active_layer;
                let hovered = self.hover == Some(UiTarget::FrameCell(li, col));
                let has_pixels = self.doc.frames[fidx].layers[li].non_empty_count() > 0;

                let cell_bg = if is_active_cell {
                    c(p.selection)
                } else if is_cur_frame || hovered {
                    c(p.raised)
                } else {
                    c(p.surface)
                };
                let cell_border = if is_cur_frame {
                    Color::rgb(44, 232, 245)
                } else if hovered {
                    c(p.accent)
                } else {
                    c(p.line)
                };
                surf.fill_rounded_rect(cr, 3, cell_bg);
                surf.draw_rounded_outline(cr, 3, cell_border);

                let dot = Rect::from_xywh(
                    cr.left + (cr.width() - 10) / 2,
                    cr.top + (cr.height() - 10) / 2,
                    10,
                    10,
                );
                if has_pixels {
                    surf.fill_rounded_rect(dot, 5, layer_dot_colors[li]);
                } else {
                    surf.draw_rounded_outline(dot, 5, c(p.muted));
                }
            }
        }
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(STATUS_RECT.left, STATUS_RECT.top, STATUS_RECT.right, STATUS_RECT.top + 1),
            c(p.line),
        );
        let line = format!(
            "Tool: {} ({})  |  {}x{} {}x  |  F{}/{}  |  L:{}  |  ({},{})  |  {}",
            self.doc.tool.name(),
            self.doc.tool.shortcut(),
            self.doc.width,
            self.doc.height,
            self.doc.zoom,
            self.doc.current_frame + 1,
            self.doc.frames.len(),
            self.doc.layers[self.doc.active_layer].name,
            self.doc.cursor_px.0,
            self.doc.cursor_px.1,
            self.doc.status
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            8,
            STATUS_RECT.top + 5,
            &line,
            c(p.text),
            STATUS_RECT,
        );
    }
}

pub fn run_main(_args: &[u8]) -> i32 {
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
        "DotStudio Pro",
    ) else {
        return 2;
    };

    // Heap-boxed state guarantees minimal bare-metal 64 KiB user stack usage
    let mut app = Box::new(App::new());
    app.draw(&mut client, &mut win, true);
    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
    let mut last_win_pos = (win.x, win.y);

    loop {
        let mut redraw = false;
        let mut user_interaction = false;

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
                UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                    if !win.focused {
                        app.win_drag = None;
                        app.doc.drag = None;
                    }
                    redraw = true;
                    user_interaction = true;
                }
                UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                    if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                        app.log_exit(&mut client, win.wid, "alt_f4");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    if app.handle_key(k.vk, k.modifiers, k.input) {
                        redraw = true;
                        user_interaction = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    let was_playing = app.doc.playing;
                    let ts = now_ms();
                    let act_id = act.act_id;
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut log_for_dispatch = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("dotstudio"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log_for_dispatch,
                        ts,
                        Some(&pre_tree),
                        |nid, action| {
                            let app_ref = &mut *app;
                            semantic::handle_semantic_act(
                                &mut app_ref.doc,
                                &mut app_ref.fs,
                                nid,
                                action,
                            )
                        },
                    );
                    let inner_logs =
                        core::mem::replace(&mut app.doc.sem_log, log_for_dispatch);
                    for e in inner_logs.entries() {
                        app.doc.sem_log.record(
                            e.ts_ms,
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
                    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
                    if mutated {
                        if app.doc.playing && !was_playing {
                            app.reset_playback_timer();
                        }
                        redraw = true;
                        user_interaction = true;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN => {
                        let lbtn = (p.buttons & MK_LBUTTON) != 0;
                        let rbtn = (p.buttons & MK_RBUTTON) != 0;
                        if lbtn || rbtn {
                            if lbtn && win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if lbtn && win.is_in_titlebar(p.x, p.y) {
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            let hit = layout::hit_ui(
                                p.x,
                                p.y,
                                semantic::visible_timeline_cols(&app.doc),
                                app.doc.palette.len(),
                            );
                            match hit {
                                Some(UiTarget::Canvas) => {
                                    if let Some((cx, cy)) = layout::screen_to_canvas(
                                        p.x,
                                        p.y,
                                        app.doc.width,
                                        app.doc.height,
                                        app.doc.zoom,
                                        app.doc.tile_preview,
                                    ) {
                                        if app.doc.begin_canvas_press(cx, cy, rbtn && !lbtn) {
                                            app.doc.sem_log.log_human(
                                                now_ms(),
                                                NID_CANVAS,
                                                "draw.begin",
                                                app.doc.tool.name(),
                                                &format!("({cx},{cy})"),
                                            );
                                            redraw = true;
                                            user_interaction = true;
                                        }
                                    }
                                }
                                Some(target) => {
                                    app.handle_ui_click(target, rbtn && !lbtn);
                                    redraw = true;
                                    user_interaction = true;
                                }
                                None => {
                                    app.doc.focus = FocusField::None;
                                    redraw = true;
                                    user_interaction = true;
                                }
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_MOVE => {
                        if let Some((dx, dy)) = app.win_drag {
                            let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                            if (nx, ny) != (win.x, win.y) {
                                let _ = client.move_window(&mut win, nx, ny);
                            }
                        } else if app.doc.drag.is_some() {
                            if let Some((cx, cy)) = layout::screen_to_canvas(
                                p.x,
                                p.y,
                                app.doc.width,
                                app.doc.height,
                                app.doc.zoom,
                                app.doc.tile_preview,
                            ) {
                                app.hover_cell = Some((cx, cy));
                                if app.doc.update_canvas_drag(cx, cy) {
                                    redraw = true;
                                }
                            }
                        } else {
                            let new_cell = layout::screen_to_canvas(
                                p.x,
                                p.y,
                                app.doc.width,
                                app.doc.height,
                                app.doc.zoom,
                                app.doc.tile_preview,
                            );
                            if let Some((cx, cy)) = new_cell {
                                app.doc.cursor_px = (cx, cy);
                            }
                            if new_cell != app.hover_cell {
                                app.hover_cell = new_cell;
                                redraw = true;
                            }
                            let nh = layout::hit_ui(
                                p.x,
                                p.y,
                                semantic::visible_timeline_cols(&app.doc),
                                app.doc.palette.len(),
                            );
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        if app.doc.drag.is_some() && app.doc.finish_canvas_drag() {
                            app.doc.sem_log.log_human(
                                now_ms(),
                                NID_CANVAS,
                                "draw.commit",
                                app.doc.tool.name(),
                                &format!("({},{})", app.doc.cursor_px.0, app.doc.cursor_px.1),
                            );
                            redraw = true;
                            user_interaction = true;
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        if VIEWPORT_RECT.contains_point(p.x, p.y) {
                            if p.wheel > 0 {
                                app.doc.adjust_zoom(1);
                                app.doc.sem_log.log_human(
                                    now_ms(),
                                    NID_CANVAS,
                                    "wheel.zoom",
                                    "canvas",
                                    &format!("{}x", app.doc.zoom),
                                );
                                redraw = true;
                                user_interaction = true;
                            } else if p.wheel < 0 {
                                app.doc.adjust_zoom(-1);
                                app.doc.sem_log.log_human(
                                    now_ms(),
                                    NID_CANVAS,
                                    "wheel.zoom",
                                    "canvas",
                                    &format!("{}x", app.doc.zoom),
                                );
                                redraw = true;
                                user_interaction = true;
                            }
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if app.doc.playing {
            let now = syscall::clock_ns();
            if now >= app.next_frame_ns {
                if app.doc.step_playback() {
                    redraw = true;
                }
                let interval = app.current_interval_ns();
                app.next_frame_ns = now.saturating_add(interval);
            }
        }

        if redraw {
            app.draw(&mut client, &mut win, user_interaction);
            last_win_pos = (win.x, win.y);
        } else if (win.x, win.y) != last_win_pos {
            app.publish_semantic(&mut client, &win);
            last_win_pos = (win.x, win.y);
        }
        let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);

        client.maybe_send_idle_ack(win.pending_commit);
        if client.is_disconnected() {
            return 0;
        }

        let wait_res = if app.doc.playing {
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
