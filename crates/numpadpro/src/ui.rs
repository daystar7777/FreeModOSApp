//! NumPad Pro — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! bare-metal stack safety, Soulver/Numi split-column dark-glass aesthetic with
//! glowing emerald/cyan live answer column, measured zero-overflow typography,
//! clipboard copy, and zero-CPU idle event loop.

use alloc::{boxed::Box, format, string::String};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{Color, Font8x16, Rect, SurfaceMut};
use studio_io::NativeFs;
use uitk::{
    clipboard, desktop_theme,
    fonts::{self, Weight},
    vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
    MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
    VK_DELETE, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_TAB, VK_UP, WS_VISIBLE,
};

use crate::doc::{now_ms, FocusField, NumPadDoc, PRESETS, SNIPPETS};
use crate::eval::AnswerKind;
use crate::layout::{
    self, UiTarget, BOTTOM_BAR_RECT, HEADER_RECT, SHEET_RECT, SNIPPET_BAR_RECT, SPLIT_X,
    STATUS_RECT, TOOLBAR_RECT, VISIBLE_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::semantic::{
    self, NID_ADD_LINE, NID_APP_CTL, NID_CLEAR, NID_COPY_ALL, NID_COPY_SEL, NID_CSS_BASE,
    NID_DEL_LINE, NID_DUP_LINE, NID_EXPORT_MD, NID_EXPORT_TXT, NID_INSERT_SUM, NID_LINE_ANS_BASE,
    NID_LINE_EXPR_BASE, NID_LOAD_JSON, NID_MOVE_DOWN, NID_MOVE_UP, NID_PATH_INPUT, NID_PRESET_BASE,
    NID_REDO, NID_SAVE_JSON, NID_SCROLL_DOWN, NID_SCROLL_UP, NID_SHEET_SCROLL, NID_SNIPPET_BASE,
    NID_UNDO,
};

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

#[inline]
fn blend_rgb(a: Color, b: Color, num: u32, den: u32) -> Color {
    let inv = den.saturating_sub(num);
    Color::rgb(
        ((a.r as u32 * inv + b.r as u32 * num + den / 2) / den) as u8,
        ((a.g as u32 * inv + b.g as u32 * num + den / 2) / den) as u8,
        ((a.b as u32 * inv + b.b as u32 * num + den / 2) / den) as u8,
    )
}

/// Measure and cleanly truncate `text` with `"..."` so it NEVER overflows `max_w` pixels.
fn truncate_to_width(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 4 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let dots = "...";
    let dots_w = fonts::text_width(weight, px, dots);
    if dots_w >= max_w {
        let mut out = String::new();
        for ch in text.chars() {
            let mut next = out.clone();
            next.push(ch);
            if fonts::text_width(weight, px, &next) > max_w {
                break;
            }
            out = next;
        }
        return out;
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut cand = out.clone();
        cand.push(ch);
        if fonts::text_width(weight, px, &cand) + dots_w > max_w {
            break;
        }
        out = cand;
    }
    out.push_str(dots);
    out
}

/// Tail-truncate long input strings (like file paths or long typing lines) so the caret end stays visible.
fn tail_fit_width(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 6 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let chars: alloc::vec::Vec<char> = text.chars().collect();
    let dots = "...";
    let dots_w = fonts::text_width(weight, px, dots);
    let mut start = chars.len();
    let mut suffix = String::new();
    while start > 0 {
        start -= 1;
        let mut cand = String::new();
        cand.push(chars[start]);
        cand.push_str(&suffix);
        if dots_w + fonts::text_width(weight, px, &cand) > max_w {
            break;
        }
        suffix = cand;
    }
    format!("{dots}{suffix}")
}

fn answer_accent_color(kind: AnswerKind, danger: Color) -> Color {
    match kind {
        AnswerKind::Currency | AnswerKind::Aggregate => Color::rgb(52, 240, 174), // Glowing emerald
        AnswerKind::Unit | AnswerKind::Number => Color::rgb(64, 224, 246),        // Luminous cyan
        AnswerKind::Timezone => Color::rgb(98, 214, 255),                         // Sky cyan
        AnswerKind::DevBase | AnswerKind::Chmod => Color::rgb(176, 152, 255),     // Crisp violet
        AnswerKind::Cron => Color::rgb(252, 200, 88),                             // Warm amber
        AnswerKind::Error => danger,
        AnswerKind::Empty | AnswerKind::Comment => Color::rgb(120, 134, 150),
    }
}

fn badge_bg_color(kind: AnswerKind, inset: Color) -> Color {
    let fg = answer_accent_color(kind, Color::rgb(240, 96, 108));
    blend_rgb(inset, fg, 22, 100)
}

pub struct App {
    doc: NumPadDoc,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        Self {
            doc: NumPadDoc::new(),
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            semantic_hash: 0,
        }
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
            "numpadpro",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn mirror_clipboard(text: Option<String>) {
        if let Some(s) = text {
            if !s.is_empty() {
                let _ = clipboard::fs_set_text(&s);
            }
        }
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        let vis = semantic::visible_line_count(&self.doc);
        match layout::hit_ui(x, y, vis) {
            Some(UiTarget::LineExpr(_)) | Some(UiTarget::PathInput) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    fn handle_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        match target {
            UiTarget::Preset(i) => {
                self.doc.load_preset(i);
                let name = PRESETS[self.doc.preset_idx].short_name;
                self.doc.sem_log.log_human(ts, NID_PRESET_BASE + i as u32, "preset", name, "load");
            }
            UiTarget::Undo => {
                self.doc.undo();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, NID_UNDO, "undo", "Sheet", &st);
            }
            UiTarget::Redo => {
                self.doc.redo();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, NID_REDO, "redo", "Sheet", &st);
            }
            UiTarget::AddLine => {
                self.doc.add_line_after_selected("");
                self.doc.sem_log.log_human(ts, NID_ADD_LINE, "line.add", "Sheet", &format!("line={}", self.doc.selected_line + 1));
            }
            UiTarget::ClearSheet => {
                self.doc.clear_sheet();
                self.doc.sem_log.log_human(ts, NID_CLEAR, "clear", "Sheet", "cleared");
            }
            UiTarget::CopySelected => {
                let copied = self.doc.copy_selected_answer();
                Self::mirror_clipboard(copied);
                self.doc.sem_log.log_human(ts, NID_COPY_SEL, "copy", "Selected Answer", &format!("line={}", self.doc.selected_line + 1));
            }
            UiTarget::SaveJson => {
                if let Err(e) = self.doc.save_json_to_fs(&mut self.fs) {
                    self.doc.status = format!("Save failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_SAVE_JSON, "save", "Sheet JSON", "ok");
                }
            }
            UiTarget::LoadJson => {
                if let Err(e) = self.doc.load_json_from_fs(&self.fs) {
                    self.doc.status = format!("Load failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_LOAD_JSON, "load", "Sheet JSON", "ok");
                }
            }
            UiTarget::ExportMd => {
                if let Err(e) = self.doc.export_markdown_to_fs(&mut self.fs) {
                    self.doc.status = format!("MD export failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_EXPORT_MD, "export", "Markdown", "ok");
                }
            }
            UiTarget::ExportTxt => {
                if let Err(e) = self.doc.export_plain_text_to_fs(&mut self.fs) {
                    self.doc.status = format!("TXT export failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_EXPORT_TXT, "export", "Plain Text", "ok");
                }
            }
            UiTarget::CssBase => {
                self.doc.cycle_css_base();
                let px = self.doc.css_base_px;
                self.doc.sem_log.log_human(ts, NID_CSS_BASE, "css_base", "CSS Root Base", &format!("{px}px"));
            }
            UiTarget::DupLine => {
                self.doc.duplicate_selected_line();
                self.doc.sem_log.log_human(ts, NID_DUP_LINE, "line.dup", "Sheet", &format!("line={}", self.doc.selected_line + 1));
            }
            UiTarget::DelLine => {
                self.doc.delete_selected_line();
                self.doc.sem_log.log_human(ts, NID_DEL_LINE, "line.delete", "Sheet", &format!("lines={}", self.doc.lines.len()));
            }
            UiTarget::MoveUp => {
                self.doc.move_line_up();
                self.doc.sem_log.log_human(ts, NID_MOVE_UP, "line.move", "Sheet", "up");
            }
            UiTarget::MoveDown => {
                self.doc.move_line_down();
                self.doc.sem_log.log_human(ts, NID_MOVE_DOWN, "line.move", "Sheet", "down");
            }
            UiTarget::Snippet(i) => {
                self.doc.insert_snippet(i);
                let lbl = SNIPPETS.get(i).map(|s| s.label).unwrap_or("snippet");
                self.doc.sem_log.log_human(ts, NID_SNIPPET_BASE + i as u32, "snippet", lbl, "insert");
            }
            UiTarget::ScrollUp => {
                self.doc.scroll_by(-3, VISIBLE_ROWS);
                let top = self.doc.scroll_top;
                self.doc.sem_log.log_human(ts, NID_SCROLL_UP, "scroll", "Sheet", &format!("top={top}"));
            }
            UiTarget::ScrollDown => {
                self.doc.scroll_by(3, VISIBLE_ROWS);
                let top = self.doc.scroll_top;
                self.doc.sem_log.log_human(ts, NID_SCROLL_DOWN, "scroll", "Sheet", &format!("top={top}"));
            }
            UiTarget::LineExpr(row) => {
                let idx = self.doc.scroll_top + row;
                self.doc.select_line(idx);
                self.doc.sem_log.log_human(ts, NID_LINE_EXPR_BASE + row as u32, "select", "Line Expression", &format!("line={}", idx + 1));
            }
            UiTarget::LineAns(row) => {
                let idx = self.doc.scroll_top + row;
                let copied = self.doc.copy_line_answer(idx);
                Self::mirror_clipboard(copied);
                self.doc.sem_log.log_human(ts, NID_LINE_ANS_BASE + row as u32, "copy", "Line Answer", &format!("line={}", idx + 1));
            }
            UiTarget::PathInput => {
                self.doc.focus = FocusField::FilePath;
                self.doc.status = String::from("Editing file path — press Enter to save JSON");
                self.doc.sem_log.log_human(ts, NID_PATH_INPUT, "focus", "File Path", "editing");
            }
            UiTarget::CopyAll => {
                let all = self.doc.copy_all_answers();
                Self::mirror_clipboard(Some(all));
                self.doc.sem_log.log_human(ts, NID_COPY_ALL, "copy", "All Answers", "clipboard");
            }
            UiTarget::InsertSum => {
                self.doc.add_line_after_selected("sum");
                self.doc.sem_log.log_human(ts, NID_INSERT_SUM, "sum", "Sheet", &format!("line={}", self.doc.selected_line + 1));
            }
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;
        let ts = now_ms();

        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'z' => {
                        let ok = self.doc.undo();
                        self.doc.sem_log.log_human(ts, NID_UNDO, "shortcut.undo", "Ctrl+Z", if ok { "ok" } else { "empty" });
                        return ok;
                    }
                    b'y' => {
                        let ok = self.doc.redo();
                        self.doc.sem_log.log_human(ts, NID_REDO, "shortcut.redo", "Ctrl+Y", if ok { "ok" } else { "empty" });
                        return ok;
                    }
                    b'c' => {
                        let copied = self.doc.copy_selected_answer();
                        Self::mirror_clipboard(copied);
                        self.doc.sem_log.log_human(ts, NID_COPY_SEL, "shortcut.copy", "Ctrl+C", "ok");
                        return true;
                    }
                    b's' => {
                        if let Err(e) = self.doc.save_json_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        } else {
                            self.doc.sem_log.log_human(ts, NID_SAVE_JSON, "shortcut.save", "Ctrl+S", "ok");
                        }
                        return true;
                    }
                    b'e' => {
                        if let Err(e) = self.doc.export_markdown_to_fs(&mut self.fs) {
                            self.doc.status = format!("MD export failed: {e}");
                        } else {
                            self.doc.sem_log.log_human(ts, NID_EXPORT_MD, "shortcut.export", "Ctrl+E", "md");
                        }
                        return true;
                    }
                    b'd' => {
                        self.doc.duplicate_selected_line();
                        self.doc.sem_log.log_human(ts, NID_DUP_LINE, "shortcut.dup", "Ctrl+D", "ok");
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        if vk == VK_TAB {
            self.doc.focus = match self.doc.focus {
                FocusField::Sheet => FocusField::FilePath,
                FocusField::FilePath => FocusField::Sheet,
            };
            return true;
        }

        if vk == VK_ESCAPE {
            self.doc.focus = FocusField::Sheet;
            return true;
        }

        // File path editing
        if self.doc.focus == FocusField::FilePath {
            match vk {
                VK_RETURN => {
                    if let Err(e) = self.doc.save_json_to_fs(&mut self.fs) {
                        self.doc.status = format!("Save failed: {e}");
                    }
                    self.doc.focus = FocusField::Sheet;
                    self.doc.sem_log.log_human(ts, NID_PATH_INPUT, "path.commit", "File Path", "saved");
                    return true;
                }
                VK_BACK => {
                    self.doc.file_path.pop();
                    self.doc.sem_log.log_human(ts, NID_PATH_INPUT, "text.edit", "File Path", "backspace");
                    return true;
                }
                _ => {
                    if let Some(ch) = decode_char(vk, mods, input) {
                        if self.doc.file_path.len() < 84 {
                            self.doc.file_path.push(ch);
                        }
                        self.doc.sem_log.log_human(ts, NID_PATH_INPUT, "text.edit", "File Path", "typed");
                        return true;
                    }
                    return false;
                }
            }
        }

        // Sheet expression editing
        let row_nid = NID_LINE_EXPR_BASE
            + self.doc.selected_line.saturating_sub(self.doc.scroll_top) as u32;
        match vk {
            VK_UP => {
                self.doc.move_selection(-1);
                self.doc.sem_log.log_human(ts, NID_SHEET_SCROLL, "nav.line", "Sheet", &format!("line={}", self.doc.selected_line + 1));
                true
            }
            VK_DOWN => {
                self.doc.move_selection(1);
                self.doc.sem_log.log_human(ts, NID_SHEET_SCROLL, "nav.line", "Sheet", &format!("line={}", self.doc.selected_line + 1));
                true
            }
            VK_RETURN => {
                self.doc.add_line_after_selected("");
                self.doc.sem_log.log_human(ts, NID_ADD_LINE, "line.add", "Enter", &format!("line={}", self.doc.selected_line + 1));
                true
            }
            VK_BACK => {
                let changed = self.doc.backspace_selected();
                if changed {
                    self.doc.sem_log.log_human(ts, row_nid, "text.edit", "Expression", "backspace");
                }
                changed
            }
            VK_DELETE => {
                self.doc.delete_selected_line();
                self.doc.sem_log.log_human(ts, NID_DEL_LINE, "line.delete", "Delete", "ok");
                true
            }
            _ => {
                if let Some(ch) = decode_char(vk, mods, input) {
                    self.doc.push_char_selected(ch);
                    self.doc.sem_log.log_human(ts, row_nid, "text.edit", "Expression", "typed");
                    true
                } else {
                    false
                }
            }
        }
    }

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, _user_interaction: bool) {
        let theme = desktop_theme();
        let p = theme.palette();
        let mut surf = client.surface_mut(win);
        let bounds = surf.bounds();

        // Outer window chrome
        surf.fill_rect(bounds, c(p.surface));
        let title = format!("NumPad Pro — {}", self.doc.title);
        widgets::draw_window_frame(&mut surf, &self.font, &title, win.active, true);

        self.draw_toolbar(&mut surf, &p);
        self.draw_snippet_bar(&mut surf, &p);
        self.draw_column_header(&mut surf, &p);
        self.draw_split_sheet(&mut surf, &p);
        self.draw_bottom_bar(&mut surf, &p);
        self.draw_status_bar(&mut surf, &p);

        drop(surf);
        let _ = client.commit_full(win);
        self.publish_semantic(client, win);
    }

    fn draw_pill_btn(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        active: bool,
        hovered: bool,
        enabled: bool,
        accent_tint: Option<Color>,
        p: &gui_core::appearance::Palette,
        font_px: u16,
    ) {
        let bg = if active {
            blend_rgb(c(p.raised), accent_tint.unwrap_or(c(p.accent)), 34, 100)
        } else if hovered && enabled {
            blend_rgb(c(p.raised), accent_tint.unwrap_or(c(p.accent)), 18, 100)
        } else if !enabled {
            c(p.inset)
        } else {
            c(p.raised)
        };
        let border = if active {
            accent_tint.unwrap_or(c(p.accent))
        } else if hovered && enabled {
            blend_rgb(c(p.line), accent_tint.unwrap_or(c(p.accent)), 55, 100)
        } else {
            c(p.line)
        };
        let fg = if !enabled {
            c(p.muted)
        } else if active {
            accent_tint.unwrap_or(Color::rgb(240, 250, 255))
        } else {
            c(p.text)
        };

        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);

        let weight = if active { Weight::Bold } else { Weight::Regular };
        let max_w = rect.width() - 6;
        let fitted = truncate_to_width(weight, font_px, label, max_w);
        let tw = fonts::text_width(weight, font_px, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(3);
        let ty = rect.top + ((rect.height() - font_px as i32) / 2).max(1) - 1;
        fonts::draw_text(surf, &self.font, weight, font_px, tx, ty, &fitted, fg, rect);
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, TOOLBAR_RECT.bottom - 1, WIN_W, TOOLBAR_RECT.bottom),
            c(p.line),
        );

        let emerald = Color::rgb(52, 240, 174);
        let cyan = Color::rgb(64, 224, 246);

        for (i, preset) in PRESETS.iter().enumerate() {
            let r = layout::preset_rect(i);
            let active = self.doc.preset_idx == i;
            let hov = self.hover == Some(UiTarget::Preset(i));
            self.draw_pill_btn(surf, r, preset.short_name, active, hov, true, Some(cyan), p, 12);
        }

        // Subtle separators
        surf.fill_rect(Rect::from_xywh(264, 40, 1, 18), c(p.line));
        surf.fill_rect(Rect::from_xywh(492, 40, 1, 18), c(p.line));

        self.draw_pill_btn(
            surf,
            layout::undo_rect(),
            "Undo",
            false,
            self.hover == Some(UiTarget::Undo),
            self.doc.can_undo(),
            None,
            p,
            12,
        );
        self.draw_pill_btn(
            surf,
            layout::redo_rect(),
            "Redo",
            false,
            self.hover == Some(UiTarget::Redo),
            self.doc.can_redo(),
            None,
            p,
            12,
        );
        self.draw_pill_btn(
            surf,
            layout::add_line_rect(),
            "+ Line",
            false,
            self.hover == Some(UiTarget::AddLine),
            true,
            Some(emerald),
            p,
            12,
        );
        self.draw_pill_btn(
            surf,
            layout::clear_rect(),
            "Clear",
            false,
            self.hover == Some(UiTarget::ClearSheet),
            true,
            Some(c(p.danger)),
            p,
            12,
        );
        self.draw_pill_btn(
            surf,
            layout::copy_rect(),
            "Copy",
            false,
            self.hover == Some(UiTarget::CopySelected),
            true,
            Some(emerald),
            p,
            12,
        );
        self.draw_pill_btn(
            surf,
            layout::save_rect(),
            "Save",
            false,
            self.hover == Some(UiTarget::SaveJson),
            true,
            None,
            p,
            12,
        );
        self.draw_pill_btn(
            surf,
            layout::load_rect(),
            "Load",
            false,
            self.hover == Some(UiTarget::LoadJson),
            true,
            None,
            p,
            12,
        );
        self.draw_pill_btn(
            surf,
            layout::export_md_rect(),
            "Exp MD",
            false,
            self.hover == Some(UiTarget::ExportMd),
            true,
            Some(cyan),
            p,
            12,
        );
        self.draw_pill_btn(
            surf,
            layout::export_txt_rect(),
            "Exp TXT",
            false,
            self.hover == Some(UiTarget::ExportTxt),
            true,
            Some(cyan),
            p,
            12,
        );
        let base_txt = format!("{}px", self.doc.css_base_px);
        self.draw_pill_btn(
            surf,
            layout::css_base_rect(),
            &base_txt,
            false,
            self.hover == Some(UiTarget::CssBase),
            true,
            None,
            p,
            11,
        );
    }

    fn draw_snippet_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let bar_bg = blend_rgb(c(p.surface), c(p.inset), 45, 100);
        surf.fill_rect(SNIPPET_BAR_RECT, bar_bg);
        surf.fill_rect(
            Rect::new(0, SNIPPET_BAR_RECT.bottom - 1, WIN_W, SNIPPET_BAR_RECT.bottom),
            c(p.line),
        );

        self.draw_pill_btn(
            surf,
            layout::dup_line_rect(),
            "Dup",
            false,
            self.hover == Some(UiTarget::DupLine),
            true,
            None,
            p,
            11,
        );
        self.draw_pill_btn(
            surf,
            layout::del_line_rect(),
            "Del",
            false,
            self.hover == Some(UiTarget::DelLine),
            true,
            Some(c(p.danger)),
            p,
            11,
        );
        self.draw_pill_btn(
            surf,
            layout::move_up_rect(),
            "Up",
            false,
            self.hover == Some(UiTarget::MoveUp),
            self.doc.selected_line > 0,
            None,
            p,
            11,
        );
        self.draw_pill_btn(
            surf,
            layout::move_down_rect(),
            "Dn",
            false,
            self.hover == Some(UiTarget::MoveDown),
            self.doc.selected_line + 1 < self.doc.lines.len(),
            None,
            p,
            11,
        );

        surf.fill_rect(Rect::from_xywh(174, 73, 1, 18), c(p.line));

        let chip_tint = Color::rgb(64, 224, 246);
        for (i, sn) in SNIPPETS.iter().enumerate() {
            self.draw_pill_btn(
                surf,
                layout::snippet_rect(i),
                sn.label,
                false,
                self.hover == Some(UiTarget::Snippet(i)),
                true,
                Some(chip_tint),
                p,
                11,
            );
        }

        self.draw_pill_btn(
            surf,
            layout::scroll_up_rect(),
            "▲",
            false,
            self.hover == Some(UiTarget::ScrollUp),
            self.doc.scroll_top > 0,
            None,
            p,
            11,
        );
        self.draw_pill_btn(
            surf,
            layout::scroll_down_rect(),
            "▼",
            false,
            self.hover == Some(UiTarget::ScrollDown),
            self.doc.scroll_top + VISIBLE_ROWS < self.doc.lines.len(),
            None,
            p,
            11,
        );
    }

    fn draw_column_header(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let left_hdr = blend_rgb(c(p.surface), c(p.raised), 35, 100);
        let right_hdr = blend_rgb(c(p.inset), Color::rgb(12, 36, 42), 38, 100);
        surf.fill_rect(Rect::from_xywh(0, HEADER_RECT.top, SPLIT_X, HEADER_RECT.height()), left_hdr);
        surf.fill_rect(
            Rect::from_xywh(SPLIT_X, HEADER_RECT.top, WIN_W - SPLIT_X, HEADER_RECT.height()),
            right_hdr,
        );
        surf.fill_rect(
            Rect::new(0, HEADER_RECT.bottom - 1, WIN_W, HEADER_RECT.bottom),
            c(p.line),
        );
        surf.fill_rect(Rect::from_xywh(SPLIT_X, HEADER_RECT.top, 1, HEADER_RECT.height()), c(p.line));

        let hdr_y = HEADER_RECT.top + 5;
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            18,
            hdr_y,
            "#",
            c(p.muted),
            HEADER_RECT,
        );
        let left_title = format!(
            "EXPRESSION NOTEBOOK  ({} LINES)",
            self.doc.lines.len()
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            46,
            hdr_y,
            &truncate_to_width(Weight::Bold, 11, &left_title, SPLIT_X - 56),
            c(p.muted),
            HEADER_RECT,
        );

        let right_title = "LIVE ANSWER · CLICK TO COPY";
        let rw = fonts::text_width(Weight::Bold, 11, right_title);
        let rx = (WIN_W - 14 - rw).max(SPLIT_X + 10);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            rx,
            hdr_y,
            right_title,
            Color::rgb(52, 240, 174),
            HEADER_RECT,
        );
    }

    fn draw_split_sheet(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        // Left expression backdrop + darker glass emerald-tinted right answer column
        let left_bg = c(p.surface);
        let right_bg = blend_rgb(c(p.inset), Color::rgb(8, 28, 34), 35, 100);
        surf.fill_rect(Rect::from_xywh(0, SHEET_RECT.top, SPLIT_X, SHEET_RECT.height()), left_bg);
        surf.fill_rect(
            Rect::from_xywh(SPLIT_X, SHEET_RECT.top, WIN_W - SPLIT_X, SHEET_RECT.height()),
            right_bg,
        );

        // Glowing subtle vertical glass split rule
        let divider_col = blend_rgb(c(p.line), Color::rgb(52, 240, 174), 28, 100);
        surf.fill_rect(Rect::from_xywh(SPLIT_X, SHEET_RECT.top, 1, SHEET_RECT.height()), divider_col);

        let vis = semantic::visible_line_count(&self.doc);
        let emerald = Color::rgb(52, 240, 174);
        let cyan = Color::rgb(64, 224, 246);

        for row in 0..vis {
            let line_idx = self.doc.scroll_top + row;
            let line_txt = &self.doc.lines[line_idx];
            let ev = &self.doc.evals[line_idx];
            let is_sel = self.doc.selected_line == line_idx;
            let is_focused_sheet = is_sel && self.doc.focus == FocusField::Sheet;
            let expr_r = layout::line_expr_rect(row);
            let ans_r = layout::line_ans_rect(row);

            // Subtle zebra striping + selected row glass highlight
            if is_sel {
                let sel_left = blend_rgb(left_bg, cyan, 14, 100);
                let sel_right = blend_rgb(right_bg, emerald, 14, 100);
                surf.fill_rounded_rect(expr_r, 4, sel_left);
                surf.draw_rounded_outline(
                    expr_r,
                    4,
                    if is_focused_sheet { cyan } else { c(p.line) },
                );
                surf.fill_rounded_rect(ans_r, 4, sel_right);
                surf.draw_rounded_outline(
                    ans_r,
                    4,
                    blend_rgb(c(p.line), emerald, 55, 100),
                );
            } else {
                if row % 2 == 1 {
                    let stripe_l = blend_rgb(left_bg, c(p.raised), 24, 100);
                    let stripe_r = blend_rgb(right_bg, c(p.surface), 18, 100);
                    surf.fill_rounded_rect(expr_r, 3, stripe_l);
                    surf.fill_rounded_rect(ans_r, 3, stripe_r);
                }
                if self.hover == Some(UiTarget::LineExpr(row)) {
                    surf.draw_rounded_outline(expr_r, 4, c(p.line));
                }
                if self.hover == Some(UiTarget::LineAns(row)) && !ev.display.is_empty() {
                    let hov_r = blend_rgb(right_bg, emerald, 18, 100);
                    surf.fill_rounded_rect(ans_r, 4, hov_r);
                    surf.draw_rounded_outline(ans_r, 4, blend_rgb(c(p.line), emerald, 50, 100));
                }
            }

            // Line number gutter (`01`..`99`)
            let lnum = format!("{:02}", line_idx + 1);
            let num_col = if is_sel { cyan } else { c(p.muted) };
            let text_y = expr_r.top + 5;
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                expr_r.left + 8,
                text_y,
                &lnum,
                num_col,
                expr_r,
            );

            // Expression text with subtle semantic syntax tinting
            let expr_x = expr_r.left + 34;
            let expr_max_w = expr_r.right - expr_x - if is_focused_sheet { 12 } else { 8 };
            let trimmed = line_txt.trim_start();
            let (expr_w, expr_col) = if trimmed.starts_with('#') || trimmed.starts_with("//") {
                (Weight::Bold, Color::rgb(138, 188, 248))
            } else if ev.assigned_var.is_some() {
                (Weight::Regular, c(p.text))
            } else {
                (Weight::Regular, c(p.text))
            };

            let drawn_expr = if is_focused_sheet {
                tail_fit_width(expr_w, 13, line_txt, expr_max_w)
            } else {
                truncate_to_width(expr_w, 13, line_txt, expr_max_w)
            };

            // Highlight variable name before `=` cleanly when not truncated from left
            if let Some(eq_idx) = drawn_expr.find('=') {
                if !trimmed.starts_with('#') && !drawn_expr.starts_with("...") && eq_idx > 0 {
                    let lhs = &drawn_expr[..eq_idx];
                    let rhs = &drawn_expr[eq_idx..];
                    fonts::draw_text(
                        surf,
                        &self.font,
                        Weight::Bold,
                        13,
                        expr_x,
                        text_y - 1,
                        lhs,
                        Color::rgb(180, 158, 255),
                        expr_r,
                    );
                    let lw = fonts::text_width(Weight::Bold, 13, lhs);
                    fonts::draw_text(
                        surf,
                        &self.font,
                        Weight::Regular,
                        13,
                        expr_x + lw,
                        text_y - 1,
                        rhs,
                        expr_col,
                        expr_r,
                    );
                } else {
                    fonts::draw_text(
                        surf,
                        &self.font,
                        expr_w,
                        13,
                        expr_x,
                        text_y - 1,
                        &drawn_expr,
                        expr_col,
                        expr_r,
                    );
                }
            } else {
                fonts::draw_text(
                    surf,
                    &self.font,
                    expr_w,
                    13,
                    expr_x,
                    text_y - 1,
                    &drawn_expr,
                    expr_col,
                    expr_r,
                );
            }

            // Active caret on selected line
            if is_focused_sheet {
                let tw = fonts::text_width(expr_w, 13, &drawn_expr);
                let cx = (expr_x + tw + 2).min(expr_r.right - 6);
                surf.fill_rect(Rect::from_xywh(cx, expr_r.top + 4, 2, 17), cyan);
            }

            // Right Live Answer Column: category badge pill + right-aligned glowing answer
            let badge = ev.kind.badge();
            let ans_color = answer_accent_color(ev.kind, c(p.danger));
            let mut ans_left_bound = ans_r.left + 8;

            if !badge.is_empty() {
                let badge_w = 38;
                let badge_r = Rect::from_xywh(ans_r.left + 6, ans_r.top + 4, badge_w, 17);
                surf.fill_rounded_rect(badge_r, 4, badge_bg_color(ev.kind, right_bg));
                let bw = fonts::text_width(Weight::Bold, 10, badge);
                let bx = badge_r.left + ((badge_w - bw) / 2).max(2);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Bold,
                    10,
                    bx,
                    badge_r.top + 3,
                    badge,
                    ans_color,
                    badge_r,
                );
                ans_left_bound = badge_r.right + 8;
            }

            if !ev.display.is_empty() {
                let avail_w = (ans_r.right - 10) - ans_left_bound;
                let weight = if ev.kind == AnswerKind::Error {
                    Weight::Regular
                } else {
                    Weight::Bold
                };
                let fitted_ans = truncate_to_width(weight, 13, &ev.display, avail_w);
                let aw = fonts::text_width(weight, 13, &fitted_ans);
                let ax = (ans_r.right - 10 - aw).max(ans_left_bound);
                fonts::draw_text(
                    surf,
                    &self.font,
                    weight,
                    13,
                    ax,
                    text_y - 1,
                    &fitted_ans,
                    ans_color,
                    ans_r,
                );
            } else if ev.kind == AnswerKind::Comment {
                let dash = "SECTION";
                let dw = fonts::text_width(Weight::Regular, 10, dash);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    10,
                    ans_r.right - 10 - dw,
                    ans_r.top + 7,
                    dash,
                    c(p.muted),
                    ans_r,
                );
            }
        }
    }

    fn draw_bottom_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(BOTTOM_BAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, BOTTOM_BAR_RECT.top, WIN_W, BOTTOM_BAR_RECT.top + 1),
            c(p.line),
        );

        // Path input textbox
        let pr = layout::path_input_rect();
        let path_focused = self.doc.focus == FocusField::FilePath;
        surf.fill_rounded_rect(pr, 5, c(p.inset));
        surf.draw_rounded_outline(
            pr,
            5,
            if path_focused { Color::rgb(64, 224, 246) } else { c(p.line) },
        );
        let path_fitted = tail_fit_width(Weight::Regular, 12, &self.doc.file_path, pr.width() - 18);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            pr.left + 8,
            pr.top + 6,
            &path_fitted,
            c(p.text),
            pr,
        );
        if path_focused {
            let tw = fonts::text_width(Weight::Regular, 12, &path_fitted);
            let cx = (pr.left + 8 + tw + 1).min(pr.right - 5);
            surf.fill_rect(Rect::from_xywh(cx, pr.top + 5, 2, 16), Color::rgb(64, 224, 246));
        }

        let emerald = Color::rgb(52, 240, 174);
        self.draw_pill_btn(
            surf,
            layout::copy_all_rect(),
            "Copy All",
            false,
            self.hover == Some(UiTarget::CopyAll),
            true,
            Some(emerald),
            p,
            12,
        );
        self.draw_pill_btn(
            surf,
            layout::insert_sum_rect(),
            "+ sum",
            false,
            self.hover == Some(UiTarget::InsertSum),
            true,
            Some(Color::rgb(64, 224, 246)),
            p,
            12,
        );

        // Variables & running summary glass pill
        let sr = layout::summary_rect();
        surf.fill_rounded_rect(sr, 5, blend_rgb(c(p.inset), Color::rgb(12, 36, 42), 35, 100));
        surf.draw_rounded_outline(sr, 5, c(p.line));
        let summary = self.doc.summary_text();
        let sum_fitted = truncate_to_width(Weight::Regular, 12, &summary, sr.width() - 16);
        let sw = fonts::text_width(Weight::Regular, 12, &sum_fitted);
        let sx = (sr.right - 8 - sw).max(sr.left + 8);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            sx,
            sr.top + 6,
            &sum_fitted,
            emerald,
            sr,
        );
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.inset));
        surf.fill_rect(
            Rect::new(0, STATUS_RECT.top, WIN_W, STATUS_RECT.top + 1),
            c(p.line),
        );

        let hint = "↑↓ Line · Enter New · Ctrl+C Copy · Ctrl+Z/Y Undo · Alt+F4 Exit";
        let hint_w = fonts::text_width(Weight::Regular, 11, hint);
        let left_max = (WIN_W - hint_w - 28).max(160);
        let status_txt = truncate_to_width(Weight::Regular, 12, &self.doc.status, left_max);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            10,
            STATUS_RECT.top + 5,
            &status_txt,
            c(p.text),
            STATUS_RECT,
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            WIN_W - hint_w - 10,
            STATUS_RECT.top + 6,
            hint,
            c(p.muted),
            STATUS_RECT,
        );
    }
}

