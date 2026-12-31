//! PeriodicLab — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! stack safety, luminous scientific dark-glass aesthetic, complete 118-element
//! periodic table, glowing 2D Bohr shell diagram, and stoichiometry calculator.

use alloc::{boxed::Box, format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::NativeFs;
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    theme, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use userlib::syscall;
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
    MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
    VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
};

use crate::elements::{
    by_z, cos_milli, fmt_hundredths, fmt_milli, fmt_pct_bp, lerp_rgb, rgb_color, scale_rgb,
    sin_milli, Category, ColorMode, Phase, ELEMENTS, QUICK_ELEMENT_ZS,
};
use crate::engine::{FocusField, PeriodicDoc, MAX_TEMP_K, TEMP_PRESETS};
use crate::formula::SAMPLE_FORMULAS;
use crate::layout::{
    self, UiTarget, BOHR_RECT, CALC_RECT, FILTER_BAR_RECT, INSPECTOR_RECT, STATUS_RECT,
    TABLE_HERO_RECT, TABLE_RECT, TOOLBAR_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::semantic::{
    self, NID_ADD_TO_FORMULA, NID_CAT_ALL, NID_CAT_BASE, NID_EXPORT_CSV, NID_EXPORT_MD,
    NID_EXPORT_PDF, NID_FORMULA_CLEAR, NID_FORMULA_INPUT, NID_FORMULA_PRESET_BASE, NID_MODE_BASE,
    NID_NEXT_ELEM, NID_ORBIT_TOGGLE, NID_PREV_ELEM, NID_QUICK_ELEM_BASE, NID_QUIZ_EXIT,
    NID_QUIZ_NEXT, NID_QUIZ_OPT_BASE, NID_QUIZ_TOGGLE, NID_SEARCH, NID_START_QUIZ, NID_TABLE_DOC,
    NID_TEMP_DOWN, NID_TEMP_PRESET_BASE, NID_TEMP_SLIDER, NID_TEMP_UP,
};

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

#[inline]
fn now_ms() -> u64 {
    syscall::clock_ns() / 1_000_000
}

/// Crisp 3x5 bitmap micro-digits (`0..=9`) for compact Periodic Table atomic numbers.
const MICRO_DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111], // 0
    [0b010, 0b110, 0b010, 0b010, 0b111], // 1
    [0b111, 0b001, 0b111, 0b100, 0b111], // 2
    [0b111, 0b001, 0b111, 0b001, 0b111], // 3
    [0b101, 0b101, 0b111, 0b001, 0b001], // 4
    [0b111, 0b100, 0b111, 0b001, 0b111], // 5
    [0b111, 0b100, 0b111, 0b101, 0b111], // 6
    [0b111, 0b001, 0b010, 0b010, 0b010], // 7
    [0b111, 0b101, 0b111, 0b101, 0b111], // 8
    [0b111, 0b101, 0b111, 0b001, 0b111], // 9
];

fn draw_micro_num(surf: &mut SurfaceMut<'_>, x: i32, y: i32, val: u16, col: Color, clip: Rect) {
    let mut digits = [0u8; 4];
    let mut n = 0usize;
    let mut v = val;
    if v == 0 {
        digits[0] = 0;
        n = 1;
    } else {
        while v > 0 && n < 4 {
            digits[n] = (v % 10) as u8;
            v /= 10;
            n += 1;
        }
    }
    let mut cx = x;
    for i in (0..n).rev() {
        let bmp = MICRO_DIGITS[digits[i] as usize];
        for (ry, &row) in bmp.iter().enumerate() {
            for rx in 0..3 {
                if (row & (1 << (2 - rx))) != 0 {
                    let px = cx + rx;
                    let py = y + ry as i32;
                    if clip.contains_point(px, py) {
                        surf.put_rgb(px, py, col);
                    }
                }
            }
        }
        cx += 4;
    }
}

/// Draw a smooth pure-integer glowing circular ring via alpha-blended distance test.
fn draw_glow_ring(
    surf: &mut SurfaceMut<'_>,
    cx: i32,
    cy: i32,
    radius: i32,
    col: Color,
    alpha: u8,
    clip: Rect,
) {
    if radius <= 1 {
        return;
    }
    let r_min = (radius - 1).max(0);
    let r_max = radius + 1;
    let r_sq = radius * radius;
    let r_min_sq = r_min * r_min;
    let r_max_sq = r_max * r_max;
    let band = (2 * radius).max(1);

    let y0 = (cy - r_max).max(clip.top);
    let y1 = (cy + r_max).min(clip.bottom - 1);
    let x0 = (cx - r_max).max(clip.left);
    let x1 = (cx + r_max).min(clip.right - 1);

    for py in y0..=y1 {
        let dy = py - cy;
        let dy2 = dy * dy;
        for px in x0..=x1 {
            let dx = px - cx;
            let d2 = dx * dx + dy2;
            if d2 >= r_min_sq && d2 <= r_max_sq {
                let diff = (d2 - r_sq).abs();
                if diff <= band {
                    let a = ((alpha as i32 * (band - diff + 1)) / (band + 1)).clamp(0, 255) as u8;
                    if a > 0 {
                        surf.blend_pixel(px, py, col, a);
                    }
                }
            }
        }
    }
}

/// Measure and cleanly truncate UTF-8 text so it NEVER overflows `max_w` pixels.
fn truncate_to_width(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 4 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let ell = "..";
    let ell_w = fonts::text_width(weight, px, ell);
    if ell_w >= max_w {
        return String::new();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut next = out.clone();
        next.push(ch);
        if fonts::text_width(weight, px, &next) + ell_w > max_w {
            break;
        }
        out = next;
    }
    out.push_str(ell);
    out
}

/// Word-wrap text cleanly into at most `max_lines` lines within `max_w` pixels.
fn wrap_text(weight: Weight, px: u16, text: &str, max_w: i32, max_lines: usize) -> Vec<String> {
    let mut lines = Vec::new();
    if max_lines == 0 || max_w <= 8 {
        return lines;
    }
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let on_last_line = lines.len() + 1 >= max_lines;
        let cand = if cur.is_empty() {
            String::from(word)
        } else {
            format!("{cur} {word}")
        };
        if on_last_line || fonts::text_width(weight, px, &cand) <= max_w {
            cur = cand;
        } else if !cur.is_empty() {
            lines.push(cur);
            cur = String::from(word);
        } else {
            lines.push(truncate_to_width(weight, px, word, max_w));
            cur = String::new();
        }
    }
    if !cur.is_empty() && lines.len() < max_lines {
        lines.push(truncate_to_width(weight, px, &cur, max_w));
    }
    lines
}

