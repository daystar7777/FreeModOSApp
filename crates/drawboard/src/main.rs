//! DrawBoard — Excalidraw-style native FreeModOS vector whiteboard & diagram studio.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod layout;
mod raster;
mod semantic;

#[cfg(target_os = "none")]
mod app {
    use alloc::{format, string::String, vec::Vec};
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
    use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
    use uitk::{
        desktop_theme,
        fonts::{self, Weight},
        theme, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
    };
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_CROSS, CURSOR_HAND, CURSOR_IBEAM, CURSOR_SIZEALL,
        KEY_FLAG_DOWN, MK_LBUTTON, MK_MBUTTON, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN,
        VK_ESCAPE, VK_F1, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_TAB, VK_UP,
        WS_VISIBLE,
    };

    use crate::{
        engine::{
            fill_color, fill_color_name, stroke_color, stroke_color_name, CanvasTheme, Document,
            DragOp, ShapeKind, StrokeStyle, Tool, GRID_STEP,
        },
        layout::{
            self, UiTarget, CANVAS_RECT, SIDEBAR_RECT, STATUS_RECT, TOOLBAR_RECT, WIN_H, WIN_W,
            WIN_X, WIN_Y,
        },
        raster,
        semantic::{
            self, SemanticEffect, NID_APP_CTL, NID_BACK, NID_CANVAS, NID_CLEAR, NID_DEL, NID_DUP,
            NID_EXPORT_SVG, NID_FILL_SWATCH_BASE, NID_FRONT, NID_GRID, NID_LABEL_INPUT,
            NID_LAYERS_DOWN, NID_LAYERS_LIST, NID_LAYERS_UP, NID_LAYER_ROW_BASE, NID_PRESET,
            NID_REDO, NID_SAVE, NID_SNAP, NID_STROKE_SWATCH_BASE, NID_STYLE_BASE, NID_THEME,
            NID_TOOL_BASE, NID_UNDO, NID_WIDTH_BASE, NID_ZOOM_IN, NID_ZOOM_OUT, NID_ZOOM_RESET,
        },
    };

    const VK_F2: u16 = VK_F1 + 1;

    const APP_DIR: &str = "/home/.appdata/drawboard";
    const SCENE_PATH: &str = "/home/.appdata/drawboard/scene.dbd";
    const SVG_PATH: &str = "/home/.appdata/drawboard/diagram.svg";
    const HOME_SVG_PATH: &str = "/home/drawboard_diagram.svg";

    #[inline]
    fn c(rgb: u32) -> Color {
        Color::from_xrgb_u32(rgb)
    }

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    struct App {
        doc: Document,
        sem_log: SemanticLogger,
        font: Font8x16<'static>,
        hover: Option<UiTarget>,
        layer_scroll: usize,
        win_drag: Option<(i32, i32)>,
        semantic_hash: u64,
    }

    impl App {
        fn new() -> Self {
            let mut doc = Document::new();
            let mut sem_log = SemanticLogger::new("drawboard");
            let ts = now_ms();
            if let Some(saved) = read_text_file(SCENE_PATH) {
                if doc.deserialize_scene(&saved) && !doc.elements.is_empty() {
                    doc.set_status("Restored saved scene.dbd", true);
                    sem_log.log_file(
                        ts,
                        LogActor::App,
                        "scene.load",
                        SCENE_PATH,
                        &format!("{} objs", doc.elements.len()),
                    );
                } else {
                    sem_log.log_error(ts, 0, "scene.load", SCENE_PATH, "corrupt or empty scene");
                    doc.load_preset(doc.preset, false);
                }
            }
            let mut layer_scroll = 0usize;
            doc.ensure_layer_scroll(&mut layer_scroll);
            sem_log.record(
                ts,
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::App,
                false,
                true,
                "app.start",
                "drawboard",
                &format!("preset={} objs={}", doc.preset.label(), doc.elements.len()),
            );
            Self {
                doc,
                sem_log,
                font: Font8x16::embedded(),
                hover: None,
                layer_scroll,
                win_drag: None,
                semantic_hash: 0,
            }
        }

        fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
            self.sem_log.record(
                now_ms(),
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::Human,
                false,
                true,
                "app.exit",
                "drawboard",
                reason,
            );
            let _ = self.sem_log.flush_to_os(client, wid);
        }

        fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            let tree = semantic::build_semantic_tree(&self.doc, self.layer_scroll);
            tree.commit_if_changed(client, win, &mut self.semantic_hash);
        }

        fn visible_layer_count(&self) -> usize {
            self.doc.elements.len().saturating_sub(self.layer_scroll).min(layout::MAX_VISIBLE_LAYERS)
        }

        fn save_scene(&mut self, actor: LogActor) {
            let ts = now_ms();
            let data = self.doc.serialize_scene();
            if write_text_file(SCENE_PATH, data.as_bytes()) {
                self.doc.dirty = false;
                self.doc.set_status(
                    format!("Saved scene.dbd ({} objs)", self.doc.elements.len()),
                    true,
                );
                self.sem_log.log_file(
                    ts,
                    actor,
                    "scene.save",
                    SCENE_PATH,
                    &format!("{}B {} objs", data.len(), self.doc.elements.len()),
                );
            } else {
                self.doc.set_status("Save failed (check /home/.appdata)", false);
                self.sem_log
                    .log_error(ts, NID_SAVE, "scene.save", SCENE_PATH, "write failed");
            }
        }

        fn export_svg(&mut self, actor: LogActor) {
            let ts = now_ms();
            let svg = self.doc.export_svg();
            let bytes = svg.as_bytes();
            let ok1 = write_text_file(SVG_PATH, bytes);
            let _ = write_text_file(HOME_SVG_PATH, bytes);
            if ok1 {
                self.doc.set_status(
                    format!(
                        "Exported diagram.svg ({} bytes, {} objs)",
                        bytes.len(),
                        self.doc.elements.len()
                    ),
                    true,
                );
                self.sem_log.log_file(
                    ts,
                    actor,
                    "svg.export",
                    SVG_PATH,
                    &format!("{}B {} objs", bytes.len(), self.doc.elements.len()),
                );
            } else {
                self.doc.set_status(
                    format!("SVG built ({} bytes, disk read-only)", bytes.len()),
                    false,
                );
                self.sem_log.log_error(
                    ts,
                    NID_EXPORT_SVG,
                    "svg.export",
                    SVG_PATH,
                    "write failed (read-only)",
                );
            }
        }

        fn finish_label_edit_logged(&mut self, ts: u64) {
            if self.doc.editing_label {
                let lbl = self
                    .doc
                    .selected_element()
                    .map(|e| e.label.clone())
                    .unwrap_or_default();
                self.doc.set_editing_label(false);
                self.sem_log.log_human(
                    ts,
                    NID_LABEL_INPUT,
                    "label.commit",
                    "Element Label",
                    &lbl,
                );
            }
        }

        fn handle_ui_click(&mut self, target: UiTarget) {
            let ts = now_ms();
            if target != UiTarget::LabelInput {
                self.finish_label_edit_logged(ts);
            }
            match target {
                UiTarget::Tool(i) => {
                    self.doc.tool = Tool::from_index(i);
                    self.doc.set_editing_label(false);
                    self.doc.set_status(format!("Tool: {}", self.doc.tool.name()), false);
                    self.sem_log.log_human(
                        ts,
                        NID_TOOL_BASE + (i as u32),
                        "tool",
                        self.doc.tool.name(),
                        "select",
                    );
                }
                UiTarget::Undo => {
                    self.doc.undo();
                    self.doc.ensure_layer_scroll(&mut self.layer_scroll);
                    self.sem_log
                        .log_human(ts, NID_UNDO, "undo", "Drawing Canvas", &self.doc.status);
                }
                UiTarget::Redo => {
                    self.doc.redo();
                    self.doc.ensure_layer_scroll(&mut self.layer_scroll);
                    self.sem_log
                        .log_human(ts, NID_REDO, "redo", "Drawing Canvas", &self.doc.status);
                }
                UiTarget::GridToggle => {
                    self.doc.show_grid = !self.doc.show_grid;
                    self.doc.set_status(
                        if self.doc.show_grid { "Grid ON" } else { "Grid OFF" },
                        false,
                    );
                    self.sem_log.log_human(
                        ts,
                        NID_GRID,
                        "toggle",
                        "Show Grid",
                        if self.doc.show_grid { "on" } else { "off" },
                    );
                }
                UiTarget::SnapToggle => {
                    self.doc.snap_grid = !self.doc.snap_grid;
                    self.doc.set_status(
                        if self.doc.snap_grid { "Snap 20px ON" } else { "Snap OFF" },
                        false,
                    );
                    self.sem_log.log_human(
                        ts,
                        NID_SNAP,
                        "toggle",
                        "Snap to Grid",
                        if self.doc.snap_grid { "on" } else { "off" },
                    );
                }
                UiTarget::CanvasThemeToggle => {
                    self.doc.canvas_theme = self.doc.canvas_theme.toggle();
                    self.doc.set_status(
                        if self.doc.canvas_theme == CanvasTheme::Paper {
                            "Whiteboard Paper mode"
                        } else {
                            "Blueprint Dark mode"
                        },
                        true,
                    );
                    self.sem_log.log_human(
                        ts,
                        NID_THEME,
                        "theme",
                        "Paper Whiteboard",
                        self.doc.canvas_theme.name(),
                    );
                }
                UiTarget::PresetCycle => {
                    let next = self.doc.preset.next();
                    self.doc.load_preset(next, true);
                    self.layer_scroll = 0;
                    self.doc.ensure_layer_scroll(&mut self.layer_scroll);
                    self.sem_log.log_human(
                        ts,
                        NID_PRESET,
                        "preset",
                        self.doc.preset.label(),
                        &format!("{} objs", self.doc.elements.len()),
                    );
                }
                UiTarget::SaveBtn => self.save_scene(LogActor::Human),
                UiTarget::ExportSvgBtn => self.export_svg(LogActor::Human),
                UiTarget::StrokeSwatch(i) => {
                    self.doc.set_stroke(i as u8);
                    self.doc.set_status(
                        format!("Stroke: {}", stroke_color_name(i as u8)),
                        false,
                    );
                    self.sem_log.log_human(
                        ts,
                        NID_STROKE_SWATCH_BASE + (i as u32),
                        "stroke",
                        stroke_color_name(i as u8),
                        &format!("idx={}", i),
                    );
                }
                UiTarget::FillSwatch(i) => {
                    self.doc.set_fill(i as u8);
                    self.doc.set_status(
                        format!("Fill: {}", fill_color_name(i as u8)),
                        false,
                    );
                    self.sem_log.log_human(
                        ts,
                        NID_FILL_SWATCH_BASE + (i as u32),
                        "fill",
                        fill_color_name(i as u8),
                        &format!("idx={}", i),
                    );
                }
                UiTarget::WidthBtn(w) => {
                    self.doc.set_width(w);
                    self.doc.set_status(format!("Stroke width {}px", w), false);
                    self.sem_log.log_human(
                        ts,
                        NID_WIDTH_BASE + (w.saturating_sub(1) as u32),
                        "width",
                        "Stroke Width",
                        &format!("{}px", w),
                    );
                }
                UiTarget::StyleBtn(i) => {
                    let st = StrokeStyle::from_index(i);
                    self.doc.set_style(st);
                    self.doc.set_status(format!("Style: {}", st.label()), false);
                    self.sem_log.log_human(
                        ts,
                        NID_STYLE_BASE + (i as u32),
                        "style",
                        st.label(),
                        st.code(),
                    );
                }
                UiTarget::LabelInput => {
                    if self.doc.selected.is_none() {
                        if let Some(first) = self.doc.elements.first() {
                            let id = first.id;
                            self.doc.select_id(Some(id));
                        }
                    }
                    if self.doc.selected.is_some() {
                        self.doc.set_editing_label(true);
                        self.doc.ensure_layer_scroll(&mut self.layer_scroll);
                        self.doc.set_status("Editing label - type text, Enter to finish", false);
                        self.sem_log
                            .log_human(ts, NID_LABEL_INPUT, "focus", "Element Label", "editing");
                    }
                }
                UiTarget::DupBtn => {
                    if self.doc.duplicate_selected() {
                        self.doc.ensure_layer_scroll(&mut self.layer_scroll);
                    }
                    self.sem_log
                        .log_human(ts, NID_DUP, "duplicate", "Element", &self.doc.status);
                }
                UiTarget::DelBtn => {
                    if self.doc.delete_selected() {
                        self.doc.ensure_layer_scroll(&mut self.layer_scroll);
                    }
                    self.sem_log
                        .log_human(ts, NID_DEL, "delete", "Element", &self.doc.status);
                }
                UiTarget::FrontBtn => {
                    if self.doc.bring_to_front() {
                        self.doc.ensure_layer_scroll(&mut self.layer_scroll);
                    }
                    self.sem_log
                        .log_human(ts, NID_FRONT, "front", "Element", &self.doc.status);
                }
                UiTarget::BackBtn => {
                    if self.doc.send_to_back() {
                        self.doc.ensure_layer_scroll(&mut self.layer_scroll);
                    }
                    self.sem_log
                        .log_human(ts, NID_BACK, "back", "Element", &self.doc.status);
                }
                UiTarget::LayerScrollUp => {
                    self.layer_scroll = self.layer_scroll.saturating_sub(1);
                    self.sem_log.log_human(
                        ts,
                        NID_LAYERS_UP,
                        "scroll",
                        "Layers List",
                        &format!("up offset={}", self.layer_scroll),
                    );
                }
                UiTarget::LayerScrollDown => {
                    let max_scroll = self
                        .doc
                        .elements
                        .len()
                        .saturating_sub(layout::MAX_VISIBLE_LAYERS);
                    self.layer_scroll = (self.layer_scroll + 1).min(max_scroll);
                    self.sem_log.log_human(
                        ts,
                        NID_LAYERS_DOWN,
                        "scroll",
                        "Layers List",
                        &format!("down offset={}", self.layer_scroll),
                    );
                }
                UiTarget::ClearBtn => {
                    self.doc.clear_all();
                    self.layer_scroll = 0;
                    self.sem_log
                        .log_human(ts, NID_CLEAR, "clear", "Drawing Canvas", "cleared");
                }
                UiTarget::ZoomOut => {
                    self.doc.zoom_out();
                    self.sem_log.log_human(
                        ts,
                        NID_ZOOM_OUT,
                        "zoom",
                        "Zoom Level",
                        &format!("{}%", self.doc.zoom_pct),
                    );
                }
                UiTarget::ZoomReset => {
                    self.doc.reset_view();
                    self.sem_log
                        .log_human(ts, NID_ZOOM_RESET, "zoom", "Zoom Level", "reset 100%");
                }
                UiTarget::ZoomIn => {
                    self.doc.zoom_in();
                    self.sem_log.log_human(
                        ts,
                        NID_ZOOM_IN,
                        "zoom",
                        "Zoom Level",
                        &format!("{}%", self.doc.zoom_pct),
                    );
                }
                UiTarget::LayerRow(row) => {
                    // Display top-most elements first
                    let len = self.doc.elements.len();
                    let rev_idx = self.layer_scroll + row;
                    if rev_idx < len {
                        let id = self.doc.elements[len - 1 - rev_idx].id;
                        let tag = self.doc.elements[len - 1 - rev_idx].kind.tag();
                        let title = String::from(self.doc.elements[len - 1 - rev_idx].display_title());
                        self.doc.select_id(Some(id));
                        self.doc.set_status(format!("Selected {} '{}'", tag, title), false);
                        self.sem_log.log_human(
                            ts,
                            NID_LAYER_ROW_BASE + (row as u32),
                            "select",
                            &format!("{} {}", tag, title),
                            &format!("id={}", id),
                        );
                    }
                }
                UiTarget::Canvas => {}
            }
        }

        fn handle_key(&mut self, vk: u16, mods: u32) -> bool {
            let ts = now_ms();
            let ctrl = (mods & MOD_CTRL) != 0;
            let shift = (mods & MOD_SHIFT) != 0;

            if ctrl {
                match vk {
                    0x5A => {
                        let changed = if shift {
                            self.doc.redo()
                        } else {
                            self.doc.undo()
                        };
                        if changed {
                            self.doc.ensure_layer_scroll(&mut self.layer_scroll);
                            self.sem_log.log_human(
                                ts,
                                if shift { NID_REDO } else { NID_UNDO },
                                if shift { "key.redo" } else { "key.undo" },
                                "Drawing Canvas",
                                &self.doc.status,
                            );
                        }
                        return changed;
                    }
                    0x59 => {
                        let changed = self.doc.redo();
                        if changed {
                            self.doc.ensure_layer_scroll(&mut self.layer_scroll);
                            self.sem_log.log_human(
                                ts,
                                NID_REDO,
                                "key.redo",
                                "Drawing Canvas",
                                &self.doc.status,
                            );
                        }
                        return changed;
                    }
                    0x44 => {
                        let changed = self.doc.duplicate_selected();
                        if changed {
                            self.doc.ensure_layer_scroll(&mut self.layer_scroll);
                            self.sem_log.log_human(
                                ts,
                                NID_DUP,
                                "key.duplicate",
                                "Element",
                                &self.doc.status,
                            );
                        }
                        return changed;
                    }
                    0x53 => {
                        self.save_scene(LogActor::Human);
                        return true;
                    }
                    0x45 => {
                        self.export_svg(LogActor::Human);
                        return true;
                    }
                    0x30 => {
                        self.doc.reset_view();
                        self.sem_log.log_human(
                            ts,
                            NID_ZOOM_RESET,
                            "key.zoom",
                            "Zoom Level",
                            "reset 100%",
                        );
                        return true;
                    }
                    0x55 | VK_BACK if self.doc.editing_label => {
                        return self.doc.clear_selected_label();
                    }
                    _ => return false,
                }
            }

            if self.doc.editing_label {
                match vk {
                    VK_ESCAPE | VK_RETURN => {
                        self.finish_label_edit_logged(ts);
                        self.doc.set_status("Label updated", true);
                        return true;
                    }
                    VK_BACK => {
                        return self.doc.backspace_label();
                    }
                    _ => {
                        if let Some(b) = vk_to_ascii(vk, mods) {
                            if (0x20..=0x7E).contains(&b) {
                                return self.doc.append_label_char(b as char);
                            }
                        }
                        return false;
                    }
                }
            }

            let step = if self.doc.snap_grid { GRID_STEP } else { 8 };
            match vk {
                VK_ESCAPE => {
                    self.doc.drag = None;
                    if self.doc.tool != Tool::Select {
                        self.doc.tool = Tool::Select;
                    } else {
                        self.doc.select_id(None);
                    }
                    self.doc.set_status("Select mode", false);
                    self.sem_log.log_human(
                        ts,
                        NID_CANVAS,
                        "key.escape",
                        "Drawing Canvas",
                        "select mode",
                    );
                    true
                }
                VK_RETURN | VK_F2 => {
                    if self.doc.selected.is_none() {
                        if let Some(first) = self.doc.elements.first() {
                            let id = first.id;
                            self.doc.select_id(Some(id));
                        }
                    }
                    if self.doc.selected.is_some() {
                        self.doc.set_editing_label(true);
                        self.doc.ensure_layer_scroll(&mut self.layer_scroll);
                        self.doc.set_status("Editing label - type text, Enter to finish", false);
                        self.sem_log.log_human(
                            ts,
                            NID_LABEL_INPUT,
                            "key.edit_label",
                            "Element Label",
                            "start",
                        );
                        true
                    } else {
                        false
                    }
                }
                VK_TAB => {
                    if shift {
                        self.doc.cycle_selection_prev();
                    } else {
                        self.doc.cycle_selection();
                    }
                    self.doc.ensure_layer_scroll(&mut self.layer_scroll);
                    let detail = self
                        .doc
                        .selected_element()
                        .map(|e| format!("id={} {}", e.id, e.display_title()))
                        .unwrap_or_else(|| String::from("none"));
                    self.sem_log
                        .log_human(ts, NID_CANVAS, "key.select", "Drawing Canvas", &detail);
                    true
                }
                VK_PRIOR => {
                    self.layer_scroll = self.layer_scroll.saturating_sub(1);
                    self.sem_log.log_human(
                        ts,
                        NID_LAYERS_LIST,
                        "key.scroll",
                        "Layers List",
                        &format!("up offset={}", self.layer_scroll),
                    );
                    true
                }
                VK_NEXT => {
                    let max_scroll = self
                        .doc
                        .elements
                        .len()
                        .saturating_sub(layout::MAX_VISIBLE_LAYERS);
                    self.layer_scroll = (self.layer_scroll + 1).min(max_scroll);
                    self.sem_log.log_human(
                        ts,
                        NID_LAYERS_LIST,
                        "key.scroll",
                        "Layers List",
                        &format!("down offset={}", self.layer_scroll),
                    );
                    true
                }
                VK_DELETE | VK_BACK => {
                    let changed = self.doc.delete_selected();
                    if changed {
                        self.doc.ensure_layer_scroll(&mut self.layer_scroll);
                        self.sem_log.log_human(
                            ts,
                            NID_DEL,
                            "key.delete",
                            "Element",
                            &self.doc.status,
                        );
                    }
                    changed
                }
                VK_LEFT => {
                    let ok = self.doc.nudge_selected(-step, 0);
                    if ok {
                        self.sem_log.log_human(
                            ts,
                            NID_CANVAS,
                            "key.nudge",
                            "Drawing Canvas",
                            &format!("dx={}", -step),
                        );
                    }
                    ok
                }
                VK_RIGHT => {
                    let ok = self.doc.nudge_selected(step, 0);
                    if ok {
                        self.sem_log.log_human(
                            ts,
                            NID_CANVAS,
                            "key.nudge",
                            "Drawing Canvas",
                            &format!("dx={}", step),
                        );
                    }
                    ok
                }
                VK_UP => {
                    let ok = self.doc.nudge_selected(0, -step);
                    if ok {
                        self.sem_log.log_human(
                            ts,
                            NID_CANVAS,
                            "key.nudge",
                            "Drawing Canvas",
                            &format!("dy={}", -step),
                        );
                    }
                    ok
                }
                VK_DOWN => {
                    let ok = self.doc.nudge_selected(0, step);
                    if ok {
                        self.sem_log.log_human(
                            ts,
                            NID_CANVAS,
                            "key.nudge",
                            "Drawing Canvas",
                            &format!("dy={}", step),
                        );
                    }
                    ok
                }
                _ => {
                    let Some(ch) = vk_to_ascii(vk, mods) else {
                        return false;
                    };
                    match ch.to_ascii_lowercase() {
                        b'1' | b'v' => self.handle_ui_click(UiTarget::Tool(0)),
                        b'2' | b'r' => self.handle_ui_click(UiTarget::Tool(1)),
                        b'3' | b'o' => self.handle_ui_click(UiTarget::Tool(2)),
                        b'4' | b'd' => self.handle_ui_click(UiTarget::Tool(3)),
                        b'5' | b'l' => self.handle_ui_click(UiTarget::Tool(4)),
                        b'6' | b'a' => self.handle_ui_click(UiTarget::Tool(5)),
                        b'7' | b't' => self.handle_ui_click(UiTarget::Tool(6)),
                        b'g' => self.handle_ui_click(UiTarget::GridToggle),
                        b's' => self.handle_ui_click(UiTarget::SnapToggle),
                        b'w' => self.handle_ui_click(UiTarget::CanvasThemeToggle),
                        b'p' => self.handle_ui_click(UiTarget::PresetCycle),
                        b'e' => self.export_svg(LogActor::Human),
                        b'0' => {
                            self.doc.reset_view();
                            self.sem_log.log_human(
                                ts,
                                NID_ZOOM_RESET,
                                "key.zoom",
                                "Zoom Level",
                                "reset 100%",
                            );
                        }
                        b'[' => {
                            if self.doc.send_to_back() {
                                self.doc.ensure_layer_scroll(&mut self.layer_scroll);
                                self.sem_log.log_human(
                                    ts,
                                    NID_BACK,
                                    "key.back",
                                    "Element",
                                    "sent to back",
                                );
                            }
                        }
                        b']' => {
                            if self.doc.bring_to_front() {
                                self.doc.ensure_layer_scroll(&mut self.layer_scroll);
                                self.sem_log.log_human(
                                    ts,
                                    NID_FRONT,
                                    "key.front",
                                    "Element",
                                    "brought to front",
                                );
                            }
                        }
                        b'+' | b'=' => {
                            self.doc.zoom_in();
                            self.sem_log.log_human(
                                ts,
                                NID_ZOOM_IN,
                                "key.zoom",
                                "Zoom Level",
                                &format!("{}%", self.doc.zoom_pct),
                            );
                        }
                        b'-' => {
                            self.doc.zoom_out();
                            self.sem_log.log_human(
                                ts,
                                NID_ZOOM_OUT,
                                "key.zoom",
                                "Zoom Level",
                                &format!("{}%", self.doc.zoom_pct),
                            );
                        }
                        _ => return false,
                    }
                    true
                }
            }
        }

        fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
            if self.doc.drag.is_some() {
                return if self.doc.tool == Tool::Select {
                    CURSOR_SIZEALL
                } else {
                    CURSOR_CROSS
                };
            }
            match layout::hit_ui(x, y, self.visible_layer_count()) {
                Some(UiTarget::LabelInput) => CURSOR_IBEAM,
                Some(UiTarget::Canvas) => {
                    if self.doc.tool != Tool::Select {
                        CURSOR_CROSS
                    } else if self.doc.hit_handle(x, y).is_some() || self.doc.hit_element(x, y).is_some() {
                        CURSOR_SIZEALL
                    } else {
                        CURSOR_ARROW
                    }
                }
                Some(_) => CURSOR_HAND,
                None => CURSOR_ARROW,
            }
        }

        fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow) {
            let mut surf = client.surface_mut(win);
            let appearance = desktop_theme();
            let p = appearance.palette();

            let title = if self.doc.dirty {
                "DrawBoard - Vector Whiteboard *"
            } else {
                "DrawBoard - Vector Whiteboard"
            };
            widgets::draw_window_frame_themed(&mut surf, &self.font, title, win.active, true, appearance);

            self.draw_toolbar(&mut surf, p);
            self.draw_sidebar(&mut surf, p);
            self.draw_canvas(&mut surf, p);
            self.draw_status_bar(&mut surf, p);

            drop(surf);
            let _ = client.commit_full(win);
            self.publish_semantic(client, win);
        }

        fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
            surf.fill_rect(TOOLBAR_RECT, c(p.bar));
            surf.fill_rect(
                Rect::new(TOOLBAR_RECT.left, TOOLBAR_RECT.bottom - 1, TOOLBAR_RECT.right, TOOLBAR_RECT.bottom),
                c(p.line),
            );

            // 7 Excalidraw-style vector tool buttons
            for (i, tool) in Tool::ALL.iter().copied().enumerate() {
                let r = layout::tool_rect(i);
                let active = self.doc.tool == tool;
                let hovered = self.hover == Some(UiTarget::Tool(i));
                let bg = if active {
                    c(p.selection)
                } else if hovered {
                    c(p.raised)
                } else {
                    c(p.surface)
                };
                let border = if active || hovered { c(p.accent) } else { c(p.line) };
                let ink = if active { c(p.on_selection) } else { c(p.text) };
                surf.fill_rounded_rect(r, 5, bg);
                surf.draw_rounded_outline(r, 5, border);
                raster::draw_tool_icon(
                    surf,
                    Rect::new(r.left + 2, r.top, r.right - 11, r.bottom - 2),
                    tool,
                    ink,
                );

                // Tiny shortcut number 1..7 in bottom-right, cleanly inset from rounded corner
                let num = [b'1' + (i as u8)];
                let num_s = core::str::from_utf8(&num).unwrap_or("");
                let num_col = if active { c(p.on_selection) } else { c(p.muted) };
                let num_clip = Rect::new(r.left + 2, r.top + 2, r.right - 2, r.bottom - 2);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    10,
                    r.right - 11,
                    r.bottom - 17,
                    num_s,
                    num_col,
                    num_clip,
                );
            }

            // Vertical divider
            surf.fill_rect(Rect::from_xywh(290, TOOLBAR_RECT.top + 7, 1, 24), c(p.line));

            // Action pills
            self.draw_pill(
                surf,
                layout::undo_rect(),
                "Undo",
                false,
                !self.doc.undo_stack.is_empty(),
                self.hover == Some(UiTarget::Undo),
                p,
            );
            self.draw_pill(
                surf,
                layout::redo_rect(),
                "Redo",
                false,
                !self.doc.redo_stack.is_empty(),
                self.hover == Some(UiTarget::Redo),
                p,
            );
            self.draw_pill(
                surf,
                layout::grid_rect(),
                "Grid",
                self.doc.show_grid,
                true,
                self.hover == Some(UiTarget::GridToggle),
                p,
            );
            self.draw_pill(
                surf,
                layout::snap_rect(),
                "Snap",
                self.doc.snap_grid,
                true,
                self.hover == Some(UiTarget::SnapToggle),
                p,
            );
            self.draw_pill(
                surf,
                layout::theme_rect(),
                self.doc.canvas_theme.label(),
                self.doc.canvas_theme == CanvasTheme::Paper,
                true,
                self.hover == Some(UiTarget::CanvasThemeToggle),
                p,
            );
            self.draw_pill(
                surf,
                layout::preset_rect(),
                self.doc.preset.label(),
                false,
                true,
                self.hover == Some(UiTarget::PresetCycle),
                p,
            );
            self.draw_pill(
                surf,
                layout::save_rect(),
                "Save",
                false,
                true,
                self.hover == Some(UiTarget::SaveBtn),
                p,
            );

            // Primary Export SVG button
            let svg_r = layout::export_svg_rect();
            let svg_hover = self.hover == Some(UiTarget::ExportSvgBtn);
            let svg_bg = if svg_hover { theme::ACCENT } else { c(p.selection) };
            surf.fill_rounded_rect(svg_r, 5, svg_bg);
            surf.draw_rounded_outline(svg_r, 5, c(p.accent));
            let label = "Export SVG";
            let tw = fonts::text_width(Weight::Bold, 12, label);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                svg_r.left + (svg_r.width() - tw) / 2,
                svg_r.top + (svg_r.height() - FONT_H) / 2,
                label,
                c(p.on_selection),
                svg_r,
            );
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
            surf.fill_rounded_rect(rect, 5, bg);
            surf.draw_rounded_outline(rect, 5, border);
            let tw = fonts::text_width(Weight::Regular, 12, label);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                rect.left + ((rect.width() - tw) / 2).max(2),
                rect.top + (rect.height() - FONT_H) / 2,
                label,
                ink,
                rect,
            );
        }

        fn draw_sidebar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
            surf.fill_rect(SIDEBAR_RECT, c(p.surface));
            surf.fill_rect(
                Rect::new(SIDEBAR_RECT.right - 1, SIDEBAR_RECT.top, SIDEBAR_RECT.right, SIDEBAR_RECT.bottom),
                c(p.line),
            );

            // Section 1: Stroke color
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                12,
                layout::WORK_TOP + 6,
                "STROKE COLOR",
                c(p.muted),
                SIDEBAR_RECT,
            );
            for i in 0..layout::SWATCH_COUNT {
                let r = layout::stroke_swatch_rect(i);
                let col = stroke_color(i as u8, self.doc.canvas_theme);
                let sel = self.doc.active_stroke as usize == i;
                let hov = self.hover == Some(UiTarget::StrokeSwatch(i));
                surf.fill_rounded_rect(r, 5, col);
                if sel {
                    surf.draw_rounded_outline(
                        Rect::new(r.left - 2, r.top - 2, r.right + 2, r.bottom + 2),
                        6,
                        c(p.accent),
                    );
                } else if hov {
                    surf.draw_rounded_outline(r, 5, c(p.text));
                } else {
                    let outline = if i == 0 && self.doc.canvas_theme == CanvasTheme::Paper {
                        c(p.muted)
                    } else {
                        c(p.line)
                    };
                    surf.draw_rounded_outline(r, 5, outline);
                }
            }

            // Section 2: Fill tint
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                12,
                layout::WORK_TOP + 56,
                "BACKGROUND FILL",
                c(p.muted),
                SIDEBAR_RECT,
            );
            for i in 0..layout::SWATCH_COUNT {
                let r = layout::fill_swatch_rect(i);
                let sel = self.doc.active_fill as usize == i;
                let hov = self.hover == Some(UiTarget::FillSwatch(i));
                if let Some(fc) = fill_color(i as u8, self.doc.canvas_theme) {
                    surf.fill_rounded_rect(r, 5, fc);
                } else {
                    surf.fill_rounded_rect(r, 5, c(p.inset));
                    raster::draw_line(
                        surf,
                        r.left + 4,
                        r.bottom - 5,
                        r.right - 5,
                        r.top + 4,
                        c(p.danger),
                        2,
                        false,
                        255,
                        r,
                    );
                }
                if sel {
                    surf.draw_rounded_outline(
                        Rect::new(r.left - 2, r.top - 2, r.right + 2, r.bottom + 2),
                        6,
                        c(p.accent),
                    );
                } else if hov {
                    surf.draw_rounded_outline(r, 5, c(p.text));
                } else {
                    surf.draw_rounded_outline(r, 5, c(p.line));
                }
            }

            // Section 3: Stroke Width & Style
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                12,
                layout::WORK_TOP + 105,
                "STROKE & STYLE",
                c(p.muted),
                SIDEBAR_RECT,
            );
            for (slot, lbl) in [(0, "1px"), (1, "2px"), (2, "3px")] {
                let w = (slot as u8) + 1;
                self.draw_pill(
                    surf,
                    layout::width_btn_rect(slot),
                    lbl,
                    self.doc.active_width == w,
                    true,
                    self.hover == Some(UiTarget::WidthBtn(w)),
                    p,
                );
            }
            for (slot, st) in StrokeStyle::ALL.iter().copied().enumerate() {
                self.draw_pill(
                    surf,
                    layout::style_btn_rect(slot),
                    st.label(),
                    self.doc.active_style == st,
                    true,
                    self.hover == Some(UiTarget::StyleBtn(slot)),
                    p,
                );
            }

            // Divider
            surf.fill_rect(Rect::from_xywh(12, layout::WORK_TOP + 183, 173, 1), c(p.line));

            // Section 4: Selected Label & Actions
            let hdr_txt = if self.doc.editing_label {
                "LABEL (TYPING...)"
            } else {
                "ELEMENT LABEL"
            };
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                12,
                layout::WORK_TOP + 186,
                hdr_txt,
                if self.doc.editing_label { c(p.accent) } else { c(p.muted) },
                SIDEBAR_RECT,
            );

            let input_r = layout::label_input_rect();
            let sel_label = self
                .doc
                .selected_element()
                .map(|e| e.label.as_str())
                .unwrap_or("(no selection)");
            let input_bg = if self.doc.editing_label {
                c(p.raised)
            } else {
                c(p.inset)
            };
            surf.fill_rounded_rect(input_r, 5, input_bg);
            if self.doc.editing_label {
                surf.draw_rounded_outline(
                    Rect::new(input_r.left - 1, input_r.top - 1, input_r.right + 1, input_r.bottom + 1),
                    6,
                    c(p.accent),
                );
                surf.draw_rounded_outline(input_r, 5, c(p.accent));
            } else {
                let border = if self.hover == Some(UiTarget::LabelInput) {
                    c(p.accent)
                } else {
                    c(p.line)
                };
                surf.draw_rounded_outline(input_r, 5, border);
            }
            let inner = Rect::new(input_r.left + 7, input_r.top + 2, input_r.right - 7, input_r.bottom - 2);
            let show_placeholder = self.doc.selected.is_some() && sel_label.is_empty();
            let display_txt = if show_placeholder {
                if self.doc.editing_label {
                    "Type label..."
                } else {
                    "(click or Enter)"
                }
            } else {
                sel_label
            };
            let txt_col = if self.doc.selected.is_some() && !show_placeholder {
                c(p.text)
            } else {
                c(p.muted)
            };
            let end_x = fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                inner.left,
                input_r.top + (input_r.height() - FONT_H) / 2,
                display_txt,
                txt_col,
                inner,
            );
            if self.doc.editing_label {
                let caret_x = if show_placeholder {
                    inner.left
                } else {
                    end_x.min(inner.right - 2)
                };
                surf.fill_rect(Rect::from_xywh(caret_x, input_r.top + 5, 2, input_r.height() - 10), c(p.accent));
            }

            let has_sel = self.doc.selected.is_some();
            self.draw_pill(surf, layout::dup_btn_rect(), "Dup", false, has_sel, self.hover == Some(UiTarget::DupBtn), p);
            self.draw_pill(surf, layout::del_btn_rect(), "Del", false, has_sel, self.hover == Some(UiTarget::DelBtn), p);
            self.draw_pill(surf, layout::front_btn_rect(), "Top", false, has_sel, self.hover == Some(UiTarget::FrontBtn), p);
            self.draw_pill(surf, layout::back_btn_rect(), "Bot", false, has_sel, self.hover == Some(UiTarget::BackBtn), p);

            // Section 5: Layers list
            surf.fill_rect(Rect::from_xywh(12, layout::WORK_TOP + 262, 173, 1), c(p.line));
            let total = self.doc.elements.len();
            let max_scroll = total.saturating_sub(layout::MAX_VISIBLE_LAYERS);
            let scroll = self.layer_scroll.min(max_scroll);
            let layer_hdr = format!("LAYERS ({})", total);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                12,
                layout::WORK_TOP + 269,
                &layer_hdr,
                c(p.muted),
                layout::layers_header_rect(),
            );
            self.draw_pill(
                surf,
                layout::layer_scroll_up_rect(),
                "^",
                false,
                scroll > 0,
                self.hover == Some(UiTarget::LayerScrollUp),
                p,
            );
            self.draw_pill(
                surf,
                layout::layer_scroll_down_rect(),
                "v",
                false,
                scroll + layout::MAX_VISIBLE_LAYERS < total,
                self.hover == Some(UiTarget::LayerScrollDown),
                p,
            );
            self.draw_pill(
                surf,
                layout::clear_btn_rect(),
                "Clear",
                false,
                total > 0,
                self.hover == Some(UiTarget::ClearBtn),
                p,
            );

            let visible = self.visible_layer_count();
            for row in 0..visible {
                let idx = total - 1 - (scroll + row);
                let el = &self.doc.elements[idx];
                let r = layout::layer_row_rect(row);
                let is_sel = self.doc.selected == Some(el.id);
                let is_hov = self.hover == Some(UiTarget::LayerRow(row));
                if is_sel {
                    surf.fill_rounded_rect(r, 4, c(p.selection));
                } else if is_hov {
                    surf.fill_rounded_rect(r, 4, c(p.raised));
                }

                // Color swatch dot
                let dot_col = stroke_color(el.stroke_idx, self.doc.canvas_theme);
                surf.fill_circle(r.left + 9, r.top + r.height() / 2, 4, dot_col, r);

                // Kind tag
                let tag_col = if is_sel { c(p.on_selection) } else { c(p.muted) };
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Bold,
                    12,
                    r.left + 18,
                    r.top + (r.height() - FONT_H) / 2,
                    el.kind.tag(),
                    tag_col,
                    r,
                );

                // Title
                let name_col = if is_sel { c(p.on_selection) } else { c(p.text) };
                let name_clip = Rect::new(r.left + 50, r.top, r.right - 4, r.bottom);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    12,
                    r.left + 50,
                    r.top + (r.height() - FONT_H) / 2,
                    el.display_title(),
                    name_col,
                    name_clip,
                );
            }

            // Crisp proportional scrollbar indicator when more than MAX_VISIBLE_LAYERS exist
            if total > layout::MAX_VISIBLE_LAYERS {
                let track = layout::layer_scrollbar_rect();
                surf.fill_rounded_rect(track, 2, c(p.inset));
                let track_h = track.height();
                let thumb_h = ((track_h * (layout::MAX_VISIBLE_LAYERS as i32)) / (total as i32)).clamp(20, track_h);
                let travel = (track_h - thumb_h).max(0);
                let thumb_y = if max_scroll > 0 {
                    track.top + (travel * (scroll as i32)) / (max_scroll as i32)
                } else {
                    track.top
                };
                surf.fill_rounded_rect(
                    Rect::from_xywh(track.left, thumb_y, track.width(), thumb_h),
                    2,
                    c(p.accent),
                );
            }
        }

        fn draw_canvas(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
            raster::paint_canvas_geometry(surf, &self.doc);

            let clip = CANVAS_RECT.intersect(surf.bounds());
            let label_ink = if self.doc.canvas_theme == CanvasTheme::Dark {
                Color::rgb(241, 246, 252)
            } else {
                Color::rgb(20, 30, 48)
            };

            // Render crisp labels for all elements
            for el in &self.doc.elements {
                if el.label.is_empty() {
                    continue;
                }
                match el.kind {
                    ShapeKind::Text => {
                        let (sx, sy) = self.doc.world_to_screen(el.x, el.y);
                        let col = stroke_color(el.stroke_idx, self.doc.canvas_theme);
                        let px = if self.doc.zoom_pct >= 125 { 16 } else { 14 };
                        fonts::draw_text(
                            surf,
                            &self.font,
                            Weight::Bold,
                            px,
                            sx + 4,
                            sy + 4,
                            &el.label,
                            col,
                            clip,
                        );
                    }
                    ShapeKind::Line | ShapeKind::Arrow => {
                        let (x0, y0) = self.doc.world_to_screen(el.x, el.y);
                        let (x1, y1) = self.doc.world_to_screen(el.x + el.w, el.y + el.h);
                        let mx = (x0 + x1) / 2;
                        let my = (y0 + y1) / 2;
                        let tw = fonts::text_width(Weight::Bold, 12, &el.label);
                        let pill = Rect::from_xywh(mx - tw / 2 - 5, my - 10, tw + 10, 19).intersect(clip);
                        if !pill.is_empty() {
                            surf.fill_rounded_rect(pill, 4, self.doc.canvas_theme.bg());
                            let col = stroke_color(el.stroke_idx, self.doc.canvas_theme);
                            fonts::draw_text(
                                surf,
                                &self.font,
                                Weight::Bold,
                                12,
                                mx - tw / 2,
                                my - 8,
                                &el.label,
                                col,
                                clip,
                            );
                        }
                    }
                    ShapeKind::Rect | ShapeKind::Ellipse | ShapeKind::Diamond => {
                        let r = self.doc.world_rect_to_screen(el.world_bounds());
                        let inner = Rect::new(r.left + 6, r.top + 4, r.right - 6, r.bottom - 4).intersect(clip);
                        if inner.is_empty() {
                            continue;
                        }
                        let px = if el.kind == ShapeKind::Diamond { 12 } else { 14 };
                        let tw = fonts::text_width(Weight::Bold, px, &el.label);
                        let tx = (r.left + r.right - tw) / 2;
                        let ty = (r.top + r.bottom - FONT_H) / 2;
                        fonts::draw_text(
                            surf,
                            &self.font,
                            Weight::Bold,
                            px,
                            tx.max(inner.left),
                            ty,
                            &el.label,
                            label_ink,
                            inner,
                        );
                    }
                }
            }

            // Floating bottom-right Zoom pill overlay inside the canvas
            let z_bar = Rect::new(
                layout::zoom_out_rect().left - 2,
                layout::zoom_out_rect().top - 2,
                layout::zoom_in_rect().right + 2,
                layout::zoom_in_rect().bottom + 2,
            );
            surf.fill_rounded_rect(z_bar, 6, c(p.bar));
            surf.draw_rounded_outline(z_bar, 6, c(p.line));
            self.draw_pill(surf, layout::zoom_out_rect(), "-", false, self.doc.zoom_pct > 75, self.hover == Some(UiTarget::ZoomOut), p);
            let z_txt = format!("{}%", self.doc.zoom_pct);
            self.draw_pill(
                surf,
                layout::zoom_label_rect(),
                &z_txt,
                false,
                true,
                self.hover == Some(UiTarget::ZoomReset),
                p,
            );
            self.draw_pill(surf, layout::zoom_in_rect(), "+", false, self.doc.zoom_pct < 150, self.hover == Some(UiTarget::ZoomIn), p);
        }

        fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
            surf.fill_rect(STATUS_RECT, c(p.bar));
            surf.fill_rect(
                Rect::new(STATUS_RECT.left, STATUS_RECT.top, STATUS_RECT.right, STATUS_RECT.top + 1),
                c(p.line),
            );

            let ty = STATUS_RECT.top + (STATUS_RECT.height() - FONT_H) / 2 + 1;
            let sel_info = match self.doc.selected_element() {
                Some(el) => format!(
                    "Tool: {}  |  {} objs  |  Sel: {} ({},{} {}x{})",
                    self.doc.tool.name(),
                    self.doc.elements.len(),
                    el.kind.tag(),
                    el.x,
                    el.y,
                    el.w,
                    el.h
                ),
                None => format!(
                    "Tool: {}  |  {} objs  |  Keys: 1-7 tools, F2 label, G grid, P preset",
                    self.doc.tool.name(),
                    self.doc.elements.len()
                ),
            };
            let left_clip = layout::status_left_rect();
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                STATUS_RECT.left + 10,
                ty,
                &sel_info,
                c(p.muted),
                left_clip,
            );

            // Right status toast
            let msg_col = if self.doc.status_is_ok { theme::SUCCESS } else { c(p.accent) };
            let right_clip = layout::status_right_rect();
            let mw = fonts::text_width(Weight::Regular, 12, &self.doc.status);
            let mx = (STATUS_RECT.right - 12 - mw).max(right_clip.left + 3);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                mx,
                ty,
                &self.doc.status,
                msg_col,
                right_clip,
            );
        }
    }

    fn ensure_app_dir() {
        let _ = syscall::mkdir(b"/home/.appdata");
        let _ = syscall::mkdir(APP_DIR.as_bytes());
    }

    fn write_text_file(path: &str, data: &[u8]) -> bool {
        ensure_app_dir();
        let Ok(fd) = syscall::open(
            path.as_bytes(),
            abi::O_CREAT | abi::O_WRONLY | abi::O_TRUNC,
        ) else {
            return false;
        };
        let res = userlib::io::write_all(fd, data).is_ok();
        let _ = syscall::close(fd);
        res
    }

    fn read_text_file(path: &str) -> Option<String> {
        let fd = syscall::open(path.as_bytes(), abi::O_RDONLY).ok()?;
        let mut out = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
            match syscall::read(fd, &mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    if out.len().saturating_add(n) > 131_072 {
                        break;
                    }
                    out.extend_from_slice(&chunk[..n]);
                }
                Err(_) => {
                    let _ = syscall::close(fd);
                    return None;
                }
            }
        }
        let _ = syscall::close(fd);
        String::from_utf8(out).ok()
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
            WIN_W,
            WIN_H,
            WS_VISIBLE,
            0,
            "DrawBoard",
        ) else {
            return 2;
        };

        let mut app = App::new();
        app.draw(&mut client, &mut win);
        let _ = app.sem_log.flush_to_os(&mut client, win.wid);
        let mut last_win_pos = (win.x, win.y);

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
                    UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            app.win_drag = None;
                            app.doc.drag = None;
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
                    UiEvent::SemanticAct(act) => {
                        let pre_tree = semantic::build_semantic_tree(&app.doc, app.layer_scroll);
                        let mut effect = SemanticEffect::None;
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut app.sem_log,
                            now_ms(),
                            Some(&pre_tree),
                            |nid, action| {
                                let (outcome, eff) = semantic::handle_semantic_act_with_effect(
                                    &mut app.doc,
                                    &mut app.layer_scroll,
                                    nid,
                                    action,
                                );
                                effect = eff;
                                outcome
                            },
                        );
                        match effect {
                            SemanticEffect::SaveScene => app.save_scene(LogActor::Agent),
                            SemanticEffect::ExportSvg => app.export_svg(LogActor::Agent),
                            SemanticEffect::None => {}
                        }
                        if mutated {
                            redraw = true;
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN => {
                            let ts = now_ms();
                            if p.buttons & MK_LBUTTON != 0 {
                                if win.close_btn_rect().contains_point(p.x, p.y) {
                                    app.log_exit(&mut client, win.wid, "close_button");
                                    let _ = client.destroy_window(win.wid);
                                    return 0;
                                }
                                if win.is_in_titlebar(p.x, p.y) {
                                    app.win_drag = Some((p.x, p.y));
                                    continue;
                                }
                                let hit = layout::hit_ui(p.x, p.y, app.visible_layer_count());
                                match hit {
                                    Some(UiTarget::Canvas) => {
                                        app.finish_label_edit_logged(ts);
                                        let was_text_tool = app.doc.tool == Tool::Text;
                                        let prev_selected = app.doc.selected;
                                        let count_before = app.doc.elements.len();
                                        app.doc.begin_canvas_press(p.x, p.y, false);
                                        app.doc.ensure_layer_scroll(&mut app.layer_scroll);
                                        if was_text_tool {
                                            if app.doc.elements.len() > count_before {
                                                if let Some(el) = app.doc.selected_element() {
                                                    app.sem_log.log_human(
                                                        ts,
                                                        NID_CANVAS,
                                                        "draw.commit",
                                                        "text",
                                                        &format!("id={} ({},{})", el.id, el.x, el.y),
                                                    );
                                                }
                                            } else {
                                                app.sem_log.log_error(
                                                    ts,
                                                    NID_CANVAS,
                                                    "draw.limit",
                                                    "text",
                                                    "element limit reached (96)",
                                                );
                                            }
                                        } else if prev_selected.is_some()
                                            && app.doc.selected.is_none()
                                            && app.doc.drag.is_none()
                                        {
                                            app.sem_log.log_human(
                                                ts,
                                                NID_CANVAS,
                                                "deselect",
                                                "Drawing Canvas",
                                                "none",
                                            );
                                        }
                                        redraw = true;
                                    }
                                    Some(target) => {
                                        app.handle_ui_click(target);
                                        redraw = true;
                                    }
                                    None => {
                                        app.finish_label_edit_logged(ts);
                                        redraw = true;
                                    }
                                }
                            } else if p.buttons & MK_MBUTTON != 0 && CANVAS_RECT.contains_point(p.x, p.y) {
                                app.finish_label_edit_logged(ts);
                                app.doc.begin_canvas_press(p.x, p.y, true);
                                redraw = true;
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
                                redraw |= app.doc.update_canvas_drag(p.x, p.y);
                            } else {
                                let nh = layout::hit_ui(p.x, p.y, app.visible_layer_count());
                                if nh != app.hover {
                                    app.hover = nh;
                                    redraw = true;
                                }
                            }
                            let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                        }
                        POINTER_KIND_UP => {
                            app.win_drag = None;
                            if let Some(drag_op) = app.doc.drag.clone() {
                                let ts = now_ms();
                                let count_before = app.doc.elements.len();
                                redraw |= app.doc.finish_canvas_drag();
                                app.doc.ensure_layer_scroll(&mut app.layer_scroll);
                                match drag_op {
                                    DragOp::Creating { kind, .. } => {
                                        if app.doc.elements.len() > count_before {
                                            if let Some(el) = app.doc.selected_element() {
                                                app.sem_log.log_human(
                                                    ts,
                                                    NID_CANVAS,
                                                    "draw.commit",
                                                    kind.code(),
                                                    &format!(
                                                        "id={} ({},{}) {}x{}",
                                                        el.id, el.x, el.y, el.w, el.h
                                                    ),
                                                );
                                            }
                                        } else {
                                            app.sem_log.log_error(
                                                ts,
                                                NID_CANVAS,
                                                "draw.limit",
                                                kind.code(),
                                                "element limit reached (96)",
                                            );
                                        }
                                    }
                                    DragOp::Moving {
                                        id,
                                        snapshot_taken,
                                        ..
                                    } => {
                                        if let Some(el) =
                                            app.doc.elements.iter().find(|e| e.id == id)
                                        {
                                            if snapshot_taken {
                                                app.sem_log.log_human(
                                                    ts,
                                                    NID_CANVAS,
                                                    "move.commit",
                                                    el.kind.code(),
                                                    &format!("id={} ({},{})", el.id, el.x, el.y),
                                                );
                                            } else {
                                                app.sem_log.log_human(
                                                    ts,
                                                    NID_CANVAS,
                                                    "select",
                                                    el.display_title(),
                                                    &format!("id={}", el.id),
                                                );
                                            }
                                        }
                                    }
                                    DragOp::Resizing {
                                        id,
                                        snapshot_taken: true,
                                        ..
                                    } => {
                                        if let Some(el) =
                                            app.doc.elements.iter().find(|e| e.id == id)
                                        {
                                            app.sem_log.log_human(
                                                ts,
                                                NID_CANVAS,
                                                "resize.commit",
                                                el.kind.code(),
                                                &format!("id={} {}x{}", el.id, el.w, el.h),
                                            );
                                        }
                                    }
                                    DragOp::Resizing {
                                        snapshot_taken: false,
                                        ..
                                    } => {}
                                    DragOp::Panning { .. } => {
                                        app.sem_log.log_human(
                                            ts,
                                            NID_CANVAS,
                                            "pan.commit",
                                            "Drawing Canvas",
                                            &format!("({},{})", app.doc.pan_x, app.doc.pan_y),
                                        );
                                    }
                                }
                            }
                            let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                        }
                        POINTER_KIND_WHEEL => {
                            let ts = now_ms();
                            if SIDEBAR_RECT.contains_point(p.x, p.y) {
                                let max_scroll = app
                                    .doc
                                    .elements
                                    .len()
                                    .saturating_sub(layout::MAX_VISIBLE_LAYERS);
                                if p.wheel < 0 {
                                    app.layer_scroll = (app.layer_scroll + 1).min(max_scroll);
                                } else if p.wheel > 0 {
                                    app.layer_scroll = app.layer_scroll.saturating_sub(1);
                                }
                                app.sem_log.log_human(
                                    ts,
                                    NID_LAYERS_LIST,
                                    "wheel.scroll",
                                    "Layers List",
                                    &format!("offset={}", app.layer_scroll),
                                );
                                redraw = true;
                            } else if CANVAS_RECT.contains_point(p.x, p.y) {
                                if p.wheel > 0 {
                                    app.doc.zoom_in();
                                } else if p.wheel < 0 {
                                    app.doc.zoom_out();
                                }
                                app.sem_log.log_human(
                                    ts,
                                    NID_CANVAS,
                                    "wheel.zoom",
                                    "Drawing Canvas",
                                    &format!("{}%", app.doc.zoom_pct),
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
                app.draw(&mut client, &mut win);
                last_win_pos = (win.x, win.y);
            } else if (win.x, win.y) != last_win_pos {
                app.publish_semantic(&mut client, &win);
                last_win_pos = (win.x, win.y);
            }
            let _ = app.sem_log.flush_to_os(&mut client, win.wid);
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
        let doc = engine::Document::new();
        let mut scroll = 0usize;
        doc.ensure_layer_scroll(&mut scroll);
        println!("{}", semantic::schema_json(&doc, scroll));
    }
}
