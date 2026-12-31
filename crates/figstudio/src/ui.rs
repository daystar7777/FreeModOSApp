//! FigStudio Pro — Native FreeModOS `uitk` UI/UX Design & Interactive Prototyping Studio UI,
//! live infinite canvas, Auto-Layout badges, cyan prototype flow arrows, Prototype Preview
//! player, live CSS inspector, and OS event loop.

use alloc::{boxed::Box, format, string::String, vec, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{Color, Font8x16, PixelFormat, Rect, Surface, SurfaceMut, FONT_H};
use studio_io::NativeFs;
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    theme, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_CROSS, CURSOR_HAND, CURSOR_IBEAM, CURSOR_SIZEALL,
    KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
    POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT,
    VK_UP, WS_VISIBLE,
};

use crate::engine::{now_ms, AlignKind, Document, FocusField, InspectorTab, StudioMode, ToolKind};
use crate::layout::{
    self, UiTarget, INSPECTOR_RECT, LEFT_RAIL_RECT, MAX_VISIBLE_FILES, MAX_VISIBLE_LAYERS,
    MAX_VISIBLE_LINK_TARGETS, MAX_VISIBLE_SCREENS, STATUS_RECT, TOOLBAR_RECT, VIEWPORT_RECT,
    WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{
    node_world_rect, token_color, AutoLayoutMode, ComponentKind, FramePreset, NodeKind,
    DESIGN_TOKENS, TOKEN_COUNT,
};
use crate::render::{
    draw_compact_text, draw_flow_arrow, fit_compact_ellipsis, measure_compact_text,
    render_node_box, CompactFontSize, SurfaceTarget,
};
use crate::semantic::{self, NID_APP_CTL, NID_CANVAS, NID_FILE_PATH, NID_LAYERS_LIST, NID_NODE_TEXT};

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

fn fit_uitk_ellipsis(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 0 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let ell = "...";
    let ell_w = fonts::text_width(weight, px, ell);
    if ell_w >= max_w {
        let mut out = String::new();
        for ch in text.chars() {
            out.push(ch);
            if fonts::text_width(weight, px, &out) > max_w {
                out.pop();
                break;
            }
        }
        return out;
    }
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if fonts::text_width(weight, px, &out) + ell_w > max_w {
            out.pop();
            break;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out.push_str(ell);
    out
}

fn fit_uitk_tail(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 0 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let chars: Vec<char> = text.chars().collect();
    let mut start = 0usize;
    while start < chars.len() {
        let slice: String = chars[start..].iter().collect();
        if fonts::text_width(weight, px, &slice) <= max_w {
            return slice;
        }
        start += 1;
    }
    String::new()
}

/// Wrap CSS lines cleanly to `max_w` pixels so no line ever crosses the inspector border.
fn wrap_css_lines(weight: Weight, px: u16, css: &str, max_w: i32, max_lines: usize) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    if max_w <= 12 || max_lines == 0 {
        return out;
    }
    for raw in css.lines() {
        if out.len() >= max_lines {
            break;
        }
        let is_comment = raw.trim_start().starts_with("/*");
        if fonts::text_width(weight, px, raw) <= max_w {
            out.push((String::from(raw), is_comment));
            continue;
        }
        let mut cur = String::new();
        for word in raw.split_whitespace() {
            let cand = if cur.is_empty() {
                String::from(word)
            } else {
                format!("{cur} {word}")
            };
            if !cur.is_empty() && fonts::text_width(weight, px, &cand) > max_w {
                out.push((fit_uitk_ellipsis(weight, px, &cur, max_w), is_comment));
                if out.len() >= max_lines {
                    return out;
                }
                cur = format!("  {word}");
            } else {
                cur = cand;
            }
        }
        if !cur.is_empty() && out.len() < max_lines {
            out.push((fit_uitk_ellipsis(weight, px, &cur, max_w), is_comment));
        }
    }
    out
}

pub struct App {
    doc: Document,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    hover_hotspot: Option<u32>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
    viewport_cache: Vec<u8>,
    viewport_cache_hash: u64,
    viewport_cache_fmt: Option<PixelFormat>,
}

impl App {
    pub fn new() -> Self {
        let mut doc = Document::new();
        let fs = NativeFs::new();
        doc.refresh_home_files(&fs);
        doc.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "figstudio",
            &format!("screens={} nodes={}", doc.top_frames().len(), doc.nodes.len()),
        );
        Self {
            doc,
            fs,
            font: Font8x16::embedded(),
            hover: None,
            hover_hotspot: None,
            win_drag: None,
            semantic_hash: 0,
            viewport_cache: Vec::new(),
            viewport_cache_hash: 0,
            viewport_cache_fmt: None,
        }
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
            "figstudio",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn viewport_fingerprint(&self, fmt: PixelFormat) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |h: &mut u64, bytes: &[u8]| {
            for &b in bytes {
                *h ^= b as u64;
                *h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        let fmt_tag: u8 = match fmt {
            PixelFormat::Bgrx => 1,
            PixelFormat::Rgbx => 2,
        };
        mix(&mut h, &[
            fmt_tag,
            self.doc.mode as u8,
            self.doc.canvas_dark as u8,
            self.doc.show_flows as u8,
            self.doc.fit_mode as u8,
        ]);
        mix(&mut h, &self.doc.selected_id.unwrap_or(0).to_le_bytes());
        mix(&mut h, &self.doc.active_frame_id.to_le_bytes());
        mix(&mut h, &self.doc.preview_frame_id.to_le_bytes());
        mix(&mut h, &self.hover_hotspot.unwrap_or(0).to_le_bytes());
        mix(&mut h, &self.doc.zoom.to_bits().to_le_bytes());
        mix(&mut h, &self.doc.pan_x.to_bits().to_le_bytes());
        mix(&mut h, &self.doc.pan_y.to_bits().to_le_bytes());
        mix(&mut h, &(self.doc.nodes.len() as u32).to_le_bytes());
        for n in &self.doc.nodes {
            mix(&mut h, &n.id.to_le_bytes());
            mix(&mut h, &n.parent_id.unwrap_or(0).to_le_bytes());
            mix(&mut h, &[
                n.kind as u8,
                n.stroke_width,
                n.bold as u8,
                n.shadow as u8,
                n.opacity,
                n.visible as u8,
                n.auto_layout as u8,
                n.link_back as u8,
            ]);
            mix(&mut h, &n.x.to_le_bytes());
            mix(&mut h, &n.y.to_le_bytes());
            mix(&mut h, &n.w.to_le_bytes());
            mix(&mut h, &n.h.to_le_bytes());
            mix(&mut h, &[n.fill.r, n.fill.g, n.fill.b, n.fill.a]);
            if let Some(st) = n.stroke {
                mix(&mut h, &[1, st.r, st.g, st.b, st.a]);
            } else {
                mix(&mut h, &[0]);
            }
            mix(&mut h, &[n.text_color.r, n.text_color.g, n.text_color.b, n.text_color.a]);
            mix(&mut h, &n.font_size.to_le_bytes());
            mix(&mut h, &n.radius.to_le_bytes());
            mix(&mut h, &n.link_target.unwrap_or(0).to_le_bytes());
            mix(&mut h, n.name.as_bytes());
            mix(&mut h, &[0xFE]);
            mix(&mut h, n.text.as_bytes());
            mix(&mut h, &[0xFF]);
        }
        if h == 0 { 1 } else { h }
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn hit_test_ui(&self, x: i32, y: i32) -> Option<UiTarget> {
        let total_layers = self.doc.inspector_layer_ids().len();
        let visible_layers = total_layers
            .saturating_sub(self.doc.layer_scroll)
            .min(MAX_VISIBLE_LAYERS);
        layout::hit_ui(
            x,
            y,
            self.doc.inspector_tab,
            visible_layers,
            self.doc.top_frames().len().min(MAX_VISIBLE_SCREENS),
            self.doc.top_frames().len().min(MAX_VISIBLE_LINK_TARGETS),
            self.doc.home_files.len().min(MAX_VISIBLE_FILES),
        )
    }

    fn handle_ui_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        self.doc.focus = FocusField::None;
        match target {
            UiTarget::NewProject => {
                self.doc.new_blank_project();
                self.doc.layer_scroll = 0;
                self.doc.sem_log.log_human(ts, semantic::NID_NEW, "new", "Project", "blank");
            }
            UiTarget::SaveJson | UiTarget::QuickSaveJson | UiTarget::InspectSaveJson => {
                if let Err(e) = self.doc.save_json_to_fs(&mut self.fs) {
                    self.doc.status = format!("Save JSON failed: {e}");
                } else {
                    let path = self.doc.file_path.clone();
                    self.doc.sem_log.log_human(ts, semantic::NID_SAVE_JSON, "save", &path, "ok");
                }
            }
            UiTarget::LoadJson | UiTarget::InspectLoadJson => {
                let p = self.doc.normalized_json_path();
                if let Err(e) = self.doc.load_json_from_fs(&self.fs, &p) {
                    self.doc.status = format!("Load JSON failed: {e}");
                } else {
                    self.doc.layer_scroll = 0;
                    self.doc.sem_log.log_human(ts, semantic::NID_LOAD_JSON, "load", &p, "ok");
                }
            }
            UiTarget::ExportHtml | UiTarget::QuickExportHtml | UiTarget::InspectExportHtml => {
                if let Err(e) = self.doc.export_html_to_fs(&mut self.fs) {
                    self.doc.status = format!("Export HTML failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, semantic::NID_EXPORT_HTML, "export", "html", "ok");
                }
            }
            UiTarget::ExportSvg | UiTarget::InspectExportSvg => {
                if let Err(e) = self.doc.export_svg_to_fs(&mut self.fs) {
                    self.doc.status = format!("Export SVG failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, semantic::NID_EXPORT_SVG, "export", "svg", "ok");
                }
            }
            UiTarget::ExportPng | UiTarget::InspectExportPng => {
                if let Err(e) = self.doc.export_png_to_fs(&mut self.fs) {
                    self.doc.status = format!("Export PNG failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, semantic::NID_EXPORT_PNG, "export", "png", "ok");
                }
            }
            UiTarget::InspectRefresh => {
                self.doc.refresh_home_files(&self.fs);
                self.doc.status = format!("Found {} .json files in /home", self.doc.home_files.len());
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_INSPECT_REFRESH,
                    "refresh",
                    "/home",
                    &format!("{} files", self.doc.home_files.len()),
                );
            }
            UiTarget::Undo => {
                self.doc.undo();
                self.doc.clamp_layer_scroll();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_UNDO, "undo", "Document", &st);
            }
            UiTarget::Redo => {
                self.doc.redo();
                self.doc.clamp_layer_scroll();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_REDO, "redo", "Document", &st);
            }
            UiTarget::Dup => {
                self.doc.duplicate_selected();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_DUP, "duplicate", "Selection", &st);
            }
            UiTarget::Del => {
                self.doc.delete_selected();
                self.doc.clamp_layer_scroll();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_DEL, "delete", "Selection", &st);
            }
            UiTarget::Align(i) => {
                if let Some(&a) = AlignKind::ALL.get(i) {
                    self.doc.align_selected(a);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_ALIGN_BASE + (i as u32),
                        "align",
                        a.name(),
                        "ok",
                    );
                }
            }
            UiTarget::ZoomOut => {
                self.doc.zoom_out();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_ZOOM_OUT, "zoom", "out", &st);
            }
            UiTarget::ZoomFit => {
                self.doc.zoom_fit();
                self.doc.sem_log.log_human(ts, semantic::NID_ZOOM_FIT, "zoom", "fit", "Fit");
            }
            UiTarget::ZoomIn => {
                self.doc.zoom_in();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_ZOOM_IN, "zoom", "in", &st);
            }
            UiTarget::FlowsToggle => {
                self.doc.show_flows = !self.doc.show_flows;
                let on = self.doc.show_flows;
                self.doc.status = String::from(if on {
                    "Prototype Flow Connectors ON"
                } else {
                    "Prototype Flow Connectors OFF"
                });
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_FLOWS,
                    "toggle",
                    "Show Prototype Flows",
                    if on { "on" } else { "off" },
                );
            }
            UiTarget::TogglePreview | UiTarget::ProtoToggleBig => {
                self.doc.toggle_preview_mode();
                let mode = if self.doc.mode == StudioMode::Prototype { "preview" } else { "design" };
                self.doc.sem_log.log_human(ts, semantic::NID_PREVIEW_TOGGLE, "preview", mode, "toggle");
            }
            UiTarget::ProtoBack | UiTarget::ProtoPreviewBack => {
                self.doc.preview_go_back();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_PROTO_BACK, "preview.back", "History", &st);
            }

            UiTarget::Tool(i) => {
                let tool = ToolKind::from_index(i);
                if let Some(nk) = tool.to_node_kind() {
                    let id = self.doc.add_element(nk);
                    self.doc.tool = ToolKind::Select;
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_TOOL_BASE + (i as u32),
                        "add.node",
                        nk.name(),
                        &format!("#{id}"),
                    );
                } else {
                    self.doc.tool = ToolKind::Select;
                    self.doc.status = String::from("Tool: Select");
                    self.doc.sem_log.log_human(ts, semantic::NID_TOOL_BASE, "tool", "Select", "ok");
                }
            }
            UiTarget::FramePreset(i) => {
                if let Some(&p) = FramePreset::ALL.get(i) {
                    let id = self.doc.add_frame_preset(p);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_PRESET_BASE + (i as u32),
                        "add.frame",
                        p.name(),
                        &format!("#{id}"),
                    );
                }
            }
            UiTarget::Component(i) => {
                if let Some(&comp) = ComponentKind::ALL.get(i) {
                    let id = self.doc.insert_component(comp);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_COMPONENT_BASE + (i as u32),
                        "add.component",
                        comp.name(),
                        &format!("#{id}"),
                    );
                }
            }
            UiTarget::ColorToken(i) => {
                self.doc.apply_color_token(i);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_TOKEN_BASE + (i as u32),
                    "token",
                    crate::model::token_name(i),
                    &format!("idx={i}"),
                );
            }
            UiTarget::ScreenJump(i) => {
                if self.doc.select_screen_by_index(i) {
                    self.doc.layer_scroll = 0;
                    let name = self.doc.node_name(self.doc.active_frame_id);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_SCREEN_JUMP_BASE + (i as u32),
                        "screen",
                        &name,
                        &format!("idx={i}"),
                    );
                }
            }
            UiTarget::CanvasTheme => {
                self.doc.canvas_dark = !self.doc.canvas_dark;
                let dark = self.doc.canvas_dark;
                self.doc.status = String::from(if dark {
                    "Canvas: Dark Theme"
                } else {
                    "Canvas: Light Theme"
                });
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_CANVAS_THEME,
                    "theme",
                    "Canvas",
                    if dark { "dark" } else { "light" },
                );
            }
            UiTarget::ResetDemo => {
                self.doc.reset_starter_prototype();
                self.doc.layer_scroll = 0;
                self.doc.sem_log.log_human(ts, semantic::NID_RESET_DEMO, "reset_demo", "Project", "3-screen");
            }

            UiTarget::TabDesign => {
                self.doc.inspector_tab = InspectorTab::Design;
                self.doc.sem_log.log_human(ts, semantic::NID_TAB_DESIGN, "tab", "Design", "select");
            }
            UiTarget::TabProto => {
                self.doc.inspector_tab = InspectorTab::Prototype;
                self.doc.sem_log.log_human(ts, semantic::NID_TAB_PROTO, "tab", "Prototype", "select");
            }
            UiTarget::TabInspect => {
                self.doc.inspector_tab = InspectorTab::Inspect;
                self.doc.refresh_home_files(&self.fs);
                self.doc.sem_log.log_human(ts, semantic::NID_TAB_INSPECT, "tab", "Inspect", "select");
            }

            UiTarget::LayerRow(r) => {
                let layers = self.doc.inspector_layer_ids();
                let idx = self.doc.layer_scroll.saturating_add(r);
                if let Some(&(nid, _)) = layers.get(idx) {
                    self.doc.select_node(Some(nid));
                    let name = self.doc.node_name(nid);
                    self.doc.status = format!("Selected {name}");
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_LAYER_ROW_BASE + (r as u32),
                        "layer.select",
                        &name,
                        &format!("#{nid}"),
                    );
                }
            }
            UiTarget::AutoNone => {
                self.doc.set_auto_layout(AutoLayoutMode::None);
                self.doc.sem_log.log_human(ts, semantic::NID_AUTO_NONE, "autolayout", "None", "ok");
            }
            UiTarget::AutoVert => {
                self.doc.set_auto_layout(AutoLayoutMode::Vertical);
                self.doc.sem_log.log_human(ts, semantic::NID_AUTO_VERT, "autolayout", "Vertical", "ok");
            }
            UiTarget::AutoHoriz => {
                self.doc.set_auto_layout(AutoLayoutMode::Horizontal);
                self.doc.sem_log.log_human(ts, semantic::NID_AUTO_HORIZ, "autolayout", "Horizontal", "ok");
            }
            UiTarget::GapDown => {
                self.doc.adjust_gap(-4);
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_GAP_DOWN, "gap", "-4", &st);
            }
            UiTarget::GapUp => {
                self.doc.adjust_gap(4);
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_GAP_UP, "gap", "+4", &st);
            }
            UiTarget::PadDown => {
                self.doc.adjust_padding(-4);
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_PAD_DOWN, "padding", "-4", &st);
            }
            UiTarget::PadUp => {
                self.doc.adjust_padding(4);
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_PAD_UP, "padding", "+4", &st);
            }
            UiTarget::RadDown => {
                self.doc.adjust_radius(-4);
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_RAD_DOWN, "radius", "-4", &st);
            }
            UiTarget::RadUp => {
                self.doc.adjust_radius(4);
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_RAD_UP, "radius", "+4", &st);
            }
            UiTarget::ShadowToggle => {
                self.doc.toggle_shadow();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_SHADOW_TOGGLE, "shadow", "toggle", &st);
            }
            UiTarget::BoldToggle => {
                self.doc.toggle_bold();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_BOLD_TOGGLE, "bold", "toggle", &st);
            }
            UiTarget::NodeTextInput => {
                self.doc.focus = FocusField::NodeText;
                self.doc.status = String::from("Editing element text — Enter to finish");
                self.doc.sem_log.log_human(ts, NID_NODE_TEXT, "focus", "Element Text", "edit");
            }
            UiTarget::FilePathInput => {
                self.doc.focus = FocusField::FilePath;
                self.doc.status = String::from("Editing file path — Enter to save JSON");
                self.doc.sem_log.log_human(ts, NID_FILE_PATH, "focus", "Project File Path", "edit");
            }

            UiTarget::ProtoCycleTarget => {
                self.doc.cycle_link_target();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_PROTO_CYCLE_LINK, "link", "cycle", &st);
            }
            UiTarget::ProtoToggleBack => {
                self.doc.toggle_link_back();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_PROTO_TOGGLE_BACK, "link", "back", &st);
            }
            UiTarget::ProtoClearLink => {
                self.doc.set_link_target(None);
                self.doc.sem_log.log_human(ts, semantic::NID_PROTO_CLEAR_LINK, "link", "clear", "ok");
            }
            UiTarget::ProtoTargetFrame(r) => {
                let targets: Vec<u32> = self.doc.top_frames().into_iter().map(|f| f.id).collect();
                if let Some(&fid) = targets.get(r) {
                    self.doc.set_link_target(Some(fid));
                    let name = self.doc.node_name(fid);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_PROTO_TARGET_BASE + (r as u32),
                        "link",
                        &name,
                        &format!("frame#{fid}"),
                    );
                }
            }
            UiTarget::FileRow(r) => {
                if let Some(path) = self.doc.home_files.get(r).cloned() {
                    if let Err(e) = self.doc.load_json_from_fs(&self.fs, &path) {
                        self.doc.status = format!("Open failed: {e}");
                    } else {
                        self.doc.layer_scroll = 0;
                        self.doc.sem_log.log_human(
                            ts,
                            semantic::NID_FILE_ROW_BASE + (r as u32),
                            "file.open",
                            &path,
                            "ok",
                        );
                    }
                }
            }
            UiTarget::Viewport => {}
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ts = now_ms();
        let ctrl = (mods & MOD_CTRL) != 0;

        if self.doc.focus != FocusField::None && !ctrl {
            match vk {
                VK_ESCAPE => {
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_RETURN => {
                    if self.doc.focus == FocusField::FilePath {
                        let path = self.doc.file_path.clone();
                        if let Err(e) = self.doc.save_json_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        } else {
                            self.doc.sem_log.log_human(ts, NID_FILE_PATH, "path.commit", &path, "saved");
                        }
                    } else if self.doc.focus == FocusField::NodeText {
                        let txt = String::from(self.doc.selected_text());
                        self.doc.sem_log.log_human(ts, NID_NODE_TEXT, "text.commit", "Element Text", &txt);
                    }
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_BACK => {
                    match self.doc.focus {
                        FocusField::FilePath => {
                            self.doc.file_path.pop();
                        }
                        FocusField::NodeText => {
                            let mut cur = String::from(self.doc.selected_text());
                            cur.pop();
                            self.doc.set_selected_text(&cur);
                        }
                        FocusField::None => {}
                    }
                    return true;
                }
                _ => {
                    let ch = uitk::key_char(vk, mods, input).or_else(|| {
                        vk_to_ascii(vk, mods).and_then(|b| {
                            if (0x20..=0x7E).contains(&b) { Some(b as char) } else { None }
                        })
                    });
                    if let Some(ch) = ch {
                        match self.doc.focus {
                            FocusField::FilePath => {
                                if self.doc.file_path.len() < 80 {
                                    self.doc.file_path.push(ch);
                                }
                            }
                            FocusField::NodeText => {
                                let mut cur = String::from(self.doc.selected_text());
                                if cur.len() < 80 {
                                    cur.push(ch);
                                    self.doc.set_selected_text(&cur);
                                }
                            }
                            FocusField::None => {}
                        }
                        return true;
                    }
                    return false;
                }
            }
        }

        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'z' => {
                        let ok = self.doc.undo();
                        self.doc.clamp_layer_scroll();
                        if ok {
                            self.doc.sem_log.log_human(ts, semantic::NID_UNDO, "shortcut", "Ctrl+Z", "undo");
                        }
                        return ok;
                    }
                    b'y' => {
                        let ok = self.doc.redo();
                        self.doc.clamp_layer_scroll();
                        if ok {
                            self.doc.sem_log.log_human(ts, semantic::NID_REDO, "shortcut", "Ctrl+Y", "redo");
                        }
                        return ok;
                    }
                    b'd' => {
                        let ok = self.doc.duplicate_selected();
                        if ok {
                            self.doc.sem_log.log_human(ts, semantic::NID_DUP, "shortcut", "Ctrl+D", "duplicate");
                        }
                        return ok;
                    }
                    b's' => {
                        if let Err(e) = self.doc.save_json_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        } else {
                            self.doc.sem_log.log_human(ts, semantic::NID_SAVE_JSON, "shortcut", "Ctrl+S", "save");
                        }
                        return true;
                    }
                    b'e' => {
                        if let Err(e) = self.doc.export_html_to_fs(&mut self.fs) {
                            self.doc.status = format!("Export HTML failed: {e}");
                        } else {
                            self.doc.sem_log.log_human(ts, semantic::NID_EXPORT_HTML, "shortcut", "Ctrl+E", "export_html");
                        }
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        match vk {
            VK_DELETE | VK_BACK => {
                if self.doc.mode == StudioMode::Prototype {
                    let ok = self.doc.preview_go_back();
                    if ok {
                        self.doc.sem_log.log_human(ts, semantic::NID_PROTO_BACK, "key", "Back", "preview_back");
                    }
                    return ok;
                }
                let ok = self.doc.delete_selected();
                self.doc.clamp_layer_scroll();
                if ok {
                    self.doc.sem_log.log_human(ts, semantic::NID_DEL, "key", "Delete", "deleted");
                }
                return ok;
            }
            VK_ESCAPE => {
                if self.doc.mode == StudioMode::Prototype {
                    self.doc.toggle_preview_mode();
                    self.doc.sem_log.log_human(ts, semantic::NID_PREVIEW_TOGGLE, "key", "Esc", "exit_preview");
                    return true;
                }
                self.doc.selected_id = None;
                self.doc.drag = None;
                return true;
            }
            VK_LEFT => {
                let ok = self.doc.nudge_selected(-8, 0);
                if ok {
                    self.doc.sem_log.log_human(ts, NID_CANVAS, "nudge", "selection", "dx=-8 dy=0");
                }
                return ok;
            }
            VK_RIGHT => {
                let ok = self.doc.nudge_selected(8, 0);
                if ok {
                    self.doc.sem_log.log_human(ts, NID_CANVAS, "nudge", "selection", "dx=8 dy=0");
                }
                return ok;
            }
            VK_UP => {
                let ok = self.doc.nudge_selected(0, -8);
                if ok {
                    self.doc.sem_log.log_human(ts, NID_CANVAS, "nudge", "selection", "dx=0 dy=-8");
                }
                return ok;
            }
            VK_DOWN => {
                let ok = self.doc.nudge_selected(0, 8);
                if ok {
                    self.doc.sem_log.log_human(ts, NID_CANVAS, "nudge", "selection", "dx=0 dy=8");
                }
                return ok;
            }
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            match b.to_ascii_lowercase() {
                b'p' => {
                    self.doc.toggle_preview_mode();
                    self.doc.sem_log.log_human(ts, semantic::NID_PREVIEW_TOGGLE, "shortcut", "P", "toggle_preview");
                    return true;
                }
                b'v' => {
                    self.doc.tool = ToolKind::Select;
                    self.doc.status = String::from("Tool: Select");
                    self.doc.sem_log.log_human(ts, semantic::NID_TOOL_BASE, "shortcut", "V", "select");
                    return true;
                }
                b'f' => {
                    self.doc.add_frame_preset(FramePreset::Mobile390);
                    self.doc.sem_log.log_human(ts, semantic::NID_PRESET_BASE + 1, "shortcut", "F", "mobile_frame");
                    return true;
                }
                b'b' => {
                    self.doc.add_element(NodeKind::Button);
                    self.doc.sem_log.log_human(ts, semantic::NID_TOOL_BASE + 2, "shortcut", "B", "add_button");
                    return true;
                }
                b't' => {
                    self.doc.add_element(NodeKind::Text);
                    self.doc.sem_log.log_human(ts, semantic::NID_TOOL_BASE + 3, "shortcut", "T", "add_text");
                    return true;
                }
                b'c' => {
                    self.doc.add_element(NodeKind::Card);
                    self.doc.sem_log.log_human(ts, semantic::NID_TOOL_BASE + 5, "shortcut", "C", "add_card");
                    return true;
                }
                b'i' => {
                    self.doc.add_element(NodeKind::Input);
                    self.doc.sem_log.log_human(ts, semantic::NID_TOOL_BASE + 4, "shortcut", "I", "add_input");
                    return true;
                }
                b'0' => {
                    self.doc.zoom_fit();
                    self.doc.sem_log.log_human(ts, semantic::NID_ZOOM_FIT, "shortcut", "0", "zoom_fit");
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match self.hit_test_ui(x, y) {
            Some(UiTarget::NodeTextInput | UiTarget::FilePathInput) => CURSOR_IBEAM,
            Some(UiTarget::Viewport) => {
                if self.doc.mode == StudioMode::Prototype {
                    if self.hover_hotspot.is_some() { CURSOR_HAND } else { CURSOR_ARROW }
                } else if self.doc.drag.is_some() {
                    CURSOR_SIZEALL
                } else if self.doc.tool == ToolKind::Select {
                    CURSOR_ARROW
                } else {
                    CURSOR_CROSS
                }
            }
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Drawing
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow) {
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = if self.doc.mode == StudioMode::Prototype {
            "FigStudio Pro - Interactive Prototype Preview"
        } else if self.doc.dirty {
            "FigStudio Pro - UI/UX Design & Prototyping Studio *"
        } else {
            "FigStudio Pro - UI/UX Design & Prototyping Studio"
        };
        widgets::draw_window_frame_themed(&mut surf, &self.font, title, win.active, true, appearance);

        self.draw_toolbar(&mut surf, p);
        self.draw_left_rail(&mut surf, p);
        self.draw_viewport(&mut surf);
        self.draw_inspector(&mut surf, p);
        self.draw_status_bar(&mut surf, p);

        drop(surf);
        let _ = client.commit_full(win);
        self.publish_semantic(client, win);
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
        let clip = Rect::new(rect.left + 3, rect.top + 1, rect.right - 3, rect.bottom - 1);
        let fitted = fit_uitk_ellipsis(Weight::Regular, 11, label, clip.width());
        let tw = fonts::text_width(Weight::Regular, 11, &fitted);
        let tx = clip.left + ((clip.width() - tw) / 2).max(0);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, Weight::Regular, 11, tx, ty, &fitted, ink, clip);
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(TOOLBAR_RECT.left, TOOLBAR_RECT.bottom - 1, TOOLBAR_RECT.right, TOOLBAR_RECT.bottom),
            c(p.line),
        );
        let has_sel = self.doc.selected_id.is_some();
        let in_preview = self.doc.mode == StudioMode::Prototype;

        self.draw_pill(surf, layout::new_btn_rect(), "New", false, true, self.hover == Some(UiTarget::NewProject), p);
        self.draw_pill(surf, layout::save_btn_rect(), "Save", false, true, self.hover == Some(UiTarget::SaveJson), p);
        self.draw_pill(surf, layout::load_btn_rect(), "Load", false, true, self.hover == Some(UiTarget::LoadJson), p);
        self.draw_pill(surf, layout::html_btn_rect(), "HTML", false, true, self.hover == Some(UiTarget::ExportHtml), p);
        self.draw_pill(surf, layout::svg_btn_rect(), "SVG", false, true, self.hover == Some(UiTarget::ExportSvg), p);
        self.draw_pill(surf, layout::png_btn_rect(), "PNG", false, true, self.hover == Some(UiTarget::ExportPng), p);

        surf.fill_rect(Rect::from_xywh(268, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::undo_rect(), "Undo", false, self.doc.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::redo_rect(), "Redo", false, self.doc.can_redo(), self.hover == Some(UiTarget::Redo), p);
        self.draw_pill(surf, layout::dup_rect(), "Dup", false, has_sel, self.hover == Some(UiTarget::Dup), p);
        self.draw_pill(surf, layout::del_rect(), "Del", false, has_sel, self.hover == Some(UiTarget::Del), p);

        surf.fill_rect(Rect::from_xywh(439, 39, 1, 22), c(p.line));
        for (i, a) in AlignKind::ALL.iter().copied().enumerate() {
            self.draw_pill(surf, layout::align_rect(i), a.short_label(), false, has_sel, self.hover == Some(UiTarget::Align(i)), p);
        }

        surf.fill_rect(Rect::from_xywh(596, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::zoom_out_rect(), "-", false, true, self.hover == Some(UiTarget::ZoomOut), p);
        self.draw_pill(surf, layout::zoom_fit_rect(), "Fit", self.doc.fit_mode, true, self.hover == Some(UiTarget::ZoomFit), p);
        self.draw_pill(surf, layout::zoom_in_rect(), "+", false, true, self.hover == Some(UiTarget::ZoomIn), p);

        surf.fill_rect(Rect::from_xywh(694, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::flows_rect(), "Flows", self.doc.show_flows, true, self.hover == Some(UiTarget::FlowsToggle), p);

        // Accent Play / Design Preview button
        let pr = layout::preview_btn_rect();
        let pbg = if in_preview {
            Color::rgb(16, 185, 129)
        } else if self.hover == Some(UiTarget::TogglePreview) {
            theme::ACCENT
        } else {
            Color::rgb(37, 99, 235)
        };
        surf.fill_rounded_rect(pr, 4, pbg);
        surf.draw_rounded_outline(pr, 4, Color::rgb(96, 165, 250));
        let plbl = if in_preview { "Design" } else { "> Play" };
        let ptw = fonts::text_width(Weight::Bold, 11, plbl);
        fonts::draw_text(
            surf, &self.font, Weight::Bold, 11,
            pr.left + (pr.width() - ptw) / 2,
            pr.top + (pr.height() - FONT_H) / 2,
            plbl, Color::rgb(255, 255, 255), pr,
        );

        self.draw_pill(
            surf,
            layout::proto_back_rect(),
            "< Back",
            false,
            !self.doc.preview_history.is_empty(),
            self.hover == Some(UiTarget::ProtoBack),
            p,
        );
    }

    fn draw_left_rail(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(LEFT_RAIL_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(LEFT_RAIL_RECT.right - 1, LEFT_RAIL_RECT.top, LEFT_RAIL_RECT.right, LEFT_RAIL_RECT.bottom),
            c(p.line),
        );

        fonts::draw_text(surf, &self.font, Weight::Bold, 11, 8, 72, "Elements", c(p.muted), LEFT_RAIL_RECT);
        for (i, tool) in ToolKind::ALL.iter().copied().enumerate() {
            self.draw_pill(surf, layout::tool_rect(i), tool.short_label(), self.doc.tool == tool, true, self.hover == Some(UiTarget::Tool(i)), p);
        }

        fonts::draw_text(surf, &self.font, Weight::Bold, 11, 8, 202, "Frame Presets", c(p.muted), LEFT_RAIL_RECT);
        for (i, preset) in FramePreset::ALL.iter().copied().enumerate() {
            self.draw_pill(surf, layout::frame_preset_rect(i), preset.short_label(), false, true, self.hover == Some(UiTarget::FramePreset(i)), p);
        }

        fonts::draw_text(surf, &self.font, Weight::Bold, 11, 8, 274, "Components", c(p.muted), LEFT_RAIL_RECT);
        for (i, comp) in ComponentKind::ALL.iter().copied().enumerate() {
            self.draw_pill(surf, layout::component_rect(i), comp.short_label(), false, true, self.hover == Some(UiTarget::Component(i)), p);
        }

        fonts::draw_text(surf, &self.font, Weight::Bold, 11, 8, 400, "Color Tokens", c(p.muted), LEFT_RAIL_RECT);
        for i in 0..TOKEN_COUNT {
            let r = layout::token_swatch_rect(i);
            surf.fill_rounded_rect(r, 3, token_color(i).to_gui_color());
            let border = if self.doc.active_token_idx == i { theme::ACCENT } else { c(p.line) };
            surf.draw_rounded_outline(r, 3, border);
        }

        fonts::draw_text(surf, &self.font, Weight::Bold, 11, 8, 468, "Screens", c(p.muted), LEFT_RAIL_RECT);
        let screens = self.doc.top_frames();
        for (i, scr) in screens.iter().take(MAX_VISIBLE_SCREENS).enumerate() {
            let lbl = format!("S{}", i + 1);
            let active = if self.doc.mode == StudioMode::Prototype {
                self.doc.preview_frame_id == scr.id
            } else {
                self.doc.active_frame_id == scr.id
            };
            self.draw_pill(surf, layout::screen_jump_rect(i), &lbl, active, true, self.hover == Some(UiTarget::ScreenJump(i)), p);
        }

        self.draw_pill(
            surf,
            layout::canvas_theme_rect(),
            if self.doc.canvas_dark { "Canvas: Dark" } else { "Canvas: Light" },
            self.doc.canvas_dark,
            true,
            self.hover == Some(UiTarget::CanvasTheme),
            p,
        );
        self.draw_pill(surf, layout::reset_demo_rect(), "Reset Demo", false, true, self.hover == Some(UiTarget::ResetDemo), p);
    }

    fn draw_viewport(&mut self, surf: &mut SurfaceMut<'_>) {
        let vw = VIEWPORT_RECT.width() as u32;
        let vh = VIEWPORT_RECT.height() as u32;
        let stride = (vw as usize) * 4;
        let need_bytes = stride * (vh as usize);
        let fmt = surf.format;
        let fp = self.viewport_fingerprint(fmt);

        if self.viewport_cache.len() != need_bytes {
            self.viewport_cache = vec![0u8; need_bytes];
            self.viewport_cache_hash = 0;
        }

        if self.viewport_cache_hash != fp || self.viewport_cache_fmt != Some(fmt) {
            if let Some(mut cache_surf) =
                SurfaceMut::new(vw, vh, stride, fmt, &mut self.viewport_cache)
            {
                render_viewport_into(&self.doc, &self.font, self.hover_hotspot, &mut cache_surf);
                self.viewport_cache_hash = fp;
                self.viewport_cache_fmt = Some(fmt);
            } else {
                render_viewport_direct(&self.doc, &self.font, self.hover_hotspot, surf);
                return;
            }
        }

        let cache_view = Surface {
            width: vw,
            height: vh,
            stride,
            format: fmt,
            data: &self.viewport_cache,
        };
        surf.blit_opaque(
            &cache_view,
            0,
            0,
            VIEWPORT_RECT.left,
            VIEWPORT_RECT.top,
            vw as i32,
            vh as i32,
            VIEWPORT_RECT,
        );
    }

    fn draw_inspector(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(INSPECTOR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(INSPECTOR_RECT.left, INSPECTOR_RECT.top, INSPECTOR_RECT.left + 1, INSPECTOR_RECT.bottom),
            c(p.line),
        );

        self.draw_pill(surf, layout::tab_design_rect(), "Design", self.doc.inspector_tab == InspectorTab::Design, true, self.hover == Some(UiTarget::TabDesign), p);
        self.draw_pill(surf, layout::tab_proto_rect(), "Proto", self.doc.inspector_tab == InspectorTab::Prototype, true, self.hover == Some(UiTarget::TabProto), p);
        self.draw_pill(surf, layout::tab_inspect_rect(), "Inspect", self.doc.inspector_tab == InspectorTab::Inspect, true, self.hover == Some(UiTarget::TabInspect), p);

        match self.doc.inspector_tab {
            InspectorTab::Design => self.draw_inspector_design(surf, p),
            InspectorTab::Prototype => self.draw_inspector_proto(surf, p),
            InspectorTab::Inspect => self.draw_inspector_inspect(surf, p),
        }
    }

    fn draw_inspector_design(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        fonts::draw_text(surf, &self.font, Weight::Bold, 11, 664, 106, "Layers & Components", c(p.muted), INSPECTOR_RECT);
        let layers = self.doc.inspector_layer_ids();
        let max_scroll = layers.len().saturating_sub(MAX_VISIBLE_LAYERS);
        let scroll = self.doc.layer_scroll.min(max_scroll);
        for (row, &(nid, depth)) in layers.iter().skip(scroll).take(MAX_VISIBLE_LAYERS).enumerate() {
            if let Some(n) = self.doc.nodes.iter().find(|x| x.id == nid) {
                let prefix = match depth {
                    0 => "",
                    1 => "  ",
                    _ => "    ",
                };
                let lbl = format!("{prefix}{}: {}", n.kind.name(), n.name);
                self.draw_pill(surf, layout::layer_row_rect(row), &lbl, self.doc.selected_id == Some(nid), true, self.hover == Some(UiTarget::LayerRow(row)), p);
            }
        }

        // Selected node box
        let ir = layout::selected_info_rect();
        surf.fill_rounded_rect(ir, 4, c(p.surface));
        surf.draw_rounded_outline(ir, 4, c(p.line));
        let ir_clip = Rect::new(ir.left + 6, ir.top + 2, ir.right - 6, ir.bottom - 2);
        if let Some(n) = self.doc.selected_node() {
            let l1 = fit_uitk_ellipsis(Weight::Bold, 11, &format!("{} ({})", n.name, n.kind.name()), ir_clip.width());
            let l2 = fit_uitk_ellipsis(Weight::Regular, 11, &format!("X:{} Y:{} W:{} H:{} R:{}", n.x, n.y, n.w, n.h, n.radius), ir_clip.width());
            fonts::draw_text(surf, &self.font, Weight::Bold, 11, ir_clip.left, ir.top + 2, &l1, c(p.text), ir_clip);
            fonts::draw_text(surf, &self.font, Weight::Regular, 11, ir_clip.left, ir.top + 17, &l2, c(p.muted), ir_clip);
        } else {
            fonts::draw_text(surf, &self.font, Weight::Regular, 11, ir_clip.left, ir.top + 9, "Click canvas to select element", c(p.muted), ir_clip);
        }

        // Auto-Layout section
        fonts::draw_text(surf, &self.font, Weight::Bold, 11, 664, 282, "Auto-Layout (Flex)", c(p.muted), INSPECTOR_RECT);
        let lf = self.doc.active_layout_frame_id().and_then(|fid| self.doc.nodes.iter().find(|n| n.id == fid));
        let cur_auto = lf.map(|f| f.auto_layout).unwrap_or(AutoLayoutMode::None);
        let cur_gap = lf.map(|f| f.gap).unwrap_or(0);
        let cur_pad = lf.map(|f| f.pad_x).unwrap_or(0);

        self.draw_pill(surf, layout::auto_none_rect(), "None", cur_auto == AutoLayoutMode::None, true, self.hover == Some(UiTarget::AutoNone), p);
        self.draw_pill(surf, layout::auto_vert_rect(), "Vertical", cur_auto == AutoLayoutMode::Vertical, true, self.hover == Some(UiTarget::AutoVert), p);
        self.draw_pill(surf, layout::auto_horiz_rect(), "Horiz", cur_auto == AutoLayoutMode::Horizontal, true, self.hover == Some(UiTarget::AutoHoriz), p);

        self.draw_pill(surf, layout::gap_down_rect(), "G-", false, true, self.hover == Some(UiTarget::GapDown), p);
        let glbl = format!("G:{cur_gap}");
        fonts::draw_text(surf, &self.font, Weight::Regular, 11, 700, 327, &glbl, c(p.text), INSPECTOR_RECT);
        self.draw_pill(surf, layout::gap_up_rect(), "G+", false, true, self.hover == Some(UiTarget::GapUp), p);

        self.draw_pill(surf, layout::pad_down_rect(), "P-", false, true, self.hover == Some(UiTarget::PadDown), p);
        let plbl = format!("P:{cur_pad}");
        fonts::draw_text(surf, &self.font, Weight::Regular, 11, 820, 327, &plbl, c(p.text), INSPECTOR_RECT);
        self.draw_pill(surf, layout::pad_up_rect(), "P+", false, true, self.hover == Some(UiTarget::PadUp), p);

        let has_sel = self.doc.selected_id.is_some();
        let rad = self.doc.selected_node().map(|n| n.radius).unwrap_or(0);
        let sh = self.doc.selected_node().map(|n| n.shadow).unwrap_or(false);
        let bd = self.doc.selected_node().map(|n| n.bold).unwrap_or(false);
        self.draw_pill(surf, layout::rad_down_rect(), "R-", false, has_sel, self.hover == Some(UiTarget::RadDown), p);
        let rlbl = format!("R:{rad}");
        fonts::draw_text(surf, &self.font, Weight::Regular, 11, 700, 353, &rlbl, c(p.text), INSPECTOR_RECT);
        self.draw_pill(surf, layout::rad_up_rect(), "R+", false, has_sel, self.hover == Some(UiTarget::RadUp), p);
        self.draw_pill(surf, layout::shadow_toggle_rect(), "Shadow", sh, has_sel, self.hover == Some(UiTarget::ShadowToggle), p);
        self.draw_pill(surf, layout::bold_toggle_rect(), "Bold", bd, has_sel, self.hover == Some(UiTarget::BoldToggle), p);

        fonts::draw_text(surf, &self.font, Weight::Regular, 11, 664, 378, "Text / Label:", c(p.muted), INSPECTOR_RECT);
        self.draw_textbox(surf, layout::node_text_input_rect(), self.doc.selected_text(), "Edit element text...", self.doc.focus == FocusField::NodeText, p);

        fonts::draw_text(surf, &self.font, Weight::Regular, 11, 664, 426, "Project File (.fig.json):", c(p.muted), INSPECTOR_RECT);
        self.draw_textbox(surf, layout::file_path_design_rect(), &self.doc.file_path, "/home/app_proto.fig.json", self.doc.focus == FocusField::FilePath, p);

        self.draw_pill(surf, layout::quick_save_json_rect(), "Save .fig.json", false, true, self.hover == Some(UiTarget::QuickSaveJson), p);
        self.draw_pill(surf, layout::quick_export_html_rect(), "Export HTML", false, true, self.hover == Some(UiTarget::QuickExportHtml), p);

        // Mini live CSS preview footer
        let mr = layout::design_css_mini_rect();
        surf.fill_rounded_rect(mr, 4, Color::rgb(15, 23, 42));
        surf.draw_rounded_outline(mr, 4, c(p.line));
        let mr_clip = Rect::new(mr.left + 6, mr.top + 2, mr.right - 6, mr.bottom - 2);
        let css = self.doc.selected_css();
        for (i, line) in css.lines().skip(1).take(3).enumerate() {
            let fitted = fit_uitk_ellipsis(Weight::Regular, 10, line, mr_clip.width());
            fonts::draw_text(surf, &self.font, Weight::Regular, 10, mr_clip.left, mr.top + 3 + (i as i32) * 15, &fitted, Color::rgb(125, 211, 252), mr_clip);
        }
    }

    fn draw_inspector_proto(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let in_preview = self.doc.mode == StudioMode::Prototype;
        self.draw_pill(
            surf,
            layout::proto_toggle_big_rect(),
            if in_preview { "Exit Preview -> Design" } else { "> Launch Prototype Preview (P)" },
            in_preview,
            true,
            self.hover == Some(UiTarget::ProtoToggleBig),
            p,
        );

        let ir = layout::proto_info_rect();
        surf.fill_rounded_rect(ir, 4, c(p.surface));
        surf.draw_rounded_outline(ir, 4, c(p.line));
        let ir_clip = Rect::new(ir.left + 6, ir.top + 3, ir.right - 6, ir.bottom - 3);
        if let Some(n) = self.doc.selected_node() {
            let l1 = fit_uitk_ellipsis(Weight::Bold, 11, &format!("Hotspot: {}", n.name), ir_clip.width());
            let raw_l2 = if n.link_back {
                String::from("Action: <- History Back")
            } else if let Some(tid) = n.link_target {
                format!("Target: -> {}", self.doc.node_name(tid))
            } else {
                String::from("Target: (None)")
            };
            let l2 = fit_uitk_ellipsis(Weight::Regular, 11, &raw_l2, ir_clip.width());
            fonts::draw_text(surf, &self.font, Weight::Bold, 11, ir_clip.left, ir.top + 4, &l1, c(p.text), ir_clip);
            fonts::draw_text(surf, &self.font, Weight::Regular, 11, ir_clip.left, ir.top + 22, &l2, Color::rgb(56, 189, 248), ir_clip);
        } else {
            fonts::draw_text(surf, &self.font, Weight::Regular, 11, ir_clip.left, ir.top + 12, "Select a button to link flow", c(p.muted), ir_clip);
        }

        let has_sel = self.doc.selected_id.is_some();
        let is_back = self.doc.selected_node().map(|n| n.link_back).unwrap_or(false);
        self.draw_pill(surf, layout::proto_cycle_rect(), "Cycle Target Screen ->", false, has_sel, self.hover == Some(UiTarget::ProtoCycleTarget), p);
        self.draw_pill(surf, layout::proto_toggle_back_rect(), "Back Action", is_back, has_sel, self.hover == Some(UiTarget::ProtoToggleBack), p);
        self.draw_pill(surf, layout::proto_clear_link_rect(), "Clear", false, has_sel, self.hover == Some(UiTarget::ProtoClearLink), p);

        fonts::draw_text(surf, &self.font, Weight::Bold, 11, 664, 258, "Wire Directly to Screen:", c(p.muted), INSPECTOR_RECT);
        let cur_target = self.doc.selected_node().and_then(|n| n.link_target);
        for (row, scr) in self.doc.top_frames().into_iter().take(MAX_VISIBLE_LINK_TARGETS).enumerate() {
            let lbl = format!("-> {}", scr.name);
            self.draw_pill(surf, layout::proto_target_frame_rect(row), &lbl, cur_target == Some(scr.id), has_sel, self.hover == Some(UiTarget::ProtoTargetFrame(row)), p);
        }

        self.draw_pill(
            surf,
            layout::proto_preview_back_rect(),
            "< Preview Go Back",
            false,
            !self.doc.preview_history.is_empty(),
            self.hover == Some(UiTarget::ProtoPreviewBack),
            p,
        );

        // Active flows summary
        let fr = layout::proto_flows_summary_rect();
        surf.fill_rounded_rect(fr, 4, Color::rgb(15, 23, 42));
        surf.draw_rounded_outline(fr, 4, c(p.line));
        let fr_clip = Rect::new(fr.left + 6, fr.top + 3, fr.right - 6, fr.bottom - 3);
        fonts::draw_text(surf, &self.font, Weight::Bold, 11, fr_clip.left, fr.top + 4, "Active Flow Links:", Color::rgb(56, 189, 248), fr_clip);
        let mut y = fr.top + 22;
        for n in self.doc.nodes.iter().filter(|n| n.is_hotspot()).take(6) {
            let line = if n.link_back {
                format!("{} <- Back", n.name)
            } else if let Some(tid) = n.link_target {
                format!("{} -> {}", n.name, self.doc.node_name(tid))
            } else {
                continue;
            };
            let fitted = fit_uitk_ellipsis(Weight::Regular, 10, &line, fr_clip.width());
            fonts::draw_text(surf, &self.font, Weight::Regular, 10, fr_clip.left, y, &fitted, Color::rgb(226, 232, 240), fr_clip);
            y += 17;
        }
    }

    fn draw_inspector_inspect(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        fonts::draw_text(surf, &self.font, Weight::Bold, 11, 664, 106, "Live CSS Inspector", c(p.muted), INSPECTOR_RECT);
        let cr = layout::inspect_css_box_rect();
        surf.fill_rounded_rect(cr, 4, Color::rgb(15, 23, 42));
        surf.draw_rounded_outline(cr, 4, Color::rgb(51, 65, 85));
        let css_clip = Rect::new(cr.left + 6, cr.top + 4, cr.right - 6, cr.bottom - 4);
        let css = self.doc.selected_css();
        let max_lines = ((css_clip.height() / 14).max(1)) as usize;
        let wrapped = wrap_css_lines(Weight::Regular, 10, &css, css_clip.width(), max_lines);
        for (i, (line, is_comment)) in wrapped.iter().enumerate() {
            let col = if *is_comment {
                Color::rgb(148, 163, 184)
            } else {
                Color::rgb(125, 211, 252)
            };
            let y = css_clip.top + (i as i32) * 14;
            if y + 10 > css_clip.bottom {
                break;
            }
            fonts::draw_text(surf, &self.font, Weight::Regular, 10, css_clip.left, y, line, col, css_clip);
        }

        // Design Tokens box
        let tr = layout::inspect_tokens_rect();
        surf.fill_rounded_rect(tr, 4, c(p.surface));
        surf.draw_rounded_outline(tr, 4, c(p.line));
        let tr_clip = Rect::new(tr.left + 6, tr.top + 3, tr.right - 6, tr.bottom - 3);
        fonts::draw_text(surf, &self.font, Weight::Bold, 11, tr_clip.left, tr.top + 3, "Design Tokens:", c(p.text), tr_clip);
        for row in 0..2 {
            let t0 = DESIGN_TOKENS[row * 2];
            let t1 = DESIGN_TOKENS[row * 2 + 1];
            let line = format!("{}:{}  {}:{}", t0.name, t0.color.to_hex_string(), t1.name, t1.color.to_hex_string());
            let fitted = fit_uitk_ellipsis(Weight::Regular, 10, &line, tr_clip.width());
            fonts::draw_text(surf, &self.font, Weight::Regular, 10, tr_clip.left, tr.top + 20 + (row as i32) * 16, &fitted, c(p.muted), tr_clip);
        }

        fonts::draw_text(surf, &self.font, Weight::Regular, 11, 664, 356, "Export / Project Path:", c(p.muted), INSPECTOR_RECT);
        self.draw_textbox(surf, layout::file_path_inspect_rect(), &self.doc.file_path, "/home/app_proto.fig.json", self.doc.focus == FocusField::FilePath, p);

        self.draw_pill(surf, layout::inspect_export_html_rect(), "Export Standalone HTML + CSS", false, true, self.hover == Some(UiTarget::InspectExportHtml), p);
        self.draw_pill(surf, layout::inspect_export_svg_rect(), "Export SVG 1.1", false, true, self.hover == Some(UiTarget::InspectExportSvg), p);
        self.draw_pill(surf, layout::inspect_export_png_rect(), "Export PNG", false, true, self.hover == Some(UiTarget::InspectExportPng), p);
        self.draw_pill(surf, layout::inspect_save_json_rect(), "Save", false, true, self.hover == Some(UiTarget::InspectSaveJson), p);
        self.draw_pill(surf, layout::inspect_load_json_rect(), "Load", false, true, self.hover == Some(UiTarget::InspectLoadJson), p);
        self.draw_pill(surf, layout::inspect_refresh_rect(), "Refresh", false, true, self.hover == Some(UiTarget::InspectRefresh), p);

        let hdr = format!("/home/*.json ({})", self.doc.home_files.len());
        fonts::draw_text(surf, &self.font, Weight::Bold, 11, 664, 494, &hdr, c(p.muted), INSPECTOR_RECT);
        for (row, path) in self.doc.home_files.iter().take(MAX_VISIBLE_FILES).enumerate() {
            let name = path.rsplit('/').next().unwrap_or(path.as_str());
            self.draw_pill(surf, layout::inspect_file_row_rect(row), name, self.doc.file_path == *path, true, self.hover == Some(UiTarget::FileRow(row)), p);
        }
    }

    fn draw_textbox(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        value: &str,
        placeholder: &str,
        focused: bool,
        p: &gui_core::appearance::Palette,
    ) {
        surf.fill_rounded_rect(rect, 4, theme::INPUT_BG);
        surf.draw_rounded_outline(rect, 4, if focused { theme::ACCENT } else { c(p.line) });
        let clip = Rect::new(rect.left + 6, rect.top + 2, rect.right - 6, rect.bottom - 2);
        let (text, ink) = if value.is_empty() && !focused {
            (placeholder, c(p.muted))
        } else {
            (value, c(p.text))
        };
        let disp = if focused {
            let with_caret = format!("{text}|");
            fit_uitk_tail(Weight::Regular, 11, &with_caret, clip.width())
        } else {
            fit_uitk_ellipsis(Weight::Regular, 11, text, clip.width())
        };
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            clip.left,
            rect.top + (rect.height() - FONT_H) / 2,
            &disp,
            ink,
            clip,
        );
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(STATUS_RECT.left, STATUS_RECT.top, STATUS_RECT.right, STATUS_RECT.top + 1),
            c(p.line),
        );
        let mode_s = if self.doc.mode == StudioMode::Prototype { "PREVIEW" } else { "DESIGN" };
        let line = format!(
            "{}  |  {} Screens / {} Nodes  |  ({}, {})  |  {}",
            mode_s,
            self.doc.top_frames().len(),
            self.doc.nodes.len(),
            self.doc.cursor_canvas.0,
            self.doc.cursor_canvas.1,
            self.doc.status
        );
        let status_clip = Rect::new(8, STATUS_RECT.top + 2, STATUS_RECT.right - 8, STATUS_RECT.bottom - 2);
        let fitted = fit_uitk_ellipsis(Weight::Regular, 11, &line, status_clip.width());
        fonts::draw_text(surf, &self.font, Weight::Regular, 11, 8, STATUS_RECT.top + 5, &fitted, c(p.text), status_clip);
    }
}

fn render_viewport_into(
    doc: &Document,
    font: &Font8x16<'_>,
    hover_hotspot: Option<u32>,
    surf: &mut SurfaceMut<'_>,
) {
    let local_vp = Rect::from_xywh(0, 0, surf.width as i32, surf.height as i32);
    let mut xf = layout::viewport_xform(doc);
    xf.ox -= VIEWPORT_RECT.left as f32;
    xf.oy -= VIEWPORT_RECT.top as f32;
    render_viewport_common(doc, font, hover_hotspot, surf, local_vp, xf);
}

fn render_viewport_direct(
    doc: &Document,
    font: &Font8x16<'_>,
    hover_hotspot: Option<u32>,
    surf: &mut SurfaceMut<'_>,
) {
    let xf = layout::viewport_xform(doc);
    render_viewport_common(doc, font, hover_hotspot, surf, VIEWPORT_RECT, xf);
}

fn render_viewport_common(
    doc: &Document,
    font: &Font8x16<'_>,
    hover_hotspot: Option<u32>,
    surf: &mut SurfaceMut<'_>,
    vp: Rect,
    xf: crate::render::CanvasXform,
) {
    let bg = if doc.mode == StudioMode::Prototype {
        Color::rgb(11, 17, 32)
    } else if doc.canvas_dark {
        Color::rgb(17, 24, 39)
    } else {
        Color::rgb(226, 232, 240)
    };
    surf.fill_rect(vp, bg);

    if doc.mode == StudioMode::Design {
        // Subtle dot grid
        let dot_col = if doc.canvas_dark {
            Color::rgb(45, 58, 78)
        } else {
            Color::rgb(148, 163, 184)
        };
        let step = 20;
        let mut gy = vp.top + 12;
        while gy < vp.bottom {
            let mut gx = vp.left + 12;
            while gx < vp.right {
                surf.put_rgb(gx, gy, dot_col);
                gx += step;
            }
            gy += step;
        }
    } else {
        // Prototype Preview top banner inside viewport
        let banner = Rect::from_xywh(vp.left, vp.top, vp.width(), 30);
        surf.fill_rect(banner, Color::rgb(15, 23, 42));
        surf.fill_rect(Rect::from_xywh(banner.left, banner.bottom - 1, banner.width(), 1), Color::rgb(6, 182, 212));
        let sname = doc.node_name(doc.preview_frame_id);
        let txt = format!("PROTOTYPE PREVIEW  |  {}  |  Click linked buttons (Esc to exit)", sname);
        let bclip = Rect::new(banner.left + 10, banner.top + 2, banner.right - 10, banner.bottom - 2);
        let fitted = fit_uitk_ellipsis(Weight::Bold, 11, &txt, bclip.width());
        fonts::draw_text(surf, font, Weight::Bold, 11, bclip.left, banner.top + 7, &fitted, Color::rgb(56, 189, 248), bclip);
    }

    // Determine which screen frame(s) to paint
    let screen_ids: Vec<u32> = if doc.mode == StudioMode::Prototype {
        alloc::vec![doc.preview_frame_id]
    } else {
        doc.top_frames().into_iter().filter(|f| f.visible).map(|f| f.id).collect()
    };

    for sid in screen_ids {
        // Screen title above frame in Design Mode
        if doc.mode == StudioMode::Design {
            if let Some(scr) = doc.nodes.iter().find(|n| n.id == sid) {
                let hx = libm::roundf(xf.map_x(scr.x as f32)) as i32;
                let hy = libm::roundf(xf.map_y(scr.y as f32)) as i32 - 16;
                let sw = libm::roundf((scr.w as f32) * xf.scale).max(40.0) as i32;
                let col = if doc.active_frame_id == sid {
                    Color::rgb(56, 189, 248)
                } else if doc.canvas_dark {
                    Color::rgb(148, 163, 184)
                } else {
                    Color::rgb(51, 65, 85)
                };
                let tag = match scr.auto_layout {
                    AutoLayoutMode::Vertical => format!("{} [Auto-V]", scr.name),
                    AutoLayoutMode::Horizontal => format!("{} [Auto-H]", scr.name),
                    AutoLayoutMode::None => scr.name.clone(),
                };
                let tclip = Rect::from_xywh(hx, hy.max(vp.top), sw + 18, 18).intersect(vp);
                if !tclip.is_empty() {
                    let fitted = fit_uitk_ellipsis(Weight::Bold, 11, &tag, tclip.width());
                    fonts::draw_text(surf, font, Weight::Bold, 11, hx, hy, &fitted, col, tclip);
                }
            }
        }

        // Iterative pre-order render of screen + children
        let mut stack: Vec<u32> = alloc::vec![sid];
        while let Some(nid) = stack.pop() {
            let Some(n) = doc.nodes.iter().find(|x| x.id == nid && x.visible) else {
                continue;
            };
            {
                let mut target = SurfaceTarget { surf, clip: vp };
                render_node_box(&mut target, &doc.nodes, n, xf, false);
            }

            // Scaled crisp typography inside node: compact bitmap font when zoomed out (< 0.72),
            // native `uitk` font at larger zooms / non-ASCII, strictly clipped inside inner rect!
            if !n.text.is_empty() {
                if let Some(wr) = node_world_rect(&doc.nodes, n.id) {
                    let sx = libm::roundf(xf.map_x(wr.x as f32)) as i32;
                    let sy = libm::roundf(xf.map_y(wr.y as f32)) as i32;
                    let sw = libm::roundf((wr.w as f32) * xf.scale).max(4.0) as i32;
                    let sh = libm::roundf((wr.h as f32) * xf.scale).max(4.0) as i32;
                    let centered = matches!(n.kind, NodeKind::Button | NodeKind::Avatar | NodeKind::Badge);
                    let pad_x = match n.kind {
                        NodeKind::Avatar => 1,
                        NodeKind::Badge => 2,
                        NodeKind::Text => 1,
                        NodeKind::Button => (4.0 * xf.scale).max(2.0) as i32,
                        _ => (10.0 * xf.scale).max(4.0) as i32,
                    };
                    let pad_y = if sh >= 14 { 1 } else { 0 };
                    let inner = Rect::from_xywh(
                        sx + pad_x,
                        sy + pad_y,
                        (sw - pad_x * 2).max(0),
                        (sh - pad_y * 2).max(0),
                    )
                    .intersect(vp);
                    if inner.width() > 2 && inner.height() > 2 {
                        let scaled_fs = (n.font_size as f32) * xf.scale;
                        if xf.scale < 0.72 && n.text.is_ascii() {
                            let size_mode = if scaled_fs < 7.5 {
                                CompactFontSize::Compact4x6
                            } else {
                                CompactFontSize::Medium5x7
                            };
                            let gh = size_mode.height();
                            let fitted = fit_compact_ellipsis(size_mode, &n.text, inner.width());
                            let tw = measure_compact_text(size_mode, &fitted);
                            let tx = if centered {
                                inner.left + ((inner.width() - tw) / 2).max(0)
                            } else {
                                inner.left
                            };
                            let ty = if sh > gh {
                                sy + ((sh - gh) / 2).max(1)
                            } else {
                                sy
                            };
                            let mut target = SurfaceTarget { surf, clip: inner };
                            draw_compact_text(
                                &mut target,
                                size_mode,
                                tx,
                                ty,
                                inner.right - tx,
                                &fitted,
                                n.text_color,
                                n.opacity,
                            );
                        } else {
                            let px = libm::roundf(scaled_fs.clamp(12.0, 20.0)) as u16;
                            let weight = if n.bold { Weight::Bold } else { Weight::Regular };
                            let fitted = fit_uitk_ellipsis(weight, px, &n.text, inner.width());
                            let tw = fonts::text_width(weight, px, &fitted);
                            let tx = if centered {
                                inner.left + ((inner.width() - tw) / 2).max(0)
                            } else {
                                inner.left
                            };
                            let ty = sy + (sh - FONT_H) / 2;
                            fonts::draw_text(
                                surf,
                                font,
                                weight,
                                px,
                                tx,
                                ty,
                                &fitted,
                                n.text_color.to_gui_color(),
                                inner,
                            );
                        }
                    }
                }
            }

            // Subtle cyan hover outline on interactive hotspots in Prototype Preview Mode
            if doc.mode == StudioMode::Prototype && n.is_hotspot() {
                if let Some(wr) = node_world_rect(&doc.nodes, n.id) {
                    let sx = libm::roundf(xf.map_x(wr.x as f32)) as i32;
                    let sy = libm::roundf(xf.map_y(wr.y as f32)) as i32;
                    let sw = libm::roundf((wr.w as f32) * xf.scale).max(4.0) as i32;
                    let sh = libm::roundf((wr.h as f32) * xf.scale).max(4.0) as i32;
                    let hr = Rect::from_xywh(sx - 2, sy - 2, sw + 4, sh + 4).intersect(vp);
                    let col = if hover_hotspot == Some(n.id) {
                        Color::rgb(56, 189, 248)
                    } else {
                        Color::rgb(14, 116, 144)
                    };
                    surf.draw_rounded_outline(hr, 6, col);
                }
            }

            let children: Vec<u32> = doc
                .nodes
                .iter()
                .filter(|ch| ch.parent_id == Some(n.id) && ch.visible)
                .map(|ch| ch.id)
                .collect();
            for cid in children.into_iter().rev() {
                stack.push(cid);
            }
        }
    }

    // Design Mode overlays: cyan prototype flow arrows + selection handles
    if doc.mode == StudioMode::Design {
        if doc.show_flows {
            let mut target = SurfaceTarget { surf, clip: vp };
            let mut flow_idx = 0i32;
            for n in doc.nodes.iter().filter(|n| n.visible && !n.link_back && n.link_target.is_some()) {
                let Some(tid) = n.link_target else { continue };
                let Some(src) = node_world_rect(&doc.nodes, n.id) else { continue };
                let Some(dst) = node_world_rect(&doc.nodes, tid) else { continue };
                let forward = dst.cx() >= src.cx();
                let x0 = xf.map_x(if forward { src.right() as f32 } else { src.x as f32 });
                let y0 = xf.map_y(src.cy() as f32);
                let x1 = xf.map_x(if forward { dst.x as f32 } else { dst.right() as f32 });
                let y1_target = if (dst.cx() - src.cx()).abs() > 500 {
                    dst.y + dst.h - 60 - (flow_idx % 3) * 28
                } else {
                    src.cy().clamp(dst.y + 72, dst.y + dst.h - 64)
                };
                let y1 = xf.map_y(y1_target as f32);
                draw_flow_arrow(&mut target, x0, y0, x1, y1, xf.scale, doc.selected_id == Some(n.id));
                flow_idx += 1;
            }
        }

        if let Some(sid) = doc.selected_id {
            if let Some(wr) = node_world_rect(&doc.nodes, sid) {
                let sx = libm::roundf(xf.map_x(wr.x as f32)) as i32;
                let sy = libm::roundf(xf.map_y(wr.y as f32)) as i32;
                let sw = libm::roundf((wr.w as f32) * xf.scale).max(4.0) as i32;
                let sh = libm::roundf((wr.h as f32) * xf.scale).max(4.0) as i32;
                let sel_r = Rect::from_xywh(sx - 2, sy - 2, sw + 4, sh + 4).intersect(vp);
                let accent = Color::rgb(56, 189, 248);
                surf.draw_rect_outline(sel_r, accent, 1);
                for (hx, hy) in [
                    (sel_r.left, sel_r.top),
                    (sel_r.right, sel_r.top),
                    (sel_r.left, sel_r.bottom),
                    (sel_r.right, sel_r.bottom),
                ] {
                    let knob = Rect::from_xywh(hx - 3, hy - 3, 6, 6).intersect(vp);
                    surf.fill_rect(knob, Color::rgb(255, 255, 255));
                    surf.draw_rect_outline(knob, accent, 1);
                }
            }
        }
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
        "FigStudio Pro",
    ) else {
        return 2;
    };

    let mut app = Box::new(App::new());
    app.draw(&mut client, &mut win);
    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
    let mut last_win_pos = (win.x, win.y);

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
                    app.log_exit(&mut client, win.wid, "close_request");
                    let _ = client.destroy_window(win.wid);
                    return 0;
                }
                UiEvent::ThemeChanged(_) => {
                    redraw = true;
                }
                UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                    if !win.focused {
                        app.win_drag = None;
                        app.doc.drag = None;
                    }
                    if (win.active, win.focused) != (prev_active, prev_focused) {
                        redraw = true;
                    }
                }
                UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                    if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                        app.log_exit(&mut client, win.wid, "alt_f4");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    redraw |= app.handle_key(k.vk, k.modifiers, k.input);
                }
                UiEvent::SemanticAct(act) => {
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut log = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("figstudio"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log,
                        now_ms(),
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
                    let domain_log = core::mem::replace(&mut app.doc.sem_log, log);
                    semantic::merge_semantic_log(&mut app.doc.sem_log, &domain_log);
                    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
                    if mutated {
                        app.draw(&mut client, &mut win);
                        last_win_pos = (win.x, win.y);
                        redraw = false;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN => {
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
                            match app.hit_test_ui(p.x, p.y) {
                                Some(UiTarget::Viewport) => {
                                    let xf = layout::viewport_xform(&app.doc);
                                    let (cx, cy) = xf.unmap(p.x as f32, p.y as f32);
                                    app.doc.begin_canvas_press(cx, cy);
                                    let st = app.doc.status.clone();
                                    app.doc.sem_log.log_human(
                                        now_ms(),
                                        NID_CANVAS,
                                        "canvas.click",
                                        "FigStudio Canvas",
                                        &st,
                                    );
                                    redraw = true;
                                }
                                Some(target) => {
                                    app.handle_ui_click(target);
                                    redraw = true;
                                }
                                None => {
                                    app.doc.focus = FocusField::None;
                                    redraw = true;
                                }
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        let ts = now_ms();
                        if app.doc.inspector_tab == InspectorTab::Design
                            && layout::layers_list_rect().contains_point(p.x, p.y)
                        {
                            let total = app.doc.inspector_layer_ids().len();
                            let max_scroll = total.saturating_sub(MAX_VISIBLE_LAYERS);
                            if p.wheel > 0 {
                                app.doc.layer_scroll = app.doc.layer_scroll.saturating_sub(1);
                            } else if p.wheel < 0 {
                                app.doc.layer_scroll = (app.doc.layer_scroll + 1).min(max_scroll);
                            }
                            app.doc.sem_log.log_human(
                                ts,
                                NID_LAYERS_LIST,
                                "scroll",
                                "Layers List",
                                &format!("offset={}", app.doc.layer_scroll),
                            );
                            redraw = true;
                        } else if VIEWPORT_RECT.contains_point(p.x, p.y) {
                            if p.wheel > 0 {
                                app.doc.zoom_in();
                            } else if p.wheel < 0 {
                                app.doc.zoom_out();
                            }
                            let st = app.doc.status.clone();
                            app.doc.sem_log.log_human(ts, NID_CANVAS, "wheel", "FigStudio Canvas", &st);
                            redraw = true;
                        }
                    }
                    POINTER_KIND_MOVE => {
                        if let Some((dx, dy)) = app.win_drag {
                            let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                            if (nx, ny) != (win.x, win.y) {
                                let _ = client.move_window(&mut win, nx, ny);
                            }
                        } else if app.doc.drag.is_some() {
                            let xf = layout::viewport_xform(&app.doc);
                            let (cx, cy) = xf.unmap(p.x as f32, p.y as f32);
                            redraw |= app.doc.update_canvas_drag(cx, cy);
                        } else {
                            if VIEWPORT_RECT.contains_point(p.x, p.y) {
                                let xf = layout::viewport_xform(&app.doc);
                                let (cx, cy) = xf.unmap(p.x as f32, p.y as f32);
                                app.doc.cursor_canvas = (cx as i32, cy as i32);
                                if app.doc.mode == StudioMode::Prototype {
                                    let hs = app.doc.hit_test_preview_hotspot(cx as i32, cy as i32);
                                    if hs != app.hover_hotspot {
                                        app.hover_hotspot = hs;
                                        redraw = true;
                                    }
                                }
                            }
                            let nh = app.hit_test_ui(p.x, p.y);
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        if app.doc.drag.is_some() {
                            redraw |= app.doc.finish_canvas_drag();
                            if redraw {
                                app.doc.sem_log.log_human(
                                    now_ms(),
                                    NID_CANVAS,
                                    "canvas.drag",
                                    "FigStudio Canvas",
                                    "move_end",
                                );
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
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
        let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
        client.maybe_send_idle_ack(win.pending_commit);
        if client.is_disconnected() || client.wait_forever().is_err() {
            return 0;
        }
    }
}