pub struct App {
    doc: PeriodicDoc,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    temp_dragging: bool,
    next_orbit_ns: u64,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        let now = syscall::clock_ns();
        let mut doc = PeriodicDoc::new();
        doc.sem_log.record(
            now / 1_000_000,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "periodiclab",
            &format!("z={} temp={}K formula={}", doc.selected_z, doc.temp_k, doc.formula_input),
        );
        Self {
            doc,
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            temp_dragging: false,
            next_orbit_ns: now.saturating_add(50_000_000),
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
            "periodiclab",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn cursor_for_pos(&self, px: i32, py: i32) -> u32 {
        match layout::hit_ui(px, py, self.doc.quiz.active) {
            Some(UiTarget::SearchInput | UiTarget::FormulaInput) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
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
        ink: Color,
        clip: Rect,
    ) {
        let fit = truncate_to_width(weight, px, text, max_w);
        if !fit.is_empty() {
            fonts::draw_text(surf, &self.font, weight, px, x, y, &fit, ink, clip);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_centered(
        &self,
        surf: &mut SurfaceMut<'_>,
        weight: Weight,
        px: u16,
        rect: Rect,
        text: &str,
        ink: Color,
    ) {
        let pad = 4;
        let max_w = (rect.width() - pad * 2).max(2);
        let fit = truncate_to_width(weight, px, text, max_w);
        if fit.is_empty() {
            return;
        }
        let tw = fonts::text_width(weight, px, &fit);
        let tx = rect.left + ((rect.width() - tw) / 2).max(2);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, weight, px, tx, ty, &fit, ink, rect);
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
        accent_override: Option<u32>,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if active {
            accent_override
                .map(|rgb| rgb_color(lerp_rgb(p.inset, rgb, 150)))
                .unwrap_or_else(|| c(p.selection))
        } else if hovered && enabled {
            c(p.raised)
        } else {
            c(p.surface)
        };
        let border = if active {
            accent_override.map(rgb_color).unwrap_or_else(|| c(p.accent))
        } else if hovered && enabled {
            c(p.accent)
        } else {
            c(p.line)
        };
        let ink = if !enabled {
            c(p.muted)
        } else if active {
            if accent_override.is_some() {
                Color::rgb(245, 251, 255)
            } else {
                c(p.on_selection)
            }
        } else {
            c(p.text)
        };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, border);
        let weight = if active { Weight::Bold } else { Weight::Regular };
        self.draw_text_centered(surf, weight, 12, rect, label, ink);
    }

    fn draw_accent_pill(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        bg_rgb: u32,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if hovered { theme::ACCENT } else { rgb_color(bg_rgb) };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, c(p.accent));
        self.draw_text_centered(surf, Weight::Bold, 12, rect, label, Color::rgb(255, 255, 255));
    }

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let p = *desktop_theme().palette();
        let mut surf = client.surface_mut(win);
        let bounds = surf.bounds();

        // Deep dark-glass backdrop
        surf.fill_rect(bounds, c(p.inset));
        widgets::draw_window_frame(
            &mut surf,
            &self.font,
            "PeriodicLab — 118-Element Periodic Table, Bohr Shells & Stoichiometry",
            win.active,
            true,
        );

        self.draw_toolbar(&mut surf, &p);
        self.draw_filter_bar(&mut surf, &p);
        self.draw_periodic_table(&mut surf, &p);
        self.draw_calculator(&mut surf, &p);
        self.draw_bohr_card(&mut surf, &p);
        if self.doc.quiz.active {
            self.draw_quiz_card(&mut surf, &p);
        } else {
            self.draw_inspector_card(&mut surf, &p);
        }
        self.draw_status_bar(&mut surf, &p);

        drop(surf);
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(TOOLBAR_RECT.left, TOOLBAR_RECT.bottom - 1, TOOLBAR_RECT.right, TOOLBAR_RECT.bottom),
            c(p.line),
        );

