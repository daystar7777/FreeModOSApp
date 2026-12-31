//! SnapNote — Native FreeModOS `uitk` screenshot markup & visual annotation studio.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod layout;
mod semantic;
#[cfg(target_os = "none")]
mod storage;

#[cfg(target_os = "none")]
mod app {
    use alloc::{format, string::String};
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
    use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
    use uitk::{fonts, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_CROSS, CURSOR_HAND, CURSOR_IBEAM, CURSOR_SIZEALL,
        KEY_FLAG_DOWN, MK_LBUTTON, MK_RBUTTON, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN,
        VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::{
        engine::{
            format_file_size, format_save_path, rgb_unpack, CanvasImage, SnapNoteEngine, PALETTE,
        },
        layout::{
            self, BrowseDir, HitTarget, SidebarTab, StrokeWidth, TemplateKind, ToolKind,
            SIDEBAR_VISIBLE_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y,
        },
        semantic::{self, SemanticEffect, NID_APP_CTL},
        storage,
    };

    #[inline]
    fn now_ms() -> u64 {
        userlib::syscall::clock_ns() / 1_000_000
    }

    // High-contrast dark-glass studio palette harmonized with SnapNote's crimson identity.
    const BG_BASE: Color = Color::rgb(13, 18, 30);
    const BG_TOOLBAR: Color = Color::rgb(21, 30, 48);
    const BG_SUBBAR: Color = Color::rgb(16, 23, 38);
    const BG_SIDEBAR: Color = Color::rgb(18, 26, 42);
    const BG_CARD: Color = Color::rgb(25, 36, 57);
    const BG_MATTE: Color = Color::rgb(10, 14, 24);
    const BG_STATUS: Color = Color::rgb(14, 20, 33);
    const BG_INPUT: Color = Color::rgb(10, 15, 25);

    const BORDER_SUBTLE: Color = Color::rgb(38, 53, 80);
    const BORDER_BRIGHT: Color = Color::rgb(78, 104, 144);
    const DIVIDER: Color = Color::rgb(33, 46, 70);

    const TEXT_MAIN: Color = Color::rgb(241, 246, 252);
    const TEXT_SUB: Color = Color::rgb(164, 184, 212);
    const TEXT_DIM: Color = Color::rgb(124, 146, 178);
    const TEXT_DISABLED: Color = Color::rgb(78, 96, 124);

    const ROSE_BG: Color = Color::rgb(68, 20, 38);
    const ROSE_PRIMARY: Color = Color::rgb(214, 30, 74);
    const ROSE_ACCENT: Color = Color::rgb(251, 113, 133);

    const CYAN_BG: Color = Color::rgb(20, 52, 78);
    const CYAN_ACCENT: Color = Color::rgb(56, 189, 248);

    const EMERALD: Color = Color::rgb(52, 211, 153);
    const VIOLET: Color = Color::rgb(167, 139, 250);
    const HOVER_BG: Color = Color::rgb(34, 48, 74);

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum DragMode {
        Window { ox: i32, oy: i32 },
        CanvasDraw,
        CanvasPan { last_x: i32, last_y: i32 },
    }

    struct SnapNoteApp {
        eng: SnapNoteEngine,
        hover: Option<HitTarget>,
        drag: Option<DragMode>,
        last_pointer: (i32, i32),
    }

    impl SnapNoteApp {
        fn new() -> Self {
            let ts = now_ms();
            storage::ensure_appdata_dir();
            let mut eng = SnapNoteEngine::new_demo();
            if let Some(saved) = storage::load_session_text() {
                if eng.deserialize_session(&saved) {
                    eng.status_msg = String::from("Restored previous SnapNote session");
                    let detail = format!("{} layers", eng.annotations.len());
                    eng.sem_log.log_file(
                        ts,
                        LogActor::App,
                        "session.load",
                        storage::STATE_PATH,
                        &detail,
                    );
                } else {
                    eng.sem_log.log_error(
                        ts,
                        0,
                        "session.load",
                        storage::STATE_PATH,
                        "corrupt session",
                    );
                }
            }
            eng.file_entries = storage::list_image_files(eng.browse_dir.path());
            let start_detail = format!(
                "{}x{} layers={} files={}",
                eng.base.width,
                eng.base.height,
                eng.annotations.len(),
                eng.file_entries.len()
            );
            eng.record_startup(ts, &start_detail);
            Self {
                eng,
                hover: None,
                drag: None,
                last_pointer: (0, 0),
            }
        }

        fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
            self.eng.sem_log.record(
                now_ms(),
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::Human,
                false,
                true,
                "app.exit",
                "snapnote",
                reason,
            );
            let _ = self.eng.sem_log.flush_to_os(client, wid);
        }

        fn refresh_files(&mut self, actor: LogActor) {
            let ts = now_ms();
            self.eng.file_entries = storage::list_image_files(self.eng.browse_dir.path());
            self.eng.selected_file = None;
            self.eng.file_scroll = 0;
            let count = self.eng.file_entries.len();
            self.eng.status_msg = format!("{} — {count} image file(s)", self.eng.browse_dir.path());
            self.eng.status_ok = true;
            self.eng.sem_log.log_file(
                ts,
                actor,
                "files.refresh",
                self.eng.browse_dir.path(),
                &format!("{count} files"),
            );
        }

        fn persist_session(&mut self) {
            let text = self.eng.serialize_session();
            if !storage::save_session_text(&text) {
                self.eng.sem_log.log_error(
                    now_ms(),
                    0,
                    "session.save",
                    storage::STATE_PATH,
                    "write failed",
                );
            }
        }

        fn save_output(&mut self, as_ppm: bool, actor: LogActor) {
            let ts = now_ms();
            let path = format_save_path(&self.eng.save_name, as_ppm);
            let export = self.eng.render_export_image();
            let verb = if as_ppm { "export.ppm" } else { "export.bmp" };
            let nid = if as_ppm {
                semantic::ID_BTN_SAVE_PPM
            } else {
                semantic::ID_BTN_SAVE_BMP
            };
            match storage::save_canvas_image(&path, &export, as_ppm) {
                Ok(bytes) => {
                    self.eng.dirty = false;
                    self.eng.status_msg = format!("Saved {path} ({})", format_file_size(bytes as u64));
                    self.eng.status_ok = true;
                    self.eng.sem_log.log_file(
                        ts,
                        actor,
                        verb,
                        &path,
                        &format!("{}B", bytes),
                    );
                    self.persist_session();
                    self.eng.file_entries = storage::list_image_files(self.eng.browse_dir.path());
                }
                Err(msg) => {
                    self.eng.status_msg = format!("Save failed: {msg}");
                    self.eng.status_ok = false;
                    self.eng.sem_log.log_error(ts, nid, verb, &path, msg);
                }
            }
        }

        fn open_file_row(&mut self, row: usize, actor: LogActor) {
            let ts = now_ms();
            let Some(entry) = self.eng.file_entries.get(row).cloned() else {
                return;
            };
            self.eng.selected_file = Some(row);
            match storage::load_canvas_image(&entry.path) {
                Ok(img) => {
                    let detail = format!("{}x{}", img.width, img.height);
                    self.eng.load_image(img, &entry.name);
                    self.eng.save_name = entry.name;
                    self.eng
                        .sem_log
                        .log_file(ts, actor, "file.open", &entry.path, &detail);
                    self.persist_session();
                }
                Err(msg) => {
                    self.eng.status_msg = format!("Open {}: {msg}", entry.name);
                    self.eng.status_ok = false;
                    self.eng.sem_log.log_error(
                        ts,
                        semantic::ID_LIST_SIDEBAR,
                        "file.open",
                        &entry.path,
                        msg,
                    );
                }
            }
        }

        fn apply_semantic_effect(&mut self, effect: SemanticEffect) {
            match effect {
                SemanticEffect::None => {}
                SemanticEffect::PersistSession => self.persist_session(),
                SemanticEffect::SaveBmp => self.save_output(false, LogActor::Agent),
                SemanticEffect::SavePpm => self.save_output(true, LogActor::Agent),
                SemanticEffect::RefreshFiles => self.refresh_files(LogActor::Agent),
                SemanticEffect::OpenFile(row) => self.open_file_row(row, LogActor::Agent),
            }
        }

        fn handle_hit(&mut self, target: HitTarget, px: i32, py: i32, buttons: u32) -> bool {
            let ts = now_ms();
            if target != HitTarget::FilenameInput {
                self.eng.filename_focused = false;
            }
            match target {
                HitTarget::Tool(tool) => {
                    self.eng.set_tool(tool);
                    self.eng.sem_log.log_human(
                        ts,
                        semantic::ID_TOOL_BASE,
                        "tool",
                        tool.label(),
                        "select",
                    );
                    true
                }
                HitTarget::Undo => {
                    self.eng.undo();
                    let msg = self.eng.status_msg.clone();
                    self.eng
                        .sem_log
                        .log_human(ts, semantic::ID_BTN_UNDO, "undo", "Canvas", &msg);
                    true
                }
                HitTarget::Redo => {
                    self.eng.redo();
                    let msg = self.eng.status_msg.clone();
                    self.eng
                        .sem_log
                        .log_human(ts, semantic::ID_BTN_REDO, "redo", "Canvas", &msg);
                    true
                }
                HitTarget::Clear => {
                    self.eng.clear_annotations();
                    self.eng.layer_scroll = 0;
                    self.eng
                        .sem_log
                        .log_human(ts, semantic::ID_BTN_CLEAR, "clear", "Canvas", "cleared");
                    true
                }
                HitTarget::SaveBmp | HitTarget::SidebarSaveBmp => {
                    self.save_output(false, LogActor::Human);
                    true
                }
                HitTarget::SavePpm | HitTarget::SidebarSavePpm => {
                    self.save_output(true, LogActor::Human);
                    true
                }
                HitTarget::Color(idx) => {
                    self.eng.set_color(idx);
                    self.eng.sem_log.log_human(
                        ts,
                        semantic::ID_COLOR_BASE + idx as u32,
                        "color",
                        self.eng.active_color_name(),
                        &format!("idx={idx}"),
                    );
                    true
                }
                HitTarget::Stroke(sw) => {
                    self.eng.set_stroke(sw);
                    self.eng.sem_log.log_human(
                        ts,
                        semantic::ID_STROKE_BASE,
                        "stroke",
                        sw.label(),
                        &format!("{}px", sw.px()),
                    );
                    true
                }
                HitTarget::ToggleMode => {
                    self.eng.toggle_mode();
                    let lbl = self.eng.mode_toggle_label();
                    self.eng
                        .sem_log
                        .log_human(ts, semantic::ID_CHK_MODE_TOGGLE, "toggle", lbl, "mode");
                    true
                }
                HitTarget::Template(tpl) => {
                    self.eng.load_template(tpl);
                    self.eng.layer_scroll = 0;
                    self.eng.sem_log.log_human(
                        ts,
                        semantic::ID_TPL_BASE,
                        "template",
                        tpl.label(),
                        "load",
                    );
                    self.persist_session();
                    true
                }
                HitTarget::ZoomOut => {
                    self.eng.zoom_out();
                    self.eng.sem_log.log_human(
                        ts,
                        semantic::ID_BTN_ZOOM_OUT,
                        "zoom",
                        "Canvas",
                        &format!("{}%", self.eng.zoom_pct()),
                    );
                    true
                }
                HitTarget::ZoomReset => {
                    self.eng.zoom_reset();
                    self.eng.sem_log.log_human(
                        ts,
                        semantic::ID_BTN_ZOOM_RESET,
                        "zoom",
                        "Canvas",
                        "reset 100%",
                    );
                    true
                }
                HitTarget::ZoomIn => {
                    self.eng.zoom_in();
                    self.eng.sem_log.log_human(
                        ts,
                        semantic::ID_BTN_ZOOM_IN,
                        "zoom",
                        "Canvas",
                        &format!("{}%", self.eng.zoom_pct()),
                    );
                    true
                }
                HitTarget::SidebarTab(tab) => {
                    self.eng.sidebar_tab = tab;
                    if tab == SidebarTab::Files {
                        self.refresh_files(LogActor::Human);
                        self.eng.sem_log.log_human(
                            ts,
                            semantic::ID_TAB_FILES,
                            "tab",
                            "Files",
                            "select",
                        );
                    } else {
                        self.eng.status_msg =
                            format!("Layers panel ({} annotation(s))", self.eng.annotations.len());
                        self.eng.status_ok = true;
                        self.eng.sem_log.log_human(
                            ts,
                            semantic::ID_TAB_LAYERS,
                            "tab",
                            "Layers",
                            "select",
                        );
                    }
                    true
                }
                HitTarget::LayerRow(row) => {
                    self.eng.select_visible_layer(row);
                    let msg = self.eng.status_msg.clone();
                    self.eng.sem_log.log_human(
                        ts,
                        semantic::ID_LAYER_ROW_BASE + row as u32,
                        "select",
                        "Layer",
                        &msg,
                    );
                    true
                }
                HitTarget::LayerDelete(row) => {
                    if let Some(idx) = self.eng.visible_layer_to_index(row) {
                        self.eng.delete_layer_by_index(idx);
                        let msg = self.eng.status_msg.clone();
                        self.eng.sem_log.log_human(
                            ts,
                            semantic::ID_LAYER_DEL_BASE + row as u32,
                            "delete",
                            "Layer",
                            &msg,
                        );
                    }
                    true
                }
                HitTarget::BrowseDir(dir) => {
                    self.eng.browse_dir = dir;
                    self.refresh_files(LogActor::Human);
                    true
                }
                HitTarget::RefreshFiles => {
                    self.refresh_files(LogActor::Human);
                    true
                }
                HitTarget::FileRow(row) => {
                    if let Some(idx) = self.eng.visible_file_to_index(row) {
                        self.open_file_row(idx, LogActor::Human);
                    }
                    true
                }
                HitTarget::FilenameInput => {
                    self.eng.filename_focused = true;
                    self.eng.status_msg = String::from("Editing filename — Enter to save, Esc done");
                    self.eng.status_ok = true;
                    self.eng.sem_log.log_human(
                        ts,
                        semantic::ID_INPUT_FILENAME,
                        "focus",
                        "Save Filename",
                        "edit",
                    );
                    true
                }
                HitTarget::Canvas => {
                    if buttons & MK_RBUTTON != 0 {
                        self.drag = Some(DragMode::CanvasPan { last_x: px, last_y: py });
                        return true;
                    }
                    let (cx, cy) = self.eng.window_to_canvas(layout::viewport_rect(), px, py);
                    self.eng.cursor_canvas = Some((cx, cy));
                    self.eng.begin_stroke(cx, cy);
                    self.drag = Some(DragMode::CanvasDraw);
                    true
                }
            }
        }

        fn handle_key(&mut self, vk: u16, mods: u32) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let shift = (mods & MOD_SHIFT) != 0;

            if self.eng.filename_focused {
                if ctrl && vk == 0x41 {
                    // Ctrl+A clears filename for quick replacement
                    self.eng.clear_save_name();
                    return true;
                }
                match vk {
                    VK_ESCAPE => {
                        self.eng.filename_focused = false;
                        self.eng.status_msg = String::from("Filename editing closed");
                        self.eng.status_ok = true;
                        return true;
                    }
                    VK_TAB => {
                        self.eng.filename_focused = false;
                        self.eng.sidebar_tab = SidebarTab::Layers;
                        self.eng.status_msg =
                            format!("Layers panel ({} annotation(s))", self.eng.annotations.len());
                        self.eng.status_ok = true;
                        return true;
                    }
                    VK_RETURN => {
                        self.eng.filename_focused = false;
                        let is_ppm = self.eng.save_name.to_ascii_lowercase().ends_with(".ppm");
                        self.save_output(is_ppm, LogActor::Human);
                        return true;
                    }
                    VK_DELETE => {
                        self.eng.clear_save_name();
                        return true;
                    }
                    VK_BACK => {
                        return self.eng.type_filename_char(0x7F);
                    }
                    _ => {
                        if !ctrl {
                            if let Some(ch) = vk_to_ascii(vk, mods) {
                                return self.eng.type_filename_char(ch);
                            }
                        }
                        return false;
                    }
                }
            }

            let ts = now_ms();
            if ctrl {
                match vk {
                    0x5A if shift => {
                        self.eng.redo();
                        let msg = self.eng.status_msg.clone();
                        self.eng.sem_log.log_human(ts, semantic::ID_BTN_REDO, "key.redo", "Canvas", &msg);
                        return true;
                    } // Ctrl+Shift+Z
                    0x5A => {
                        self.eng.undo();
                        let msg = self.eng.status_msg.clone();
                        self.eng.sem_log.log_human(ts, semantic::ID_BTN_UNDO, "key.undo", "Canvas", &msg);
                        return true;
                    } // Ctrl+Z
                    0x59 => {
                        self.eng.redo();
                        let msg = self.eng.status_msg.clone();
                        self.eng.sem_log.log_human(ts, semantic::ID_BTN_REDO, "key.redo", "Canvas", &msg);
                        return true;
                    } // Ctrl+Y
                    0x53 => { self.save_output(false, LogActor::Human); return true; }  // Ctrl+S
                    0x45 => { self.save_output(true, LogActor::Human); return true; }   // Ctrl+E
                    0x46 => {
                        // Ctrl+F: switch to Files tab and focus filename box
                        self.eng.sidebar_tab = SidebarTab::Files;
                        self.refresh_files(LogActor::Human);
                        self.eng.filename_focused = true;
                        self.eng.status_msg =
                            String::from("Filename focused — type name, Enter to save");
                        self.eng.status_ok = true;
                        self.eng.sem_log.log_human(
                            ts,
                            semantic::ID_INPUT_FILENAME,
                            "key.focus_file",
                            "Save Filename",
                            "focus",
                        );
                        return true;
                    }
                    _ => return false,
                }
            }

            match vk {
                VK_ESCAPE => {
                    self.eng.cancel_stroke();
                    self.drag = None;
                    return true;
                }
                VK_DELETE | VK_BACK => {
                    if self.eng.delete_selected_layer() {
                        let msg = self.eng.status_msg.clone();
                        self.eng.sem_log.log_human(ts, semantic::ID_LIST_SIDEBAR, "key.delete", "Layer", &msg);
                        return true;
                    }
                    return false;
                }
                VK_TAB => {
                    if self.eng.sidebar_tab == SidebarTab::Layers {
                        self.eng.sidebar_tab = SidebarTab::Files;
                        self.refresh_files(LogActor::Human);
                    } else {
                        self.eng.filename_focused = true;
                        self.eng.status_msg =
                            String::from("Editing filename — Enter to save, Tab for Layers");
                        self.eng.status_ok = true;
                    }
                    return true;
                }
                VK_RETURN => {
                    match self.eng.sidebar_tab {
                        SidebarTab::Files => {
                            if let Some(row) = self.eng.selected_file {
                                self.open_file_row(row, LogActor::Human);
                            } else {
                                self.eng.filename_focused = true;
                                self.eng.status_msg =
                                    String::from("Editing filename — Enter to save, Esc done");
                                self.eng.status_ok = true;
                            }
                        }
                        SidebarTab::Layers => {
                            if let Some(idx) = self.eng.selected_layer {
                                if let Some(ann) = self.eng.annotations.get(idx) {
                                    self.eng.status_msg = format!(
                                        "Layer #{} {} ({})",
                                        idx + 1,
                                        ann.summary(),
                                        self.eng.layer_semantic_value(idx)
                                    );
                                    self.eng.status_ok = true;
                                }
                            } else if !self.eng.annotations.is_empty() {
                                self.eng.select_visible_layer(0);
                            }
                        }
                    }
                    return true;
                }
                VK_UP => {
                    if self.eng.zoom_pct() > 100 || shift {
                        self.eng.pan_by(0, 24);
                    } else if self.eng.sidebar_tab == SidebarTab::Layers {
                        let _ = self.eng.select_prev_layer();
                    } else {
                        let _ = self.eng.select_prev_file();
                    }
                    return true;
                }
                VK_DOWN => {
                    if self.eng.zoom_pct() > 100 || shift {
                        self.eng.pan_by(0, -24);
                    } else if self.eng.sidebar_tab == SidebarTab::Layers {
                        let _ = self.eng.select_next_layer();
                    } else {
                        let _ = self.eng.select_next_file();
                    }
                    return true;
                }
                VK_LEFT => {
                    if self.eng.zoom_pct() > 100 || shift {
                        self.eng.pan_by(24, 0);
                    } else {
                        self.eng.set_tool(self.eng.tool.prev());
                    }
                    return true;
                }
                VK_RIGHT => {
                    if self.eng.zoom_pct() > 100 || shift {
                        self.eng.pan_by(-24, 0);
                    } else {
                        self.eng.set_tool(self.eng.tool.next());
                    }
                    return true;
                }
                _ => {}
            }

            let Some(ch) = vk_to_ascii(vk, mods) else { return false };
            match ch.to_ascii_lowercase() {
                b'1' | b'a' => { self.eng.set_tool(ToolKind::Arrow); true }
                b'2' | b'r' => { self.eng.set_tool(ToolKind::Rect); true }
                b'3' | b'h' => { self.eng.set_tool(ToolKind::Highlight); true }
                b'4' | b'p' => { self.eng.set_tool(ToolKind::Pen); true }
                b'5' | b'x' => { self.eng.set_tool(ToolKind::Redact); true }
                b'6' | b's' => { self.eng.set_tool(ToolKind::Step); true }
                b'7' | b'l' => { self.eng.set_tool(ToolKind::Line); true }
                b'z' => { self.eng.undo(); true }
                b'y' => { self.eng.redo(); true }
                b'+' | b'=' => { self.eng.zoom_in(); true }
                b'-' => { self.eng.zoom_out(); true }
                b'0' => { self.eng.zoom_reset(); true }
                b'[' => { self.eng.set_stroke(self.eng.stroke.prev()); true }
                b']' => { self.eng.set_stroke(self.eng.stroke.next()); true }
                b'c' => { self.eng.cycle_color(); true }
                b'm' => { self.eng.toggle_mode(); true }
                _ => false,
            }
        }