fn decode_char(vk: u16, mods: u32, input: u32) -> Option<char> {
    uitk::key_char(vk, mods, input).or_else(|| {
        vk_to_ascii(vk, mods).and_then(|b| {
            if (0x20..=0x7E).contains(&b) {
                Some(b as char)
            } else {
                None
            }
        })
    })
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
        "NumPad Pro",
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
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut clip_copy: Option<String> = None;
                    let mut log_for_dispatch = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("numpadpro"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log_for_dispatch,
                        now_ms(),
                        Some(&pre_tree),
                        |nid, action| {
                            let app_ref = &mut *app;
                            let (outcome, copied) = semantic::handle_semantic_act(
                                &mut app_ref.doc,
                                &mut app_ref.fs,
                                nid,
                                action,
                            );
                            if copied.is_some() {
                                clip_copy = copied;
                            }
                            outcome
                        },
                    );
                    let domain_log = core::mem::replace(&mut app.doc.sem_log, log_for_dispatch);
                    semantic::merge_semantic_log(&mut app.doc.sem_log, &domain_log);
                    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
                    App::mirror_clipboard(clip_copy);
                    if mutated {
                        redraw = true;
                        user_interaction = true;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN => {
                        if (p.buttons & MK_LBUTTON) != 0 {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            let vis = semantic::visible_line_count(&app.doc);
                            if let Some(target) = layout::hit_ui(p.x, p.y, vis) {
                                app.handle_click(target);
                                redraw = true;
                                user_interaction = true;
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
                        } else {
                            let vis = semantic::visible_line_count(&app.doc);
                            let nh = layout::hit_ui(p.x, p.y, vis);
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        if SHEET_RECT.contains_point(p.x, p.y) {
                            let old = app.doc.scroll_top;
                            if p.wheel > 0 {
                                app.doc.scroll_by(-2, VISIBLE_ROWS);
                            } else if p.wheel < 0 {
                                app.doc.scroll_by(2, VISIBLE_ROWS);
                            }
                            if app.doc.scroll_top != old {
                                let top = app.doc.scroll_top;
                                app.doc.sem_log.log_human(
                                    now_ms(),
                                    NID_SHEET_SCROLL,
                                    "wheel.scroll",
                                    "Calculation Sheet",
                                    &format!("top={top}"),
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
