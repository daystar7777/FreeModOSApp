//! TileForge — Native FreeModOS `uitk` dark-glass game-dev studio renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! bare-metal stack safety, zero text overflow via `uitk::fonts::text_width`, crisp
//! 16×16 pixel tilemap viewport with 4-bit NESW shorelines, collision overlay, and entity labels.

use alloc::{boxed::Box, format, string::String};
use app_semantic::{LogActor, SemanticLogger};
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
    POINTER_KIND_WHEEL, VK_BACK, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_UP,
    WS_VISIBLE,
};

use crate::engine::TileDoc;
use crate::layout::{
    self, UiTarget, LEFT_PANEL_RECT, RIGHT_PANEL_RECT, STATUS_RECT, TOOLBAR_RECT, VIEWPORT_RECT,
    WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{
    tile_info, EntityKind, FocusField, Tool, LAYER_COLORS, LAYER_COUNT, LAYER_ENTITIES,
    LAYER_GROUND, LAYER_NAMES, LAYER_WALLS, MAP_PRESETS, TILE_CATALOG, TILE_COUNT, TILE_EMPTY,
    TILE_SIZE, TILE_WATER,
};
use crate::semantic::{
    self, NID_AUTO_COLL, NID_AUTO_MODE, NID_CANVAS, NID_CLEAR_LAYER, NID_COLLISION_OVERLAY,
    NID_ENTITIES_OVERLAY, NID_ENTITY_KIND_BASE, NID_EXPORT_LDTK, NID_EXPORT_MAP_PNG,
    NID_EXPORT_TILESET_PNG, NID_EXPORT_TMX, NID_GRID, NID_IMPORT_TILESET_PNG, NID_IMPORT_TMX,
    NID_LAYER_SEL_BASE, NID_LAYER_VIS_BASE, NID_LOAD, NID_NEW, NID_PATH_INPUT, NID_PRESET_BASE,
    NID_REDO, NID_SAVE, NID_SHOWCASE, NID_TILE_BASE, NID_TOOL_BASE, NID_UNDO, NID_ZOOM_1X,
    NID_ZOOM_2X,
};
use crate::tileset::water_shore_pixel;

#[inline]
fn now_ms() -> u64 {
    syscall::clock_ns() / 1_000_000
}

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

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

/// Measure text with `uitk::fonts::text_width` and truncate cleanly with `..` so it NEVER overflows.
fn fit_text(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 4 {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let dots = "..";
    let dots_w = fonts::text_width(weight, px, dots);
    if dots_w >= max_w {
        return String::new();
    }
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if fonts::text_width(weight, px, &out) + dots_w > max_w {
            out.pop();
            break;
        }
    }
    out.push_str(dots);
    out
}

/// Tail-fit a file path so the end (filename) remains visible inside a narrow input box.
fn fit_path_tail(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 8 || fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let prefix = "..";
    let pref_w = fonts::text_width(weight, px, prefix);
    let chars: alloc::vec::Vec<char> = text.chars().collect();
    let mut start = 0usize;
    while start < chars.len() {
        let slice: String = chars[start..].iter().collect();
        if pref_w + fonts::text_width(weight, px, &slice) <= max_w {
            return format!("{prefix}{slice}");
        }
        start += 1;
    }
    String::from(prefix)
}

pub struct App {
    doc: TileDoc,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    hover_tile: Option<(i32, i32)>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        let mut doc = TileDoc::new();
        let ts = now_ms();
        let detail = format!(
            "map={}x{} ents={}",
            doc.map.width,
            doc.map.height,
            doc.map.entities.len()
        );
        doc.log_lifecycle(ts, LogActor::App, "app.start", &detail);
        Self {
            doc,
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            hover_tile: None,
            win_drag: None,
            semantic_hash: 0,
        }
    }

    fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
        self.doc
            .log_lifecycle(now_ms(), LogActor::Human, "app.exit", reason);
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn handle_ui_click(&mut self, target: UiTarget, _secondary: bool) {
        let ts = now_ms();
        self.doc.set_clock_ms(ts);
        match target {
            UiTarget::NewMap => {
                self.doc.new_blank_map();
                self.doc
                    .sem_log
                    .log_human(ts, NID_NEW, "ui.map_new", "New Blank Map", &self.doc.status);
            }
            UiTarget::SaveProj => {
                if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                    self.doc.status = format!("Save failed: {e}");
                }
                self.doc
                    .sem_log
                    .log_human(ts, NID_SAVE, "ui.save", "Save Project", &self.doc.file_path);
            }
            UiTarget::LoadProj => {
                if let Err(e) = self.doc.load_project_from_fs(&self.fs) {
                    self.doc.status = format!("Load failed: {e}");
                }
                self.doc
                    .sem_log
                    .log_human(ts, NID_LOAD, "ui.load", "Load Project", &self.doc.file_path);
            }
            UiTarget::ExportTmx => {
                if let Err(e) = self.doc.export_tmx_to_fs(&mut self.fs) {
                    self.doc.status = format!("TMX export failed: {e}");
                }
                self.doc
                    .sem_log
                    .log_human(ts, NID_EXPORT_TMX, "ui.export", "TMX", &self.doc.last_export);
            }
            UiTarget::ImportTmx => {
                if let Err(e) = self.doc.import_tmx_from_fs(&self.fs) {
                    self.doc.status = format!("TMX import failed: {e}");
                }
                self.doc
                    .sem_log
                    .log_human(ts, NID_IMPORT_TMX, "ui.import", "TMX", &self.doc.last_export);
            }
            UiTarget::ExportLdtk => {
                if let Err(e) = self.doc.export_ldtk_to_fs(&mut self.fs) {
                    self.doc.status = format!("LDtk export failed: {e}");
                }
                self.doc
                    .sem_log
                    .log_human(ts, NID_EXPORT_LDTK, "ui.export", "LDtk", &self.doc.last_export);
            }
            UiTarget::ExportMapPng => {
                if let Err(e) = self.doc.export_map_png_to_fs(&mut self.fs) {
                    self.doc.status = format!("Map PNG failed: {e}");
                }
                self.doc.sem_log.log_human(
                    ts,
                    NID_EXPORT_MAP_PNG,
                    "ui.export",
                    "Map PNG",
                    &self.doc.last_export,
                );
            }
            UiTarget::ExportTilesetPng => {
                if let Err(e) = self.doc.export_tileset_png_to_fs(&mut self.fs) {
                    self.doc.status = format!("Tileset PNG failed: {e}");
                }
                self.doc.sem_log.log_human(
                    ts,
                    NID_EXPORT_TILESET_PNG,
                    "ui.export",
                    "Tileset PNG",
                    &self.doc.last_export,
                );
            }
            UiTarget::ImportTilesetPng => {
                if let Err(e) = self.doc.import_tileset_png_from_fs(&self.fs) {
                    self.doc.status = format!("Tileset import failed: {e}");
                }
                self.doc.sem_log.log_human(
                    ts,
                    NID_IMPORT_TILESET_PNG,
                    "ui.import",
                    "Tileset PNG",
                    &self.doc.last_export,
                );
            }
            UiTarget::Undo => {
                self.doc.undo();
                self.doc
                    .sem_log
                    .log_human(ts, NID_UNDO, "ui.undo", "Tilemap Canvas", &self.doc.status);
            }
            UiTarget::Redo => {
                self.doc.redo();
                self.doc
                    .sem_log
                    .log_human(ts, NID_REDO, "ui.redo", "Tilemap Canvas", &self.doc.status);
            }
            UiTarget::ToggleGrid => {
                self.doc.toggle_grid();
                self.doc.sem_log.log_human(
                    ts,
                    NID_GRID,
                    "ui.toggle",
                    "Grid Overlay",
                    if self.doc.grid_visible { "on" } else { "off" },
                );
            }
            UiTarget::ToggleCollision => {
                self.doc.toggle_collision_overlay();
                self.doc.sem_log.log_human(
                    ts,
                    NID_COLLISION_OVERLAY,
                    "ui.toggle",
                    "Collision Overlay",
                    if self.doc.collision_overlay { "on" } else { "off" },
                );
            }
            UiTarget::ToggleEntities => {
                self.doc.toggle_entities_overlay();
                self.doc.sem_log.log_human(
                    ts,
                    NID_ENTITIES_OVERLAY,
                    "ui.toggle",
                    "Entities Overlay",
                    if self.doc.layer_visible[LAYER_ENTITIES] { "on" } else { "off" },
                );
            }
            UiTarget::Zoom1x => {
                self.doc.set_zoom(1);
                self.doc
                    .sem_log
                    .log_human(ts, NID_ZOOM_1X, "ui.zoom", "Viewport", "1x");
            }
            UiTarget::Zoom2x => {
                self.doc.set_zoom(2);
                self.doc
                    .sem_log
                    .log_human(ts, NID_ZOOM_2X, "ui.zoom", "Viewport", "2x");
            }
            UiTarget::ReloadShowcase => {
                self.doc.reload_showcase();
                self.doc.sem_log.log_human(
                    ts,
                    NID_SHOWCASE,
                    "ui.showcase",
                    "Dungeon-Village",
                    "reloaded",
                );
            }
            UiTarget::Tool(i) => {
                let t = Tool::from_index(i);
                self.doc.set_tool(t);
                self.doc
                    .sem_log
                    .log_human(ts, NID_TOOL_BASE + i as u32, "ui.tool", t.name(), "select");
            }
            UiTarget::AutoModeToggle => {
                self.doc.toggle_auto_mode();
                self.doc.sem_log.log_human(
                    ts,
                    NID_AUTO_MODE,
                    "ui.auto_mode",
                    "Auto-Tile",
                    self.doc.auto_mode.label(),
                );
            }
            UiTarget::Tile(tid) => {
                self.doc.select_tile(tid);
                let name = tile_info(tid).map(|i| i.name).unwrap_or("Tile");
                self.doc.sem_log.log_human(
                    ts,
                    NID_TILE_BASE + (tid.saturating_sub(1)) as u32,
                    "ui.tile",
                    name,
                    &format!("#{tid:02}"),
                );
            }
            UiTarget::LayerVis(li) => {
                self.doc.toggle_layer_visibility(li);
                self.doc.sem_log.log_human(
                    ts,
                    NID_LAYER_VIS_BASE + li as u32,
                    "ui.layer_vis",
                    LAYER_NAMES[li],
                    if self.doc.layer_visible[li] { "on" } else { "off" },
                );
            }
            UiTarget::LayerSelect(li) => {
                self.doc.select_layer(li);
                self.doc.sem_log.log_human(
                    ts,
                    NID_LAYER_SEL_BASE + li as u32,
                    "ui.layer",
                    LAYER_NAMES[li],
                    "active",
                );
            }
            UiTarget::EntityKindBtn(ei) => {
                let k = EntityKind::from_index(ei);
                self.doc.select_entity_kind(k);
                self.doc.sem_log.log_human(
                    ts,
                    NID_ENTITY_KIND_BASE + ei as u32,
                    "ui.entity_kind",
                    k.type_name(),
                    "select",
                );
            }
            UiTarget::MapPreset(pi) => {
                if let Some(&(w, h)) = MAP_PRESETS.get(pi) {
                    self.doc.resize_map(w, h);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_PRESET_BASE + pi as u32,
                        "ui.map_resize",
                        "Map Size",
                        &format!("{w}x{h}"),
                    );
                }
            }
            UiTarget::ClearLayer => {
                self.doc.clear_active_layer();
                self.doc.sem_log.log_human(
                    ts,
                    NID_CLEAR_LAYER,
                    "ui.layer_clear",
                    LAYER_NAMES[self.doc.active_layer],
                    "cleared",
                );
            }
            UiTarget::AutoCollision => {
                self.doc.sync_auto_collision();
                self.doc.sem_log.log_human(
                    ts,
                    NID_AUTO_COLL,
                    "ui.auto_coll",
                    "Collision",
                    &format!("{} solid", self.doc.map.solid_count()),
                );
            }
            UiTarget::PathInput => {
                self.doc.focus = FocusField::FilePath;
                self.doc.status = String::from("Editing project path (Enter to confirm)");
                self.doc
                    .sem_log
                    .log_human(ts, NID_PATH_INPUT, "ui.focus", "Project Path", "editing");
            }
            UiTarget::Canvas => {}
        }
    }

    fn key_ascii(vk: u16, modifiers: u32, input: u32) -> Option<u8> {
        if (0x20..=0x7E).contains(&input) {
            Some(input as u8)
        } else {
            vk_to_ascii(vk, modifiers)
        }
    }

    fn handle_key(&mut self, vk: u16, modifiers: u32, input: u32) -> bool {
        let ts = now_ms();
        self.doc.set_clock_ms(ts);
        let ctrl = (modifiers & MOD_CTRL) != 0;

        if self.doc.focus == FocusField::FilePath {
            match vk {
                VK_ESCAPE | VK_RETURN => {
                    self.doc.focus = FocusField::None;
                    self.doc.status = format!("Path set: {}", self.doc.file_path);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_PATH_INPUT,
                        "ui.path_commit",
                        "Project Path",
                        &self.doc.file_path,
                    );
                    return true;
                }
                VK_BACK => {
                    self.doc.file_path.pop();
                    return true;
                }
                _ => {
                    if !ctrl {
                        if let Some(ch) = Self::key_ascii(vk, modifiers, input) {
                            if (0x20..=0x7E).contains(&ch) && self.doc.file_path.len() < 92 {
                                self.doc.file_path.push(ch as char);
                                return true;
                            }
                        }
                    }
                    return false;
                }
            }
        }

        if ctrl {
            if let Some(ch) = Self::key_ascii(vk, modifiers, input) {
                match ch.to_ascii_lowercase() {
                    b'z' => {
                        self.doc.undo();
                        self.doc
                            .sem_log
                            .log_human(ts, NID_UNDO, "ui.key_undo", "Canvas", &self.doc.status);
                        return true;
                    }
                    b'y' => {
                        self.doc.redo();
                        self.doc
                            .sem_log
                            .log_human(ts, NID_REDO, "ui.key_redo", "Canvas", &self.doc.status);
                        return true;
                    }
                    b's' => {
                        if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        }
                        self.doc.sem_log.log_human(
                            ts,
                            NID_SAVE,
                            "ui.key_save",
                            "Save Project",
                            &self.doc.file_path,
                        );
                        return true;
                    }
                    b'o' => {
                        if let Err(e) = self.doc.load_project_from_fs(&self.fs) {
                            self.doc.status = format!("Load failed: {e}");
                        }
                        self.doc.sem_log.log_human(
                            ts,
                            NID_LOAD,
                            "ui.key_load",
                            "Load Project",
                            &self.doc.file_path,
                        );
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        match vk {
            VK_LEFT => {
                self.doc.pan_by(-2, 0);
                self.doc.sem_log.log_human(ts, NID_CANVAS, "ui.pan", "Viewport", "left");
                return true;
            }
            VK_RIGHT => {
                self.doc.pan_by(2, 0);
                self.doc.sem_log.log_human(ts, NID_CANVAS, "ui.pan", "Viewport", "right");
                return true;
            }
            VK_UP => {
                self.doc.pan_by(0, -2);
                self.doc.sem_log.log_human(ts, NID_CANVAS, "ui.pan", "Viewport", "up");
                return true;
            }
            VK_DOWN => {
                self.doc.pan_by(0, 2);
                self.doc.sem_log.log_human(ts, NID_CANVAS, "ui.pan", "Viewport", "down");
                return true;
            }
            VK_ESCAPE => {
                self.doc.drag = None;
                return true;
            }
            _ => {}
        }

        if let Some(ch) = Self::key_ascii(vk, modifiers, input) {
            match ch {
                b'b' | b'B' => {
                    self.doc.set_tool(Tool::Brush);
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE, "ui.key_tool", "Brush", "B");
                    return true;
                }
                b'a' | b'A' => {
                    self.doc.set_tool(Tool::AutoTile);
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 1, "ui.key_tool", "Auto-Tile", "A");
                    return true;
                }
                b'r' | b'R' => {
                    self.doc.set_tool(Tool::RectFill);
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 2, "ui.key_tool", "Rect Fill", "R");
                    return true;
                }
                b'g' | b'G' => {
                    self.doc.set_tool(Tool::FloodFill);
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 3, "ui.key_tool", "Flood Fill", "G");
                    return true;
                }
                b'e' | b'E' => {
                    self.doc.set_tool(Tool::Eraser);
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 4, "ui.key_tool", "Eraser", "E");
                    return true;
                }
                b'i' | b'I' => {
                    self.doc.set_tool(Tool::Eyedropper);
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 5, "ui.key_tool", "Eyedropper", "I");
                    return true;
                }
                b't' | b'T' => {
                    self.doc.set_tool(Tool::EntityStamp);
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 6, "ui.key_tool", "Entity Stamp", "T");
                    return true;
                }
                b'#' => {
                    self.doc.toggle_grid();
                    self.doc.sem_log.log_human(
                        ts,
                        NID_GRID,
                        "ui.key_toggle",
                        "Grid",
                        if self.doc.grid_visible { "on" } else { "off" },
                    );
                    return true;
                }
                b'c' | b'C' => {
                    self.doc.toggle_collision_overlay();
                    self.doc.sem_log.log_human(
                        ts,
                        NID_COLLISION_OVERLAY,
                        "ui.key_toggle",
                        "Collision",
                        if self.doc.collision_overlay { "on" } else { "off" },
                    );
                    return true;
                }
                b'1' | b'-' => {
                    self.doc.set_zoom(1);
                    self.doc.sem_log.log_human(ts, NID_ZOOM_1X, "ui.key_zoom", "Viewport", "1x");
                    return true;
                }
                b'2' | b'+' | b'=' => {
                    self.doc.set_zoom(2);
                    self.doc.sem_log.log_human(ts, NID_ZOOM_2X, "ui.key_zoom", "Viewport", "2x");
                    return true;
                }
                b'[' => {
                    let prev = if self.doc.selected_tile > 1 {
                        self.doc.selected_tile - 1
                    } else {
                        TILE_COUNT as u8
                    };
                    self.doc.select_tile(prev);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_TILE_SLIDER,
                        "ui.key_tile",
                        "Tile",
                        &format!("#{prev:02}"),
                    );
                    return true;
                }
                b']' => {
                    let next = if (self.doc.selected_tile as usize) < TILE_COUNT {
                        self.doc.selected_tile + 1
                    } else {
                        1
                    };
                    self.doc.select_tile(next);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_TILE_SLIDER,
                        "ui.key_tile",
                        "Tile",
                        &format!("#{next:02}"),
                    );
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y) {
            Some(UiTarget::PathInput) => CURSOR_IBEAM,
            Some(UiTarget::Canvas) => CURSOR_CROSS,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Rendering (Pure Integer, Zero Text Overflow)
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = if self.doc.dirty {
            "TileForge - 2D Tilemap & Game Level Editor *"
        } else {
            "TileForge - 2D Tilemap & Game Level Editor"
        };
        widgets::draw_window_frame_themed(&mut surf, &self.font, title, win.active, true, appearance);

        self.draw_toolbar(&mut surf, p);
        self.draw_left_panel(&mut surf, p);
        self.draw_viewport(&mut surf, p);
        self.draw_right_panel(&mut surf, p);
        self.draw_status_bar(&mut surf, p);

        drop(surf);
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_fit(
        &self,
        surf: &mut SurfaceMut<'_>,
        weight: Weight,
        px: u16,
        x: i32,
        y: i32,
        max_w: i32,
        text: &str,
        color: Color,
        clip: Rect,
    ) {
        let fitted = fit_text(weight, px, text, max_w);
        if !fitted.is_empty() {
            fonts::draw_text(surf, &self.font, weight, px, x, y, &fitted, color, clip);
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
        let fitted = fit_text(Weight::Regular, 12, label, rect.width() - 6);
        let tw = fonts::text_width(Weight::Regular, 12, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(3);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, tx, ty, &fitted, ink, rect);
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
        let fitted = fit_text(Weight::Bold, 12, label, rect.width() - 6);
        let tw = fonts::text_width(Weight::Bold, 12, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(3);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            tx,
            ty,
            &fitted,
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

        self.draw_pill(surf, layout::new_btn_rect(), "New", false, true, self.hover == Some(UiTarget::NewMap), p);
        self.draw_pill(surf, layout::save_btn_rect(), "Save", false, true, self.hover == Some(UiTarget::SaveProj), p);
        self.draw_pill(surf, layout::load_btn_rect(), "Load", false, true, self.hover == Some(UiTarget::LoadProj), p);

        surf.fill_rect(Rect::from_xywh(143, 39, 1, 22), c(p.line));
        self.draw_accent_pill(surf, layout::export_tmx_rect(), "TMX", Color::rgb(79, 70, 229), self.hover == Some(UiTarget::ExportTmx), p);
        self.draw_pill(surf, layout::import_tmx_rect(), "InTMX", false, true, self.hover == Some(UiTarget::ImportTmx), p);
        self.draw_accent_pill(surf, layout::export_ldtk_rect(), "LDtk", Color::rgb(13, 148, 136), self.hover == Some(UiTarget::ExportLdtk), p);
        self.draw_accent_pill(surf, layout::export_png_rect(), "PNG", Color::rgb(5, 150, 105), self.hover == Some(UiTarget::ExportMapPng), p);
        self.draw_pill(surf, layout::export_tiles_rect(), "Tiles", false, true, self.hover == Some(UiTarget::ExportTilesetPng), p);
        self.draw_pill(surf, layout::import_tiles_rect(), "ImpTS", false, true, self.hover == Some(UiTarget::ImportTilesetPng), p);

        surf.fill_rect(Rect::from_xywh(461, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::undo_rect(), "Undo", false, self.doc.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::redo_rect(), "Redo", false, self.doc.can_redo(), self.hover == Some(UiTarget::Redo), p);

        surf.fill_rect(Rect::from_xywh(563, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::grid_rect(), "Grid", self.doc.grid_visible, true, self.hover == Some(UiTarget::ToggleGrid), p);
        self.draw_pill(surf, layout::coll_rect(), "Coll", self.doc.collision_overlay, true, self.hover == Some(UiTarget::ToggleCollision), p);
        self.draw_pill(surf, layout::ents_rect(), "Ents", self.doc.layer_visible[LAYER_ENTITIES], true, self.hover == Some(UiTarget::ToggleEntities), p);

        surf.fill_rect(Rect::from_xywh(712, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::zoom_1x_rect(), "1x", self.doc.zoom == 1, true, self.hover == Some(UiTarget::Zoom1x), p);
        self.draw_pill(surf, layout::zoom_2x_rect(), "2x", self.doc.zoom == 2, true, self.hover == Some(UiTarget::Zoom2x), p);

        surf.fill_rect(Rect::from_xywh(790, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::showcase_rect(), "Showcase", false, true, self.hover == Some(UiTarget::ReloadShowcase), p);
    }

    fn blit_tile_scaled(
        &self,
        surf: &mut SurfaceMut<'_>,
        tile_id: u8,
        dx: i32,
        dy: i32,
        scale: i32,
        checker_bg: bool,
        clip: Rect,
    ) {
        let Some(pixels) = self.doc.tileset.get_tile(tile_id) else {
            return;
        };
        let chk_a = Color::rgb(34, 41, 56);
        let chk_b = Color::rgb(26, 32, 44);
        for py in 0..TILE_SIZE as i32 {
            let sy0 = dy + py * scale;
            if sy0 + scale <= clip.top || sy0 >= clip.bottom {
                continue;
            }
            for px in 0..TILE_SIZE as i32 {
                let sx0 = dx + px * scale;
                if sx0 + scale <= clip.left || sx0 >= clip.right {
                    continue;
                }
                let argb = pixels[(py as usize) * 16 + (px as usize)];
                let bg = if ((px / 4) + (py / 4)) % 2 == 0 { chk_a } else { chk_b };
                let out = if checker_bg {
                    blend_over_opaque(bg, argb)
                } else {
                    let (r, g, b, a) = RgbaImage::unpack(argb);
                    if a == 0 {
                        continue;
                    }
                    Color::rgb(r, g, b)
                };
                for oy in 0..scale {
                    let yy = sy0 + oy;
                    if yy < clip.top || yy >= clip.bottom {
                        continue;
                    }
                    for ox in 0..scale {
                        let xx = sx0 + ox;
                        if xx >= clip.left && xx < clip.right {
                            surf.put_rgb(xx, yy, out);
                        }
                    }
                }
            }
        }
    }

    fn draw_left_panel(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(LEFT_PANEL_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(LEFT_PANEL_RECT.right - 1, LEFT_PANEL_RECT.top, LEFT_PANEL_RECT.right, LEFT_PANEL_RECT.bottom),
            c(p.line),
        );

        self.draw_text_fit(surf, Weight::Bold, 11, 10, 72, 156, "MAP TOOLS", c(p.muted), LEFT_PANEL_RECT);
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

        // Section divider & Tileset header
        surf.fill_rect(Rect::from_xywh(8, 200, 160, 1), c(p.line));
        self.draw_text_fit(surf, Weight::Bold, 11, 10, 203, 156, "TILESET (24 x 16px)", c(p.muted), LEFT_PANEL_RECT);

        // Selected Tile preview card
        let card = layout::selected_tile_card_rect();
        surf.fill_rounded_rect(card, 4, c(p.inset));
        surf.draw_rounded_outline(card, 4, c(p.line));
        self.blit_tile_scaled(surf, self.doc.selected_tile, card.left + 5, card.top + 5, 2, true, card);
        surf.draw_rect_outline(Rect::from_xywh(card.left + 4, card.top + 4, 34, 34), c(p.accent), 1);

        if let Some(info) = tile_info(self.doc.selected_tile) {
            let line1 = format!("#{:02} {}", info.id, info.name);
            let line2 = format!(
                "{} | {}",
                info.category,
                if info.default_solid { "Solid" } else { "Walk" }
            );
            self.draw_text_fit(surf, Weight::Bold, 12, card.left + 44, card.top + 6, 110, &line1, c(p.text), card);
            self.draw_text_fit(surf, Weight::Regular, 11, card.left + 44, card.top + 23, 110, &line2, c(p.muted), card);
        }

        // 24-Tile visual palette grid (4 cols x 6 rows, 2x crisp pixel art preview!)
        for i in 0..TILE_COUNT {
            let tid = (i + 1) as u8;
            let r = layout::tile_slot_rect(i);
            let selected = self.doc.selected_tile == tid;
            let hovered = self.hover == Some(UiTarget::Tile(tid));
            let bg = if selected {
                Color::rgb(14, 116, 144)
            } else if hovered {
                c(p.raised)
            } else {
                c(p.inset)
            };
            surf.fill_rounded_rect(r, 4, bg);
            self.blit_tile_scaled(surf, tid, r.left + 2, r.top + 2, 2, true, r);
            let border = if selected {
                Color::rgb(56, 189, 248)
            } else if hovered {
                c(p.accent)
            } else {
                c(p.line)
            };
            surf.draw_rounded_outline(r, 4, border);
            if selected {
                surf.draw_rect_outline(
                    Rect::from_xywh(r.left + 1, r.top + 1, r.width() - 2, r.height() - 2),
                    Color::rgb(186, 230, 253),
                    1,
                );
            }
        }

        // Auto-Tile mode pill & short hint
        self.draw_pill(
            surf,
            layout::auto_mode_rect(),
            self.doc.auto_mode.label(),
            self.doc.tool == Tool::AutoTile,
            true,
            self.hover == Some(UiTarget::AutoModeToggle),
            p,
        );
        self.draw_text_fit(
            surf,
            Weight::Regular,
            11,
            10,
            534,
            158,
            "LMB Paint | RMB Erase",
            c(p.muted),
            LEFT_PANEL_RECT,
        );
    }

    fn draw_viewport(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let canvas_bg = Color::rgb(14, 18, 27);
        surf.fill_rect(VIEWPORT_RECT, canvas_bg);

        let g = layout::map_geometry(
            self.doc.map.width,
            self.doc.map.height,
            self.doc.zoom,
            self.doc.pan_x,
            self.doc.pan_y,
        );

        // Subtle outer border frame around map area
        let frame = Rect::from_xywh(
            g.draw_rect.left - 2,
            g.draw_rect.top - 2,
            g.draw_rect.width() + 4,
            g.draw_rect.height() + 4,
        );
        surf.draw_rect_outline(frame, Color::rgb(51, 65, 85), 2);

        // Top & left integer ruler coordinate labels when margin permits
        if g.draw_rect.top - VIEWPORT_RECT.top >= 18 {
            let step = if self.doc.zoom == 2 { 2 } else { 4 };
            let mut tx = 0u32;
            while tx < self.doc.map.width {
                let x = g.draw_rect.left + (tx as i32) * g.tile_px + 2;
                if x >= VIEWPORT_RECT.left + 4 && x < VIEWPORT_RECT.right - 16 {
                    let s = format!("{tx}");
                    self.draw_text_fit(
                        surf,
                        Weight::Regular,
                        10,
                        x,
                        g.draw_rect.top - 15,
                        20,
                        &s,
                        c(p.muted),
                        VIEWPORT_RECT,
                    );
                }
                tx += step;
            }
        }
        if g.draw_rect.left - VIEWPORT_RECT.left >= 22 {
            let step = if self.doc.zoom == 2 { 2 } else { 4 };
            let mut ty = 0u32;
            while ty < self.doc.map.height {
                let y = g.draw_rect.top + (ty as i32) * g.tile_px + 2;
                if y >= VIEWPORT_RECT.top + 4 && y < VIEWPORT_RECT.bottom - 14 {
                    let s = format!("{ty}");
                    self.draw_text_fit(
                        surf,
                        Weight::Regular,
                        10,
                        g.draw_rect.left - 20,
                        y,
                        18,
                        &s,
                        c(p.muted),
                        VIEWPORT_RECT,
                    );
                }
                ty += step;
            }
        }

        // Render visible tiles inside VIEWPORT_RECT
        let scale = self.doc.zoom.clamp(1, 2);
        let tile_bg_a = Color::rgb(22, 28, 40);
        let tile_bg_b = Color::rgb(18, 23, 33);

        for ty in 0..self.doc.map.height {
            let dy = g.draw_rect.top + (ty as i32) * g.tile_px;
            if dy + g.tile_px <= VIEWPORT_RECT.top || dy >= VIEWPORT_RECT.bottom {
                continue;
            }
            for tx in 0..self.doc.map.width {
                let dx = g.draw_rect.left + (tx as i32) * g.tile_px;
                if dx + g.tile_px <= VIEWPORT_RECT.left || dx >= VIEWPORT_RECT.right {
                    continue;
                }

                let g_id = if self.doc.layer_visible[LAYER_GROUND] {
                    self.doc.map.get_ground(tx, ty)
                } else {
                    TILE_EMPTY
                };
                let w_id = if self.doc.layer_visible[LAYER_WALLS] {
                    self.doc.map.get_wall(tx, ty)
                } else {
                    TILE_EMPTY
                };
                let solid = self.doc.collision_overlay && self.doc.map.get_collision(tx, ty);
                let water_mask = if g_id == TILE_WATER {
                    Some(self.doc.map.water_nesw_mask(tx, ty))
                } else {
                    None
                };

                let base_bg = if (tx + ty) % 2 == 0 { tile_bg_a } else { tile_bg_b };

                for py in 0..TILE_SIZE {
                    let sy0 = dy + (py as i32) * scale;
                    if sy0 + scale <= VIEWPORT_RECT.top || sy0 >= VIEWPORT_RECT.bottom {
                        continue;
                    }
                    for px in 0..TILE_SIZE {
                        let sx0 = dx + (px as i32) * scale;
                        if sx0 + scale <= VIEWPORT_RECT.left || sx0 >= VIEWPORT_RECT.right {
                            continue;
                        }
                        let mut col = base_bg;
                        if g_id != TILE_EMPTY {
                            col = blend_over_opaque(col, self.doc.tileset.pixel(g_id, px, py));
                        }
                        if let Some(wm) = water_mask {
                            if let Some(shore) = water_shore_pixel(wm, px, py) {
                                col = blend_over_opaque(col, shore);
                            }
                        }
                        if w_id != TILE_EMPTY {
                            col = blend_over_opaque(col, self.doc.tileset.pixel(w_id, px, py));
                        }
                        if solid {
                            let overlay = if px == 0 || py == 0 || px == 15 || py == 15 {
                                RgbaImage::pack(248, 113, 113, 185)
                            } else if ((px + py) & 3) == 0 {
                                RgbaImage::pack(239, 68, 68, 108)
                            } else {
                                RgbaImage::pack(220, 38, 38, 56)
                            };
                            col = blend_over_opaque(col, overlay);
                        }

                        for oy in 0..scale {
                            let yy = sy0 + oy;
                            if yy < VIEWPORT_RECT.top || yy >= VIEWPORT_RECT.bottom {
                                continue;
                            }
                            for ox in 0..scale {
                                let xx = sx0 + ox;
                                if xx >= VIEWPORT_RECT.left && xx < VIEWPORT_RECT.right {
                                    surf.put_rgb(xx, yy, col);
                                }
                            }
                        }
                    }
                }
            }
        }

        // Grid overlay (#)
        if self.doc.grid_visible {
            let grid_c = Color::rgb(30, 41, 59);
            let x0 = g.draw_rect.left.max(VIEWPORT_RECT.left);
            let x1 = g.draw_rect.right.min(VIEWPORT_RECT.right);
            let y0 = g.draw_rect.top.max(VIEWPORT_RECT.top);
            let y1 = g.draw_rect.bottom.min(VIEWPORT_RECT.bottom);
            for tx in 1..self.doc.map.width {
                let gx = g.draw_rect.left + (tx as i32) * g.tile_px;
                if gx >= x0 && gx < x1 {
                    surf.fill_rect(Rect::new(gx, y0, gx + 1, y1), grid_c);
                }
            }
            for ty in 1..self.doc.map.height {
                let gy = g.draw_rect.top + (ty as i32) * g.tile_px;
                if gy >= y0 && gy < y1 {
                    surf.fill_rect(Rect::new(x0, gy, x1, gy + 1), grid_c);
                }
            }
        }

        // Entities layer (colored markers + crisp floating label badges)
        if self.doc.layer_visible[LAYER_ENTITIES] {
            for ent in &self.doc.map.entities {
                let dx = g.draw_rect.left + (ent.x as i32) * g.tile_px;
                let dy = g.draw_rect.top + (ent.y as i32) * g.tile_px;
                let cell = Rect::from_xywh(dx, dy, g.tile_px, g.tile_px);
                if cell.right <= VIEWPORT_RECT.left
                    || cell.left >= VIEWPORT_RECT.right
                    || cell.bottom <= VIEWPORT_RECT.top
                    || cell.top >= VIEWPORT_RECT.bottom
                {
                    continue;
                }
                let ec = c(ent.kind.color_rgb());
                let pad = if self.doc.zoom == 2 { 4 } else { 2 };
                let marker = Rect::from_xywh(
                    dx + pad,
                    dy + pad,
                    g.tile_px - pad * 2,
                    g.tile_px - pad * 2,
                );
                surf.fill_rounded_rect(marker, 4, ec);
                surf.draw_rounded_outline(marker, 4, Color::rgb(255, 255, 255));
                let glyph = ent.kind.badge_char();
                let gw = fonts::text_width(Weight::Bold, 11, glyph);
                let gx = marker.left + (marker.width() - gw) / 2;
                let gy = marker.top + (marker.height() - 12) / 2;
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Bold,
                    11,
                    gx,
                    gy,
                    glyph,
                    Color::rgb(15, 23, 42),
                    VIEWPORT_RECT,
                );

                // Floating sleek dark-glass label pill above entity
                let tag = fit_text(Weight::Bold, 10, &ent.name, 76);
                let tw = fonts::text_width(Weight::Bold, 10, &tag);
                let pill_w = tw + 8;
                let pill_h = 14;
                let pill_x = (dx + (g.tile_px - pill_w) / 2)
                    .max(VIEWPORT_RECT.left + 2)
                    .min(VIEWPORT_RECT.right - pill_w - 2);
                let pill_y = if dy - pill_h - 2 >= VIEWPORT_RECT.top + 2 {
                    dy - pill_h - 2
                } else {
                    (dy + g.tile_px + 2).min(VIEWPORT_RECT.bottom - pill_h - 2)
                };
                let pill = Rect::from_xywh(pill_x, pill_y, pill_w, pill_h);
                surf.fill_rounded_rect(pill, 3, Color::rgb(15, 23, 42));
                surf.draw_rounded_outline(pill, 3, ec);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Bold,
                    10,
                    pill.left + 4,
                    pill.top + 1,
                    &tag,
                    Color::rgb(248, 250, 252),
                    VIEWPORT_RECT,
                );
            }
        }

        // Live Rect Fill preview outline while dragging
        if let Some(d) = &self.doc.drag {
            if d.tool == Tool::RectFill {
                let min_x = d.start.0.min(d.last.0);
                let max_x = d.start.0.max(d.last.0);
                let min_y = d.start.1.min(d.last.1);
                let max_y = d.start.1.max(d.last.1);
                let rr = Rect::from_xywh(
                    g.draw_rect.left + min_x * g.tile_px,
                    g.draw_rect.top + min_y * g.tile_px,
                    (max_x - min_x + 1) * g.tile_px,
                    (max_y - min_y + 1) * g.tile_px,
                );
                surf.draw_rect_outline(rr, Color::rgb(56, 189, 248), 2);
            }
        }

        // Hover tile cursor highlight
        if let Some((hx, hy)) = self.hover_tile {
            let hr = Rect::from_xywh(
                g.draw_rect.left + hx * g.tile_px,
                g.draw_rect.top + hy * g.tile_px,
                g.tile_px,
                g.tile_px,
            );
            if hr.left >= VIEWPORT_RECT.left
                && hr.top >= VIEWPORT_RECT.top
                && hr.right <= VIEWPORT_RECT.right
                && hr.bottom <= VIEWPORT_RECT.bottom
            {
                surf.draw_rect_outline(hr, Color::rgb(250, 204, 21), 1);
            }
        }

        // Subtle viewport caption badge at top-left
        let badge = format!(
            "{}x{} | {}x | {}",
            self.doc.map.width,
            self.doc.map.height,
            self.doc.zoom,
            LAYER_NAMES[self.doc.active_layer]
        );
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            VIEWPORT_RECT.left + 8,
            VIEWPORT_RECT.top + 5,
            240,
            &badge,
            c(p.muted),
            VIEWPORT_RECT,
        );
    }

    fn draw_right_panel(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(RIGHT_PANEL_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(RIGHT_PANEL_RECT.left, RIGHT_PANEL_RECT.top, RIGHT_PANEL_RECT.left + 1, RIGHT_PANEL_RECT.bottom),
            c(p.line),
        );

        // 1. 4 Dedicated Map Layers
        self.draw_text_fit(surf, Weight::Bold, 11, 706, 72, 166, "MAP LAYERS (4)", c(p.muted), RIGHT_PANEL_RECT);
        for li in 0..LAYER_COUNT {
            let vis = self.doc.layer_visible[li];
            self.draw_pill(
                surf,
                layout::layer_vis_rect(li),
                if vis { "V" } else { "-" },
                vis,
                true,
                self.hover == Some(UiTarget::LayerVis(li)),
                p,
            );

            let sr = layout::layer_select_rect(li);
            let active = self.doc.active_layer == li;
            let hovered = self.hover == Some(UiTarget::LayerSelect(li));
            let bg = if active {
                c(p.selection)
            } else if hovered {
                c(p.raised)
            } else {
                c(p.surface)
            };
            let border = if active || hovered { c(p.accent) } else { c(p.line) };
            let ink = if active { c(p.on_selection) } else { c(p.text) };
            surf.fill_rounded_rect(sr, 4, bg);
            surf.draw_rounded_outline(sr, 4, border);
            // Colored layer indicator dot
            let dot = Rect::from_xywh(sr.left + 6, sr.top + 7, 10, 10);
            surf.fill_rounded_rect(dot, 5, c(LAYER_COLORS[li]));
            let count_tag = match li {
                LAYER_GROUND => format!("{}", self.doc.map.ground.iter().filter(|&&v| v != 0).count()),
                LAYER_WALLS => format!("{}", self.doc.map.non_empty_wall_count()),
                2 => format!("{}", self.doc.map.solid_count()),
                LAYER_ENTITIES => format!("{}", self.doc.map.entities.len()),
                _ => String::new(),
            };
            let cw = fonts::text_width(Weight::Regular, 11, &count_tag);
            self.draw_text_fit(
                surf,
                Weight::Regular,
                12,
                sr.left + 21,
                sr.top + (sr.height() - FONT_H) / 2,
                sr.width() - cw - 30,
                LAYER_NAMES[li],
                ink,
                sr,
            );
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                11,
                sr.right - cw - 6,
                sr.top + 5,
                &count_tag,
                if active { c(p.on_selection) } else { c(p.muted) },
                sr,
            );
        }

        // 2. Entity Stamp selector (6 kinds)
        surf.fill_rect(Rect::from_xywh(704, 204, 168, 1), c(p.line));
        self.draw_text_fit(surf, Weight::Bold, 11, 706, 208, 166, "ENTITY STAMP (T)", c(p.muted), RIGHT_PANEL_RECT);
        for (i, kind) in EntityKind::ALL.iter().copied().enumerate() {
            let r = layout::entity_kind_rect(i);
            let active = self.doc.selected_entity == kind && self.doc.tool == Tool::EntityStamp;
            let hovered = self.hover == Some(UiTarget::EntityKindBtn(i));
            let bg = if active {
                c(p.selection)
            } else if hovered {
                c(p.raised)
            } else {
                c(p.surface)
            };
            let border = if active || hovered { c(kind.color_rgb()) } else { c(p.line) };
            let ink = if active { c(p.on_selection) } else { c(p.text) };
            surf.fill_rounded_rect(r, 4, bg);
            surf.draw_rounded_outline(r, 4, border);
            surf.fill_rounded_rect(Rect::from_xywh(r.left + 5, r.top + 6, 9, 9), 4, c(kind.color_rgb()));
            self.draw_text_fit(
                surf,
                Weight::Regular,
                11,
                r.left + 18,
                r.top + 4,
                r.width() - 22,
                kind.short_btn(),
                ink,
                r,
            );
        }
        let ent_summary = format!("Placed: {} entities", self.doc.map.entities.len());
        self.draw_text_fit(surf, Weight::Regular, 11, 706, 305, 166, &ent_summary, c(p.muted), RIGHT_PANEL_RECT);

        // 3. Map Size Presets & Layer Actions
        surf.fill_rect(Rect::from_xywh(704, 324, 168, 1), c(p.line));
        self.draw_text_fit(surf, Weight::Bold, 11, 706, 328, 166, "MAP PRESETS", c(p.muted), RIGHT_PANEL_RECT);
        for (i, &(w, h)) in MAP_PRESETS.iter().enumerate() {
            let lbl = format!("{w}x{h}");
            self.draw_pill(
                surf,
                layout::map_preset_rect(i),
                &lbl,
                self.doc.map.width == w && self.doc.map.height == h,
                true,
                self.hover == Some(UiTarget::MapPreset(i)),
                p,
            );
        }
        self.draw_pill(surf, layout::clear_layer_rect(), "Clear Lyr", false, true, self.hover == Some(UiTarget::ClearLayer), p);
        self.draw_pill(surf, layout::auto_coll_rect(), "AutoColl", false, true, self.hover == Some(UiTarget::AutoCollision), p);

        // 4. Project File Path input
        surf.fill_rect(Rect::from_xywh(704, 403, 168, 1), c(p.line));
        self.draw_text_fit(surf, Weight::Bold, 11, 706, 406, 166, "PROJECT PATH", c(p.muted), RIGHT_PANEL_RECT);
        let pr = layout::path_input_rect();
        let focused = self.doc.focus == FocusField::FilePath;
        surf.fill_rounded_rect(pr, 4, c(p.inset));
        surf.draw_rounded_outline(pr, 4, if focused { c(p.accent) } else { c(p.line) });
        let disp = if focused {
            format!("{}|", fit_path_tail(Weight::Regular, 11, &self.doc.file_path, pr.width() - 16))
        } else {
            fit_path_tail(Weight::Regular, 11, &self.doc.file_path, pr.width() - 12)
        };
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            pr.left + 6,
            pr.top + 6,
            &disp,
            c(p.text),
            pr,
        );

        // 5. Export & Map Telemetry Card
        let card = layout::info_card_rect();
        surf.fill_rounded_rect(card, 5, c(p.inset));
        surf.draw_rounded_outline(card, 5, c(p.line));
        let l1 = format!(
            "Map: {}x{} ({}x{}px)",
            self.doc.map.width,
            self.doc.map.height,
            self.doc.map.width * TILE_SIZE,
            self.doc.map.height * TILE_SIZE
        );
        let l2 = format!("Tileset: {} x 16x16 RGBA", TILE_COUNT);
        let l3 = format!(
            "Solid: {} | Ents: {}",
            self.doc.map.solid_count(),
            self.doc.map.entities.len()
        );
        let l4 = "Formats: TMX LDtk PNG JSON";
        let l5 = format!("IO: {}", self.doc.last_export);
        self.draw_text_fit(surf, Weight::Bold, 11, card.left + 7, card.top + 6, card.width() - 14, &l1, c(p.text), card);
        self.draw_text_fit(surf, Weight::Regular, 11, card.left + 7, card.top + 23, card.width() - 14, &l2, c(p.muted), card);
        self.draw_text_fit(surf, Weight::Regular, 11, card.left + 7, card.top + 40, card.width() - 14, &l3, c(p.text), card);
        self.draw_text_fit(surf, Weight::Regular, 11, card.left + 7, card.top + 57, card.width() - 14, l4, Color::rgb(56, 189, 248), card);
        self.draw_text_fit(surf, Weight::Regular, 11, card.left + 7, card.top + 74, card.width() - 14, &l5, Color::rgb(52, 211, 153), card);
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(STATUS_RECT.left, STATUS_RECT.top, STATUS_RECT.right, STATUS_RECT.top + 1),
            c(p.line),
        );
        let tile_name = TILE_CATALOG
            .get((self.doc.selected_tile.saturating_sub(1)) as usize)
            .map(|t| t.name)
            .unwrap_or("Empty");
        let line = format!(
            "Tool: {} ({}) | Layer: {} | Tile: #{:02} {} | ({},{}) | {}x{} {}x | {}",
            self.doc.tool.name(),
            self.doc.tool.shortcut(),
            LAYER_NAMES[self.doc.active_layer],
            self.doc.selected_tile,
            tile_name,
            self.doc.cursor_tile.0,
            self.doc.cursor_tile.1,
            self.doc.map.width,
            self.doc.map.height,
            self.doc.zoom,
            self.doc.status
        );
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            8,
            STATUS_RECT.top + 5,
            STATUS_RECT.width() - 16,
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
        "TileForge",
    ) else {
        return 2;
    };

    // Heap-boxed state guarantees 64 KiB bare-metal user stack safety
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
                    let ts = now_ms();
                    let act_id = act.act_id;
                    app.doc.set_clock_ms(ts);
                    let snap = semantic::build_semantic_tree(&app.doc);
                    let mut log_for_dispatch = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("tileforge"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log_for_dispatch,
                        ts,
                        Some(&snap),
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
                    let inner_logs = core::mem::replace(&mut app.doc.sem_log, log_for_dispatch);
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
                    if mutated {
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
                            match layout::hit_ui(p.x, p.y) {
                                Some(UiTarget::Canvas) => {
                                    if let Some((tx, ty)) = layout::screen_to_tile(
                                        p.x,
                                        p.y,
                                        app.doc.map.width,
                                        app.doc.map.height,
                                        app.doc.zoom,
                                        app.doc.pan_x,
                                        app.doc.pan_y,
                                    ) {
                                        let ts = now_ms();
                                        app.doc.set_clock_ms(ts);
                                        if app.doc.begin_canvas_press(tx, ty, rbtn && !lbtn) {
                                            app.doc.sem_log.log_human(
                                                ts,
                                                NID_CANVAS,
                                                "ui.canvas_press",
                                                app.doc.tool.name(),
                                                &format!("({tx},{ty}) L:{}", LAYER_NAMES[app.doc.active_layer]),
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
                            if let Some((tx, ty)) = layout::screen_to_tile(
                                p.x,
                                p.y,
                                app.doc.map.width,
                                app.doc.map.height,
                                app.doc.zoom,
                                app.doc.pan_x,
                                app.doc.pan_y,
                            ) {
                                app.hover_tile = Some((tx, ty));
                                if app.doc.update_canvas_drag(tx, ty) {
                                    redraw = true;
                                }
                            }
                        } else {
                            let new_tile = layout::screen_to_tile(
                                p.x,
                                p.y,
                                app.doc.map.width,
                                app.doc.map.height,
                                app.doc.zoom,
                                app.doc.pan_x,
                                app.doc.pan_y,
                            );
                            if let Some((tx, ty)) = new_tile {
                                app.doc.cursor_tile = (tx, ty);
                            }
                            if new_tile != app.hover_tile {
                                app.hover_tile = new_tile;
                                redraw = true;
                            }
                            let nh = layout::hit_ui(p.x, p.y);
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
                            let ts = now_ms();
                            app.doc.sem_log.log_human(
                                ts,
                                NID_CANVAS,
                                "ui.canvas_commit",
                                app.doc.tool.name(),
                                &app.doc.status,
                            );
                            redraw = true;
                            user_interaction = true;
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        if VIEWPORT_RECT.contains_point(p.x, p.y) {
                            let ts = now_ms();
                            if p.wheel > 0 {
                                app.doc.set_zoom(2);
                                app.doc.sem_log.log_human(ts, NID_CANVAS, "ui.wheel_zoom", "Viewport", "2x");
                                redraw = true;
                                user_interaction = true;
                            } else if p.wheel < 0 {
                                app.doc.set_zoom(1);
                                app.doc.sem_log.log_human(ts, NID_CANVAS, "ui.wheel_zoom", "Viewport", "1x");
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

        if redraw {
            app.draw(&mut client, &mut win, user_interaction);
            last_win_pos = (win.x, win.y);
        } else if (win.x, win.y) != last_win_pos {
            app.publish_semantic(&mut client, &win);
            last_win_pos = (win.x, win.y);
        }

        let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
        client.maybe_send_idle_ack(win.pending_commit);
        if client.is_disconnected() || client.wait_forever().is_err() {
            return 0;
        }
    }
}