        // Search box
        let sr = layout::search_input_rect();
        let focused = self.doc.focus == FocusField::Search;
        surf.fill_rounded_rect(sr, 4, c(p.inset));
        surf.draw_rounded_outline(sr, 4, if focused { c(p.accent) } else { c(p.line) });
        let (stxt, scol) = if self.doc.search.is_empty() && !focused {
            (String::from("Search H, Fe, 79.."), c(p.muted))
        } else if focused {
            (format!("{}|", self.doc.search), c(p.text))
        } else {
            (self.doc.search.clone(), c(p.text))
        };
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            sr.left + 6,
            sr.top + (sr.height() - FONT_H) / 2,
            sr.width() - 12,
            &stxt,
            scol,
            sr,
        );

        // Prev / Next Element
        self.draw_pill(surf, layout::prev_elem_rect(), "<", false, true, self.hover == Some(UiTarget::PrevElem), None, p);
        self.draw_pill(surf, layout::next_elem_rect(), ">", false, true, self.hover == Some(UiTarget::NextElem), None, p);

        // 4 Color Map Modes
        for (i, mode) in ColorMode::ALL.iter().copied().enumerate() {
            let acc = match mode {
                ColorMode::Family => Some(0x22D3EE),
                ColorMode::Phase => Some(0x2DD4BF),
                ColorMode::Electronegativity => Some(0xF59E0B),
                ColorMode::Radius => Some(0x34D399),
            };
            self.draw_pill(
                surf,
                layout::color_mode_rect(i),
                mode.short_label(),
                self.doc.color_mode == mode,
                true,
                self.hover == Some(UiTarget::ColorModeBtn(i)),
                acc,
                p,
            );
        }

        // Divider
        surf.fill_rect(Rect::from_xywh(468, 39, 1, 22), c(p.line));

        // Temperature controls (-, thermal slider, +)
        self.draw_pill(
            surf,
            layout::temp_down_rect(),
            "-",
            false,
            self.doc.temp_k > 0,
            self.hover == Some(UiTarget::TempDown),
            None,
            p,
        );
        self.draw_temp_slider(surf, p);
        self.draw_pill(
            surf,
            layout::temp_up_rect(),
            "+",
            false,
            self.doc.temp_k < MAX_TEMP_K,
            self.hover == Some(UiTarget::TempUp),
            None,
            p,
        );

        // Divider
        surf.fill_rect(Rect::from_xywh(634, 39, 1, 22), c(p.line));

        // Quiz & Orbit toggles + CSV / MD / PDF exports
        self.draw_pill(
            surf,
            layout::quiz_toggle_rect(),
            "Quiz",
            self.doc.quiz.active,
            true,
            self.hover == Some(UiTarget::QuizToggle),
            Some(0xA855F7),
            p,
        );
        self.draw_pill(
            surf,
            layout::orbit_toggle_rect(),
            "Orbit",
            self.doc.orbit_anim,
            true,
            self.hover == Some(UiTarget::OrbitToggle),
            Some(0x38BDF8),
            p,
        );

        self.draw_pill(surf, layout::export_csv_rect(), "CSV", false, true, self.hover == Some(UiTarget::ExportCsv), None, p);
        self.draw_pill(surf, layout::export_md_rect(), "MD", false, true, self.hover == Some(UiTarget::ExportMd), None, p);
        self.draw_accent_pill(
            surf,
            layout::export_pdf_rect(),
            "PDF",
            0x2563EB,
            self.hover == Some(UiTarget::ExportPdf),
            p,
        );
    }

    fn draw_temp_slider(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let r = layout::temp_slider_rect();
        surf.fill_rounded_rect(r, 4, c(p.inset));

        let frac_w = ((r.width() - 4) * self.doc.temp_k) / MAX_TEMP_K;
        let thermal_col = if self.doc.temp_k < 250 {
            0x38BDF8 // Cryo blue
        } else if self.doc.temp_k < 700 {
            0x14B8A6 // Room aqua
        } else if self.doc.temp_k < 2000 {
            0xF59E0B // Molten amber
        } else {
            0xF43F5E // Plasma crimson
        };
        if frac_w > 0 {
            let fill = Rect::from_xywh(r.left + 2, r.top + 2, frac_w.max(2), r.height() - 4);
            surf.fill_rounded_rect(fill, 3, rgb_color(lerp_rgb(p.inset, thermal_col, 145)));
        }
        // Thumb tick
        let tx = (r.left + 3 + frac_w).clamp(r.left + 3, r.right - 5);
        surf.fill_rect(Rect::from_xywh(tx, r.top + 3, 2, r.height() - 6), rgb_color(thermal_col));
        surf.draw_rounded_outline(
            r,
            4,
            if self.temp_dragging || self.hover == Some(UiTarget::TempSlider) {
                rgb_color(thermal_col)
            } else {
                c(p.line)
            },
        );
        let lbl = format!("{} K", self.doc.temp_k);
        self.draw_text_centered(surf, Weight::Bold, 12, r, &lbl, Color::rgb(245, 250, 255));
    }

    fn draw_filter_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(FILTER_BAR_RECT, c(p.surface));
        surf.fill_rect(
            Rect::new(FILTER_BAR_RECT.left, FILTER_BAR_RECT.bottom - 1, FILTER_BAR_RECT.right, FILTER_BAR_RECT.bottom),
            c(p.line),
        );

        // "All" + 10 Family filter pills with color-coded indicator bars
        self.draw_pill(
            surf,
            layout::cat_all_rect(),
            "All",
            self.doc.category_filter.is_none(),
            true,
            self.hover == Some(UiTarget::CatAll),
            Some(0x38BDF8),
            p,
        );
        for (i, cat) in Category::ALL.iter().copied().enumerate() {
            let r = layout::cat_filter_rect(i);
            let active = self.doc.category_filter == Some(cat);
            let hovered = self.hover == Some(UiTarget::CatFilter(i));
            let acc = cat.accent_rgb();
            let bg = if active {
                rgb_color(lerp_rgb(p.inset, acc, 155))
            } else if hovered {
                c(p.raised)
            } else {
                rgb_color(lerp_rgb(p.inset, cat.tile_bg_rgb(), 140))
            };
            surf.fill_rounded_rect(r, 4, bg);
            surf.draw_rounded_outline(r, 4, if active || hovered { rgb_color(acc) } else { c(p.line) });
            // Left color accent pip
            surf.fill_rect(Rect::from_xywh(r.left + 3, r.top + 5, 3, r.height() - 10), rgb_color(acc));
            let text_r = Rect::new(r.left + 6, r.top, r.right, r.bottom);
            self.draw_text_centered(
                surf,
                if active { Weight::Bold } else { Weight::Regular },
                12,
                text_r,
                cat.short_label(),
                if active { Color::rgb(255, 255, 255) } else { c(p.text) },
            );
        }

        // 4 Quick Temperature Presets
        for (i, &tk) in TEMP_PRESETS.iter().enumerate() {
            let lbl = format!("{tk}K");
            let acc = match tk {
                0..=150 => 0x38BDF8,
                151..=500 => 0x14B8A6,
                501..=1800 => 0xF59E0B,
                _ => 0xF43F5E,
            };
            self.draw_pill(
                surf,
                layout::temp_preset_rect(i),
                &lbl,
                self.doc.temp_k == tk,
                true,
                self.hover == Some(UiTarget::TempPreset(i)),
                Some(acc),
                p,
            );
        }

        // Live Phase Count Badge (`S:105 L:2 G:11` / unknown omitted if compact)
        let pr = layout::phase_badge_rect();
        surf.fill_rounded_rect(pr, 4, c(p.inset));
        surf.draw_rounded_outline(pr, 4, c(p.line));
        let (s, l, g, _) = self.doc.phase_counts();
        let badge = format!("S:{s} L:{l} G:{g}");
        self.draw_text_centered(surf, Weight::Regular, 12, pr, &badge, c(p.accent));
    }

    fn draw_periodic_table(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(TABLE_RECT, 6, rgb_color(0x0F1726));
        surf.draw_rounded_outline(TABLE_RECT, 6, c(p.line));

        // Group numbers 1..18 header
        for col in 0..18u8 {
            let x = layout::GRID_X + col as i32 * layout::STEP_X + 10;
            draw_micro_num(surf, x, TABLE_RECT.top + 7, (col + 1) as u16, c(p.muted), TABLE_RECT);
        }

        // Period numbers 1..7 on left rail
        for row in 0..7u8 {
            let y = layout::GRID_Y + row as i32 * layout::STEP_Y + 12;
            draw_micro_num(surf, TABLE_RECT.left + 7, y, (row + 1) as u16, c(p.muted), TABLE_RECT);
        }

        // Lanthanide & Actinide placeholder tiles in Period 6 & 7 Group 3
        self.draw_fblock_marker(surf, 5, 2, "57-71", Category::Lanthanide.accent_rgb());
        self.draw_fblock_marker(surf, 6, 2, "89-103", Category::Actinide.accent_rgb());

        // f-block left labels (rows 7 & 8, cols 0..3)
        let la_label_r = Rect::from_xywh(layout::GRID_X, layout::FBLOCK_Y, 94, layout::CELL_H);
        surf.fill_rounded_rect(la_label_r, 4, rgb_color(0x181B3A));
        surf.draw_rounded_outline(la_label_r, 4, rgb_color(Category::Lanthanide.accent_rgb()));
        self.draw_text_centered(surf, Weight::Bold, 12, la_label_r, "57-71 La-Lu", rgb_color(0xA5B4FC));

        let ac_label_r = Rect::from_xywh(
            layout::GRID_X,
            layout::FBLOCK_Y + layout::STEP_Y,
            94,
            layout::CELL_H,
        );
        surf.fill_rounded_rect(ac_label_r, 4, rgb_color(0x361D12));
        surf.draw_rounded_outline(ac_label_r, 4, rgb_color(Category::Actinide.accent_rgb()));
        self.draw_text_centered(surf, Weight::Bold, 12, ac_label_r, "89-103 Ac-Lr", rgb_color(0xFDBA74));

        // D-block luminous Selected Element Hero Mini-Card + Heatmap Scale Legend
        self.draw_table_hero(surf, p);

        // Draw all 118 element tiles!
        let hide_target_in_quiz = self.doc.quiz.active && self.doc.quiz.answered.is_none();
        for el in &ELEMENTS {
            let r = layout::element_cell_rect(el);
            let selected = !hide_target_in_quiz && self.doc.selected_z == el.z;
            let hovered = self.hover == Some(UiTarget::ElementTile(el.z));
            let matched = self.doc.element_highlighted(el);
            let (base_bg, base_acc) = el.tile_colors(self.doc.color_mode, self.doc.temp_k);

            let (fill_rgb, border_rgb, sym_col, num_col) = if selected {
                (
                    lerp_rgb(base_bg, base_acc, 165),
                    0xFDE047, // Luminous Gold selection ring
                    Color::rgb(255, 255, 255),
                    Color::rgb(254, 249, 195),
                )
            } else if !matched {
                (
                    0x131B2A,
                    0x232F44,
                    Color::rgb(78, 94, 118),
                    Color::rgb(58, 70, 90),
                )
            } else if hovered {
                (
                    lerp_rgb(base_bg, base_acc, 115),
                    0xE0F2FE,
                    Color::rgb(255, 255, 255),
                    Color::rgb(224, 242, 254),
                )
            } else {
                (
                    base_bg,
                    scale_rgb(base_acc, 185),
                    Color::rgb(241, 245, 249),
                    rgb_color(lerp_rgb(0xCBD5E1, base_acc, 100)),
                )
            };

            surf.fill_rounded_rect(r, 3, rgb_color(fill_rgb));
            surf.draw_rounded_outline(r, 3, rgb_color(border_rgb));
            if selected {
                // Inner 1px crisp selection glow
                let inner = Rect::new(r.left + 1, r.top + 1, r.right - 1, r.bottom - 1);
                surf.draw_rounded_outline(inner, 2, rgb_color(0x38BDF8));
            }

            // Micro atomic number at top-left
            draw_micro_num(surf, r.left + 3, r.top + 3, el.z as u16, num_col, r);

            // Tiny physical-phase dot at top-right (3x3)
            if matched {
                let ph_col = rgb_color(el.phase_at(self.doc.temp_k).accent_rgb());
                surf.fill_rect(Rect::from_xywh(r.right - 5, r.top + 3, 3, 3), ph_col);
            }

            // Crisp Bold 12px Element Symbol centered in lower half
            let sym_rect = Rect::new(r.left + 1, r.top + 9, r.right - 1, r.bottom - 1);
            let tw = fonts::text_width(Weight::Bold, 12, el.symbol);
            let sx = sym_rect.left + ((sym_rect.width() - tw) / 2).max(0);
            let sy = sym_rect.top + (sym_rect.height() - FONT_H) / 2;
            fonts::draw_text(surf, &self.font, Weight::Bold, 12, sx, sy, el.symbol, sym_col, r);
        }
    }

    fn draw_fblock_marker(&self, surf: &mut SurfaceMut<'_>, row: u8, col: u8, tag: &str, acc: u32) {
        let r = layout::grid_cell_rect(row, col);
        surf.fill_rounded_rect(r, 3, rgb_color(lerp_rgb(0x0F1726, acc, 42)));
        surf.draw_rounded_outline(r, 3, rgb_color(scale_rgb(acc, 160)));
        let label = if tag.starts_with("57") { "La*" } else { "Ac*" };
        self.draw_text_centered(surf, Weight::Regular, 12, r, label, rgb_color(acc));
    }

    fn draw_table_hero(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let hr = TABLE_HERO_RECT;
        let el = self.doc.selected();
        let (bg_rgb, acc_rgb) = el.tile_colors(self.doc.color_mode, self.doc.temp_k);

        surf.fill_rounded_rect(hr, 6, rgb_color(0x132034));
        surf.draw_rounded_outline(hr, 6, rgb_color(scale_rgb(acc_rgb, 180)));

        // Left big glowing specimen tile (58 x 68)
        let tile = Rect::from_xywh(hr.left + 8, hr.top + 9, 58, 69);
        surf.fill_rounded_rect(tile, 5, rgb_color(lerp_rgb(bg_rgb, acc_rgb, 80)));
        surf.draw_rounded_outline(tile, 5, rgb_color(acc_rgb));

        let hide_sym = self.doc.quiz.active && self.doc.quiz.answered.is_none();
        if hide_sym {
            self.draw_text_centered(surf, Weight::Bold, 24, tile, "?", Color::rgb(254, 240, 138));
        } else {
            self.draw_text_fit(
                surf,
                Weight::Bold,
                12,
                tile.left + 5,
                tile.top + 2,
                tile.width() - 8,
                &format!("{}", el.z),
                Color::rgb(224, 242, 254),
                tile,
            );
            let sym_box = Rect::from_xywh(tile.left, tile.top + 16, tile.width(), 32);
            self.draw_text_centered(surf, Weight::Bold, 24, sym_box, el.symbol, Color::rgb(255, 255, 255));
            let mass_box = Rect::from_xywh(tile.left, tile.bottom - 18, tile.width(), 16);
            self.draw_text_centered(
                surf,
                Weight::Regular,
                12,
                mass_box,
                &fmt_milli(el.mass_milli as u64),
                Color::rgb(203, 213, 225),
            );
        }

        // Right metadata + active Color Map Legend
        let rx = tile.right + 10;
        let rw = hr.right - rx - 8;
        if hide_sym {
            self.draw_text_fit(
                surf,
                Weight::Bold,
                14,
                rx,
                hr.top + 10,
                rw,
                "Quiz Challenge Active",
                Color::rgb(254, 240, 138),
                hr,
            );
            self.draw_text_fit(
                surf,
                Weight::Regular,
                12,
                rx,
                hr.top + 30,
                rw,
                &format!("Score {}/{} · Streak {}", self.doc.quiz.score, self.doc.quiz.attempts, self.doc.quiz.streak),
                c(p.text),
                hr,
            );
            self.draw_text_fit(
                surf,
                Weight::Regular,
                12,
                rx,
                hr.top + 48,
                rw,
                "Answer in right panel (1-4)",
                c(p.muted),
                hr,
            );
        } else {
            let title = format!("{} · {}", el.name_en, el.name_ko);
            self.draw_text_fit(surf, Weight::Bold, 14, rx, hr.top + 7, rw, &title, c(p.text), hr);

            let sub = format!("{} · {}-block", el.category.name(), el.block());
            self.draw_text_fit(surf, Weight::Regular, 12, rx, hr.top + 26, rw, &sub, rgb_color(acc_rgb), hr);

            let detail = format!(
                "Shells {} · {} @ {}K",
                el.shells_csv(),
                el.phase_at(self.doc.temp_k).name(),
                self.doc.temp_k
            );
            self.draw_text_fit(surf, Weight::Regular, 12, rx, hr.top + 44, rw, &detail, c(p.muted), hr);
        }

        // Bottom Heatmap Legend Strip inside Hero Box (`y = hr.bottom - 20..hr.bottom - 6`)
        let ly = hr.bottom - 18;
        match self.doc.color_mode {
            ColorMode::Family => {
                for (i, cat) in Category::ALL.iter().enumerate() {
                    surf.fill_rounded_rect(
                        Rect::from_xywh(rx + i as i32 * 11, ly + 2, 8, 8),
                        2,
                        rgb_color(cat.accent_rgb()),
                    );
                }
                let cnt = self.doc.matching_element_count();
                self.draw_text_fit(
                    surf,
                    Weight::Regular,
                    12,
                    rx + 114,
                    ly - 2,
                    (rw - 114).max(16),
                    &format!("{cnt}/118 shown"),
                    c(p.muted),
                    hr,
                );
            }
            ColorMode::Phase => {
                let items = [
                    (Phase::Solid, "Solid"),
                    (Phase::Liquid, "Liquid"),
                    (Phase::Gas, "Gas"),
                ];
                let mut cx = rx;
                for (ph, lbl) in items {
                    surf.fill_rounded_rect(Rect::from_xywh(cx, ly + 3, 8, 8), 2, rgb_color(ph.accent_rgb()));
                    self.draw_text_fit(surf, Weight::Regular, 12, cx + 11, ly - 2, 54, lbl, c(p.text), hr);
                    cx += 66;
                }
            }
            ColorMode::Electronegativity => {
                let bar_w = 110;
                for dx in 0..bar_w {
                    let t = (dx * 255) / (bar_w - 1);
                    let col = if t < 128 {
                        lerp_rgb(0x38BDF8, 0xF59E0B, t * 2)
                    } else {
                        lerp_rgb(0xF59E0B, 0xF43F5E, (t - 128) * 2)
                    };
                    surf.fill_rect(Rect::from_xywh(rx + dx as i32, ly + 3, 1, 8), rgb_color(col));
                }
                self.draw_text_fit(
                    surf,
                    Weight::Regular,
                    12,
                    rx + 116,
                    ly - 2,
                    (rw - 116).max(16),
                    "0.70 -> 3.98",
                    c(p.muted),
                    hr,
                );
            }
            ColorMode::Radius => {
                let bar_w = 110;
                for dx in 0..bar_w {
                    let t = (dx * 255) / (bar_w - 1);
                    let col = if t < 128 {
                        lerp_rgb(0x818CF8, 0x22D3EE, t * 2)
                    } else {
                        lerp_rgb(0x22D3EE, 0x34D399, (t - 128) * 2)
                    };
                    surf.fill_rect(Rect::from_xywh(rx + dx as i32, ly + 3, 1, 8), rgb_color(col));
                }
                self.draw_text_fit(
                    surf,
                    Weight::Regular,
                    12,
                    rx + 116,
                    ly - 2,
                    (rw - 116).max(16),
                    "31 -> 298 pm",
                    c(p.muted),
                    hr,
                );
            }
        }
    }

    fn draw_bohr_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let r = BOHR_RECT;
        let el = self.doc.selected();
        let acc = el.category.accent_rgb();
        let hide_identity = self.doc.quiz.active && self.doc.quiz.answered.is_none();

        surf.fill_rounded_rect(r, 6, rgb_color(0x0E1626));
        surf.draw_rounded_outline(r, 6, rgb_color(scale_rgb(acc, 180)));

        // Header line
        let title = if hide_identity {
            String::from("BOHR SHELLS (QUIZ)")
        } else {
            format!("BOHR · {} ({})", el.name_en, el.name_ko)
        };
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            r.left + 8,
            r.top + 4,
            r.width() - 78,
            &title,
            rgb_color(acc),
            r,
        );
        let badge = format!("Val {}", el.valence_electrons());
        let bw = fonts::text_width(Weight::Regular, 12, &badge);
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            r.right - bw - 8,
            r.top + 4,
            70,
            &badge,
            c(p.muted),
            r,
        );

        // Atom diagram canvas area (`y = r.top + 22 .. r.bottom - 22`)
        let cx = r.left + r.width() / 2;
        let cy = r.top + 102;
        let clip = Rect::new(r.left + 4, r.top + 20, r.right - 4, r.bottom - 20);

        let shell_n = el.shell_count().max(1);
        let min_rad = if shell_n <= 2 { 34 } else { 22 };
        let max_rad = 70;

        // Concentric glowing orbital rings
        let ring_col = rgb_color(lerp_rgb(0x38BDF8, acc, 110));
        for s in 0..shell_n {
            let rad = if shell_n == 1 {
                44
            } else {
                min_rad + ((max_rad - min_rad) * s as i32) / (shell_n as i32 - 1)
            };
            draw_glow_ring(surf, cx, cy, rad, ring_col, 150, clip);
        }

        // Luminous radial nucleus glow
        let acc_col = rgb_color(acc);
        surf.fill_circle(cx, cy, 17, rgb_color(lerp_rgb(0x0E1626, acc, 75)), clip);
        surf.fill_circle(cx, cy, 13, rgb_color(lerp_rgb(0x0E1626, acc, 175)), clip);
        surf.fill_circle(cx, cy, 11, acc_col, clip);

        // Symbol inside nucleus
        let nuc_txt = if hide_identity { "?" } else { el.symbol };
        let nbox = Rect::from_xywh(cx - 14, cy - 10, 28, 20);
        self.draw_text_centered(surf, Weight::Bold, 12, nbox, nuc_txt, Color::rgb(10, 18, 30));

        // Glowing electron dots around each occupied shell
        let elec_halo = rgb_color(0x22D3EE);
        let elec_core = Color::rgb(245, 253, 255);
        for s in 0..shell_n {
            let cnt = el.shells[s] as i32;
            if cnt <= 0 {
                continue;
            }
            let rad = if shell_n == 1 {
                44
            } else {
                min_rad + ((max_rad - min_rad) * s as i32) / (shell_n as i32 - 1)
            };
            let dot_r = if cnt <= 8 { 4 } else if cnt <= 18 { 3 } else { 2 };
            // Alternate orbit direction per shell when animating
            let spin = if self.doc.orbit_anim {
                if s % 2 == 0 {
                    self.doc.orbit_phase_deg
                } else {
                    -self.doc.orbit_phase_deg
                }
            } else {
                0
            };
            for k in 0..cnt {
                let deg = -90 + (k * 360) / cnt + (s as i32 * 19) + spin;
                let ex = cx + (rad * cos_milli(deg)) / 1000;
                let ey = cy + (rad * sin_milli(deg)) / 1000;
                surf.fill_circle(ex, ey, dot_r + 1, rgb_color(0x164E63), clip);
                surf.fill_circle(ex, ey, dot_r, elec_halo, clip);
                if dot_r >= 3 {
                    surf.fill_circle(ex, ey, dot_r - 2, elec_core, clip);
                }
            }
        }

        // Bottom shell counts bar
        let foot = format!("Shells: {}", el.shells_string());
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            r.left + 8,
            r.bottom - 20,
            r.width() - 16,
            &foot,
            Color::rgb(125, 211, 252),
            r,
        );
    }

    fn draw_inspector_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let r = INSPECTOR_RECT;
        let el = self.doc.selected();
        let acc = el.category.accent_rgb();

        surf.fill_rounded_rect(r, 6, c(p.surface));
        surf.draw_rounded_outline(r, 6, c(p.line));

        // Card header
        let hdr = Rect::from_xywh(r.left + 1, r.top + 1, r.width() - 2, 24);
        surf.fill_rounded_rect(hdr, 5, c(p.bar));
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            r.left + 10,
            r.top + 5,
            r.width() - 20,
            &format!("#{} {} · PROPERTIES", el.z, el.symbol),
            rgb_color(acc),
            hdr,
        );

        let eneg = if el.eneg_x100 > 0 {
            format!("{} (Pauling)", fmt_hundredths(el.eneg_x100 as u32))
        } else {
            String::from("N/A")
        };
        let rad = if el.radius_pm > 0 {
            format!("{} pm", el.radius_pm)
        } else {
            String::from("N/A")
        };
        let melt = if el.melt_k > 0 {
            format!("{} K", el.melt_k)
        } else {
            String::from("N/A")
        };
        let boil = if el.boil_k > 0 {
            format!("{} K", el.boil_k)
        } else {
            String::from("N/A")
        };
        let ph = el.phase_at(self.doc.temp_k);

        let rows: [(&str, String, Option<u32>); 8] = [
            ("Name", format!("{} ({})", el.name_en, el.name_ko), None),
            ("Mass", format!("{} u", fmt_milli(el.mass_milli as u64)), Some(0x7DD3FC)),
            ("Family", String::from(el.category.name()), Some(acc)),
            ("Grid", format!("Per {} · Grp {} · {}-blk", el.period, el.group, el.block()), None),
            ("Phase", format!("{} @ {} K", ph.name(), self.doc.temp_k), Some(ph.accent_rgb())),
            ("ENeg / R", format!("{} · {}", eneg, rad), None),
            ("Melt/Boil", format!("{} / {}", melt, boil), None),
            ("Config", String::from(el.config), Some(0xA5B4FC)),
        ];

        for (i, (k, v, col_opt)) in rows.iter().enumerate() {
            let ry = r.top + 28 + i as i32 * 22;
            let row_r = Rect::from_xywh(r.left + 6, ry, r.width() - 12, 20);
            if i % 2 == 0 {
                surf.fill_rounded_rect(row_r, 3, rgb_color(0x141F30));
            }
            self.draw_text_fit(
                surf,
                Weight::Regular,
                12,
                row_r.left + 6,
                row_r.top + 2,
                64,
                k,
                c(p.muted),
                row_r,
            );
            self.draw_text_fit(
                surf,
                Weight::Bold,
                12,
                row_r.left + 72,
                row_r.top + 2,
                row_r.width() - 76,
                v,
                col_opt.map(rgb_color).unwrap_or_else(|| c(p.text)),
                row_r,
            );
        }

        // Bottom actions: `+ Formula` and `Element Quiz`
        self.draw_accent_pill(
            surf,
            layout::add_to_formula_rect(),
            "+ To Formula",
            0x0F766E,
            self.hover == Some(UiTarget::AddToFormula),
            p,
        );
        self.draw_accent_pill(
            surf,
            layout::start_quiz_rect(),
            "Element Quiz",
            0x6D28D9,
            self.hover == Some(UiTarget::StartQuiz),
            p,
        );
    }

    fn draw_quiz_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let r = INSPECTOR_RECT;
        surf.fill_rounded_rect(r, 6, c(p.surface));
        surf.draw_rounded_outline(r, 6, rgb_color(0xA855F7));

        let hdr = Rect::from_xywh(r.left + 1, r.top + 1, r.width() - 2, 24);
        surf.fill_rounded_rect(hdr, 5, rgb_color(0x2A1A42));
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            r.left + 10,
            r.top + 5,
            110,
            &format!("QUIZ · Q{}", self.doc.quiz.question_num),
            rgb_color(0xE9D5FF),
            hdr,
        );
        let score_s = format!(
            "{}/{} · Str {}",
            self.doc.quiz.score, self.doc.quiz.attempts, self.doc.quiz.streak
        );
        let sw = fonts::text_width(Weight::Bold, 12, &score_s);
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            r.right - sw - 8,
            r.top + 5,
            120,
            &score_s,
            rgb_color(0x34D399),
            hdr,
        );

        // Wrapped prompt text (`y = 328..356`)
        let lines = wrap_text(Weight::Bold, 12, &self.doc.quiz.current.prompt, r.width() - 20, 2);
        for (li, line) in lines.iter().enumerate() {
            self.draw_text_fit(
                surf,
                Weight::Bold,
                12,
                r.left + 10,
                r.top + 26 + li as i32 * 14,
                r.width() - 20,
                line,
                Color::rgb(254, 249, 195),
                r,
            );
        }

        // 4 Answer Option Buttons
        let keys = ["1", "2", "3", "4"];
        for i in 0..4 {
            let opt_r = layout::quiz_option_rect(i);
            let hovered = self.hover == Some(UiTarget::QuizOption(i));
            let (bg, border, ink) = match self.doc.quiz.answered {
                Some(chosen) => {
                    if i == self.doc.quiz.current.correct_idx {
                        (rgb_color(0x0D4A35), rgb_color(0x10B981), Color::rgb(236, 253, 245))
                    } else if i == chosen {
                        (rgb_color(0x5A1A28), rgb_color(0xF43F5E), Color::rgb(255, 228, 230))
                    } else {
                        (c(p.inset), c(p.line), c(p.muted))
                    }
                }
                None => {
                    if hovered {
                        (c(p.raised), rgb_color(0xC084FC), Color::rgb(255, 255, 255))
                    } else {
                        (rgb_color(0x172438), c(p.line), c(p.text))
                    }
                }
            };
            surf.fill_rounded_rect(opt_r, 5, bg);
            surf.draw_rounded_outline(opt_r, 5, border);

            // Key badge
            let kb = Rect::from_xywh(opt_r.left + 6, opt_r.top + 6, 18, 18);
            surf.fill_rounded_rect(kb, 3, c(p.inset));
            self.draw_text_centered(surf, Weight::Bold, 12, kb, keys[i], rgb_color(0xC084FC));

            self.draw_text_fit(
                surf,
                Weight::Regular,
                12,
                kb.right + 8,
                opt_r.top + (opt_r.height() - FONT_H) / 2,
                opt_r.width() - 36,
                &self.doc.quiz.current.options[i],
                ink,
                opt_r,
            );
        }

        // Feedback line (`y = 495..512`)
        let fb = match self.doc.quiz.answered {
            Some(chosen) if chosen == self.doc.quiz.current.correct_idx => {
                ("Correct! Press Next or Enter", rgb_color(0x34D399))
            }
            Some(_) => ("Review answer above · Press Next", rgb_color(0xFDA4AF)),
            None => ("Click an option or press keys 1-4", c(p.muted)),
        };
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            r.left + 10,
            r.top + 194,
            r.width() - 20,
            fb.0,
            fb.1,
            r,
        );

        self.draw_accent_pill(
            surf,
            layout::quiz_next_rect(),
            "Next Question",
            0x2563EB,
            self.hover == Some(UiTarget::QuizNext),
            p,
        );
        self.draw_pill(
            surf,
            layout::quiz_exit_rect(),
            "Exit Quiz",
            false,
            true,
            self.hover == Some(UiTarget::QuizExit),
            None,
            p,
        );
    }

    fn draw_calculator(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let r = CALC_RECT;
        surf.fill_rounded_rect(r, 6, c(p.surface));
        surf.draw_rounded_outline(r, 6, c(p.line));

        // Row 1: Label + Formula Textbox + Big Molar Mass Readout
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            r.left + 10,
            423,
            90,
            "MOLAR MASS",
            rgb_color(0x38BDF8),
            r,
        );

        let fr = layout::formula_input_rect();
        let focused = self.doc.focus == FocusField::Formula;
        surf.fill_rounded_rect(fr, 4, c(p.inset));
        surf.draw_rounded_outline(fr, 4, if focused { rgb_color(0x22D3EE) } else { c(p.line) });
        let ftxt = if focused {
            format!("{}|", self.doc.formula_input)
        } else if self.doc.formula_input.is_empty() {
            String::from("e.g. C6H12O6")
        } else {
            self.doc.formula_input.clone()
        };
        let fcol = if self.doc.formula_input.is_empty() && !focused {
            c(p.muted)
        } else {
            Color::rgb(245, 250, 255)
        };
        self.draw_text_fit(
            surf,
            Weight::Bold,
            14,
            fr.left + 7,
            fr.top + (fr.height() - FONT_H) / 2,
            fr.width() - 14,
            &ftxt,
            fcol,
            fr,
        );

        // Live Molar Mass & Atom Count summary
        let sr = layout::calc_summary_rect();
        match &self.doc.formula_result {
            Ok(res) => {
                let mass_s = res.molar_mass_str();
                self.draw_text_fit(
                    surf,
                    Weight::Bold,
                    16,
                    sr.left + 4,
                    sr.top + (sr.height() - FONT_H) / 2,
                    186,
                    &mass_s,
                    rgb_color(0x22D3EE),
                    sr,
                );
                let mw = fonts::text_width(Weight::Bold, 16, &mass_s).min(186);
                let meta = format!("{} atoms · {} elem", res.total_atoms, res.components.len());
                self.draw_text_fit(
                    surf,
                    Weight::Regular,
                    12,
                    sr.left + mw + 14,
                    sr.top + (sr.height() - FONT_H) / 2,
                    (sr.width() - mw - 18).max(20),
                    &meta,
                    c(p.muted),
                    sr,
                );
            }
            Err(err) => {
                self.draw_text_fit(
                    surf,
                    Weight::Regular,
                    12,
                    sr.left + 4,
                    sr.top + (sr.height() - FONT_H) / 2,
                    sr.width() - 8,
                    err,
                    c(p.danger),
                    sr,
                );
            }
        }

        // Row 2: 8 Sample Formula Presets + Clear
        for (i, &(formula, _)) in SAMPLE_FORMULAS.iter().enumerate() {
            self.draw_pill(
                surf,
                layout::formula_preset_rect(i),
                formula,
                self.doc.formula_input == formula,
                true,
                self.hover == Some(UiTarget::FormulaPreset(i)),
                Some(0x22D3EE),
                p,
            );
        }
        self.draw_pill(
            surf,
            layout::formula_clear_rect(),
            "Clear",
            false,
            true,
            self.hover == Some(UiTarget::FormulaClear),
            None,
            p,
        );

        // Row 3: Proportional Mass-Percentage Composition Bar
        let br = layout::comp_bar_rect();
        surf.fill_rounded_rect(br, 4, c(p.inset));
        if let Ok(res) = &self.doc.formula_result {
            let mut cur_x = br.left + 1;
            let usable_w = (br.width() - 2).max(1);
            for (idx, comp) in res.components.iter().enumerate() {
                let seg_w = if idx + 1 == res.components.len() {
                    (br.right - 1 - cur_x).max(0)
                } else {
                    ((usable_w as u64 * comp.pct_bp as u64) / 10_000) as i32
                };
                if seg_w > 0 {
                    let seg_r = Rect::from_xywh(cur_x, br.top + 1, seg_w, br.height() - 2);
                    let col = by_z(comp.z)
                        .map(|e| e.category.accent_rgb())
                        .unwrap_or(0x3B82F6);
                    surf.fill_rect(seg_r, rgb_color(col));
                    if seg_w >= 46 {
                        let sym = by_z(comp.z).map(|e| e.symbol).unwrap_or("?");
                        let tag = format!("{} {}", sym, fmt_pct_bp(comp.pct_bp));
                        self.draw_text_centered(
                            surf,
                            Weight::Bold,
                            12,
                            seg_r,
                            &tag,
                            Color::rgb(10, 18, 30),
                        );
                    } else if seg_w >= 20 {
                        let sym = by_z(comp.z).map(|e| e.symbol).unwrap_or("?");
                        self.draw_text_centered(
                            surf,
                            Weight::Bold,
                            12,
                            seg_r,
                            sym,
                            Color::rgb(10, 18, 30),
                        );
                    }
                    cur_x += seg_w;
                }
            }
        }
        surf.draw_rounded_outline(br, 4, c(p.line));

        // Row 4: Constituent breakdown line (`C 40.00% (×6) · H 6.71% (×12) · O 53.29% (×6)`)
        let dr = layout::comp_detail_rect();
        if let Ok(res) = &self.doc.formula_result {
            let mut parts = String::new();
            for (i, comp) in res.components.iter().enumerate() {
                if i > 0 {
                    parts.push_str("  ·  ");
                }
                let sym = by_z(comp.z).map(|e| e.symbol).unwrap_or("?");
                parts.push_str(&format!("{} {} (x{})", sym, fmt_pct_bp(comp.pct_bp), comp.count));
            }
            self.draw_text_fit(
                surf,
                Weight::Regular,
                12,
                dr.left + 2,
                dr.top + 3,
                dr.width() - 4,
                &parts,
                c(p.text),
                dr,
            );
        }

        // Row 5: Quick Famous Elements Jump Strip (`H, C, N, O, Na, Fe, Cu, Ag, Au, U`)
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            r.left + 10,
            527,
            46,
            "Quick:",
            c(p.muted),
            r,
        );
        for (i, &qz) in QUICK_ELEMENT_ZS.iter().enumerate() {
            if let Some(qe) = by_z(qz) {
                let lbl = format!("{} {}", qe.z, qe.symbol);
                self.draw_pill(
                    surf,
                    layout::quick_elem_rect(i),
                    &lbl,
                    self.doc.selected_z == qe.z,
                    true,
                    self.hover == Some(UiTarget::QuickElement(i)),
                    Some(qe.category.accent_rgb()),
                    p,
                );
            }
        }
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(STATUS_RECT.left, STATUS_RECT.top, STATUS_RECT.right, STATUS_RECT.top + 1),
            c(p.line),
        );
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            8,
            STATUS_RECT.top + 4,
            STATUS_RECT.width() - 16,
            &self.doc.status,
            c(p.text),
            STATUS_RECT,
        );
    }

    fn handle_click(&mut self, target: UiTarget, px: i32) {
        let ts = now_ms();
        match target {
            UiTarget::SearchInput => {
                self.doc.focus = FocusField::Search;
                self.doc.sem_log.log_human(ts, NID_SEARCH, "focus", "Search Element", "search");
            }
            UiTarget::PrevElem => {
                self.doc.focus = FocusField::None;
                self.doc.prev_element();
                let el = self.doc.selected();
                self.doc
                    .sem_log
                    .log_human(ts, NID_PREV_ELEM, "select", el.symbol, &format!("Z={}", el.z));
            }
            UiTarget::NextElem => {
                self.doc.focus = FocusField::None;
                self.doc.next_element();
                let el = self.doc.selected();
                self.doc
                    .sem_log
                    .log_human(ts, NID_NEXT_ELEM, "select", el.symbol, &format!("Z={}", el.z));
            }
            UiTarget::ColorModeBtn(i) => {
                self.doc.focus = FocusField::None;
                if let Some(&m) = ColorMode::ALL.get(i) {
                    self.doc.set_color_mode(m);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_MODE_BASE + i as u32,
                        "mode",
                        m.name(),
                        m.short_label(),
                    );
                }
            }
            UiTarget::TempDown => {
                self.doc.focus = FocusField::None;
                self.doc.step_temp(-100);
                self.doc.sem_log.log_human(
                    ts,
                    NID_TEMP_DOWN,
                    "temp",
                    "Temperature",
                    &format!("{}K", self.doc.temp_k),
                );
            }
            UiTarget::TempSlider => {
                self.doc.focus = FocusField::None;
                self.temp_dragging = true;
                self.doc.set_temp_k(layout::temp_from_slider_x(px));
                self.doc.sem_log.log_human(
                    ts,
                    NID_TEMP_SLIDER,
                    "temp",
                    "Temperature Slider",
                    &format!("{}K", self.doc.temp_k),
                );
            }
            UiTarget::TempUp => {
                self.doc.focus = FocusField::None;
                self.doc.step_temp(100);
                self.doc.sem_log.log_human(
                    ts,
                    NID_TEMP_UP,
                    "temp",
                    "Temperature",
                    &format!("{}K", self.doc.temp_k),
                );
            }
            UiTarget::QuizToggle => {
                self.doc.focus = FocusField::None;
                self.doc.toggle_quiz();
                self.doc.sem_log.log_human(
                    ts,
                    NID_QUIZ_TOGGLE,
                    "quiz",
                    "Element Quiz",
                    if self.doc.quiz.active { "on" } else { "off" },
                );
            }
            UiTarget::OrbitToggle => {
                self.doc.focus = FocusField::None;
                self.doc.toggle_orbit();
                if self.doc.orbit_anim {
                    self.next_orbit_ns = syscall::clock_ns().saturating_add(50_000_000);
                }
                self.doc.sem_log.log_human(
                    ts,
                    NID_ORBIT_TOGGLE,
                    "orbit",
                    "Bohr Orbits",
                    if self.doc.orbit_anim { "on" } else { "off" },
                );
            }
            UiTarget::ExportCsv => {
                self.doc.focus = FocusField::None;
                match self.doc.export_csv_to_fs(&mut self.fs) {
                    Ok(path) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.csv", &path, "118 elements"),
                    Err(e) => {
                        self.doc.status = format!("CSV export failed: {e}");
                        self.doc.sem_log.log_error(ts, NID_EXPORT_CSV, "export.csv", crate::export::CSV_PATH, &e);
                    }
                }
            }
            UiTarget::ExportMd => {
                self.doc.focus = FocusField::None;
                match self.doc.export_md_to_fs(&mut self.fs) {
                    Ok(path) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.md", &path, &self.doc.formula_input.clone()),
                    Err(e) => {
                        self.doc.status = format!("MD export failed: {e}");
                        self.doc.sem_log.log_error(ts, NID_EXPORT_MD, "export.md", crate::export::MD_PATH, &e);
                    }
                }
            }
            UiTarget::ExportPdf => {
                self.doc.focus = FocusField::None;
                match self.doc.export_pdf_to_fs(&mut self.fs) {
                    Ok(path) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.pdf", &path, "A4 study sheet"),
                    Err(e) => {
                        self.doc.status = format!("PDF export failed: {e}");
                        self.doc.sem_log.log_error(ts, NID_EXPORT_PDF, "export.pdf", crate::export::PDF_PATH, &e);
                    }
                }
            }
            UiTarget::CatAll => {
                self.doc.focus = FocusField::None;
                self.doc.set_category_filter(None);
                self.doc.group_filter = None;
                self.doc.sem_log.log_human(ts, NID_CAT_ALL, "filter", "All Families", "all");
            }
            UiTarget::CatFilter(i) => {
                self.doc.focus = FocusField::None;
                if let Some(&cat) = Category::ALL.get(i) {
                    if self.doc.category_filter == Some(cat) {
                        self.doc.set_category_filter(None);
                    } else {
                        self.doc.set_category_filter(Some(cat));
                    }
                    self.doc.sem_log.log_human(
                        ts,
                        NID_CAT_BASE + i as u32,
                        "filter",
                        cat.name(),
                        if self.doc.category_filter.is_some() { "on" } else { "off" },
                    );
                }
            }
            UiTarget::TempPreset(i) => {
                self.doc.focus = FocusField::None;
                if let Some(&tk) = TEMP_PRESETS.get(i) {
                    self.doc.set_temp_k(tk);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_TEMP_PRESET_BASE + i as u32,
                        "temp",
                        "Temp Preset",
                        &format!("{}K", tk),
                    );
                }
            }
            UiTarget::ElementTile(z) => {
                self.doc.focus = FocusField::None;
                self.doc.select_z(z);
                let el = self.doc.selected();
                self.doc
                    .sem_log
                    .log_human(ts, NID_TABLE_DOC, "select", el.symbol, &format!("Z={}", el.z));
            }
            UiTarget::FormulaInput => {
                self.doc.focus = FocusField::Formula;
                self.doc.sem_log.log_human(ts, NID_FORMULA_INPUT, "focus", "Formula Input", "editing");
            }
            UiTarget::FormulaPreset(i) => {
                self.doc.focus = FocusField::None;
                if let Some(&(formula, _)) = SAMPLE_FORMULAS.get(i) {
                    self.doc.set_formula(formula);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_FORMULA_PRESET_BASE + i as u32,
                        "formula",
                        formula,
                        &self.doc.formula_summary_line(),
                    );
                }
            }
            UiTarget::FormulaClear => {
                self.doc.focus = FocusField::Formula;
                self.doc.set_formula("");
                self.doc.sem_log.log_human(ts, NID_FORMULA_CLEAR, "formula.clear", "Formula", "cleared");
            }
            UiTarget::QuickElement(i) => {
                self.doc.focus = FocusField::None;
                if let Some(&qz) = QUICK_ELEMENT_ZS.get(i) {
                    self.doc.select_z(qz);
                    let el = self.doc.selected();
                    self.doc.sem_log.log_human(
                        ts,
                        NID_QUICK_ELEM_BASE + i as u32,
                        "select",
                        el.symbol,
                        &format!("Z={}", el.z),
                    );
                }
            }
            UiTarget::AddToFormula => {
                self.doc.focus = FocusField::None;
                self.doc.append_selected_to_formula();
                let f = self.doc.formula_input.clone();
                self.doc.sem_log.log_human(ts, NID_ADD_TO_FORMULA, "formula.append", "Formula", &f);
            }
            UiTarget::StartQuiz => {
                self.doc.focus = FocusField::None;
                if !self.doc.quiz.active {
                    self.doc.toggle_quiz();
                }
                self.doc.sem_log.log_human(ts, NID_START_QUIZ, "quiz", "Quiz Mode", "start");
            }
            UiTarget::QuizOption(i) => {
                self.doc.focus = FocusField::None;
                self.doc.answer_quiz(i);
                let detail = format!("score={}/{}", self.doc.quiz.score, self.doc.quiz.attempts);
                self.doc
                    .sem_log
                    .log_human(ts, NID_QUIZ_OPT_BASE + i as u32, "quiz.answer", "Quiz", &detail);
            }
            UiTarget::QuizNext => {
                self.doc.focus = FocusField::None;
                self.doc.next_quiz_question();
                self.doc.sem_log.log_human(
                    ts,
                    NID_QUIZ_NEXT,
                    "quiz.next",
                    "Quiz",
                    &format!("Q{}", self.doc.quiz.question_num),
                );
            }
            UiTarget::QuizExit => {
                self.doc.focus = FocusField::None;
                if self.doc.quiz.active {
                    self.doc.toggle_quiz();
                }
                self.doc.sem_log.log_human(ts, NID_QUIZ_EXIT, "quiz", "Quiz Mode", "exit");
            }
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;

        // Focused text inputs (Search or Chemical Formula)
        if self.doc.focus != FocusField::None && !ctrl {
            match vk {
                VK_ESCAPE => {
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_TAB => {
                    self.doc.focus = match self.doc.focus {
                        FocusField::Search => FocusField::Formula,
                        FocusField::Formula => FocusField::None,
                        FocusField::None => FocusField::Search,
                    };
                    return true;
                }
                VK_RETURN => {
                    if self.doc.focus == FocusField::Formula {
                        self.doc.recompute_formula();
                    }
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_BACK => {
                    match self.doc.focus {
                        FocusField::Search => {
                            let mut s = self.doc.search.clone();
                            s.pop();
                            self.doc.set_search(&s);
                        }
                        FocusField::Formula => {
                            let mut f = self.doc.formula_input.clone();
                            f.pop();
                            self.doc.set_formula(&f);
                        }
                        FocusField::None => {}
                    }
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
                        match self.doc.focus {
                            FocusField::Search => {
                                if self.doc.search.chars().count() < 28 {
                                    let mut s = self.doc.search.clone();
                                    s.push(ch);
                                    self.doc.set_search(&s);
                                }
                                return true;
                            }
                            FocusField::Formula => {
                                if self.doc.formula_input.len() < 44
                                    && (ch.is_ascii_alphanumeric()
                                        || matches!(ch, '(' | ')' | '[' | ']' | '.' | '*'))
                                {
                                    let mut f = self.doc.formula_input.clone();
                                    f.push(ch);
                                    self.doc.set_formula(&f);
                                }
                                return true;
                            }
                            FocusField::None => {}
                        }
                    }
                    return false;
                }
            }
        }

        // Ctrl shortcuts: Ctrl+F search, Ctrl+S export CSV, Ctrl+E export PDF
        if ctrl {
            let ts = now_ms();
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'f' => {
                        self.doc.focus = FocusField::Search;
                        self.doc.sem_log.log_human(ts, NID_SEARCH, "key.focus", "Search", "ctrl+f");
                        return true;
                    }
                    b's' => {
                        match self.doc.export_csv_to_fs(&mut self.fs) {
                            Ok(path) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.csv", &path, "ctrl+s"),
                            Err(e) => self.doc.sem_log.log_error(ts, NID_EXPORT_CSV, "export.csv", crate::export::CSV_PATH, &e),
                        }
                        return true;
                    }
                    b'e' => {
                        match self.doc.export_pdf_to_fs(&mut self.fs) {
                            Ok(path) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.pdf", &path, "ctrl+e"),
                            Err(e) => self.doc.sem_log.log_error(ts, NID_EXPORT_PDF, "export.pdf", crate::export::PDF_PATH, &e),
                        }
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        // Quiz quick answer keys (1..4, Enter)
        if self.doc.quiz.active {
            if vk == VK_RETURN {
                self.doc.next_quiz_question();
                return true;
            }
            if let Some(b) = vk_to_ascii(vk, 0) {
                if (b'1'..=b'4').contains(&b) {
                    self.doc.answer_quiz((b - b'1') as usize);
                    return true;
                }
            }
        }

        let ts = now_ms();
        match vk {
            VK_LEFT => {
                self.doc.prev_element();
                let el = self.doc.selected();
                self.doc.sem_log.log_human(ts, NID_TABLE_DOC, "key.nav", el.symbol, &format!("Z={}", el.z));
                return true;
            }
            VK_RIGHT => {
                self.doc.next_element();
                let el = self.doc.selected();
                self.doc.sem_log.log_human(ts, NID_TABLE_DOC, "key.nav", el.symbol, &format!("Z={}", el.z));
                return true;
            }
            VK_UP => {
                self.doc.step_temp(100);
                self.doc.sem_log.log_human(ts, NID_TEMP_SLIDER, "key.temp", "Temperature", &format!("{}K", self.doc.temp_k));
                return true;
            }
            VK_DOWN => {
                self.doc.step_temp(-100);
                self.doc.sem_log.log_human(ts, NID_TEMP_SLIDER, "key.temp", "Temperature", &format!("{}K", self.doc.temp_k));
                return true;
            }
            VK_TAB => {
                self.doc.focus = FocusField::Formula;
                self.doc.sem_log.log_human(ts, NID_FORMULA_INPUT, "key.focus", "Formula", "tab");
                return true;
            }
            VK_ESCAPE => {
                if self.doc.quiz.active {
                    self.doc.toggle_quiz();
                } else {
                    self.doc.set_search("");
                    self.doc.set_category_filter(None);
                    self.doc.group_filter = None;
                }
                self.doc.sem_log.log_human(ts, NID_APP_CTL, "key.escape", "PeriodicLab", "reset");
                return true;
            }
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            match b.to_ascii_lowercase() {
                b'q' => {
                    self.doc.toggle_quiz();
                    return true;
                }
                b'o' => {
                    self.doc.toggle_orbit();
                    if self.doc.orbit_anim {
                        self.next_orbit_ns = syscall::clock_ns().saturating_add(50_000_000);
                    }
                    return true;
                }
                b'/' => {
                    self.doc.focus = FocusField::Search;
                    return true;
                }
                _ => {}
            }
        }
        false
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
        "PeriodicLab",
    ) else {
        return 2;
    };

    // Heap-boxed App for bare-metal 64 KiB user stack safety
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
                        app.temp_dragging = false;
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
                    let was_orbit = app.doc.orbit_anim;
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut sem_log = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("periodiclab"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut sem_log,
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
                    app.doc.sem_log = sem_log;
                    if mutated {
                        if app.doc.orbit_anim && !was_orbit {
                            app.next_orbit_ns = syscall::clock_ns().saturating_add(50_000_000);
                        }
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
                            if let Some(target) = layout::hit_ui(p.x, p.y, app.doc.quiz.active) {
                                app.handle_click(target, p.x);
                                redraw = true;
                                user_interaction = true;
                            } else {
                                app.doc.focus = FocusField::None;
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
                        } else if app.temp_dragging {
                            let nt = layout::temp_from_slider_x(p.x);
                            if nt != app.doc.temp_k {
                                app.doc.set_temp_k(nt);
                                redraw = true;
                            }
                        } else {
                            let nh = layout::hit_ui(p.x, p.y, app.doc.quiz.active);
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        if app.temp_dragging {
                            app.temp_dragging = false;
                            app.doc.sem_log.log_human(
                                now_ms(),
                                NID_TEMP_SLIDER,
                                "slider.commit",
                                "Temperature Slider",
                                &format!("{}K", app.doc.temp_k),
                            );
                            redraw = true;
                            user_interaction = true;
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        let ts = now_ms();
                        if layout::temp_slider_rect().contains_point(p.x, p.y) {
                            app.doc.step_temp(if p.wheel > 0 { 50 } else { -50 });
                            app.doc.sem_log.log_human(
                                ts,
                                NID_TEMP_SLIDER,
                                "wheel.temp",
                                "Temperature Slider",
                                &format!("{}K", app.doc.temp_k),
                            );
                            redraw = true;
                            user_interaction = true;
                        } else if TABLE_RECT.contains_point(p.x, p.y) {
                            if p.wheel > 0 {
                                app.doc.prev_element();
                            } else if p.wheel < 0 {
                                app.doc.next_element();
                            }
                            let el = app.doc.selected();
                            app.doc.sem_log.log_human(
                                ts,
                                NID_TABLE_DOC,
                                "wheel.select",
                                el.symbol,
                                &format!("Z={}", el.z),
                            );
                            redraw = true;
                            user_interaction = true;
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if app.doc.orbit_anim {
            let now = syscall::clock_ns();
            if now >= app.next_orbit_ns {
                app.doc.step_orbit();
                app.next_orbit_ns = now.saturating_add(50_000_000);
                redraw = true;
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

        let wait_res = if app.doc.orbit_anim {
            let now = syscall::clock_ns();
            let remain = app.next_orbit_ns.saturating_sub(now).max(4_000_000);
            client.wait_next(&[], remain).map(|_| ())
        } else {
            client.wait_forever()
        };
        if wait_res.is_err() {
            return 0;
        }
    }
}
