//! RefBoard — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! stack safety, neutral dark artist canvas (`desktop_theme().palette()`), and
//! zero text overflow via `uitk::fonts::text_width` truncation & word-wrapping.

use alloc::{boxed::Box, format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::{NativeFs, RgbaImage};
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    theme, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_CROSS, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN,
    MK_LBUTTON, MK_RBUTTON, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN, POINTER_KIND_MOVE,
    POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_HOME, VK_LEFT,
    VK_RETURN, VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
};

use crate::engine::{now_ms, scale_step_down, scale_step_up, DragState, RefBoardDoc, PAN_KEY_STEP};
use crate::layout::{
    self, card_body_screen_rect, card_resize_handle_rect, card_screen_header_h, card_screen_rect,
    UiTarget, CANVAS_RECT, INSPECTOR_RECT, PALETTE_BAR_RECT, STATUS_RECT, TOOLBAR_RECT, WIN_H,
    WIN_W, WIN_X, WIN_Y,
};
use crate::model::{
    rgb_to_luma, sample_card_image_pixel, xrgb_to_grayscale, CardKind, FocusField, RefCard, Tool,
    MAX_CARD_SCALE, MIN_CARD_SCALE, PALETTE_SLOTS, ZOOM_STEPS,
};
use crate::semantic::{
    self, NID_ADD_IMG, NID_ADD_NOTE, NID_ADD_STUDY, NID_APP_CTL, NID_ARRANGE_GRID,
    NID_ARRANGE_ROW, NID_CANVAS, NID_CARD_DELETE, NID_CARD_FLIP_H, NID_CARD_FLIP_V,
    NID_CARD_FRONT, NID_CARD_GRAY, NID_CARD_ITEM_BASE, NID_CARD_LOCK, NID_CARD_SCALE_DOWN,
    NID_CARD_SCALE_RESET, NID_CARD_SCALE_UP, NID_CENTER_CANVAS, NID_EXPORT_GPL, NID_EXPORT_HEX,
    NID_EXPORT_PNG, NID_EXTRACT_PALETTE, NID_FOCUS_SEL, NID_GRAY_GLOBAL, NID_LOAD, NID_NOTE_INPUT,
    NID_PALETTE_SLOT_BASE, NID_PATH_INPUT, NID_PIN_COLOR, NID_REDO, NID_RESET_SHOWCASE, NID_SAVE,
    NID_SORT_PALETTE, NID_TOOL_EYEDROPPER, NID_TOOL_SELECT, NID_UNDO, NID_ZOOM_CYCLE, NID_ZOOM_IN,
    NID_ZOOM_OUT, NID_ZOOM_PRESET_BASE,
};

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

#[inline]
fn clip_rect(a: Rect, b: Rect) -> Option<Rect> {
    let left = a.left.max(b.left);
    let top = a.top.max(b.top);
    let right = a.right.min(b.right);
    let bottom = a.bottom.min(b.bottom);
    if right > left && bottom > top {
        Some(Rect::new(left, top, right, bottom))
    } else {
        None
    }
}