        fn cursor_for_hover(&self) -> u32 {
            if matches!(self.drag, Some(DragMode::CanvasPan { .. })) {
                return CURSOR_SIZEALL;
            }
            if matches!(self.drag, Some(DragMode::CanvasDraw)) {
                return CURSOR_CROSS;
            }
            match self.hover {
                Some(HitTarget::Canvas) => CURSOR_CROSS,
                Some(HitTarget::FilenameInput) => CURSOR_IBEAM,
                Some(_) => CURSOR_HAND,
                None => CURSOR_ARROW,
            }
        }

        // ====================================================================
        // Rendering
        // ====================================================================

        fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let _ = self.eng.ensure_composite();
            let mut surf = client.surface_mut(win);
            let bounds = surf.bounds();

            widgets::draw_window_frame(&mut surf, font, "SnapNote — Screenshot & Canvas Studio", win.active, true);
            surf.fill_rect(Rect::new(1, layout::TOOLBAR_Y, bounds.right - 1, bounds.bottom - 1), BG_BASE);

            self.draw_toolbar(&mut surf, font);
            self.draw_subbar(&mut surf, font);
            self.draw_sidebar(&mut surf, font);
            self.draw_viewport(&mut surf, font);
            self.draw_status_bar(&mut surf, font);

            drop(surf);
            let _ = client.commit_full(win);
        }

        fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let bar = layout::toolbar_rect();
            surf.fill_rect(bar, BG_TOOLBAR);
            surf.fill_rect(Rect::new(bar.left, bar.bottom - 1, bar.right, bar.bottom), DIVIDER);

            for tool in ToolKind::ALL {
                let r = layout::tool_rect(tool);
                let active = self.eng.tool == tool;
                let hovered = self.hover == Some(HitTarget::Tool(tool));
                let bg = if active { ROSE_BG } else if hovered { HOVER_BG } else { BG_CARD };
                let border = if active { ROSE_ACCENT } else if hovered { BORDER_BRIGHT } else { BORDER_SUBTLE };
                let ink = if active { TEXT_MAIN } else { TEXT_SUB };
                surf.fill_rounded_rect(r, 6, bg);
                surf.draw_rounded_outline(r, 6, border);
                draw_tool_icon(surf, tool, r.left + 6, r.top + 7, if active { ROSE_ACCENT } else { CYAN_ACCENT });
                fonts::draw_text(
                    surf,
                    font,
                    if active { fonts::Weight::Bold } else { fonts::Weight::Regular },
                    12,
                    r.left + 22,
                    r.top + (r.height() - FONT_H) / 2,
                    tool.label(),
                    ink,
                    r,
                );
            }

            // Separators
            surf.fill_rect(Rect::from_xywh(463, 41, 1, 24), DIVIDER);
            surf.fill_rect(Rect::from_xywh(645, 41, 1, 24), DIVIDER);

            draw_pill_btn(
                surf,
                font,
                layout::undo_rect(),
                "Undo",
                false,
                !self.eng.undo_stack.is_empty(),
                self.hover == Some(HitTarget::Undo),
            );
            draw_pill_btn(
                surf,
                font,
                layout::redo_rect(),
                "Redo",
                false,
                !self.eng.redo_stack.is_empty(),
                self.hover == Some(HitTarget::Redo),
            );
            draw_pill_btn(
                surf,
                font,
                layout::clear_rect(),
                "Clear",
                false,
                !self.eng.annotations.is_empty(),
                self.hover == Some(HitTarget::Clear),
            );
            draw_primary_btn(
                surf,
                font,
                layout::save_bmp_rect(),
                "Save BMP",
                self.hover == Some(HitTarget::SaveBmp),
            );
            draw_pill_btn(
                surf,
                font,
                layout::save_ppm_rect(),
                "Save PPM",
                false,
                true,
                self.hover == Some(HitTarget::SavePpm),
            );
        }

        fn draw_subbar(&self, surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let bar = layout::subbar_rect();
            surf.fill_rect(bar, BG_SUBBAR);
            surf.fill_rect(Rect::new(bar.left, bar.bottom - 1, bar.right, bar.bottom), DIVIDER);

            fonts::draw_text(surf, font, fonts::Weight::Regular, 12, 10, bar.top + 9, "Color", TEXT_DIM, bar);

            for (i, swatch) in PALETTE.iter().enumerate() {
                let r = layout::color_swatch_rect(i);
                let active = self.eng.color_idx == i;
                let hovered = self.hover == Some(HitTarget::Color(i));
                if active {
                    let ring = Rect::new(r.left - 2, r.top - 2, r.right + 2, r.bottom + 2);
                    surf.draw_rounded_outline(ring, 6, TEXT_MAIN);
                } else if hovered {
                    let ring = Rect::new(r.left - 1, r.top - 1, r.right + 1, r.bottom + 1);
                    surf.draw_rounded_outline(ring, 5, BORDER_BRIGHT);
                }
                surf.fill_rounded_rect(r, 4, Color::from_xrgb_u32(swatch.rgb));
                let (sr, sg, sb) = rgb_unpack(swatch.rgb);
                let luma = (sr as u32 * 299 + sg as u32 * 587 + sb as u32 * 114) / 1000;
                let swatch_border = if luma < 64 { BORDER_BRIGHT } else { BORDER_SUBTLE };
                surf.draw_rounded_outline(r, 4, swatch_border);
            }

            surf.fill_rect(Rect::from_xywh(255, 80, 1, 22), DIVIDER);
            fonts::draw_text(surf, font, fonts::Weight::Regular, 12, 263, bar.top + 9, "Size", TEXT_DIM, bar);

            for sw in StrokeWidth::ALL {
                let r = layout::stroke_rect(sw);
                let active = self.eng.stroke == sw;
                draw_pill_btn(
                    surf,
                    font,
                    r,
                    sw.label(),
                    active,
                    true,
                    self.hover == Some(HitTarget::Stroke(sw)),
                );
            }

            surf.fill_rect(Rect::from_xywh(388, 80, 1, 22), DIVIDER);
            draw_pill_btn(
                surf,
                font,
                layout::toggle_mode_rect(),
                self.eng.mode_toggle_label(),
                false,
                true,
                self.hover == Some(HitTarget::ToggleMode),
            );

            surf.fill_rect(Rect::from_xywh(512, 80, 1, 22), DIVIDER);
            for tpl in TemplateKind::ALL {
                let r = layout::template_rect(tpl);
                let active = self.eng.active_template == Some(tpl);
                draw_pill_btn(
                    surf,
                    font,
                    r,
                    tpl.label(),
                    active,
                    true,
                    self.hover == Some(HitTarget::Template(tpl)),
                );
            }

            surf.fill_rect(Rect::from_xywh(716, 80, 1, 22), DIVIDER);
            draw_pill_btn(surf, font, layout::zoom_out_rect(), "-", false, self.eng.zoom_idx > 0, self.hover == Some(HitTarget::ZoomOut));
            let zoom_lbl = format!("{}%", self.eng.zoom_pct());
            draw_pill_btn(surf, font, layout::zoom_reset_rect(), &zoom_lbl, false, true, self.hover == Some(HitTarget::ZoomReset));
            draw_pill_btn(surf, font, layout::zoom_in_rect(), "+", false, self.eng.zoom_idx < 4, self.hover == Some(HitTarget::ZoomIn));
        }

        fn draw_sidebar(&self, surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let panel = layout::sidebar_rect();
            surf.fill_rounded_rect(panel, 8, BG_SIDEBAR);
            surf.draw_rounded_outline(panel, 8, BORDER_SUBTLE);

            // Tabs: Layers | Files
            for (tab, label) in [(SidebarTab::Layers, "Layers"), (SidebarTab::Files, "Files")] {
                let r = layout::sidebar_tab_rect(tab);
                let active = self.eng.sidebar_tab == tab;
                let hovered = self.hover == Some(HitTarget::SidebarTab(tab));
                let bg = if active { CYAN_BG } else if hovered { HOVER_BG } else { BG_CARD };
                let border = if active { CYAN_ACCENT } else { BORDER_SUBTLE };
                surf.fill_rounded_rect(r, 6, bg);
                surf.draw_rounded_outline(r, 6, border);
                let tw = fonts::text_width(fonts::Weight::Bold, 12, label);
                fonts::draw_text(
                    surf,
                    font,
                    if active { fonts::Weight::Bold } else { fonts::Weight::Regular },
                    12,
                    r.left + (r.width() - tw) / 2,
                    r.top + (r.height() - FONT_H) / 2,
                    label,
                    if active { TEXT_MAIN } else { TEXT_SUB },
                    r,
                );
            }

            match self.eng.sidebar_tab {
                SidebarTab::Layers => self.draw_layers_tab(surf, font, panel),
                SidebarTab::Files => self.draw_files_tab(surf, font, panel),
            }
        }

        fn draw_layers_tab(&self, surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, panel: Rect) {
            let hdr_clip = Rect::new(panel.left + 6, 152, panel.right - 6, 172);
            fonts::draw_text(surf, font, fonts::Weight::Bold, 12, panel.left + 8, 154, "ANNOTATIONS", TEXT_DIM, hdr_clip);
            let cnt = format!("{}", self.eng.annotations.len());
            let badge = Rect::from_xywh(panel.right - 34, 153, 26, 16);
            surf.fill_rounded_rect(badge, 4, BG_CARD);
            let cw = fonts::text_width(fonts::Weight::Bold, 12, &cnt);
            fonts::draw_text(surf, font, fonts::Weight::Bold, 12, badge.left + (badge.width() - cw) / 2, badge.top, &cnt, CYAN_ACCENT, badge);

            if self.eng.annotations.is_empty() {
                let empty = Rect::from_xywh(16, 186, 172, 64);
                surf.fill_rounded_rect(empty, 6, BG_INPUT);
                surf.draw_rounded_outline(empty, 6, BORDER_SUBTLE);
                fonts::draw_text(surf, font, fonts::Weight::Regular, 12, 26, 198, "No annotations yet", TEXT_SUB, empty);
                fonts::draw_text(surf, font, fonts::Weight::Regular, 12, 26, 218, "Drag on canvas to draw", TEXT_DIM, empty);
            } else {
                let count = self.eng.annotations.len().min(SIDEBAR_VISIBLE_ROWS);
                for row in 0..count {
                    let Some(idx) = self.eng.visible_layer_to_index(row) else { continue };
                    let ann = &self.eng.annotations[idx];
                    let r = layout::layer_row_rect(row);
                    let del = layout::layer_delete_rect(row);
                    let selected = self.eng.selected_layer == Some(idx);
                    let hovered = self.hover == Some(HitTarget::LayerRow(row));
                    let del_hover = self.hover == Some(HitTarget::LayerDelete(row));

                    let bg = if selected { CYAN_BG } else if hovered { HOVER_BG } else { BG_CARD };
                    let border = if selected { CYAN_ACCENT } else { BORDER_SUBTLE };
                    surf.fill_rounded_rect(r, 5, bg);
                    surf.draw_rounded_outline(r, 5, border);

                    // Color indicator dot with crisp outer ring so dark Ink layers stand out clearly
                    surf.fill_circle(r.left + 10, r.top + r.height() / 2, 5, BORDER_BRIGHT, r);
                    surf.fill_circle(r.left + 10, r.top + r.height() / 2, 4, Color::from_xrgb_u32(ann.color), r);

                    let label = format!("#{} {}", idx + 1, ann.summary());
                    let text_clip = Rect::new(r.left + 19, r.top, del.left - 2, r.bottom);
                    fonts::draw_text(
                        surf,
                        font,
                        if selected { fonts::Weight::Bold } else { fonts::Weight::Regular },
                        12,
                        r.left + 19,
                        r.top + (r.height() - FONT_H) / 2,
                        &label,
                        if selected { TEXT_MAIN } else { TEXT_SUB },
                        text_clip,
                    );

                    // Delete button (`x`)
                    if del_hover {
                        surf.fill_rounded_rect(del, 4, ROSE_BG);
                    }
                    fonts::draw_text(
                        surf,
                        font,
                        fonts::Weight::Bold,
                        12,
                        del.left + 6,
                        del.top + (del.height() - FONT_H) / 2,
                        "x",
                        if del_hover { ROSE_ACCENT } else { TEXT_DIM },
                        del,
                    );
                }
            }

            // Bottom Studio Info Card
            let info = layout::studio_info_rect();
            surf.fill_rounded_rect(info, 6, BG_INPUT);
            surf.draw_rounded_outline(info, 6, BORDER_SUBTLE);
            let inner = Rect::new(info.left + 8, info.top + 6, info.right - 6, info.bottom - 4);
            fonts::draw_text(surf, font, fonts::Weight::Bold, 12, inner.left, info.top + 7, "CANVAS STUDIO", CYAN_ACCENT, inner);
            fonts::draw_text(surf, font, fonts::Weight::Regular, 12, inner.left, info.top + 25, &self.eng.source_label, TEXT_MAIN, inner);
            let dim = format!("{} x {} px ({}%)", self.eng.base.width, self.eng.base.height, self.eng.zoom_pct());
            fonts::draw_text(surf, font, fonts::Weight::Regular, 12, inner.left, info.top + 43, &dim, TEXT_SUB, inner);
            fonts::draw_text(surf, font, fonts::Weight::Regular, 12, inner.left, info.top + 63, "1-7 Tools  Tab Panel", TEXT_DIM, inner);
            fonts::draw_text(surf, font, fonts::Weight::Regular, 12, inner.left, info.top + 81, "Z/Y Undo  ^S Save", TEXT_DIM, inner);
        }

        fn draw_files_tab(&self, surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, _panel: Rect) {
            draw_pill_btn(
                surf,
                font,
                layout::browse_dir_rect(BrowseDir::Home),
                "/home",
                self.eng.browse_dir == BrowseDir::Home,
                true,
                self.hover == Some(HitTarget::BrowseDir(BrowseDir::Home)),
            );
            draw_pill_btn(
                surf,
                font,
                layout::browse_dir_rect(BrowseDir::AppData),
                "appdata",
                self.eng.browse_dir == BrowseDir::AppData,
                true,
                self.hover == Some(HitTarget::BrowseDir(BrowseDir::AppData)),
            );
            draw_pill_btn(
                surf,
                font,
                layout::refresh_files_rect(),
                "Reload",
                false,
                true,
                self.hover == Some(HitTarget::RefreshFiles),
            );

            if self.eng.file_entries.is_empty() {
                let empty = Rect::from_xywh(14, 190, 176, 72);
                surf.fill_rounded_rect(empty, 6, BG_INPUT);
                surf.draw_rounded_outline(empty, 6, BORDER_SUBTLE);
                fonts::draw_text(surf, font, fonts::Weight::Regular, 12, 22, 202, "No BMP/PPM files", TEXT_SUB, empty);
                fonts::draw_text(surf, font, fonts::Weight::Regular, 12, 22, 222, "Click Save BMP below", TEXT_DIM, empty);
                fonts::draw_text(surf, font, fonts::Weight::Regular, 12, 22, 240, "or drop into /home", TEXT_DIM, empty);
            } else {
                let count = self.eng.file_entries.len().min(SIDEBAR_VISIBLE_ROWS);
                for row in 0..count {
                    let Some(idx) = self.eng.visible_file_to_index(row) else { continue };
                    let entry = &self.eng.file_entries[idx];
                    let r = layout::file_row_rect(row);
                    let selected = self.eng.selected_file == Some(idx);
                    let hovered = self.hover == Some(HitTarget::FileRow(row));
                    let bg = if selected { CYAN_BG } else if hovered { HOVER_BG } else { BG_CARD };
                    let border = if selected { CYAN_ACCENT } else { BORDER_SUBTLE };
                    surf.fill_rounded_rect(r, 5, bg);
                    surf.draw_rounded_outline(r, 5, border);

                    let ext_col = if entry.is_ppm { VIOLET } else { CYAN_ACCENT };
                    let ext_tag = if entry.is_ppm { "PPM" } else { "BMP" };
                    let tag_rect = Rect::from_xywh(r.left + 4, r.top + 4, 28, 17);
                    surf.fill_rounded_rect(tag_rect, 3, BG_INPUT);
                    fonts::draw_text(surf, font, fonts::Weight::Bold, 12, tag_rect.left + 2, tag_rect.top + 1, ext_tag, ext_col, tag_rect);

                    let name_clip = Rect::new(r.left + 35, r.top, r.right - 36, r.bottom);
                    fonts::draw_text(
                        surf,
                        font,
                        fonts::Weight::Regular,
                        12,
                        r.left + 35,
                        r.top + (r.height() - FONT_H) / 2,
                        &entry.name,
                        TEXT_MAIN,
                        name_clip,
                    );

                    let sz = format_file_size(entry.size);
                    let sz_clip = Rect::new(r.right - 35, r.top, r.right - 3, r.bottom);
                    fonts::draw_text(surf, font, fonts::Weight::Regular, 12, r.right - 34, r.top + (r.height() - FONT_H) / 2, &sz, TEXT_DIM, sz_clip);
                }
            }

            // Save-As section
            surf.fill_rect(Rect::from_xywh(14, 424, 176, 1), DIVIDER);
            let lbl_clip = Rect::from_xywh(14, 430, 176, 18);
            fonts::draw_text(surf, font, fonts::Weight::Bold, 12, 16, 431, "SAVE TO /HOME/", TEXT_DIM, lbl_clip);

            let input_r = layout::filename_input_rect();
            let input_bg = if self.eng.filename_focused {
                Color::rgb(15, 27, 46)
            } else {
                BG_INPUT
            };
            surf.fill_rounded_rect(input_r, 5, input_bg);
            surf.draw_rounded_outline(
                input_r,
                5,
                if self.eng.filename_focused { CYAN_ACCENT } else { BORDER_SUBTLE },
            );
            if self.eng.filename_focused {
                let outer_ring = Rect::new(
                    input_r.left - 1,
                    input_r.top - 1,
                    input_r.right + 1,
                    input_r.bottom + 1,
                );
                surf.draw_rounded_outline(outer_ring, 6, CYAN_ACCENT);
            }
            let display_name = if self.eng.filename_focused {
                format!("{}|", self.eng.save_name)
            } else {
                self.eng.save_name.clone()
            };
            let inner = Rect::new(input_r.left + 6, input_r.top + 2, input_r.right - 6, input_r.bottom - 2);
            fonts::draw_text(surf, font, fonts::Weight::Regular, 12, inner.left, input_r.top + (input_r.height() - FONT_H) / 2, &display_name, TEXT_MAIN, inner);

            draw_primary_btn(
                surf,
                font,
                layout::sidebar_save_bmp_rect(),
                "Save BMP",
                self.hover == Some(HitTarget::SidebarSaveBmp),
            );
            draw_pill_btn(
                surf,
                font,
                layout::sidebar_save_ppm_rect(),
                "Save PPM",
                false,
                true,
                self.hover == Some(HitTarget::SidebarSavePpm),
            );
        }

        fn draw_viewport(&mut self, surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let vp = layout::viewport_rect();
            surf.fill_rounded_rect(vp, 8, BG_MATTE);
            surf.draw_rounded_outline(vp, 8, BORDER_SUBTLE);

            let clip = Rect::new(vp.left + 2, vp.top + 2, vp.right - 2, vp.bottom - 2);
            let dst = self.eng.canvas_screen_rect(vp);

            // Subtle studio drop shadow behind canvas
            let shadow = Rect::new(dst.left + 4, dst.top + 5, dst.right + 4, dst.bottom + 5).intersect(clip);
            surf.fill_rect_alpha(shadow, Color::rgb(2, 5, 12), 160);

            let zoom = self.eng.zoom_pct();
            {
                let comp = self.eng.ensure_composite();
                blit_canvas_image(surf, comp, dst, zoom, clip);
            }

            // Crisp frame outline around the canvas edges
            let frame = dst.intersect(clip);
            if !frame.is_empty() {
                surf.draw_rect_outline(frame, Color::rgb(66, 88, 122), 1);
            }

            // Selection handles for selected layer
            if let Some(sel_idx) = self.eng.selected_layer {
                if let Some(ann) = self.eng.annotations.get(sel_idx) {
                    let b = ann.bounds();
                    if !b.is_empty() {
                        let (x0, y0) = self.eng.canvas_to_window(vp, b.left, b.top);
                        let (x1, y1) = self.eng.canvas_to_window(vp, b.right, b.bottom);
                        let sel_r = Rect::new(x0 - 2, y0 - 2, x1 + 2, y1 + 2).intersect(clip);
                        if !sel_r.is_empty() {
                            surf.draw_rect_outline(sel_r, CYAN_ACCENT, 1);
                            for (hx, hy) in [
                                (sel_r.left, sel_r.top),
                                (sel_r.right - 1, sel_r.top),
                                (sel_r.left, sel_r.bottom - 1),
                                (sel_r.right - 1, sel_r.bottom - 1),
                            ] {
                                let hr = Rect::from_xywh(hx - 2, hy - 2, 5, 5).intersect(clip);
                                surf.fill_rect(hr, TEXT_MAIN);
                                surf.draw_rect_outline(hr, CYAN_ACCENT, 1);
                            }
                        }
                    }
                }
            }

            // Live Shottr-style dimension HUD pill while drawing!
            if let Some(ref draft) = self.eng.draft {
                if let Some(readout) = draft.dimension_readout() {
                    let tw = fonts::text_width(fonts::Weight::Bold, 12, &readout) + 14;
                    let px = (self.last_pointer.0 + 14).clamp(clip.left + 4, (clip.right - tw - 4).max(clip.left + 4));
                    let py = (self.last_pointer.1 - 26).clamp(clip.top + 4, (clip.bottom - 24).max(clip.top + 4));
                    let hud = Rect::from_xywh(px, py, tw, 20);
                    surf.fill_rounded_rect_alpha(hud, 5, Color::rgb(12, 20, 34), 230);
                    surf.draw_rounded_outline(hud, 5, CYAN_ACCENT);
                    fonts::draw_text(surf, font, fonts::Weight::Bold, 12, hud.left + 7, hud.top + 2, &readout, TEXT_MAIN, hud);
                }
            }
        }

        fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let bar = layout::status_rect();
            surf.fill_rect(bar, BG_STATUS);
            surf.fill_rect(Rect::new(bar.left, bar.top, bar.right, bar.top + 1), DIVIDER);

            let dot_col = if self.eng.status_ok { EMERALD } else { ROSE_ACCENT };
            surf.fill_circle(14, bar.top + bar.height() / 2, 4, dot_col, bar);

            let left_clip = layout::status_msg_rect();
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Regular,
                12,
                24,
                bar.top + (bar.height() - FONT_H) / 2,
                &self.eng.status_msg,
                if self.eng.status_ok { TEXT_MAIN } else { ROSE_ACCENT },
                left_clip,
            );

            let dirty_mark = if self.eng.dirty { "*" } else { "" };
            let mid = format!(
                "{}x{}  |  {}%  |  {} layers{}  |  U:{} R:{}",
                self.eng.base.width,
                self.eng.base.height,
                self.eng.zoom_pct(),
                self.eng.annotations.len(),
                dirty_mark,
                self.eng.undo_stack.len(),
                self.eng.redo_stack.len(),
            );
            let mid_clip = layout::status_metrics_rect();
            fonts::draw_text(surf, font, fonts::Weight::Regular, 12, 404, bar.top + (bar.height() - FONT_H) / 2, &mid, TEXT_SUB, mid_clip);

            let right = if let Some((cx, cy)) = self.eng.cursor_canvas {
                format!("XY: {cx}, {cy}  [{}]", self.eng.active_color_name())
            } else {
                format!("{}  [{}]", self.eng.tool.label(), self.eng.active_color_name())
            };
            let right_clip = layout::status_tool_rect();
            let rw = fonts::text_width(fonts::Weight::Regular, 12, &right);
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Regular,
                12,
                (right_clip.right - rw).max(right_clip.left),
                bar.top + (bar.height() - FONT_H) / 2,
                &right,
                CYAN_ACCENT,
                right_clip,
            );
        }
    }

    fn draw_pill_btn(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        rect: Rect,
        label: &str,
        active: bool,
        enabled: bool,
        hovered: bool,
    ) {
        let bg = if !enabled {
            BG_SUBBAR
        } else if active {
            CYAN_BG
        } else if hovered {
            HOVER_BG
        } else {
            BG_CARD
        };
        let border = if !enabled {
            DIVIDER
        } else if active {
            CYAN_ACCENT
        } else if hovered {
            BORDER_BRIGHT
        } else {
            BORDER_SUBTLE
        };
        let ink = if !enabled {
            TEXT_DISABLED
        } else if active {
            TEXT_MAIN
        } else {
            TEXT_SUB
        };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);
        let weight = if active { fonts::Weight::Bold } else { fonts::Weight::Regular };
        let tw = fonts::text_width(weight, 12, label);
        let x = rect.left + ((rect.width() - tw) / 2).max(2);
        let y = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, font, weight, 12, x, y, label, ink, rect);
    }

    fn draw_primary_btn(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        rect: Rect,
        label: &str,
        hovered: bool,
    ) {
        let bg = if hovered { Color::rgb(232, 42, 88) } else { ROSE_PRIMARY };
        surf.fill_rounded_rect(rect, 6, bg);
        surf.draw_rounded_outline(rect, 6, ROSE_ACCENT);
        let tw = fonts::text_width(fonts::Weight::Bold, 12, label);
        let x = rect.left + ((rect.width() - tw) / 2).max(2);
        let y = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, font, fonts::Weight::Bold, 12, x, y, label, TEXT_MAIN, rect);
    }

    /// Crisp 12x12 pixel icons for the 7 annotation tools in the top toolbar.
    fn draw_tool_icon(surf: &mut SurfaceMut<'_>, tool: ToolKind, x: i32, y: i32, col: Color) {
        match tool {
            ToolKind::Arrow => {
                for i in 0..9 {
                    surf.put_rgb(x + 2 + i, y + 10 - i, col);
                    surf.put_rgb(x + 2 + i, y + 11 - i, col);
                }
                surf.fill_rect(Rect::from_xywh(x + 6, y + 2, 5, 2), col);
                surf.fill_rect(Rect::from_xywh(x + 9, y + 2, 2, 5), col);
            }
            ToolKind::Rect => {
                surf.draw_rect_outline(Rect::from_xywh(x + 1, y + 2, 10, 8), col, 2);
            }
            ToolKind::Highlight => {
                surf.fill_rect(Rect::from_xywh(x + 1, y + 4, 10, 5), col);
                surf.fill_rect(Rect::from_xywh(x + 2, y + 10, 8, 1), TEXT_MAIN);
            }
            ToolKind::Pen => {
                for i in 0..8 {
                    let py = y + 6 + match i {
                        0 | 7 => 2,
                        1 | 2 => -2,
                        3 | 4 => 0,
                        _ => 3,
                    };
                    surf.fill_rect(Rect::from_xywh(x + 2 + i, py, 2, 2), col);
                }
            }
            ToolKind::Redact => {
                surf.fill_rect(Rect::from_xywh(x + 1, y + 2, 4, 4), col);
                surf.fill_rect(Rect::from_xywh(x + 6, y + 7, 4, 4), col);
                surf.fill_rect(Rect::from_xywh(x + 6, y + 2, 4, 4), BORDER_BRIGHT);
                surf.fill_rect(Rect::from_xywh(x + 1, y + 7, 4, 4), BORDER_BRIGHT);
            }
            ToolKind::Step => {
                let clip = Rect::from_xywh(x, y, 13, 13);
                surf.fill_circle(x + 6, y + 6, 5, col, clip);
                surf.fill_rect(Rect::from_xywh(x + 5, y + 3, 2, 6), BG_BASE);
            }
            ToolKind::Line => {
                for i in 0..9 {
                    surf.fill_rect(Rect::from_xywh(x + 2 + i, y + 10 - i, 2, 1), col);
                }
                surf.fill_rect(Rect::from_xywh(x + 1, y + 9, 2, 3), TEXT_MAIN);
                surf.fill_rect(Rect::from_xywh(x + 10, y + 1, 2, 3), TEXT_MAIN);
            }
        }
    }

    fn blit_canvas_image(
        surf: &mut SurfaceMut<'_>,
        img: &CanvasImage,
        dst: Rect,
        zoom_pct: i32,
        clip: Rect,
    ) {
        let vis = dst.intersect(clip).intersect(surf.bounds());
        if vis.is_empty() || img.width == 0 || img.height == 0 {
            return;
        }
        let w = img.width as i32;
        let h = img.height as i32;
        let fmt = surf.format;

        if zoom_pct == 100 {
            for dy in vis.top..vis.bottom {
                let sy = dy - dst.top;
                if sy < 0 || sy >= h { continue; }
                let src_row = (sy as usize) * (img.width as usize);
                let dst_row = (dy as usize) * surf.stride;
                for dx in vis.left..vis.right {
                    let sx = dx - dst.left;
                    if sx < 0 || sx >= w { continue; }
                    let px = img.pixels[src_row + (sx as usize)];
                    let packed = Color::from_xrgb_u32(px).pack(fmt).to_le_bytes();
                    let off = dst_row + (dx as usize) * 4;
                    surf.data[off..off + 4].copy_from_slice(&packed);
                }
            }
        } else {
            let z = zoom_pct.max(1);
            for dy in vis.top..vis.bottom {
                let sy = ((dy - dst.top) * 100) / z;
                if sy < 0 || sy >= h { continue; }
                let src_row = (sy as usize) * (img.width as usize);
                let dst_row = (dy as usize) * surf.stride;
                for dx in vis.left..vis.right {
                    let sx = ((dx - dst.left) * 100) / z;
                    if sx < 0 || sx >= w { continue; }
                    let px = img.pixels[src_row + (sx as usize)];
                    let packed = Color::from_xrgb_u32(px).pack(fmt).to_le_bytes();
                    let off = dst_row + (dx as usize) * 4;
                    surf.data[off..off + 4].copy_from_slice(&packed);
                }
            }
        }
    }

    pub fn main(_args: &[u8]) -> i32 {
        let start_ns = userlib::syscall::clock_ns();
        let font = Font8x16::embedded();
        let mut app = SnapNoteApp::new();
        let _ = app.eng.ensure_composite();

        // Brief settle after launch so shell echo finishes before the studio window presents.
        let present_at_ns = start_ns.saturating_add(1_600_000_000);
        let mut guard = 0u32;
        while userlib::syscall::clock_ns() < present_at_ns && guard < 320 {
            let _ = userlib::syscall::sleep_ticks(5);
            guard += 1;
        }

        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
        else {
            return 1;
        };
        let Ok(mut win) = client.create_window(
            WIN_X,
            WIN_Y,
            WIN_W,
            WIN_H,
            WS_VISIBLE,
            0,
            "SnapNote",
        ) else {
            return 2;
        };

        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);
        app.draw(&mut client, &mut win, &font);
        semantic::build_semantic_tree(&app.eng).commit_if_changed(
            &mut client,
            &win,
            &mut semantic_hash,
        );
        let _ = app.eng.sem_log.flush_to_os(&mut client, win.wid);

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
                        app.persist_session();
                        app.log_exit(&mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            app.drag = None;
                            app.hover = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts = now_ms();
                        let pre_tree = semantic::build_semantic_tree(&app.eng);
                        let mut effect = SemanticEffect::None;
                        let mut log = core::mem::replace(
                            &mut app.eng.sem_log,
                            SemanticLogger::new("snapnote"),
                        );
                        let handled = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                let (outcome, eff) = semantic::handle_semantic_act_with_effect(
                                    &mut app.eng,
                                    nid,
                                    action,
                                );
                                effect = eff;
                                outcome
                            },
                        );
                        let domain_log = core::mem::replace(&mut app.eng.sem_log, log);
                        semantic::merge_semantic_log(&mut app.eng.sem_log, &domain_log);
                        if handled {
                            app.apply_semantic_effect(effect);
                            if app.eng.dirty
                                && !matches!(
                                    effect,
                                    SemanticEffect::PersistSession
                                        | SemanticEffect::SaveBmp
                                        | SemanticEffect::SavePpm
                                )
                            {
                                app.persist_session();
                            }
                            redraw = true;
                        }
                        let _ = app.eng.sem_log.flush_to_os(&mut client, win.wid);
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            app.persist_session();
                            app.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        let prev_status = app.eng.status_msg.clone();
                        let changed = app.handle_key(k.vk, k.modifiers);
                        if changed && app.eng.status_msg != prev_status && (k.modifiers & MOD_CTRL) == 0 {
                            let msg = app.eng.status_msg.clone();
                            app.eng.sem_log.log_human(
                                now_ms(),
                                semantic::ID_CANVAS_DOCUMENT,
                                "key.act",
                                "Annotation Canvas",
                                &msg,
                            );
                        }
                        redraw |= changed;
                    }
                    UiEvent::Pointer(p) => {
                        app.last_pointer = (p.x, p.y);
                        match p.kind {
                            POINTER_KIND_DOWN if p.buttons & (MK_LBUTTON | MK_RBUTTON) != 0 => {
                                if p.buttons & MK_LBUTTON != 0
                                    && win.close_btn_rect().contains_point(p.x, p.y)
                                {
                                    app.persist_session();
                                    app.log_exit(&mut client, win.wid, "close_button");
                                    let _ = client.destroy_window(win.wid);
                                    return 0;
                                }
                                if p.buttons & MK_LBUTTON != 0 && win.is_in_titlebar(p.x, p.y) {
                                    app.drag = Some(DragMode::Window { ox: p.x, oy: p.y });
                                    let _ = client.capture_pointer(win.wid, true);
                                    continue;
                                }
                                let hit = layout::hit_test(
                                    p.x,
                                    p.y,
                                    app.eng.sidebar_tab,
                                    app.eng.annotations.len(),
                                    app.eng.file_entries.len(),
                                );
                                if let Some(target) = hit {
                                    redraw |= app.handle_hit(target, p.x, p.y, p.buttons);
                                    if matches!(
                                        app.drag,
                                        Some(DragMode::CanvasDraw | DragMode::CanvasPan { .. })
                                    ) {
                                        let _ = client.capture_pointer(win.wid, true);
                                    }
                                }
                            }
                            POINTER_KIND_MOVE => {
                                match app.drag {
                                    Some(DragMode::Window { ox, oy }) => {
                                        let nx = p.screen_x - ox;
                                        let ny = (p.screen_y - oy).max(0);
                                        if (nx, ny) != (win.x, win.y) {
                                            let _ = client.move_window(&mut win, nx, ny);
                                        }
                                    }
                                    Some(DragMode::CanvasDraw) => {
                                        let (cx, cy) = app.eng.window_to_canvas(layout::viewport_rect(), p.x, p.y);
                                        app.eng.cursor_canvas = Some((cx, cy));
                                        app.eng.update_stroke(cx, cy);
                                        redraw = true;
                                    }
                                    Some(DragMode::CanvasPan { last_x, last_y }) => {
                                        let dx = p.x - last_x;
                                        let dy = p.y - last_y;
                                        app.drag = Some(DragMode::CanvasPan { last_x: p.x, last_y: p.y });
                                        app.eng.pan_by(dx, dy);
                                        redraw = true;
                                    }
                                    None => {
                                        let hit = layout::hit_test(
                                            p.x,
                                            p.y,
                                            app.eng.sidebar_tab,
                                            app.eng.annotations.len(),
                                            app.eng.file_entries.len(),
                                        );
                                        let prev_cursor = app.eng.cursor_canvas;
                                        if hit == Some(HitTarget::Canvas) {
                                            app.eng.cursor_canvas =
                                                Some(app.eng.window_to_canvas(layout::viewport_rect(), p.x, p.y));
                                        } else {
                                            app.eng.cursor_canvas = None;
                                        }
                                        if app.hover != hit || prev_cursor != app.eng.cursor_canvas {
                                            app.hover = hit;
                                            redraw = true;
                                        }
                                    }
                                }
                                let _ = client.set_cursor(app.cursor_for_hover());
                            }
                            POINTER_KIND_UP => {
                                if let Some(mode) = app.drag.take() {
                                    let _ = client.capture_pointer(win.wid, false);
                                    match mode {
                                        DragMode::CanvasDraw => {
                                            let (cx, cy) = app.eng.window_to_canvas(layout::viewport_rect(), p.x, p.y);
                                            app.eng.update_stroke(cx, cy);
                                            if app.eng.finish_stroke() {
                                                let msg = app.eng.status_msg.clone();
                                                app.eng.sem_log.log_human(
                                                    now_ms(),
                                                    semantic::ID_CANVAS_DOCUMENT,
                                                    "draw.commit",
                                                    app.eng.tool.label(),
                                                    &msg,
                                                );
                                            }
                                            redraw = true;
                                        }
                                        DragMode::CanvasPan { .. } => {
                                            app.eng.sem_log.log_human(
                                                now_ms(),
                                                semantic::ID_CANVAS_DOCUMENT,
                                                "pan.commit",
                                                "Annotation Canvas",
                                                &format!("({},{})", app.eng.pan_x, app.eng.pan_y),
                                            );
                                        }
                                        DragMode::Window { .. } => {}
                                    }
                                }
                                let _ = client.set_cursor(app.cursor_for_hover());
                            }
                            POINTER_KIND_WHEEL => {
                                let ts = now_ms();
                                if layout::viewport_rect().contains_point(p.x, p.y) {
                                    if p.wheel > 0 {
                                        app.eng.zoom_in();
                                    } else if p.wheel < 0 {
                                        app.eng.zoom_out();
                                    }
                                    app.eng.sem_log.log_human(
                                        ts,
                                        semantic::ID_CANVAS_DOCUMENT,
                                        "wheel.zoom",
                                        "Annotation Canvas",
                                        &format!("{}%", app.eng.zoom_pct()),
                                    );
                                    redraw = true;
                                } else if layout::sidebar_rect().contains_point(p.x, p.y) {
                                    match app.eng.sidebar_tab {
                                        SidebarTab::Layers => {
                                            let max_s = app.eng.annotations.len().saturating_sub(SIDEBAR_VISIBLE_ROWS);
                                            if p.wheel > 0 {
                                                app.eng.layer_scroll = app.eng.layer_scroll.saturating_sub(1);
                                            } else if p.wheel < 0 {
                                                app.eng.layer_scroll = (app.eng.layer_scroll + 1).min(max_s);
                                            }
                                            app.eng.sem_log.log_human(
                                                ts,
                                                semantic::ID_LIST_SIDEBAR,
                                                "wheel.scroll",
                                                "Annotations",
                                                &format!("off={}", app.eng.layer_scroll),
                                            );
                                        }
                                        SidebarTab::Files => {
                                            let max_s = app.eng.file_entries.len().saturating_sub(SIDEBAR_VISIBLE_ROWS);
                                            if p.wheel > 0 {
                                                app.eng.file_scroll = app.eng.file_scroll.saturating_sub(1);
                                            } else if p.wheel < 0 {
                                                app.eng.file_scroll = (app.eng.file_scroll + 1).min(max_s);
                                            }
                                            app.eng.sem_log.log_human(
                                                ts,
                                                semantic::ID_LIST_SIDEBAR,
                                                "wheel.scroll",
                                                "Image Files",
                                                &format!("off={}", app.eng.file_scroll),
                                            );
                                        }
                                    }
                                    redraw = true;
                                }
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }

            if redraw {
                app.draw(&mut client, &mut win, &font);
                semantic::build_semantic_tree(&app.eng).commit_if_changed(
                    &mut client,
                    &win,
                    &mut semantic_hash,
                );
                last_win_pos = (win.x, win.y);
            } else if (win.x, win.y) != last_win_pos {
                semantic::build_semantic_tree(&app.eng).commit_if_changed(
                    &mut client,
                    &win,
                    &mut semantic_hash,
                );
                last_win_pos = (win.x, win.y);
            }
            let _ = app.eng.sem_log.flush_to_os(&mut client, win.wid);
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
        let eng = engine::SnapNoteEngine::new_demo();
        println!("{}", semantic::schema_json(&eng));
    }
}