/// Measure with `uitk::fonts::text_width` and cleanly truncate with `..` so text NEVER overflows.
fn fit_text_ellipsis(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 4 || text.is_empty() {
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

/// Word-wrap text into lines that strictly fit `max_w` using exact `uitk::fonts::text_width`.
fn wrap_text_lines(
    weight: Weight,
    px: u16,
    text: &str,
    max_w: i32,
    max_lines: usize,
) -> Vec<String> {
    let mut lines = Vec::new();
    if max_w <= 8 || max_lines == 0 {
        return lines;
    }
    let mut cur = String::new();
    for word in text.split_whitespace() {
        if lines.len() >= max_lines {
            break;
        }
        let cand = if cur.is_empty() {
            String::from(word)
        } else {
            format!("{cur} {word}")
        };
        if fonts::text_width(weight, px, &cand) <= max_w {
            cur = cand;
        } else if cur.is_empty() {
            lines.push(fit_text_ellipsis(weight, px, word, max_w));
        } else {
            lines.push(cur);
            if lines.len() >= max_lines {
                cur = String::new();
                break;
            }
            cur = fit_text_ellipsis(weight, px, word, max_w);
        }
    }
    if !cur.is_empty() && lines.len() < max_lines {
        lines.push(fit_text_ellipsis(weight, px, &cur, max_w));
    }
    lines
}

pub struct App {
    doc: RefBoardDoc,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        Self {
            doc: RefBoardDoc::new(),
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            semantic_hash: 0,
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
            "refboard",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn handle_ui_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        match target {
            UiTarget::AddImage => {
                if let Err(e) = self.doc.add_image_from_fs(&self.fs, None) {
                    self.doc.status = format!("Import image: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_ADD_IMG, "add.image", "board", &format!("{} cards", self.doc.cards.len()));
                }
            }
            UiTarget::AddNote => {
                let id = self.doc.add_sticky_note(None);
                self.doc.sem_log.log_human(ts, NID_ADD_NOTE, "add.note", "board", &format!("id={id}"));
            }
            UiTarget::AddStudy => {
                let id = self.doc.add_study_card(None);
                self.doc.sem_log.log_human(ts, NID_ADD_STUDY, "add.study", "board", &format!("id={id}"));
            }
            UiTarget::SaveBoard => {
                if let Err(e) = self.doc.save_board_json(&mut self.fs) {
                    self.doc.status = format!("Save failed: {e}");
                } else {
                    let p = self.doc.file_path.clone();
                    self.doc.sem_log.log_human(ts, NID_SAVE, "save", "board", &p);
                }
            }
            UiTarget::LoadBoard => {
                if let Err(e) = self.doc.load_board_json(&self.fs) {
                    self.doc.status = format!("Load failed: {e}");
                } else {
                    let p = self.doc.file_path.clone();
                    self.doc.sem_log.log_human(ts, NID_LOAD, "load", "board", &p);
                }
            }
            UiTarget::ExportPng => {
                if let Err(e) = self.doc.export_moodboard_png(&mut self.fs) {
                    self.doc.status = format!("PNG export failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_EXPORT_PNG, "export.png", "moodboard.png", "ok");
                }
            }
            UiTarget::ExportGpl => {
                if let Err(e) = self.doc.export_palette_gpl_to_fs(&mut self.fs) {
                    self.doc.status = format!("GPL export failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_EXPORT_GPL, "export.gpl", "moodboard.gpl", "ok");
                }
            }
            UiTarget::ExportHex => {
                if let Err(e) = self.doc.export_palette_hex_to_fs(&mut self.fs) {
                    self.doc.status = format!("HEX export failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_EXPORT_HEX, "export.hex", "moodboard.hex", "ok");
                }
            }
            UiTarget::Undo => {
                self.doc.undo();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, NID_UNDO, "undo", "history", &st);
            }
            UiTarget::Redo => {
                self.doc.redo();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, NID_REDO, "redo", "history", &st);
            }
            UiTarget::ToolSelect => {
                self.doc.set_tool(Tool::Select);
                self.doc.sem_log.log_human(ts, NID_TOOL_SELECT, "tool", "canvas", "select");
            }
            UiTarget::ToolEyedropper => {
                self.doc.set_tool(Tool::Eyedropper);
                self.doc.sem_log.log_human(ts, NID_TOOL_EYEDROPPER, "tool", "canvas", "eyedropper");
            }
            UiTarget::GlobalGrayscale => {
                self.doc.toggle_global_grayscale();
                self.doc.sem_log.log_human(ts, NID_GRAY_GLOBAL, "toggle", "Global Grayscale", if self.doc.global_grayscale { "on" } else { "off" });
            }
            UiTarget::ArrangeGrid => {
                self.doc.arrange_pack_grid();
                self.doc.sem_log.log_human(ts, NID_ARRANGE_GRID, "arrange", "board", "grid");
            }
            UiTarget::ArrangeRow => {
                self.doc.arrange_row_strip();
                self.doc.sem_log.log_human(ts, NID_ARRANGE_ROW, "arrange", "board", "row");
            }
            UiTarget::FocusSelected => {
                self.doc.focus_selected();
                self.doc.sem_log.log_human(ts, NID_FOCUS_SEL, "focus", "camera", &format!("({},{})", self.doc.cam_x, self.doc.cam_y));
            }
            UiTarget::CenterCanvas => {
                self.doc.center_canvas();
                self.doc.sem_log.log_human(ts, NID_CENTER_CANVAS, "center", "camera", "100%");
            }
            UiTarget::ZoomOut => {
                self.doc.zoom_step(-1);
                self.doc.sem_log.log_human(ts, NID_ZOOM_OUT, "zoom", "Canvas Zoom", &format!("{}%", self.doc.zoom_pct));
            }
            UiTarget::ZoomCycle => {
                self.doc.cycle_zoom();
                self.doc.sem_log.log_human(ts, NID_ZOOM_CYCLE, "zoom", "Canvas Zoom", &format!("{}%", self.doc.zoom_pct));
            }
            UiTarget::ZoomIn => {
                self.doc.zoom_step(1);
                self.doc.sem_log.log_human(ts, NID_ZOOM_IN, "zoom", "Canvas Zoom", &format!("{}%", self.doc.zoom_pct));
            }
            UiTarget::CardScaleDown => {
                self.doc.scale_selected_by(scale_step_down());
                let sc = self.doc.selected_card().map(|c| c.scale_pct).unwrap_or(100);
                self.doc.sem_log.log_human(ts, NID_CARD_SCALE_DOWN, "card.scale", "card", &format!("{sc}%"));
            }
            UiTarget::CardScaleReset => {
                self.doc.reset_selected_scale();
                self.doc.sem_log.log_human(ts, NID_CARD_SCALE_RESET, "card.scale", "card", "100%");
            }
            UiTarget::CardScaleUp => {
                self.doc.scale_selected_by(scale_step_up());
                let sc = self.doc.selected_card().map(|c| c.scale_pct).unwrap_or(100);
                self.doc.sem_log.log_human(ts, NID_CARD_SCALE_UP, "card.scale", "card", &format!("{sc}%"));
            }
            UiTarget::CardFlipH => {
                self.doc.toggle_flip_h();
                self.doc.sem_log.log_human(ts, NID_CARD_FLIP_H, "card.flip_h", "card", "toggle");
            }
            UiTarget::CardFlipV => {
                self.doc.toggle_flip_v();
                self.doc.sem_log.log_human(ts, NID_CARD_FLIP_V, "card.flip_v", "card", "toggle");
            }
            UiTarget::CardGrayscale => {
                self.doc.toggle_card_grayscale();
                self.doc.sem_log.log_human(ts, NID_CARD_GRAY, "card.gray", "card", "toggle");
            }
            UiTarget::CardBringFront => {
                self.doc.bring_selected_to_front();
                self.doc.sem_log.log_human(ts, NID_CARD_FRONT, "card.front", "card", "front");
            }
            UiTarget::CardLock => {
                self.doc.toggle_card_lock();
                self.doc.sem_log.log_human(ts, NID_CARD_LOCK, "card.lock", "card", "toggle");
            }
            UiTarget::CardDelete => {
                self.doc.delete_selected_card();
                self.doc.sem_log.log_human(ts, NID_CARD_DELETE, "card.delete", "board", &format!("{} left", self.doc.cards.len()));
            }
            UiTarget::ZoomPreset(i) => {
                if let Some(&pct) = ZOOM_STEPS.get(i) {
                    self.doc.set_zoom_pct(pct);
                    self.doc.sem_log.log_human(ts, NID_ZOOM_PRESET_BASE + i as u32, "zoom", "Canvas Zoom", &format!("{pct}%"));
                }
            }
            UiTarget::NoteInput => {
                self.doc.focus = FocusField::NoteText;
                self.doc.status = String::from("Editing sticky note — type text, Enter/Esc when done");
                self.doc.sem_log.log_human(ts, NID_NOTE_INPUT, "focus", "Sticky Note Text", "editing");
            }
            UiTarget::PinColor => {
                self.doc.pin_sampled_to_active_slot();
                self.doc.sem_log.log_human(ts, NID_PIN_COLOR, "palette.pin", "palette", &format!("slot={}", self.doc.active_swatch + 1));
            }
            UiTarget::ResetShowcase => {
                self.doc.reload_showcase();
                self.doc.sem_log.log_human(ts, NID_RESET_SHOWCASE, "reset", "board", "showcase");
            }
            UiTarget::CardListItem(row) => {
                if self.doc.select_visible_list_row(row) {
                    let title = self.doc.selected_card().map(|c| c.title.clone()).unwrap_or_default();
                    self.doc.sem_log.log_human(ts, NID_CARD_ITEM_BASE + row as u32, "card.select", &title, &format!("row={row}"));
                }
            }
            UiTarget::PathInput => {
                self.doc.focus = FocusField::FilePath;
                self.doc.status = String::from("Editing path — Enter to save/import, Esc to finish");
                self.doc.sem_log.log_human(ts, NID_PATH_INPUT, "focus", "Board / Image File Path", "editing");
            }
            UiTarget::ExtractPalette => {
                self.doc.auto_extract_palette();
                self.doc.sem_log.log_human(ts, NID_EXTRACT_PALETTE, "palette.extract", "palette", "8 colors");
            }
            UiTarget::SortPalette => {
                self.doc.sort_palette_by_luma();
                self.doc.sem_log.log_human(ts, NID_SORT_PALETTE, "palette.sort", "palette", "luma");
            }
            UiTarget::PaletteSlot(i) => {
                self.doc.select_swatch(i);
                let hex = self.doc.palette[i].hex_upper();
                self.doc.sem_log.log_human(ts, NID_PALETTE_SLOT_BASE + i as u32, "palette.slot", &hex, &format!("slot={}", i + 1));
            }
            UiTarget::Canvas => {}
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ts = now_ms();
        let ctrl = (mods & MOD_CTRL) != 0;
        let shift = (mods & MOD_SHIFT) != 0;

        // Focused text field editing (Sticky Note or File Path)
        if self.doc.focus != FocusField::None && !ctrl {
            match vk {
                VK_ESCAPE => {
                    self.doc.focus = FocusField::None;
                    self.doc.sem_log.log_human(ts, NID_APP_CTL, "text.cancel", "editor", "esc");
                    return true;
                }
                VK_RETURN => {
                    if self.doc.focus == FocusField::FilePath {
                        let p = self.doc.file_path.to_ascii_lowercase();
                        if p.ends_with(".png")
                            || p.ends_with(".bmp")
                            || p.ends_with(".ppm")
                            || p.ends_with(".jpg")
                            || p.ends_with(".jpeg")
                        {
                            if let Err(e) = self.doc.add_image_from_fs(&self.fs, None) {
                                self.doc.status = format!("Import failed: {e}");
                            }
                        } else if let Err(e) = self.doc.save_board_json(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        }
                    } else {
                        self.doc.status = String::from("Saved sticky note edit");
                        let txt = String::from(self.doc.active_note_text());
                        self.doc.sem_log.log_human(ts, NID_NOTE_INPUT, "note.commit", "Sticky Note Text", &txt);
                    }
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_BACK => {
                    return match self.doc.focus {
                        FocusField::NoteText => self.doc.pop_note_char(),
                        FocusField::FilePath => self.doc.file_path.pop().is_some(),
                        FocusField::None => false,
                    };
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
                        return match self.doc.focus {
                            FocusField::NoteText => self.doc.push_note_char(ch),
                            FocusField::FilePath => {
                                if self.doc.file_path.len() < 96 {
                                    self.doc.file_path.push(ch);
                                    true
                                } else {
                                    false
                                }
                            }
                            FocusField::None => false,
                        };
                    }
                    return false;
                }
            }
        }

        // Ctrl shortcuts
        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'z' => {
                        let ok = self.doc.undo();
                        if ok {
                            let st = self.doc.status.clone();
                            self.doc.sem_log.log_human(ts, NID_UNDO, "key.undo", "history", &st);
                        }
                        return ok;
                    }
                    b'y' => {
                        let ok = self.doc.redo();
                        if ok {
                            let st = self.doc.status.clone();
                            self.doc.sem_log.log_human(ts, NID_REDO, "key.redo", "history", &st);
                        }
                        return ok;
                    }
                    b's' => {
                        if let Err(e) = self.doc.save_board_json(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        } else {
                            let p = self.doc.file_path.clone();
                            self.doc.sem_log.log_human(ts, NID_SAVE, "key.save", "board", &p);
                        }
                        return true;
                    }
                    b'e' => {
                        if let Err(e) = self.doc.export_moodboard_png(&mut self.fs) {
                            self.doc.status = format!("PNG export failed: {e}");
                        } else {
                            self.doc.sem_log.log_human(ts, NID_EXPORT_PNG, "key.export_png", "moodboard.png", "ok");
                        }
                        return true;
                    }
                    b'+' | b'=' => {
                        self.doc.zoom_step(1);
                        self.doc.sem_log.log_human(ts, NID_ZOOM_CYCLE, "key.zoom", "Canvas Zoom", &format!("{}%", self.doc.zoom_pct));
                        return true;
                    }
                    b'-' => {
                        self.doc.zoom_step(-1);
                        self.doc.sem_log.log_human(ts, NID_ZOOM_CYCLE, "key.zoom", "Canvas Zoom", &format!("{}%", self.doc.zoom_pct));
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        match vk {
            VK_LEFT => {
                if shift {
                    self.doc.move_selected_by(-12, 0);
                    self.doc.sem_log.log_human(ts, NID_CANVAS, "key.move", "card", "dx=-12");
                } else {
                    self.doc.pan_by(-PAN_KEY_STEP, 0);
                    self.doc.sem_log.log_human(ts, NID_CANVAS, "key.pan", "camera", &format!("({},{})", self.doc.cam_x, self.doc.cam_y));
                }
                return true;
            }
            VK_RIGHT => {
                if shift {
                    self.doc.move_selected_by(12, 0);
                    self.doc.sem_log.log_human(ts, NID_CANVAS, "key.move", "card", "dx=12");
                } else {
                    self.doc.pan_by(PAN_KEY_STEP, 0);
                    self.doc.sem_log.log_human(ts, NID_CANVAS, "key.pan", "camera", &format!("({},{})", self.doc.cam_x, self.doc.cam_y));
                }
                return true;
            }
            VK_UP => {
                if shift {
                    self.doc.move_selected_by(0, -12);
                    self.doc.sem_log.log_human(ts, NID_CANVAS, "key.move", "card", "dy=-12");
                } else {
                    self.doc.pan_by(0, -PAN_KEY_STEP);
                    self.doc.sem_log.log_human(ts, NID_CANVAS, "key.pan", "camera", &format!("({},{})", self.doc.cam_x, self.doc.cam_y));
                }
                return true;
            }
            VK_DOWN => {
                if shift {
                    self.doc.move_selected_by(0, 12);
                    self.doc.sem_log.log_human(ts, NID_CANVAS, "key.move", "card", "dy=12");
                } else {
                    self.doc.pan_by(0, PAN_KEY_STEP);
                    self.doc.sem_log.log_human(ts, NID_CANVAS, "key.pan", "camera", &format!("({},{})", self.doc.cam_x, self.doc.cam_y));
                }
                return true;
            }
            VK_HOME => {
                self.doc.center_canvas();
                self.doc.sem_log.log_human(ts, NID_CENTER_CANVAS, "key.center", "camera", "100%");
                return true;
            }
            VK_TAB => {
                self.doc.cycle_selected_card();
                let title = self.doc.selected_card().map(|c| c.title.clone()).unwrap_or_default();
                self.doc.sem_log.log_human(ts, NID_CANVAS, "key.select", &title, "next");
                return true;
            }
            VK_DELETE | VK_BACK => {
                self.doc.delete_selected_card();
                self.doc.sem_log.log_human(ts, NID_CARD_DELETE, "key.delete", "board", &format!("{} left", self.doc.cards.len()));
                return true;
            }
            VK_ESCAPE => {
                self.doc.drag = None;
                self.doc.focus = FocusField::None;
                self.doc.set_tool(Tool::Select);
                self.doc.sem_log.log_human(ts, NID_TOOL_SELECT, "key.escape", "canvas", "select");
                return true;
            }
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            match b.to_ascii_lowercase() {
                b'i' => {
                    let next = if self.doc.tool == Tool::Eyedropper {
                        Tool::Select
                    } else {
                        Tool::Eyedropper
                    };
                    self.doc.set_tool(next);
                    self.doc.sem_log.log_human(ts, NID_TOOL_EYEDROPPER, "key.tool", "canvas", next.name());
                    return true;
                }
                b'h' => {
                    self.doc.toggle_flip_h();
                    self.doc.sem_log.log_human(ts, NID_CARD_FLIP_H, "key.flip_h", "card", "toggle");
                    return true;
                }
                b'v' => {
                    self.doc.toggle_flip_v();
                    self.doc.sem_log.log_human(ts, NID_CARD_FLIP_V, "key.flip_v", "card", "toggle");
                    return true;
                }
                b'g' => {
                    if shift {
                        self.doc.toggle_global_grayscale();
                        self.doc.sem_log.log_human(ts, NID_GRAY_GLOBAL, "key.gray_all", "board", if self.doc.global_grayscale { "on" } else { "off" });
                    } else {
                        self.doc.toggle_card_grayscale();
                        self.doc.sem_log.log_human(ts, NID_CARD_GRAY, "key.gray_card", "card", "toggle");
                    }
                    return true;
                }
                b'l' => {
                    self.doc.toggle_card_lock();
                    self.doc.sem_log.log_human(ts, NID_CARD_LOCK, "key.lock", "card", "toggle");
                    return true;
                }
                b'f' => {
                    self.doc.focus_selected();
                    self.doc.sem_log.log_human(ts, NID_FOCUS_SEL, "key.focus", "camera", "selected");
                    return true;
                }
                b'b' => {
                    self.doc.bring_selected_to_front();
                    self.doc.sem_log.log_human(ts, NID_CARD_FRONT, "key.front", "card", "front");
                    return true;
                }
                b'+' | b'=' => {
                    self.doc.scale_selected_by(scale_step_up());
                    self.doc.sem_log.log_human(ts, NID_CARD_SCALE_UP, "key.scale", "card", "+15%");
                    return true;
                }
                b'-' => {
                    self.doc.scale_selected_by(scale_step_down());
                    self.doc.sem_log.log_human(ts, NID_CARD_SCALE_DOWN, "key.scale", "card", "-15%");
                    return true;
                }
                b'[' => {
                    self.doc.zoom_step(-1);
                    self.doc.sem_log.log_human(ts, NID_ZOOM_OUT, "key.zoom", "Canvas Zoom", &format!("{}%", self.doc.zoom_pct));
                    return true;
                }
                b']' => {
                    self.doc.zoom_step(1);
                    self.doc.sem_log.log_human(ts, NID_ZOOM_IN, "key.zoom", "Canvas Zoom", &format!("{}%", self.doc.zoom_pct));
                    return true;
                }
                b'0' => {
                    self.doc.center_canvas();
                    self.doc.sem_log.log_human(ts, NID_CENTER_CANVAS, "key.center", "camera", "100%");
                    return true;
                }
                b'1'..=b'8' => {
                    let idx = (b - b'1') as usize;
                    self.doc.select_swatch(idx);
                    self.doc.sem_log.log_human(ts, NID_PALETTE_SLOT_BASE + idx as u32, "key.slot", "palette", &format!("slot={}", idx + 1));
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        let vis_n = self.doc.visible_card_list_indices().len();
        match layout::hit_ui(x, y, vis_n) {
            Some(UiTarget::NoteInput | UiTarget::PathInput) => CURSOR_IBEAM,
            Some(UiTarget::Canvas) => {
                if self.doc.tool == Tool::Eyedropper {
                    CURSOR_CROSS
                } else if self.doc.hit_card_at_screen(x, y).is_some() {
                    CURSOR_HAND
                } else {
                    CURSOR_ARROW
                }
            }
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Rendering (Pure Integer, Zero Text Overflow via `uitk::fonts::text_width`)
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = if self.doc.dirty {
            "RefBoard - Sci-Fi Character & Lighting Board *"
        } else {
            "RefBoard - Sci-Fi Character & Lighting Board"
        };
        widgets::draw_window_frame_themed(&mut surf, &self.font, title, win.active, true, appearance);

        self.draw_toolbar(&mut surf, p);
        self.draw_canvas(&mut surf, p);
        self.draw_inspector(&mut surf, p);
        self.draw_palette_bar(&mut surf, p);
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
        let fitted = fit_text_ellipsis(Weight::Regular, 12, label, (rect.width() - 6).max(4));
        let tw = fonts::text_width(Weight::Regular, 12, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(2);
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
        let fitted = fit_text_ellipsis(Weight::Bold, 12, label, (rect.width() - 6).max(4));
        let tw = fonts::text_width(Weight::Bold, 12, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(2);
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

        self.draw_pill(surf, layout::add_img_rect(), "+Img", false, true, self.hover == Some(UiTarget::AddImage), p);
        self.draw_pill(surf, layout::add_note_rect(), "+Note", false, true, self.hover == Some(UiTarget::AddNote), p);
        self.draw_pill(surf, layout::add_study_rect(), "+Study", false, true, self.hover == Some(UiTarget::AddStudy), p);

        surf.fill_rect(Rect::from_xywh(158, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::save_rect(), "Save", false, true, self.hover == Some(UiTarget::SaveBoard), p);
        self.draw_pill(surf, layout::load_rect(), "Load", false, true, self.hover == Some(UiTarget::LoadBoard), p);
        self.draw_accent_pill(
            surf,
            layout::export_png_rect(),
            "PNG",
            Color::rgb(13, 148, 136),
            self.hover == Some(UiTarget::ExportPng),
            p,
        );
        self.draw_pill(surf, layout::export_gpl_rect(), "GPL", false, true, self.hover == Some(UiTarget::ExportGpl), p);
        self.draw_pill(surf, layout::export_hex_rect(), "HEX", false, true, self.hover == Some(UiTarget::ExportHex), p);

        surf.fill_rect(Rect::from_xywh(369, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::undo_rect(), "Undo", false, self.doc.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::redo_rect(), "Redo", false, self.doc.can_redo(), self.hover == Some(UiTarget::Redo), p);

        surf.fill_rect(Rect::from_xywh(465, 39, 1, 22), c(p.line));
        self.draw_pill(
            surf,
            layout::tool_select_rect(),
            "Move",
            self.doc.tool == Tool::Select,
            true,
            self.hover == Some(UiTarget::ToolSelect),
            p,
        );
        self.draw_pill(
            surf,
            layout::tool_pick_rect(),
            "Pick",
            self.doc.tool == Tool::Eyedropper,
            true,
            self.hover == Some(UiTarget::ToolEyedropper),
            p,
        );
        self.draw_pill(
            surf,
            layout::global_gray_rect(),
            "Gray",
            self.doc.global_grayscale,
            true,
            self.hover == Some(UiTarget::GlobalGrayscale),
            p,
        );

        surf.fill_rect(Rect::from_xywh(606, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::arrange_grid_rect(), "Grid", false, !self.doc.cards.is_empty(), self.hover == Some(UiTarget::ArrangeGrid), p);
        self.draw_pill(surf, layout::arrange_row_rect(), "Row", false, !self.doc.cards.is_empty(), self.hover == Some(UiTarget::ArrangeRow), p);
        self.draw_pill(surf, layout::focus_sel_rect(), "Focus", false, self.doc.selected_card().is_some(), self.hover == Some(UiTarget::FocusSelected), p);
        self.draw_pill(surf, layout::center_canvas_rect(), "Center", false, true, self.hover == Some(UiTarget::CenterCanvas), p);

        surf.fill_rect(Rect::from_xywh(787, 39, 1, 22), c(p.line));
        self.draw_pill(
            surf,
            layout::zoom_out_rect(),
            "-",
            false,
            self.doc.zoom_pct > ZOOM_STEPS[0],
            self.hover == Some(UiTarget::ZoomOut),
            p,
        );
        let z_txt = format!("{}%", self.doc.zoom_pct);
        self.draw_pill(surf, layout::zoom_cycle_rect(), &z_txt, false, true, self.hover == Some(UiTarget::ZoomCycle), p);
        self.draw_pill(
            surf,
            layout::zoom_in_rect(),
            "+",
            false,
            self.doc.zoom_pct < ZOOM_STEPS[ZOOM_STEPS.len() - 1],
            self.hover == Some(UiTarget::ZoomIn),
            p,
        );
    }

    fn draw_canvas(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        // Ultra-clean neutral dark artist desk (PureRef aesthetic)
        let desk_bg = Color::rgb(22, 23, 27);
        surf.fill_rect(CANVAS_RECT, desk_bg);

        // Subtle world-aligned reference dot grid (step 32px in world space)
        let dot_col = Color::rgb(42, 45, 54);
        let step_s = ((32 * self.doc.zoom_pct + 50) / 100).max(16);
        let (ox, oy) = layout::world_to_screen(0, 0, self.doc.cam_x, self.doc.cam_y, self.doc.zoom_pct);
        let start_x = CANVAS_RECT.left + (ox - CANVAS_RECT.left).rem_euclid(step_s);
        let start_y = CANVAS_RECT.top + (oy - CANVAS_RECT.top).rem_euclid(step_s);
        let mut gy = start_y;
        while gy < CANVAS_RECT.bottom {
            let mut gx = start_x;
            while gx < CANVAS_RECT.right {
                surf.put_rgb(gx, gy, dot_col);
                gx += step_s;
            }
            gy += step_s;
        }

        // Draw all reference cards in ascending Z-order
        for idx in self.doc.cards_z_ascending() {
            let card = &self.doc.cards[idx];
            self.draw_card(surf, card, p);
        }

        // Clean top-left HUD pill (Board title + active mode badges)
        let hud_txt = if self.doc.global_grayscale {
            format!("{}  |  VALUE CHECK  |  {}%", self.doc.board_title, self.doc.zoom_pct)
        } else if self.doc.tool == Tool::Eyedropper {
            format!("{}  |  EYEDROPPER (click card)  |  {}%", self.doc.board_title, self.doc.zoom_pct)
        } else {
            format!("{}  |  {}%", self.doc.board_title, self.doc.zoom_pct)
        };
        let hud_fit = fit_text_ellipsis(Weight::Regular, 12, &hud_txt, CANVAS_RECT.width() - 32);
        let hud_w = (fonts::text_width(Weight::Regular, 12, &hud_fit) + 16).min(CANVAS_RECT.width() - 16);
        let hud_rect = Rect::from_xywh(CANVAS_RECT.left + 8, CANVAS_RECT.top + 6, hud_w, 20);
        surf.fill_rounded_rect_alpha(hud_rect, 4, Color::rgb(14, 15, 20), 210);
        surf.draw_rounded_outline(
            hud_rect,
            4,
            if self.doc.global_grayscale {
                Color::rgb(245, 180, 65)
            } else if self.doc.tool == Tool::Eyedropper {
                Color::rgb(44, 232, 245)
            } else {
                Color::rgb(52, 56, 68)
            },
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            hud_rect.left + 8,
            hud_rect.top + 3,
            &hud_fit,
            Color::rgb(220, 226, 238),
            hud_rect,
        );

        // Right border separator against inspector
        surf.fill_rect(
            Rect::new(CANVAS_RECT.right - 1, CANVAS_RECT.top, CANVAS_RECT.right, CANVAS_RECT.bottom),
            c(p.line),
        );
    }

    fn draw_card(&self, surf: &mut SurfaceMut<'_>, card: &RefCard, p: &gui_core::appearance::Palette) {
        let full = card_screen_rect(card, self.doc.cam_x, self.doc.cam_y, self.doc.zoom_pct);
        let Some(vis_full) = clip_rect(full, CANVAS_RECT) else {
            return;
        };
        let hh = card_screen_header_h(self.doc.zoom_pct);
        let head_rect = Rect::new(full.left, full.top, full.right, (full.top + hh).min(full.bottom));
        let body_rect = card_body_screen_rect(card, self.doc.cam_x, self.doc.cam_y, self.doc.zoom_pct);
        let is_sel = self.doc.selected_id == Some(card.id);
        let use_gray = self.doc.global_grayscale || card.grayscale;

        // Soft drop shadow clipped to CANVAS_RECT
        let shadow_r = Rect::from_xywh(full.left + 3, full.top + 3, full.width(), full.height());
        if let Some(vis_sh) = clip_rect(shadow_r, CANVAS_RECT) {
            surf.fill_rect_alpha(vis_sh, Color::rgb(6, 7, 10), 170);
        }

        match &card.kind {
            CardKind::Study { image_id, .. } | CardKind::Image { image_id, .. } => {
                // Header bar
                if let Some(vis_h) = clip_rect(head_rect, CANVAS_RECT) {
                    let hbg = if is_sel {
                        Color::rgb(36, 44, 58)
                    } else {
                        Color::rgb(30, 32, 40)
                    };
                    surf.fill_rect(vis_h, hbg);
                }
                // Image body pixels (clipped strictly to CANVAS_RECT)
                if let (Some(vis_b), Some(img)) = (clip_rect(body_rect, CANVAS_RECT), self.doc.images.get(*image_id)) {
                    let bw = body_rect.width().max(1);
                    let bh = body_rect.height().max(1);
                    for py in vis_b.top..vis_b.bottom {
                        let by = py - body_rect.top;
                        for px in vis_b.left..vis_b.right {
                            let bx = px - body_rect.left;
                            let argb = sample_card_image_pixel(
                                img,
                                bx,
                                by,
                                bw,
                                bh,
                                card.flip_h,
                                card.flip_v,
                                use_gray,
                            );
                            let (r, g, b, _) = RgbaImage::unpack(argb);
                            surf.put_rgb(px, py, Color::rgb(r, g, b));
                        }
                    }
                }
                // Title + status badges inside header (measured & clipped)
                if let Some(vis_h) = clip_rect(head_rect, CANVAS_RECT) {
                    let mut tag = String::new();
                    if card.flip_h { tag.push('H'); }
                    if card.flip_v { tag.push('V'); }
                    if card.grayscale { tag.push('G'); }
                    if card.locked { tag.push('L'); }
                    let label = if tag.is_empty() {
                        card.title.clone()
                    } else {
                        format!("{} [{}]", card.title, tag)
                    };
                    let fitted = fit_text_ellipsis(Weight::Regular, 12, &label, (head_rect.width() - 8).max(4));
                    fonts::draw_text(
                        surf,
                        &self.font,
                        Weight::Regular,
                        12,
                        head_rect.left + 4,
                        head_rect.top + (head_rect.height() - FONT_H).max(0) / 2,
                        &fitted,
                        Color::rgb(222, 228, 240),
                        vis_h,
                    );
                }
            }
            CardKind::StickyNote { text, tone } => {
                let (mut body_rgb, mut head_rgb, mut fold_rgb, ink_rgb) = tone.colors();
                if use_gray {
                    body_rgb = xrgb_to_grayscale(body_rgb);
                    head_rgb = xrgb_to_grayscale(head_rgb);
                    fold_rgb = xrgb_to_grayscale(fold_rgb);
                }
                if let Some(vis_h) = clip_rect(head_rect, CANVAS_RECT) {
                    surf.fill_rect(vis_h, c(head_rgb));
                    let lbl = if card.locked {
                        format!("{} [L]", card.title)
                    } else {
                        card.title.clone()
                    };
                    let fitted = fit_text_ellipsis(Weight::Bold, 12, &lbl, (head_rect.width() - 8).max(4));
                    fonts::draw_text(
                        surf,
                        &self.font,
                        Weight::Bold,
                        12,
                        head_rect.left + 5,
                        head_rect.top + (head_rect.height() - FONT_H).max(0) / 2,
                        &fitted,
                        c(ink_rgb),
                        vis_h,
                    );
                }
                if let Some(vis_b) = clip_rect(body_rect, CANVAS_RECT) {
                    surf.fill_rect(vis_b, c(body_rgb));
                    // Folded corner indicator bottom-right
                    let fold_r = Rect::from_xywh(body_rect.right - 12, body_rect.bottom - 12, 12, 12);
                    if let Some(vf) = clip_rect(fold_r, CANVAS_RECT) {
                        surf.fill_rect(vf, c(fold_rgb));
                    }
                    // Wrapped critique text measured via `text_width`
                    let max_w = (body_rect.width() - 14).max(16);
                    let max_lines = ((body_rect.height() - 10) / 16).max(1) as usize;
                    let lines = wrap_text_lines(Weight::Regular, 12, text, max_w, max_lines);
                    for (li, line) in lines.iter().enumerate() {
                        let ty = body_rect.top + 6 + (li as i32) * 16;
                        if ty + 14 > body_rect.bottom {
                            break;
                        }
                        fonts::draw_text(
                            surf,
                            &self.font,
                            Weight::Regular,
                            12,
                            body_rect.left + 7,
                            ty,
                            line,
                            c(ink_rgb),
                            vis_b,
                        );
                    }
                }
            }
        }

        // Outer frame outline (highlight cyan/accent if selected, amber if locked)
        let border_col = if is_sel {
            if card.locked {
                Color::rgb(245, 180, 65)
            } else {
                Color::rgb(44, 232, 245)
            }
        } else if card.locked {
            Color::rgb(176, 130, 56)
        } else {
            Color::rgb(64, 70, 84)
        };
        let thick = if is_sel { 2 } else { 1 };
        surf.draw_rect_outline(vis_full, border_col, thick);

        // Corner resize grip on selected unlocked card
        if is_sel && !card.locked {
            let grip = card_resize_handle_rect(card, self.doc.cam_x, self.doc.cam_y, self.doc.zoom_pct);
            if let Some(vg) = clip_rect(grip, CANVAS_RECT) {
                surf.fill_rect(vg, c(p.accent));
                surf.draw_rect_outline(vg, Color::rgb(255, 255, 255), 1);
            }
        }
    }

    fn draw_inspector(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(INSPECTOR_RECT, c(p.surface));

        // Section 1: Card Inspector Header
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            676,
            74,
            "CARD INSPECTOR",
            c(p.accent),
            INSPECTOR_RECT,
        );
        let cnt_str = format!("{} cards", self.doc.cards.len());
        let cw = fonts::text_width(Weight::Regular, 12, &cnt_str);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            872 - cw,
            74,
            &cnt_str,
            c(p.muted),
            INSPECTOR_RECT,
        );

        let sel = self.doc.selected_card();
        let has_sel = sel.is_some();
        let unlocked = sel.map(|card| !card.locked).unwrap_or(false);
        let cur_scale = sel.map(|card| card.scale_pct).unwrap_or(100);
        let sel_info = match sel {
            Some(card) => format!(
                "{} ({}x{} · {}%)",
                card.title, card.base_w, card.base_h, card.scale_pct
            ),
            None => String::from("No card selected"),
        };
        let sel_fit = fit_text_ellipsis(Weight::Regular, 12, &sel_info, 196);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            676,
            92,
            &sel_fit,
            c(p.text),
            INSPECTOR_RECT,
        );

        // Card scale row
        self.draw_pill(
            surf,
            layout::card_scale_down_rect(),
            "Scale -",
            false,
            unlocked && cur_scale > MIN_CARD_SCALE,
            self.hover == Some(UiTarget::CardScaleDown),
            p,
        );
        let sc_lbl = format!("{cur_scale}%");
        self.draw_pill(
            surf,
            layout::card_scale_reset_rect(),
            &sc_lbl,
            cur_scale == 100 && has_sel,
            unlocked,
            self.hover == Some(UiTarget::CardScaleReset),
            p,
        );
        self.draw_pill(
            surf,
            layout::card_scale_up_rect(),
            "Scale +",
            false,
            unlocked && cur_scale < MAX_CARD_SCALE,
            self.hover == Some(UiTarget::CardScaleUp),
            p,
        );

        // Card transform row
        self.draw_pill(
            surf,
            layout::card_flip_h_rect(),
            "Flip H",
            sel.map(|x| x.flip_h).unwrap_or(false),
            unlocked,
            self.hover == Some(UiTarget::CardFlipH),
            p,
        );
        self.draw_pill(
            surf,
            layout::card_flip_v_rect(),
            "Flip V",
            sel.map(|x| x.flip_v).unwrap_or(false),
            unlocked,
            self.hover == Some(UiTarget::CardFlipV),
            p,
        );
        self.draw_pill(
            surf,
            layout::card_gray_rect(),
            "Gray (G)",
            sel.map(|x| x.grayscale).unwrap_or(false),
            unlocked,
            self.hover == Some(UiTarget::CardGrayscale),
            p,
        );

        // Card order/lock/delete row
        self.draw_pill(
            surf,
            layout::card_front_rect(),
            "Front",
            false,
            has_sel,
            self.hover == Some(UiTarget::CardBringFront),
            p,
        );
        self.draw_pill(
            surf,
            layout::card_lock_rect(),
            if sel.map(|x| x.locked).unwrap_or(false) { "Unlock" } else { "Lock" },
            sel.map(|x| x.locked).unwrap_or(false),
            has_sel,
            self.hover == Some(UiTarget::CardLock),
            p,
        );
        let del_r = layout::card_delete_rect();
        if unlocked {
            self.draw_accent_pill(
                surf,
                del_r,
                "Delete",
                c(p.danger),
                self.hover == Some(UiTarget::CardDelete),
                p,
            );
        } else {
            self.draw_pill(surf, del_r, "Delete", false, false, false, p);
        }

        // Quick Zoom presets row (`50% 75% 100% 125% 150%`)
        for (i, &pct) in ZOOM_STEPS.iter().enumerate() {
            let lbl = format!("{pct}%");
            self.draw_pill(
                surf,
                layout::zoom_preset_rect(i),
                &lbl,
                self.doc.zoom_pct == pct,
                true,
                self.hover == Some(UiTarget::ZoomPreset(i)),
                p,
            );
        }

        // Section 2: Sticky Note Editor & Eyedropper Sample
        surf.fill_rect(Rect::from_xywh(676, 224, 196, 1), c(p.line));
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            676,
            228,
            "NOTE & EYEDROPPER",
            c(p.muted),
            INSPECTOR_RECT,
        );

        let note_rect = layout::note_input_rect();
        let note_focused = self.doc.focus == FocusField::NoteText;
        surf.fill_rounded_rect(note_rect, 4, c(p.inset));
        surf.draw_rounded_outline(
            note_rect,
            4,
            if note_focused { c(p.accent) } else { c(p.line) },
        );
        let note_raw = self.doc.active_note_text();
        let note_show = if note_focused {
            format!("{note_raw}_")
        } else if note_raw.is_empty() {
            String::from("Click to edit note...")
        } else {
            String::from(note_raw)
        };
        let note_fit = fit_text_ellipsis(Weight::Regular, 12, &note_show, note_rect.width() - 10);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            note_rect.left + 5,
            note_rect.top + 6,
            &note_fit,
            if note_raw.is_empty() && !note_focused { c(p.muted) } else { c(p.text) },
            note_rect,
        );

        // Sampled RGB/HEX readout + Pin button
        let sw_r = layout::sample_swatch_rect();
        let (sr, sg, sb) = self.doc.sampled_rgb;
        let disp_col = if self.doc.global_grayscale {
            let y = rgb_to_luma(sr, sg, sb);
            Color::rgb(y, y, y)
        } else {
            Color::rgb(sr, sg, sb)
        };
        surf.fill_rounded_rect(sw_r, 4, disp_col);
        surf.draw_rounded_outline(sw_r, 4, c(p.line));
        let hex_info = format!("#{:02X}{:02X}{:02X} ({},{},{})", sr, sg, sb, sr, sg, sb);
        let hex_fit = fit_text_ellipsis(Weight::Regular, 12, &hex_info, 114);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            705,
            283,
            &hex_fit,
            c(p.text),
            INSPECTOR_RECT,
        );
        self.draw_pill(
            surf,
            layout::pin_color_rect(),
            "Pin",
            false,
            true,
            self.hover == Some(UiTarget::PinColor),
            p,
        );

        // Section 3: Board Cards Stack
        surf.fill_rect(Rect::from_xywh(676, 308, 196, 1), c(p.line));
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            676,
            313,
            "BOARD CARDS",
            c(p.muted),
            INSPECTOR_RECT,
        );
        self.draw_pill(
            surf,
            layout::reset_showcase_rect(),
            "Reset",
            false,
            true,
            self.hover == Some(UiTarget::ResetShowcase),
            p,
        );

        let vis_cards = self.doc.visible_card_list_indices();
        for (row, &ci) in vis_cards.iter().enumerate() {
            let card = &self.doc.cards[ci];
            let r = layout::card_list_item_rect(row);
            let is_sel = self.doc.selected_id == Some(card.id);
            let hovered = self.hover == Some(UiTarget::CardListItem(row));
            let bg = if is_sel {
                c(p.selection)
            } else if hovered {
                c(p.raised)
            } else {
                c(p.inset)
            };
            surf.fill_rounded_rect(r, 3, bg);
            surf.draw_rounded_outline(r, 3, if is_sel { c(p.accent) } else { c(p.line) });
            let prefix = if card.is_note() { "[N]" } else { "[I]" };
            let lock_tag = if card.locked { " [L]" } else { "" };
            let row_txt = format!("{prefix} {}{lock_tag}", card.title);
            let row_fit = fit_text_ellipsis(Weight::Regular, 12, &row_txt, r.width() - 8);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                r.left + 4,
                r.top + 1,
                &row_fit,
                if is_sel { c(p.on_selection) } else { c(p.text) },
                r,
            );
        }

        // Section 4: File & Import Path
        surf.fill_rect(Rect::from_xywh(676, 431, 196, 1), c(p.line));
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            676,
            435,
            "BOARD / IMAGE PATH",
            c(p.muted),
            INSPECTOR_RECT,
        );
        let path_r = layout::path_input_rect();
        let path_focused = self.doc.focus == FocusField::FilePath;
        surf.fill_rounded_rect(path_r, 4, c(p.inset));
        surf.draw_rounded_outline(
            path_r,
            4,
            if path_focused { c(p.accent) } else { c(p.line) },
        );
        let path_show = if path_focused {
            format!("{}_", self.doc.file_path)
        } else {
            self.doc.file_path.clone()
        };
        let path_fit = fit_text_ellipsis(Weight::Regular, 12, &path_show, path_r.width() - 10);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            path_r.left + 5,
            path_r.top + 5,
            &path_fit,
            c(p.text),
            path_r,
        );
        let hint = fit_text_ellipsis(Weight::Regular, 12, "PNG/BMP/PPM/JPG or .refboard.json", 196);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            676,
            480,
            &hint,
            c(p.muted),
            INSPECTOR_RECT,
        );
    }

    fn draw_palette_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(PALETTE_BAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(PALETTE_BAR_RECT.left, PALETTE_BAR_RECT.top, PALETTE_BAR_RECT.right, PALETTE_BAR_RECT.top + 1),
            c(p.line),
        );

        let hdr = fit_text_ellipsis(Weight::Bold, 12, "BOARD PALETTE", 122);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            8,
            504,
            &hdr,
            c(p.accent),
            PALETTE_BAR_RECT,
        );

        self.draw_accent_pill(
            surf,
            layout::extract_palette_rect(),
            "Extract",
            Color::rgb(79, 70, 229),
            self.hover == Some(UiTarget::ExtractPalette),
            p,
        );
        self.draw_pill(
            surf,
            layout::sort_palette_rect(),
            "Sort",
            false,
            true,
            self.hover == Some(UiTarget::SortPalette),
            p,
        );

        for i in 0..PALETTE_SLOTS {
            let sw = &self.doc.palette[i];
            let r = layout::palette_slot_rect(i);
            let active = self.doc.active_swatch == i;
            let hovered = self.hover == Some(UiTarget::PaletteSlot(i));

            surf.fill_rounded_rect(r, 4, c(p.inset));

            let col_block = Rect::from_xywh(r.left + 2, r.top + 2, r.width() - 4, 21);
            let sw_col = if self.doc.global_grayscale {
                let y = rgb_to_luma(sw.r, sw.g, sw.b);
                Color::rgb(y, y, y)
            } else {
                Color::rgb(sw.r, sw.g, sw.b)
            };
            surf.fill_rounded_rect(col_block, 3, sw_col);

            let hex = sw.hex_upper();
            let fit_hex = fit_text_ellipsis(Weight::Regular, 12, &hex, r.width() - 6);
            let tw = fonts::text_width(Weight::Regular, 12, &fit_hex);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                r.left + ((r.width() - tw) / 2).max(2),
                r.top + 24,
                &fit_hex,
                if active { c(p.accent) } else { c(p.text) },
                r,
            );

            let border = if active {
                Color::rgb(44, 232, 245)
            } else if hovered {
                c(p.accent)
            } else {
                c(p.line)
            };
            surf.draw_rounded_outline(r, 4, border);
            if active {
                let inner = Rect::new(r.left + 1, r.top + 1, r.right - 1, r.bottom - 1);
                surf.draw_rounded_outline(inner, 3, border);
            }
        }
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.surface));
        surf.fill_rect(
            Rect::new(STATUS_RECT.left, STATUS_RECT.top, STATUS_RECT.right, STATUS_RECT.top + 1),
            c(p.line),
        );
        let line = format!(
            "Tool: {} ({})  |  Zoom {}%  |  Cam ({},{})  |  Gray:{}  |  {}",
            self.doc.tool.name(),
            self.doc.tool.shortcut(),
            self.doc.zoom_pct,
            self.doc.cam_x,
            self.doc.cam_y,
            if self.doc.global_grayscale { "ALL" } else { "OFF" },
            self.doc.status
        );
        let fitted = fit_text_ellipsis(Weight::Regular, 12, &line, STATUS_RECT.width() - 16);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            8,
            STATUS_RECT.top + 5,
            &fitted,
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
        "RefBoard",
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
                    let ts = now_ms();
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut log = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("refboard"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log,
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
                    let inner_log = core::mem::replace(&mut app.doc.sem_log, log);
                    semantic::merge_semantic_log(&mut app.doc.sem_log, &inner_log);
                    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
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
                            let vis_n = app.doc.visible_card_list_indices().len();
                            match layout::hit_ui(p.x, p.y, vis_n) {
                                Some(UiTarget::Canvas) => {
                                    let was_pick = app.doc.tool == Tool::Eyedropper && !(rbtn && !lbtn);
                                    if app.doc.begin_canvas_press(p.x, p.y, rbtn && !lbtn) {
                                        if was_pick {
                                            let (r, g, b) = app.doc.sampled_rgb;
                                            app.doc.sem_log.log_human(
                                                now_ms(),
                                                NID_CANVAS,
                                                "pick",
                                                "eyedropper",
                                                &format!("#{:02X}{:02X}{:02X}", r, g, b),
                                            );
                                        }
                                        redraw = true;
                                        user_interaction = true;
                                    }
                                }
                                Some(target) if lbtn => {
                                    app.handle_ui_click(target);
                                    redraw = true;
                                    user_interaction = true;
                                }
                                _ => {
                                    app.doc.focus = FocusField::None;
                                    redraw = true;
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
                            if app.doc.update_canvas_drag(p.x, p.y) {
                                redraw = true;
                            }
                        } else {
                            let vis_n = app.doc.visible_card_list_indices().len();
                            let nh = layout::hit_ui(p.x, p.y, vis_n);
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        let prev_drag = app.doc.drag;
                        if app.doc.finish_canvas_drag() {
                            let ts = now_ms();
                            match prev_drag {
                                Some(DragState::Pan { .. }) => {
                                    app.doc.sem_log.log_human(
                                        ts,
                                        NID_CANVAS,
                                        "pan.commit",
                                        "camera",
                                        &format!("({},{})", app.doc.cam_x, app.doc.cam_y),
                                    );
                                }
                                Some(DragState::MoveCard { card_id, pushed_undo: true, .. }) => {
                                    if let Some(c) = app.doc.cards.iter().find(|c| c.id == card_id) {
                                        let detail = format!("id={} ({},{})", c.id, c.x, c.y);
                                        let title = c.title.clone();
                                        app.doc.sem_log.log_human(ts, NID_CANVAS, "move.commit", &title, &detail);
                                    }
                                }
                                Some(DragState::ResizeCard { card_id, pushed_undo: true, .. }) => {
                                    if let Some(c) = app.doc.cards.iter().find(|c| c.id == card_id) {
                                        let detail = format!("id={} {}%", c.id, c.scale_pct);
                                        let title = c.title.clone();
                                        app.doc.sem_log.log_human(ts, NID_CANVAS, "scale.commit", &title, &detail);
                                    }
                                }
                                _ => {}
                            }
                            redraw = true;
                            user_interaction = true;
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        if CANVAS_RECT.contains_point(p.x, p.y) {
                            let ts = now_ms();
                            if p.wheel > 0 {
                                app.doc.zoom_step(1);
                                app.doc.sem_log.log_human(ts, NID_CANVAS, "wheel.zoom", "Canvas Zoom", &format!("{}%", app.doc.zoom_pct));
                                redraw = true;
                                user_interaction = true;
                            } else if p.wheel < 0 {
                                app.doc.zoom_step(-1);
                                app.doc.sem_log.log_human(ts, NID_CANVAS, "wheel.zoom", "Canvas Zoom", &format!("{}%", app.doc.zoom_pct));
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
