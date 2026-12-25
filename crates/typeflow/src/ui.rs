//! Native `uitk` / `gui_core` zero-float renderer for TypeFlow.

#![cfg(target_os = "none")]

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H, FONT_W};
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    widgets,
};

use crate::drills::{Category, DurationMode, QUICK_TEMPLATES};
use crate::engine::{EditorFocus, SecondSample, SessionPhase, TypeFlowEngine};
use crate::layout::{self, ActiveTab, Hit, DRILL_VISIBLE_ROWS};

#[derive(Clone, Copy)]
struct StudioPalette {
    bg: Color,
    header_bg: Color,
    card: Color,
    card_hi: Color,
    inset: Color,
    border: Color,
    border_hi: Color,
    text: Color,
    muted: Color,
    untyped: Color,
    amber: Color,
    amber_dim: Color,
    amber_ink: Color,
    cyan: Color,
    emerald: Color,
    emerald_bg: Color,
    rose: Color,
    rose_bg: Color,
    violet: Color,
    grid: Color,
    key_idle: Color,
}

impl StudioPalette {
    fn current() -> Self {
        let theme = desktop_theme();
        let p = theme.palette();
        let surf = Color::from_xrgb_u32(p.surface);
        let light = surf.r > 180 && surf.g > 180 && surf.b > 180;
        if light {
            Self {
                bg: Color::rgb(244, 241, 234),
                header_bg: Color::rgb(235, 231, 222),
                card: Color::rgb(252, 250, 246),
                card_hi: Color::rgb(240, 234, 222),
                inset: Color::rgb(238, 234, 225),
                border: Color::rgb(198, 191, 178),
                border_hi: Color::rgb(180, 118, 36),
                text: Color::rgb(28, 34, 44),
                muted: Color::rgb(96, 105, 118),
                untyped: Color::rgb(138, 146, 158),
                amber: Color::rgb(186, 114, 16),
                amber_dim: Color::rgb(245, 226, 192),
                amber_ink: Color::rgb(255, 252, 246),
                cyan: Color::rgb(14, 116, 168),
                emerald: Color::rgb(16, 136, 94),
                emerald_bg: Color::rgb(214, 245, 232),
                rose: Color::rgb(196, 44, 72),
                rose_bg: Color::rgb(250, 218, 224),
                violet: Color::rgb(112, 76, 186),
                grid: Color::rgb(218, 212, 200),
                key_idle: Color::rgb(228, 223, 214),
            }
        } else {
            Self {
                bg: Color::rgb(18, 24, 36),
                header_bg: Color::rgb(22, 30, 46),
                card: Color::rgb(25, 34, 52),
                card_hi: Color::rgb(33, 45, 68),
                inset: Color::rgb(14, 19, 30),
                border: Color::rgb(46, 61, 88),
                border_hi: Color::rgb(245, 184, 65),
                text: Color::rgb(238, 244, 252),
                muted: Color::rgb(142, 162, 190),
                untyped: Color::rgb(104, 124, 152),
                amber: Color::rgb(245, 184, 65),
                amber_dim: Color::rgb(58, 47, 26),
                amber_ink: Color::rgb(20, 24, 34),
                cyan: Color::rgb(56, 189, 248),
                emerald: Color::rgb(52, 211, 153),
                emerald_bg: Color::rgb(20, 62, 52),
                rose: Color::rgb(251, 113, 133),
                rose_bg: Color::rgb(68, 26, 39),
                violet: Color::rgb(167, 139, 250),
                grid: Color::rgb(35, 48, 72),
                key_idle: Color::rgb(31, 42, 62),
            }
        }
    }
}

pub fn render(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active: bool,
    eng: &TypeFlowEngine,
    hover: Option<Hit>,
    now_ns: u64,
) {
    let pal = StudioPalette::current();
    widgets::draw_window_frame(surf, font, "TypeFlow — Typing Studio", active, true);

    // Fill client area cleanly beneath the titlebar
    let client = Rect::new(1, layout::TITLEBAR_H, surf.width as i32 - 1, surf.height as i32 - 1);
    surf.fill_rect(client, pal.bg);

    draw_header(surf, font, eng, hover, &pal);

    match eng.tab {
        ActiveTab::Practice => draw_practice_view(surf, font, eng, hover, now_ns, &pal),
        ActiveTab::Analytics => draw_analytics_view(surf, font, eng, hover, &pal),
        ActiveTab::Drills => draw_drills_view(surf, font, eng, hover, &pal),
    }

    draw_status_bar(surf, font, eng, &pal);

    // Subtle crisp outer border accent
    let theme = desktop_theme();
    let p = theme.palette();
    surf.draw_rect_outline(
        surf.bounds(),
        Color::from_xrgb_u32(if active { p.accent } else { p.line }),
        1,
    );
}

// ── Top Navigation Header ──────────────────────────────────────────────────

fn draw_header(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    eng: &TypeFlowEngine,
    hover: Option<Hit>,
    pal: &StudioPalette,
) {
    let hdr = layout::header_rect();
    surf.fill_rect(hdr, pal.header_bg);
    surf.fill_rect(Rect::new(hdr.left, hdr.bottom - 1, hdr.right, hdr.bottom), pal.border);

    // Brand emblem (rounded keycap with "TF")
    let badge = Rect::from_xywh(18, 41, 26, 26);
    surf.fill_rounded_rect(badge, 6, pal.amber);
    surf.fill_rounded_rect(Rect::from_xywh(20, 43, 22, 20), 4, Color::rgb(255, 204, 96));
    draw_text_centered(surf, font, Weight::Bold, 12, badge, "TF", pal.amber_ink);

    // Wordmark & studio tag
    draw_text_left(surf, font, Weight::Bold, 16, 52, 46, "TypeFlow", pal.text, hdr);
    let tag = Rect::from_xywh(134, 45, 52, 18);
    surf.fill_rounded_rect(tag, 4, pal.amber_dim);
    surf.draw_rounded_outline(tag, 4, pal.amber);
    draw_text_centered(surf, font, Weight::Bold, 12, tag, "STUDIO", pal.amber);

    // Segmented view tabs
    let track = layout::tab_track_rect();
    surf.fill_rounded_rect(track, 8, pal.inset);
    surf.draw_rounded_outline(track, 8, pal.border);

    for tab in ActiveTab::ALL {
        let r = layout::tab_rect(tab);
        let selected = eng.tab == tab;
        let hovered = hover == Some(Hit::Tab(tab));
        if selected {
            surf.fill_rounded_rect(r, 6, pal.amber);
            draw_text_centered(surf, font, Weight::Bold, 14, r, tab.label(), pal.amber_ink);
        } else {
            if hovered {
                surf.fill_rounded_rect(r, 6, pal.card_hi);
            }
            draw_text_centered(
                surf,
                font,
                Weight::Regular,
                14,
                r,
                tab.label(),
                if hovered { pal.text } else { pal.muted },
            );
        }
    }

    // Compact PB & run count chips on the right
    let pb_chip = layout::header_pb_chip_rect();
    surf.fill_rounded_rect(pb_chip, 6, pal.inset);
    surf.draw_rounded_outline(pb_chip, 6, pal.border);
    let pb_label = format!("PB {} wpm", eng.overall_best_wpm());
    draw_text_centered(surf, font, Weight::Bold, 12, pb_chip, &pb_label, pal.amber);

    let runs_chip = layout::header_runs_chip_rect();
    surf.fill_rounded_rect(runs_chip, 6, pal.inset);
    surf.draw_rounded_outline(runs_chip, 6, pal.border);
    let runs_label = format!("{} runs", eng.history.len());
    draw_text_centered(surf, font, Weight::Regular, 12, runs_chip, &runs_label, pal.cyan);

    let rst = layout::header_restart_rect();
    let rst_hov = hover == Some(Hit::HeaderRestart);
    draw_pill_btn(surf, font, rst, "Reset", false, rst_hov, pal.amber, pal);
}

// ── Practice View ──────────────────────────────────────────────────────────

fn draw_practice_view(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    eng: &TypeFlowEngine,
    hover: Option<Hit>,
    now_ns: u64,
    pal: &StudioPalette,
) {
    // 1. Monkeytype-inspired compact mode bar
    let bar = layout::mode_bar_rect();
    surf.fill_rounded_rect(bar, 8, pal.card);
    surf.draw_rounded_outline(bar, 8, pal.border);

    for (i, cat) in Category::ALL.iter().enumerate() {
        let r = layout::category_rect(i);
        let active = eng.category == *cat;
        let hov = hover == Some(Hit::Category(i));
        draw_pill_btn(surf, font, r, cat.label(), active, hov, pal.amber, pal);
    }

    // Divider 1
    surf.fill_rect(Rect::from_xywh(304, 91, 1, 20), pal.border);

    for (i, dur) in DurationMode::ALL.iter().enumerate() {
        let r = layout::duration_rect(i);
        let active = eng.duration == *dur;
        let hov = hover == Some(Hit::Duration(i));
        draw_pill_btn(surf, font, r, dur.label(), active, hov, pal.cyan, pal);
    }

    // Divider 2
    surf.fill_rect(Rect::from_xywh(496, 91, 1, 20), pal.border);

    // Punctuation / auto-indent toggle
    let punct_r = layout::punct_toggle_rect();
    let punct_label = if eng.category.is_code() { "Indent" } else { "Punct" };
    let punct_on = if eng.category.is_code() { eng.auto_indent } else { eng.punct_enabled };
    draw_pill_btn(
        surf,
        font,
        punct_r,
        punct_label,
        punct_on,
        hover == Some(Hit::TogglePunct),
        pal.violet,
        pal,
    );

    // Snippet nav (< 1/5 >)
    draw_pill_btn(
        surf,
        font,
        layout::prev_snippet_rect(),
        "<",
        false,
        hover == Some(Hit::PrevSnippet),
        pal.amber,
        pal,
    );
    let cnt = format!(
        "{}/{}",
        eng.current_snippet_index() + 1,
        eng.snippet_count(eng.category)
    );
    draw_text_centered(
        surf,
        font,
        Weight::Bold,
        12,
        layout::snippet_counter_rect(),
        &cnt,
        pal.muted,
    );
    draw_pill_btn(
        surf,
        font,
        layout::next_snippet_rect(),
        ">",
        false,
        hover == Some(Hit::NextSnippet),
        pal.amber,
        pal,
    );

    draw_pill_btn(
        surf,
        font,
        layout::restart_btn_rect(),
        "Restart",
        false,
        hover == Some(Hit::RestartBtn),
        pal.amber,
        pal,
    );

    // 2. 4 Telemetry KPI Cards
    let wpm_x10 = eng.current_wpm_x10(now_ns);
    let raw_x10 = eng.current_raw_wpm_x10(now_ns);
    let acc_x10 = eng.accuracy_x10();
    let last_wpm = eng.history.last().map(|r| r.wpm).unwrap_or(0);

    let (wpm_str, wpm_sub) = if eng.phase == SessionPhase::Ready {
        (
            format!("{}", last_wpm),
            format!("Last run  |  Avg {}", eng.average_wpm()),
        )
    } else {
        (
            format!("{}", wpm_x10 / 10),
            format!("Raw {}  |  Con {}%", raw_x10 / 10, eng.consistency_pct()),
        )
    };
    draw_kpi_card(
        surf,
        font,
        layout::kpi_card_rect(0),
        if eng.phase == SessionPhase::Ready { "LAST WPM" } else { "LIVE WPM" },
        &wpm_str,
        &wpm_sub,
        pal.amber,
        None,
        pal,
    );

    let acc_color = if acc_x10 >= 950 {
        pal.emerald
    } else if acc_x10 >= 880 {
        pal.amber
    } else {
        pal.rose
    };
    let acc_str = format!("{}.{}%", acc_x10 / 10, acc_x10 % 10);
    let active_err = eng.current_uncorrected_errors();
    let acc_sub = if active_err > 0 {
        format!("{} err ({} fix) | {}/{}", eng.total_errors, active_err, eng.typed.len(), eng.target.len())
    } else {
        format!("{} err  |  {}/{} ch", eng.total_errors, eng.typed.len(), eng.target.len())
    };
    draw_kpi_card(
        surf,
        font,
        layout::kpi_card_rect(1),
        "ACCURACY",
        &acc_str,
        &acc_sub,
        acc_color,
        None,
        pal,
    );

    let (timer_title, timer_val, timer_sub) = if let Some(rem) = eng.remaining_secs(now_ns) {
        let elapsed_s = (eng.elapsed_ms(now_ns) / 1000) as u32;
        (
            "TIME LEFT",
            format!("{}s", rem),
            if eng.phase == SessionPhase::Ready {
                format!("{}s sprint ready", eng.duration.limit_secs().unwrap_or(30))
            } else {
                format!("Elapsed {}s", elapsed_s)
            },
        )
    } else {
        let elapsed_s = (eng.elapsed_ms(now_ns) / 1000) as u32;
        let pct = eng.progress_permille(now_ns) / 10;
        (
            "FULL DRILL",
            format!("{}%", pct),
            format!("Elapsed {}s", elapsed_s),
        )
    };
    draw_kpi_card(
        surf,
        font,
        layout::kpi_card_rect(2),
        timer_title,
        &timer_val,
        &timer_sub,
        pal.cyan,
        Some(eng.progress_permille(now_ns)),
        pal,
    );

    let pb_val = eng.current_pb();
    let pb_title = format!("PB ({} {})", eng.category.badge(), eng.duration.label());
    let pb_display = if pb_val > 0 {
        format!("{} wpm", pb_val)
    } else {
        String::from("-- wpm")
    };
    let pb_sub = if eng.last_run_new_pb && eng.phase == SessionPhase::Finished {
        String::from("NEW PERSONAL BEST!")
    } else {
        format!(
            "Avg {}.{}% acc",
            eng.average_acc_x10() / 10,
            eng.average_acc_x10() % 10
        )
    };
    draw_kpi_card(
        surf,
        font,
        layout::kpi_card_rect(3),
        &pb_title,
        &pb_display,
        &pb_sub,
        if eng.last_run_new_pb && eng.phase == SessionPhase::Finished {
            pal.amber
        } else {
            pal.violet
        },
        None,
        pal,
    );

    // 3. Main Typing Canvas
    draw_typing_canvas(surf, font, eng, now_ns, pal);

    // 4. Bottom Row: Live WPM & Accuracy Graph + Insights / Results Card
    draw_practice_chart(surf, font, eng, pal);
    draw_practice_side_panel(surf, font, eng, hover, now_ns, pal);
}

fn draw_typing_canvas(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    eng: &TypeFlowEngine,
    now_ns: u64,
    pal: &StudioPalette,
) {
    let card = layout::typing_card_rect();
    surf.fill_rounded_rect(card, 10, pal.inset);
    let border_col = match eng.phase {
        SessionPhase::Running => pal.border_hi,
        SessionPhase::Finished => pal.emerald,
        SessionPhase::Ready => pal.border,
    };
    surf.draw_rounded_outline(card, 10, border_col);

    // Top micro-header inside typing canvas
    let cat_badge = Rect::from_xywh(card.left + 14, card.top + 10, 58, 18);
    let badge_col = match eng.category {
        Category::Prose => pal.amber,
        Category::Rust => pal.rose,
        Category::Python => pal.cyan,
        Category::Custom => pal.violet,
    };
    surf.fill_rounded_rect(cat_badge, 4, pal.card);
    surf.draw_rounded_outline(cat_badge, 4, badge_col);
    draw_text_centered(surf, font, Weight::Bold, 12, cat_badge, eng.category.badge(), badge_col);

    let title_clip = Rect::new(card.left + 80, card.top + 8, card.left + 440, card.top + 30);
    let title_str = format!("{}  —  {}", eng.current_title, eng.current_subtitle);
    draw_text_left(surf, font, Weight::Bold, 12, card.left + 80, card.top + 11, &title_str, pal.text, title_clip);

    let (hint_text, hint_col) = match eng.phase {
        SessionPhase::Ready => ("Start typing to begin  •  Tab: restart", pal.amber),
        SessionPhase::Running => ("Live session active  •  Esc: reset", pal.emerald),
        SessionPhase::Finished if eng.last_run_new_pb => ("NEW PB!  •  Tab / Enter: retry", pal.amber),
        SessionPhase::Finished => ("Run complete  •  Tab / Enter: retry", pal.cyan),
    };
    let hint_w = fonts::text_width(Weight::Bold, 12, hint_text);
    let hint_clip = Rect::new(card.left + 444, card.top + 8, card.right - 14, card.top + 30);
    draw_text_left(
        surf,
        font,
        Weight::Bold,
        12,
        (card.right - 14 - hint_w).max(card.left + 444),
        card.top + 11,
        hint_text,
        hint_col,
        hint_clip,
    );

    surf.fill_rect(Rect::new(card.left + 14, card.top + 34, card.right - 14, card.top + 35), pal.grid);

    // Main text viewport
    let text_area = Rect::new(card.left + 18, card.top + 42, card.right - 18, card.bottom - 18);
    if eng.category.is_code() {
        draw_code_typing_text(surf, font, eng, text_area, pal);
    } else {
        draw_prose_typing_text(surf, font, eng, text_area, pal);
    }

    // Bottom thin progress track
    let track = Rect::from_xywh(card.left + 16, card.bottom - 10, card.width() - 32, 4);
    surf.fill_rounded_rect(track, 2, pal.grid);
    let prog = eng.progress_permille(now_ns);
    let fill_w = ((track.width() as u64 * u64::from(prog)) / 1000) as i32;
    if fill_w > 0 {
        let fill_col = if eng.phase == SessionPhase::Finished {
            pal.emerald
        } else {
            pal.amber
        };
        surf.fill_rounded_rect(Rect::from_xywh(track.left, track.top, fill_w.max(4), 4), 2, fill_col);
    }
}

/// Renders anti-aliased word-wrapped Prose / Custom text with crisp per-character highlighting.
fn draw_prose_typing_text(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    eng: &TypeFlowEngine,
    area: Rect,
    pal: &StudioPalette,
) {
    let max_w = area.width() - 8;
    let caret_idx = eng.typed.len();

    let rendered = fonts::with_face(Weight::Regular, 20, |face| {
        let line_h = 29;
        let ascent = face.ascent();

        // Compute character widths once
        let widths: Vec<i32> = eng
            .target
            .iter()
            .map(|&ch| if ch == '\n' { 0 } else { face.advance(ch).max(4) })
            .collect();

        // Word-wrap into (start_idx, end_idx) lines
        let lines = wrap_target_lines(&eng.target, &widths, max_w);
        let caret_line = find_caret_line(&lines, caret_idx);
        let visible_lines = (area.height() / line_h).max(1) as usize;
        let scroll_line = if caret_line > 1 && lines.len() > visible_lines {
            (caret_line - 1).min(lines.len().saturating_sub(visible_lines))
        } else {
            0
        };

        for (row, &(start, end)) in lines.iter().skip(scroll_line).take(visible_lines).enumerate() {
            let y = area.top + (row as i32) * line_h + 2;
            let baseline = y + ascent;
            let mut pen = area.left + 4;

            for idx in start..end {
                let expected = eng.target[idx];
                if expected == '\n' {
                    if idx == caret_idx && eng.phase != SessionPhase::Finished {
                        surf.fill_rect(Rect::from_xywh(pen, y + 2, 2, 20), pal.amber);
                    }
                    continue;
                }
                let adv = widths[idx];
                let is_caret = idx == caret_idx && eng.phase != SessionPhase::Finished;
                if is_caret {
                    surf.fill_rounded_rect_alpha(
                        Rect::from_xywh(pen - 2, y + 1, adv.max(8) + 3, 23),
                        4,
                        pal.amber,
                        36,
                    );
                    surf.fill_rect(Rect::from_xywh(pen - 2, y + 2, 2, 21), pal.amber);
                }

                if idx < eng.typed.len() {
                    let typed_ch = eng.typed[idx];
                    if typed_ch == expected {
                        face.draw_glyph_advance(surf, pen, baseline, expected, pal.text, area);
                    } else {
                        surf.fill_rounded_rect(
                            Rect::from_xywh(pen, y + 1, adv.max(7), 22),
                            3,
                            pal.rose_bg,
                        );
                        if expected == ' ' {
                            surf.fill_rect(
                                Rect::from_xywh(pen + 1, baseline + 2, (adv - 2).max(5), 2),
                                pal.rose,
                            );
                        } else {
                            face.draw_glyph_advance(surf, pen, baseline, expected, pal.rose, area);
                        }
                    }
                } else {
                    let col = if is_caret { pal.text } else { pal.untyped };
                    face.draw_glyph_advance(surf, pen, baseline, expected, col, area);
                }

                pen += adv;
            }
            // Caret at very end of text on final line
            if caret_idx == end && end == eng.target.len() && eng.phase != SessionPhase::Finished {
                surf.fill_rect(Rect::from_xywh(pen, y + 2, 2, 21), pal.amber);
            }
        }
    });

    if rendered.is_none() {
        // Fallback using built-in 8x16 bitmap font if MDF strike unavailable
        let widths = alloc::vec![FONT_W; eng.target.len()];
        let lines = wrap_target_lines(&eng.target, &widths, max_w);
        let caret_line = find_caret_line(&lines, caret_idx);
        let visible_lines = (area.height() / 22).max(1) as usize;
        let scroll_line = if caret_line > 1 && lines.len() > visible_lines {
            (caret_line - 1).min(lines.len().saturating_sub(visible_lines))
        } else {
            0
        };
        for (row, &(start, end)) in lines.iter().skip(scroll_line).take(visible_lines).enumerate() {
            let y = area.top + (row as i32) * 22 + 4;
            let mut pen = area.left + 2;
            for idx in start..end {
                let ch = eng.target[idx];
                if ch == '\n' {
                    continue;
                }
                if idx == caret_idx && eng.phase != SessionPhase::Finished {
                    surf.fill_rect(Rect::from_xywh(pen, y, 2, 16), pal.amber);
                }
                let (fg, bg) = if idx < eng.typed.len() {
                    if eng.typed[idx] == ch {
                        (pal.text, None)
                    } else {
                        (pal.rose, Some(pal.rose_bg))
                    }
                } else {
                    (pal.untyped, None)
                };
                surf.draw_glyph_8x16(font, pen, y, ch as u8, fg, bg, area);
                pen += FONT_W;
            }
        }
    }
}

/// Renders fixed-pitch anti-aliased Rust / Python code with line numbers and return indicators.
fn draw_code_typing_text(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    eng: &TypeFlowEngine,
    area: Rect,
    pal: &StudioPalette,
) {
    let caret_idx = eng.typed.len();
    let mut lines: Vec<(usize, usize)> = Vec::new();
    let mut start = 0usize;
    for (i, &ch) in eng.target.iter().enumerate() {
        if ch == '\n' {
            lines.push((start, i + 1)); // include '\n' at end of line
            start = i + 1;
        }
    }
    if start < eng.target.len() || lines.is_empty() {
        lines.push((start, eng.target.len()));
    }

    let caret_line = find_caret_line(&lines, caret_idx);
    let line_h = 22;
    let visible_lines = (area.height() / line_h).max(1) as usize;
    let scroll_line = if caret_line > 1 && lines.len() > visible_lines {
        (caret_line - 1).min(lines.len().saturating_sub(visible_lines))
    } else {
        0
    };

    let gutter_w = 28;
    let code_x0 = area.left + gutter_w + 6;
    surf.fill_rect(
        Rect::new(area.left + gutter_w, area.top, area.left + gutter_w + 1, area.bottom),
        pal.grid,
    );

    let cell_w = 9;
    let rendered = fonts::with_face(Weight::Regular, 16, |face| {
        let ascent = face.ascent();
        for (row, &(lstart, lend)) in lines.iter().skip(scroll_line).take(visible_lines).enumerate() {
            let line_no = scroll_line + row + 1;
            let y = area.top + (row as i32) * line_h + 2;
            let baseline = y + ascent;

            // Active line subtle band
            if scroll_line + row == caret_line {
                surf.fill_rounded_rect_alpha(
                    Rect::from_xywh(code_x0 - 4, y - 1, area.right - code_x0 + 2, line_h - 1),
                    4,
                    pal.cyan,
                    16,
                );
            }

            // Line number
            let num_s = format!("{:>2}", line_no);
            let num_col = if scroll_line + row == caret_line {
                pal.amber
            } else {
                pal.muted
            };
            face.draw_text(surf, area.left + 2, y, &num_s, num_col, area);

            let mut pen = code_x0;
            for idx in lstart..lend {
                let expected = eng.target[idx];
                let is_caret = idx == caret_idx && eng.phase != SessionPhase::Finished;

                if expected == '\n' {
                    if is_caret {
                        surf.fill_rounded_rect_alpha(
                            Rect::from_xywh(pen, y, 16, 18),
                            3,
                            pal.amber,
                            46,
                        );
                        surf.fill_rect(Rect::from_xywh(pen, y + 1, 2, 16), pal.amber);
                    }
                    let ret_col = if idx < eng.typed.len() {
                        if eng.typed[idx] == '\n' { pal.emerald } else { pal.rose }
                    } else if is_caret {
                        pal.amber
                    } else {
                        pal.grid
                    };
                    draw_return_glyph(surf, pen + 4, y + 5, ret_col);
                    continue;
                }

                if pen + cell_w > area.right {
                    break;
                }

                if is_caret {
                    surf.fill_rounded_rect_alpha(
                        Rect::from_xywh(pen, y, cell_w, 18),
                        3,
                        pal.amber,
                        42,
                    );
                    surf.fill_rect(Rect::from_xywh(pen, y + 1, 2, 16), pal.amber);
                }

                let adv = face.advance(expected);
                let dx = (cell_w - adv).max(0) / 2;

                if idx < eng.typed.len() {
                    let typed_ch = eng.typed[idx];
                    if typed_ch == expected {
                        let col = if eng.auto_skipped.get(idx).copied() == Some(true) {
                            pal.muted
                        } else {
                            pal.text
                        };
                        face.draw_glyph_advance(surf, pen + dx, baseline, expected, col, area);
                    } else {
                        surf.fill_rounded_rect(
                            Rect::from_xywh(pen, y, cell_w, 18),
                            2,
                            pal.rose_bg,
                        );
                        if expected == ' ' {
                            surf.fill_rect(Rect::from_xywh(pen + 1, baseline + 1, cell_w - 2, 2), pal.rose);
                        } else {
                            face.draw_glyph_advance(surf, pen + dx, baseline, expected, pal.rose, area);
                        }
                    }
                } else {
                    let col = if is_caret { pal.text } else { pal.untyped };
                    face.draw_glyph_advance(surf, pen + dx, baseline, expected, col, area);
                }
                pen += cell_w;
            }
        }
    });

    if rendered.is_none() {
        for (row, &(lstart, lend)) in lines.iter().skip(scroll_line).take(visible_lines).enumerate() {
            let y = area.top + (row as i32) * line_h + 2;
            let mut pen = code_x0;
            for idx in lstart..lend {
                let ch = eng.target[idx];
                if ch == '\n' {
                    continue;
                }
                let fg = if idx < eng.typed.len() {
                    if eng.typed[idx] == ch { pal.text } else { pal.rose }
                } else {
                    pal.untyped
                };
                surf.draw_glyph_8x16(font, pen, y, ch as u8, fg, None, area);
                pen += FONT_W;
            }
        }
    }
}

fn draw_return_glyph(surf: &mut SurfaceMut<'_>, x: i32, y: i32, col: Color) {
    // Crisp geometric "↵" icon
    surf.fill_rect(Rect::from_xywh(x + 7, y, 2, 7), col);
    surf.fill_rect(Rect::from_xywh(x + 2, y + 5, 7, 2), col);
    surf.put_rgb(x + 1, y + 6, col);
    surf.put_rgb(x + 3, y + 4, col);
    surf.put_rgb(x + 3, y + 8, col);
}

fn wrap_target_lines(target: &[char], widths: &[i32], max_w: i32) -> Vec<(usize, usize)> {
    let mut lines = Vec::new();
    let mut i = 0usize;
    let n = target.len();
    while i < n {
        let line_start = i;
        let mut line_w = 0i32;
        let mut last_break: Option<usize> = None;
        while i < n {
            let ch = target[i];
            if ch == '\n' {
                i += 1;
                break;
            }
            let w = widths[i];
            if line_w + w > max_w && i > line_start {
                if let Some(brk) = last_break {
                    i = brk;
                }
                break;
            }
            line_w += w;
            i += 1;
            if ch == ' ' {
                last_break = Some(i);
            }
        }
        if i == line_start {
            i += 1;
        }
        lines.push((line_start, i));
    }
    if lines.is_empty() {
        lines.push((0, 0));
    }
    lines
}

fn find_caret_line(lines: &[(usize, usize)], caret: usize) -> usize {
    for (row, &(s, e)) in lines.iter().enumerate() {
        if caret >= s && caret < e {
            return row;
        }
    }
    lines.len().saturating_sub(1)
}

// ── Practice Live Graph & Side Panel ───────────────────────────────────────

fn draw_practice_chart(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    eng: &TypeFlowEngine,
    pal: &StudioPalette,
) {
    let card = layout::practice_chart_card_rect();
    surf.fill_rounded_rect(card, 8, pal.card);
    surf.draw_rounded_outline(card, 8, pal.border);

    let live_samples: &[SecondSample] = if eng.phase != SessionPhase::Ready && !eng.samples.is_empty() {
        &eng.samples
    } else {
        &eng.last_samples_preview
    };

    let title = if eng.phase == SessionPhase::Running {
        "LIVE WPM & RAW SPEED"
    } else if eng.phase == SessionPhase::Finished {
        "RUN WPM & ERROR TIMELINE"
    } else {
        "LAST SESSION WPM CURVE"
    };
    draw_text_left(surf, font, Weight::Bold, 12, card.left + 12, card.top + 8, title, pal.text, card);

    // Legend dots
    let leg_y = card.top + 16;
    surf.fill_circle(card.right - 144, leg_y, 3, pal.amber, card);
    draw_text_left(surf, font, Weight::Regular, 12, card.right - 137, card.top + 8, "WPM", pal.muted, card);
    surf.fill_circle(card.right - 96, leg_y, 3, pal.cyan, card);
    draw_text_left(surf, font, Weight::Regular, 12, card.right - 89, card.top + 8, "Raw", pal.muted, card);
    surf.fill_circle(card.right - 52, leg_y, 3, pal.rose, card);
    draw_text_left(surf, font, Weight::Regular, 12, card.right - 45, card.top + 8, "Err", pal.muted, card);

    let plot = Rect::new(card.left + 38, card.top + 30, card.right - 14, card.bottom - 20);
    draw_sample_chart(surf, font, plot, live_samples, pal);
}

fn draw_sample_chart(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    plot: Rect,
    samples: &[SecondSample],
    pal: &StudioPalette,
) {
    surf.fill_rounded_rect(plot, 4, pal.inset);

    if samples.is_empty() {
        draw_text_centered(
            surf,
            font,
            Weight::Regular,
            12,
            plot,
            "Type to record live WPM telemetry...",
            pal.muted,
        );
        return;
    }

    let max_val = samples
        .iter()
        .map(|s| s.wpm.max(s.raw_wpm))
        .max()
        .unwrap_or(60)
        .max(40);
    let y_max = ((max_val + 19) / 20) * 20;

    // 3 horizontal gridlines + Y labels
    for step in 0..=2 {
        let val = (y_max * (2 - step)) / 2;
        let gy = plot.top + 6 + ((plot.height() - 12) * (step as i32)) / 2;
        surf.fill_rect(Rect::new(plot.left + 1, gy, plot.right - 1, gy + 1), pal.grid);
        let lbl = format!("{:>3}", val);
        draw_text_left(
            surf,
            font,
            Weight::Regular,
            12,
            plot.left - 28,
            gy - 7,
            &lbl,
            pal.muted,
            Rect::new(plot.left - 34, gy - 10, plot.left, gy + 10),
        );
    }

    let n = samples.len();
    let x_at = |idx: usize| -> i32 {
        if n <= 1 {
            plot.left + plot.width() / 2
        } else {
            plot.left + 8 + ((plot.width() - 16) * (idx as i32)) / ((n - 1) as i32)
        }
    };
    let y_at = |v: u32| -> i32 {
        let clamped = v.min(y_max);
        plot.bottom - 6 - (((plot.height() - 12) as u64 * u64::from(clamped)) / u64::from(y_max.max(1))) as i32
    };

    // Soft area fill under net WPM curve
    if n == 1 {
        let y0 = y_at(samples[0].wpm);
        let yr = y_at(samples[0].raw_wpm);
        fill_trapezoid_alpha(surf, plot.left + 8, y0, plot.right - 8, y0, plot.bottom - 2, pal.amber, 28, plot);
        draw_line_clipped(surf, plot.left + 8, yr, plot.right - 8, yr, pal.cyan, plot);
        draw_thick_line_clipped(surf, plot.left + 8, y0, plot.right - 8, y0, pal.amber, plot);
    } else if n >= 2 {
        for i in 0..(n - 1) {
            let (x0, y0) = (x_at(i), y_at(samples[i].wpm));
            let (x1, y1) = (x_at(i + 1), y_at(samples[i + 1].wpm));
            fill_trapezoid_alpha(surf, x0, y0, x1, y1, plot.bottom - 2, pal.amber, 28, plot);
        }
        // Raw WPM line (cyan)
        for i in 0..(n - 1) {
            draw_line_clipped(
                surf,
                x_at(i),
                y_at(samples[i].raw_wpm),
                x_at(i + 1),
                y_at(samples[i + 1].raw_wpm),
                pal.cyan,
                plot,
            );
        }
        // Net WPM thick line (amber)
        for i in 0..(n - 1) {
            draw_thick_line_clipped(
                surf,
                x_at(i),
                y_at(samples[i].wpm),
                x_at(i + 1),
                y_at(samples[i + 1].wpm),
                pal.amber,
                plot,
            );
        }
    }

    // Points & error markers
    for (i, s) in samples.iter().enumerate() {
        let px = x_at(i);
        let py = y_at(s.wpm);
        surf.fill_circle(px, py, 2, pal.amber, plot);
        if s.errors > 0 {
            let ey = (py - 8).max(plot.top + 6);
            draw_cross(surf, px, ey, pal.rose, plot);
        }
    }

    // X-axis start/mid/end second ticks
    let tick_clip = Rect::new(plot.left - 4, plot.bottom, plot.right + 6, plot.bottom + 18);
    let first_s = format!("{}s", samples[0].second);
    draw_text_left(surf, font, Weight::Regular, 12, plot.left + 2, plot.bottom + 1, &first_s, pal.muted, tick_clip);
    if n >= 3 {
        let mid_s = format!("{}s", samples[n / 2].second);
        let mw = fonts::text_width(Weight::Regular, 12, &mid_s);
        draw_text_left(
            surf,
            font,
            Weight::Regular,
            12,
            plot.left + (plot.width() - mw) / 2,
            plot.bottom + 1,
            &mid_s,
            pal.muted,
            tick_clip,
        );
    }
    if n >= 2 {
        let end_s = format!("{}s", samples[n - 1].second);
        let ew = fonts::text_width(Weight::Regular, 12, &end_s);
        draw_text_left(
            surf,
            font,
            Weight::Regular,
            12,
            plot.right - ew - 2,
            plot.bottom + 1,
            &end_s,
            pal.muted,
            tick_clip,
        );
    }
}

fn draw_practice_side_panel(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    eng: &TypeFlowEngine,
    hover: Option<Hit>,
    now_ns: u64,
    pal: &StudioPalette,
) {
    let card = layout::practice_side_card_rect();
    surf.fill_rounded_rect(card, 8, pal.card);
    surf.draw_rounded_outline(card, 8, pal.border);

    if eng.phase == SessionPhase::Finished {
        draw_text_left(
            surf,
            font,
            Weight::Bold,
            12,
            card.left + 12,
            card.top + 8,
            "SESSION SUMMARY",
            pal.emerald,
            card,
        );
        let rows = [
            ("Net / Raw", format!("{} / {} wpm", eng.current_wpm_x10(now_ns) / 10, eng.current_raw_wpm_x10(now_ns) / 10)),
            ("Accuracy", format!("{}.{}% ({} err)", eng.accuracy_x10() / 10, eng.accuracy_x10() % 10, eng.total_errors)),
            ("Consistency", format!("{}%  ({} chars)", eng.consistency_pct(), eng.correct_chars())),
        ];
        for (i, (k, v)) in rows.iter().enumerate() {
            let ry = card.top + 30 + (i as i32) * 19;
            draw_text_left(surf, font, Weight::Regular, 12, card.left + 12, ry, k, pal.muted, card);
            let vw = fonts::text_width(Weight::Bold, 12, v);
            draw_text_left(
                surf,
                font,
                Weight::Bold,
                12,
                (card.right - 12 - vw).max(card.left + 96),
                ry,
                v,
                pal.text,
                card,
            );
        }
        draw_pill_btn(
            surf,
            font,
            layout::quick_action_primary_rect(),
            "Retry (Tab)",
            true,
            hover == Some(Hit::QuickActionPrimary),
            pal.amber,
            pal,
        );
        draw_pill_btn(
            surf,
            font,
            layout::quick_action_secondary_rect(),
            "Next Drill",
            false,
            hover == Some(Hit::QuickActionSecondary),
            pal.cyan,
            pal,
        );
    } else {
        draw_text_left(
            surf,
            font,
            Weight::Bold,
            12,
            card.left + 12,
            card.top + 8,
            "KEYS TO FOCUS ON",
            pal.text,
            card,
        );
        let weak = eng.weakest_keys(4);
        if weak.is_empty() {
            draw_text_left(
                surf,
                font,
                Weight::Regular,
                12,
                card.left + 12,
                card.top + 36,
                "Complete a run to rank",
                pal.muted,
                card,
            );
            draw_text_left(
                surf,
                font,
                Weight::Regular,
                12,
                card.left + 12,
                card.top + 54,
                "your weakest keys here.",
                pal.muted,
                card,
            );
        } else {
            for (i, ks) in weak.iter().enumerate() {
                let kx = card.left + 12 + (i as i32) * 60;
                let ky = card.top + 32;
                let kbox = Rect::from_xywh(kx, ky, 54, 48);
                surf.fill_rounded_rect(kbox, 6, pal.inset);
                let col = if ks.acc_x10 < 880 {
                    pal.rose
                } else if ks.acc_x10 < 950 {
                    pal.amber
                } else {
                    pal.emerald
                };
                surf.draw_rounded_outline(kbox, 6, col);
                let ch_s = format!("{}", ks.ch.to_ascii_uppercase());
                draw_text_centered(
                    surf,
                    font,
                    Weight::Bold,
                    16,
                    Rect::from_xywh(kx, ky + 4, 54, 22),
                    &ch_s,
                    pal.text,
                );
                let pct = format!("{}%", ks.acc_x10 / 10);
                draw_text_centered(
                    surf,
                    font,
                    Weight::Bold,
                    12,
                    Rect::from_xywh(kx, ky + 27, 54, 16),
                    &pct,
                    col,
                );
            }
        }

        let next_mode_lbl = match eng.category {
            Category::Prose => "Try Rust",
            Category::Rust => "Try Python",
            Category::Python => "Try Custom",
            Category::Custom => "Try Prose",
        };
        draw_pill_btn(
            surf,
            font,
            layout::quick_action_primary_rect(),
            next_mode_lbl,
            false,
            hover == Some(Hit::QuickActionPrimary),
            pal.cyan,
            pal,
        );
        draw_pill_btn(
            surf,
            font,
            layout::quick_action_secondary_rect(),
            "Analytics ->",
            false,
            hover == Some(Hit::QuickActionSecondary),
            pal.amber,
            pal,
        );
    }
}

// ── Analytics View ─────────────────────────────────────────────────────────

fn draw_analytics_view(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    eng: &TypeFlowEngine,
    hover: Option<Hit>,
    pal: &StudioPalette,
) {
    // 1. Summary KPIs
    let kpis = [
        ("OVERALL BEST", format!("{} wpm", eng.overall_best_wpm()), String::from("All modes peak"), pal.amber),
        ("AVERAGE WPM", format!("{} wpm", eng.average_wpm()), format!("Across {} runs", eng.history.len()), pal.cyan),
        (
            "AVG ACCURACY",
            format!("{}.{}%", eng.average_acc_x10() / 10, eng.average_acc_x10() % 10),
            String::from("Precision mean"),
            pal.emerald,
        ),
        (
            "TOTAL VOLUME",
            format!("{} ch", eng.total_chars_history()),
            format!("{} saved drills", eng.custom_drills.len()),
            pal.violet,
        ),
    ];
    for (i, (t, v, s, col)) in kpis.iter().enumerate() {
        draw_kpi_card(surf, font, layout::analytics_kpi_rect(i), t, v, s, *col, None, pal);
    }

    // 2. Historical WPM & Accuracy Chart
    let chart_card = layout::analytics_chart_rect();
    surf.fill_rounded_rect(chart_card, 8, pal.card);
    surf.draw_rounded_outline(chart_card, 8, pal.border);
    draw_text_left(
        surf,
        font,
        Weight::Bold,
        12,
        chart_card.left + 12,
        chart_card.top + 8,
        "PERFORMANCE TREND (WPM & ACCURACY)",
        pal.text,
        chart_card,
    );
    surf.fill_circle(chart_card.right - 118, chart_card.top + 14, 3, pal.amber, chart_card);
    draw_text_left(surf, font, Weight::Regular, 12, chart_card.right - 111, chart_card.top + 7, "WPM", pal.muted, chart_card);
    surf.fill_circle(chart_card.right - 66, chart_card.top + 14, 3, pal.emerald, chart_card);
    draw_text_left(surf, font, Weight::Regular, 12, chart_card.right - 59, chart_card.top + 7, "Acc%", pal.muted, chart_card);

    let plot = Rect::new(
        chart_card.left + 38,
        chart_card.top + 30,
        chart_card.right - 14,
        chart_card.bottom - 20,
    );
    draw_history_chart(surf, font, plot, eng, pal);

    // 3. Personal Bests Matrix
    let pb_card = layout::analytics_pb_matrix_rect();
    surf.fill_rounded_rect(pb_card, 8, pal.card);
    surf.draw_rounded_outline(pb_card, 8, pal.border);
    draw_text_left(
        surf,
        font,
        Weight::Bold,
        12,
        pb_card.left + 12,
        pb_card.top + 8,
        "PERSONAL BESTS (WPM)",
        pal.amber,
        pb_card,
    );
    let cols = [0, 74, 122, 170, 218];
    let headers = ["Mode", "15s", "30s", "60s", "Full"];
    for (c, &h) in headers.iter().enumerate() {
        draw_text_left(
            surf,
            font,
            Weight::Bold,
            12,
            pb_card.left + 12 + cols[c],
            pb_card.top + 32,
            h,
            pal.muted,
            pb_card,
        );
    }
    surf.fill_rect(Rect::new(pb_card.left + 10, pb_card.top + 50, pb_card.right - 10, pb_card.top + 51), pal.grid);

    for (r, cat) in Category::ALL.iter().enumerate() {
        let ry = pb_card.top + 58 + (r as i32) * 28;
        if r % 2 == 1 {
            surf.fill_rounded_rect(
                Rect::from_xywh(pb_card.left + 8, ry - 3, pb_card.width() - 16, 24),
                4,
                pal.inset,
            );
        }
        draw_text_left(surf, font, Weight::Bold, 12, pb_card.left + 12, ry, cat.label(), pal.text, pb_card);
        for d in 0..4 {
            let v = eng.personal_bests[cat.index()][d];
            let s = if v > 0 { format!("{}", v) } else { String::from("--") };
            let col = if v >= 80 {
                pal.amber
            } else if v > 0 {
                pal.cyan
            } else {
                pal.muted
            };
            draw_text_left(surf, font, Weight::Bold, 12, pb_card.left + 12 + cols[d + 1], ry, &s, col, pb_card);
        }
    }

    // 4. Recent Runs Table
    let runs_card = layout::analytics_runs_rect();
    surf.fill_rounded_rect(runs_card, 8, pal.card);
    surf.draw_rounded_outline(runs_card, 8, pal.border);
    draw_text_left(
        surf,
        font,
        Weight::Bold,
        12,
        runs_card.left + 12,
        runs_card.top + 6,
        "RECENT SESSIONS",
        pal.text,
        runs_card,
    );
    let rcols = [12, 86, 140, 206, 276, 336];
    let rhdrs = ["Category", "Mode", "WPM", "Accuracy", "Err", "Con"];
    for (c, &h) in rhdrs.iter().enumerate() {
        draw_text_left(surf, font, Weight::Bold, 12, runs_card.left + rcols[c], runs_card.top + 24, h, pal.muted, runs_card);
    }
    surf.fill_rect(
        Rect::new(runs_card.left + 10, runs_card.top + 39, runs_card.right - 10, runs_card.top + 40),
        pal.grid,
    );
    if eng.history.is_empty() {
        draw_text_centered(surf, font, Weight::Regular, 12, runs_card, "No recorded runs yet", pal.muted);
    } else {
        for (row, rec) in eng.history.iter().rev().take(6).enumerate() {
            let rr = layout::analytics_run_row_rect(row);
            let sel = eng.selected_history_row == row;
            let hov = hover == Some(Hit::HistoryRow(row));
            if sel {
                surf.fill_rounded_rect(rr, 4, pal.card_hi);
                surf.draw_rounded_outline(rr, 4, pal.amber);
            } else if hov {
                surf.fill_rounded_rect(rr, 4, pal.inset);
            }
            let ty = rr.top + 3;
            draw_text_left(surf, font, Weight::Bold, 12, runs_card.left + rcols[0], ty, rec.category.label(), pal.text, rr);
            draw_text_left(surf, font, Weight::Regular, 12, runs_card.left + rcols[1], ty, rec.duration.label(), pal.muted, rr);
            let wpm_s = format!("{} wpm", rec.wpm);
            draw_text_left(surf, font, Weight::Bold, 12, runs_card.left + rcols[2], ty, &wpm_s, pal.amber, rr);
            let acc_s = format!("{}.{}%", rec.acc_x10 / 10, rec.acc_x10 % 10);
            let acol = if rec.acc_x10 >= 950 { pal.emerald } else { pal.amber };
            draw_text_left(surf, font, Weight::Bold, 12, runs_card.left + rcols[3], ty, &acc_s, acol, rr);
            let err_s = format!("{}", rec.errors);
            draw_text_left(surf, font, Weight::Regular, 12, runs_card.left + rcols[4], ty, &err_s, if rec.errors > 5 { pal.rose } else { pal.muted }, rr);
            let con_s = format!("{}%", rec.consistency);
            draw_text_left(surf, font, Weight::Regular, 12, runs_card.left + rcols[5], ty, &con_s, pal.cyan, rr);
        }
    }

    // 5. Visual QWERTY Keyboard Error Heatmap
    let hm_card = layout::analytics_heatmap_rect();
    surf.fill_rounded_rect(hm_card, 8, pal.card);
    surf.draw_rounded_outline(hm_card, 8, pal.border);
    draw_text_left(
        surf,
        font,
        Weight::Bold,
        12,
        hm_card.left + 12,
        hm_card.top + 8,
        "KEYBOARD ACCURACY HEATMAP",
        pal.text,
        hm_card,
    );

    let clear_r = layout::analytics_clear_btn_rect();
    let clear_lbl = if eng.confirm_clear { "Confirm Clear" } else { "Clear Stats" };
    draw_pill_btn(
        surf,
        font,
        clear_r,
        clear_lbl,
        eng.confirm_clear,
        hover == Some(Hit::ClearHistoryBtn),
        pal.rose,
        pal,
    );

    let rows: [&[char]; 3] = [
        &['q', 'w', 'e', 'r', 't', 'y', 'u', 'i', 'o', 'p'],
        &['a', 's', 'd', 'f', 'g', 'h', 'j', 'k', 'l', ';'],
        &['z', 'x', 'c', 'v', 'b', 'n', 'm', ',', '.', '/'],
    ];
    let offsets = [14, 24, 34];
    for (r_idx, keys) in rows.iter().enumerate() {
        let ky = hm_card.top + 40 + (r_idx as i32) * 38;
        for (c_idx, &ch) in keys.iter().enumerate() {
            let kx = hm_card.left + offsets[r_idx] + (c_idx as i32) * 32;
            let kr = Rect::from_xywh(kx, ky, 28, 32);
            let (bg, border, ink) = match eng.key_accuracy_x10(ch) {
                None => (pal.key_idle, pal.border, pal.muted),
                Some(acc) if acc >= 960 => (pal.emerald_bg, pal.emerald, pal.text),
                Some(acc) if acc >= 880 => (pal.amber_dim, pal.amber, pal.text),
                Some(_) => (pal.rose_bg, pal.rose, pal.text),
            };
            surf.fill_rounded_rect(kr, 5, bg);
            surf.draw_rounded_outline(kr, 5, border);
            let ks = format!("{}", ch.to_ascii_uppercase());
            draw_text_centered(
                surf,
                font,
                Weight::Bold,
                12,
                Rect::from_xywh(kx, ky + 3, 28, 14),
                &ks,
                ink,
            );
            if let Some(acc) = eng.key_accuracy_x10(ch) {
                let as_str = format!("{}", acc / 10);
                draw_text_centered(
                    surf,
                    font,
                    Weight::Regular,
                    12,
                    Rect::from_xywh(kx, ky + 16, 28, 13),
                    &as_str,
                    border,
                );
            }
        }
    }

    // Legend below heatmap
    let ly = hm_card.bottom - 20;
    surf.fill_rounded_rect(Rect::from_xywh(hm_card.left + 16, ly + 3, 10, 10), 2, pal.emerald);
    draw_text_left(surf, font, Weight::Regular, 12, hm_card.left + 30, ly, ">=96%", pal.muted, hm_card);
    surf.fill_rounded_rect(Rect::from_xywh(hm_card.left + 92, ly + 3, 10, 10), 2, pal.amber);
    draw_text_left(surf, font, Weight::Regular, 12, hm_card.left + 106, ly, "88-95%", pal.muted, hm_card);
    surf.fill_rounded_rect(Rect::from_xywh(hm_card.left + 178, ly + 3, 10, 10), 2, pal.rose);
    draw_text_left(surf, font, Weight::Regular, 12, hm_card.left + 192, ly, "<88%", pal.muted, hm_card);
    let untested_swatch = Rect::from_xywh(hm_card.left + 252, ly + 3, 10, 10);
    surf.fill_rounded_rect(untested_swatch, 2, pal.key_idle);
    surf.draw_rounded_outline(untested_swatch, 2, pal.border);
    draw_text_left(surf, font, Weight::Regular, 12, hm_card.left + 266, ly, "Untested", pal.muted, hm_card);
}

fn draw_history_chart(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    plot: Rect,
    eng: &TypeFlowEngine,
    pal: &StudioPalette,
) {
    surf.fill_rounded_rect(plot, 4, pal.inset);
    if eng.history.is_empty() {
        draw_text_centered(surf, font, Weight::Regular, 12, plot, "Complete runs to plot history", pal.muted);
        return;
    }

    let max_wpm = eng
        .history
        .iter()
        .map(|r| r.wpm)
        .max()
        .unwrap_or(80)
        .max(60);
    let y_max = ((max_wpm + 19) / 20) * 20;

    for step in 0..=2 {
        let val = (y_max * (2 - step)) / 2;
        let gy = plot.top + 8 + ((plot.height() - 16) * (step as i32)) / 2;
        surf.fill_rect(Rect::new(plot.left + 1, gy, plot.right - 1, gy + 1), pal.grid);
        let lbl = format!("{:>3}", val);
        draw_text_left(
            surf,
            font,
            Weight::Regular,
            12,
            plot.left - 28,
            gy - 7,
            &lbl,
            pal.muted,
            Rect::new(plot.left - 34, gy - 10, plot.left, gy + 10),
        );
    }

    let n = eng.history.len();
    let x_at = |idx: usize| -> i32 {
        if n <= 1 {
            plot.left + plot.width() / 2
        } else {
            plot.left + 10 + ((plot.width() - 20) * (idx as i32)) / ((n - 1) as i32)
        }
    };
    let y_wpm = |w: u32| -> i32 {
        plot.bottom - 8 - (((plot.height() - 16) as u64 * u64::from(w.min(y_max))) / u64::from(y_max.max(1))) as i32
    };
    let y_acc = |acc_x10: u32| -> i32 {
        // Map 75%..100% across chart height
        let clamped = acc_x10.clamp(750, 1000) - 750;
        plot.bottom - 8 - (((plot.height() - 16) as u64 * u64::from(clamped)) / 250) as i32
    };

    if n >= 2 {
        for i in 0..(n - 1) {
            fill_trapezoid_alpha(
                surf,
                x_at(i),
                y_wpm(eng.history[i].wpm),
                x_at(i + 1),
                y_wpm(eng.history[i + 1].wpm),
                plot.bottom - 2,
                pal.amber,
                26,
                plot,
            );
        }
        for i in 0..(n - 1) {
            draw_line_clipped(
                surf,
                x_at(i),
                y_acc(eng.history[i].acc_x10),
                x_at(i + 1),
                y_acc(eng.history[i + 1].acc_x10),
                pal.emerald,
                plot,
            );
        }
        for i in 0..(n - 1) {
            draw_thick_line_clipped(
                surf,
                x_at(i),
                y_wpm(eng.history[i].wpm),
                x_at(i + 1),
                y_wpm(eng.history[i + 1].wpm),
                pal.amber,
                plot,
            );
        }
    }

    let sel_rev = eng.history.len().saturating_sub(1 + eng.selected_history_row);
    for (i, r) in eng.history.iter().enumerate() {
        let px = x_at(i);
        let py = y_wpm(r.wpm);
        if i == sel_rev {
            surf.fill_circle(px, py, 5, pal.cyan, plot);
            surf.fill_circle(px, py, 3, pal.amber, plot);
        } else {
            surf.fill_circle(px, py, 3, pal.amber, plot);
        }
    }

    let tick_clip = Rect::new(plot.left - 4, plot.bottom, plot.right + 4, plot.bottom + 18);
    draw_text_left(surf, font, Weight::Regular, 12, plot.left + 2, plot.bottom + 1, "Run #1", pal.muted, tick_clip);
    let end_lbl = format!("Run #{}", n);
    let ew = fonts::text_width(Weight::Regular, 12, &end_lbl);
    draw_text_left(surf, font, Weight::Regular, 12, plot.right - ew - 2, plot.bottom + 1, &end_lbl, pal.muted, tick_clip);
}

// ── Drills Library & Custom Editor View ────────────────────────────────────

fn draw_drills_view(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    eng: &TypeFlowEngine,
    hover: Option<Hit>,
    pal: &StudioPalette,
) {
    // Left Panel: Drill Library Browser
    let list_panel = layout::drills_list_panel_rect();
    surf.fill_rounded_rect(list_panel, 8, pal.card);
    surf.draw_rounded_outline(list_panel, 8, pal.border);
    draw_text_left(
        surf,
        font,
        Weight::Bold,
        14,
        list_panel.left + 12,
        list_panel.top + 10,
        "DRILL LIBRARY",
        pal.text,
        list_panel,
    );

    let filter_labels = ["All", "Prose", "Rust", "Python", "Custom"];
    for (i, &lbl) in filter_labels.iter().enumerate() {
        let r = layout::drill_filter_rect(i);
        draw_pill_btn(
            surf,
            font,
            r,
            lbl,
            eng.drill_filter == i,
            hover == Some(Hit::DrillFilter(i)),
            pal.amber,
            pal,
        );
    }

    let drills = eng.filtered_drills();
    if !drills.is_empty() {
        let start = eng.drill_scroll + 1;
        let end = (eng.drill_scroll + DRILL_VISIBLE_ROWS).min(drills.len());
        let range_lbl = format!("{}-{} / {}", start, end, drills.len());
        let rw = fonts::text_width(Weight::Regular, 12, &range_lbl);
        draw_text_left(
            surf,
            font,
            Weight::Regular,
            12,
            list_panel.right - 12 - rw,
            list_panel.top + 11,
            &range_lbl,
            pal.muted,
            list_panel,
        );
    }

    for (vis_row, (cat, _, title, sub, chars)) in drills
        .iter()
        .skip(eng.drill_scroll)
        .take(DRILL_VISIBLE_ROWS)
        .enumerate()
    {
        let abs_row = eng.drill_scroll + vis_row;
        let rr = layout::drill_row_rect(vis_row);
        let sel = eng.selected_drill_row == abs_row;
        let hov = hover == Some(Hit::DrillRow(vis_row));
        surf.fill_rounded_rect(rr, 6, if sel { pal.card_hi } else if hov { pal.inset } else { pal.bg });
        surf.draw_rounded_outline(rr, 6, if sel { pal.amber } else { pal.border });

        let bcol = match cat {
            Category::Prose => pal.amber,
            Category::Rust => pal.rose,
            Category::Python => pal.cyan,
            Category::Custom => pal.violet,
        };
        let pill = Rect::from_xywh(rr.left + 8, rr.top + 8, 52, 18);
        surf.fill_rounded_rect(pill, 4, pal.inset);
        surf.draw_rounded_outline(pill, 4, bcol);
        draw_text_centered(surf, font, Weight::Bold, 12, pill, cat.badge(), bcol);

        let title_clip = Rect::new(rr.left + 68, rr.top + 2, rr.right - 56, rr.top + 19);
        draw_text_left(surf, font, Weight::Bold, 12, rr.left + 68, rr.top + 3, title, pal.text, title_clip);
        let sub_clip = Rect::new(rr.left + 68, rr.top + 18, rr.right - 56, rr.bottom - 2);
        draw_text_left(surf, font, Weight::Regular, 12, rr.left + 68, rr.top + 18, sub, pal.muted, sub_clip);

        let cs = format!("{}c", chars);
        let cw = fonts::text_width(Weight::Regular, 12, &cs);
        draw_text_left(surf, font, Weight::Regular, 12, rr.right - cw - 8, rr.top + 10, &cs, pal.muted, rr);
    }

    // Subtle scroll indicator when list has more drills than fit on screen
    if drills.len() > DRILL_VISIBLE_ROWS {
        let track = Rect::from_xywh(list_panel.right - 7, 150, 3, 355);
        surf.fill_rounded_rect(track, 1, pal.inset);
        let thumb_h = ((track.height() as usize * DRILL_VISIBLE_ROWS) / drills.len()).max(24) as i32;
        let max_scroll = drills.len().saturating_sub(DRILL_VISIBLE_ROWS).max(1);
        let thumb_y = track.top
            + (((track.height() - thumb_h) as usize * eng.drill_scroll) / max_scroll) as i32;
        surf.fill_rounded_rect(Rect::from_xywh(track.left, thumb_y, 3, thumb_h), 1, pal.amber);
    }

    // Right Panel: Custom Drill Editor & Launcher
    let ed_panel = layout::drills_editor_panel_rect();
    surf.fill_rounded_rect(ed_panel, 8, pal.card);
    surf.draw_rounded_outline(ed_panel, 8, pal.border);
    draw_text_left(
        surf,
        font,
        Weight::Bold,
        14,
        ed_panel.left + 16,
        ed_panel.top + 10,
        "CUSTOM DRILL STUDIO & PREVIEW",
        pal.text,
        ed_panel,
    );
    draw_text_left(
        surf,
        font,
        Weight::Regular,
        12,
        ed_panel.left + 16,
        ed_panel.top + 32,
        "Click a field to edit or choose a drill on the left to practice.",
        pal.muted,
        ed_panel,
    );

    // Title field
    let title_focused = eng.editor_focus == EditorFocus::Title;
    draw_text_left(
        surf,
        font,
        Weight::Bold,
        12,
        392,
        138,
        if title_focused { "DRILL TITLE  [EDITING]" } else { "DRILL TITLE" },
        if title_focused { pal.amber } else { pal.muted },
        ed_panel,
    );
    let title_box = layout::editor_title_rect();
    surf.fill_rounded_rect(title_box, 6, pal.inset);
    surf.draw_rounded_outline(title_box, 6, if title_focused { pal.amber } else { pal.border });
    if title_focused {
        surf.draw_rounded_outline(
            Rect::new(title_box.left + 1, title_box.top + 1, title_box.right - 1, title_box.bottom - 1),
            5,
            pal.amber,
        );
    }
    let title_disp = if title_focused {
        format!("{}|", eng.editor_title)
    } else {
        eng.editor_title.clone()
    };
    draw_text_left(
        surf,
        font,
        Weight::Regular,
        14,
        title_box.left + 10,
        title_box.top + 7,
        &title_disp,
        pal.text,
        Rect::new(title_box.left + 8, title_box.top + 2, title_box.right - 8, title_box.bottom - 2),
    );

    // Body editor field
    let body_focused = eng.editor_focus == EditorFocus::Body;
    draw_text_left(
        surf,
        font,
        Weight::Bold,
        12,
        392,
        194,
        if body_focused {
            "PRACTICE TEXT (ASCII / CODE)  [EDITING]"
        } else {
            "PRACTICE TEXT (ASCII / CODE)"
        },
        if body_focused { pal.amber } else { pal.muted },
        ed_panel,
    );
    let len_lbl = format!("{}/420 chars", eng.editor_body.len());
    let lw = fonts::text_width(Weight::Regular, 12, &len_lbl);
    draw_text_left(surf, font, Weight::Regular, 12, 786 - lw, 194, &len_lbl, pal.cyan, ed_panel);

    let body_box = layout::editor_body_rect();
    surf.fill_rounded_rect(body_box, 6, pal.inset);
    surf.draw_rounded_outline(body_box, 6, if body_focused { pal.amber } else { pal.border });
    if body_focused {
        surf.draw_rounded_outline(
            Rect::new(body_box.left + 1, body_box.top + 1, body_box.right - 1, body_box.bottom - 1),
            5,
            pal.amber,
        );
    }

    // Multi-line wrapped preview inside body box
    let body_inner = Rect::new(body_box.left + 10, body_box.top + 8, body_box.right - 10, body_box.bottom - 8);
    let body_with_caret = if body_focused {
        format!("{}|", eng.editor_body)
    } else {
        eng.editor_body.clone()
    };
    draw_wrapped_plain_text(surf, font, body_inner, &body_with_caret, pal.text);

    // Quick templates
    for (i, &(name, _)) in QUICK_TEMPLATES.iter().enumerate() {
        draw_pill_btn(
            surf,
            font,
            layout::quick_template_rect(i),
            name,
            false,
            hover == Some(Hit::QuickTemplate(i)),
            pal.cyan,
            pal,
        );
    }

    // Main action buttons
    draw_pill_btn(
        surf,
        font,
        layout::save_custom_btn_rect(),
        "Save Custom",
        true,
        hover == Some(Hit::SaveCustomBtn),
        pal.amber,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        layout::practice_drill_btn_rect(),
        "Practice Now",
        true,
        hover == Some(Hit::PracticeDrillBtn),
        pal.emerald,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        layout::new_custom_btn_rect(),
        "New Blank",
        false,
        hover == Some(Hit::NewCustomBtn),
        pal.violet,
        pal,
    );
}

fn draw_wrapped_plain_text(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    area: Rect,
    text: &str,
    col: Color,
) {
    let chars_per_line = ((area.width() / FONT_W).max(16)) as usize;
    let mut y = area.top;
    let mut seg = String::with_capacity(chars_per_line);
    for raw_line in text.split('\n') {
        if raw_line.is_empty() {
            y += 18;
            continue;
        }
        let chars: Vec<char> = raw_line
            .chars()
            .map(|ch| if ch.is_ascii() { ch } else { '?' })
            .collect();
        let mut start = 0usize;
        while start < chars.len() {
            if y + 16 > area.bottom {
                return;
            }
            let remaining = chars.len() - start;
            let (end, next_start) = if remaining <= chars_per_line {
                (chars.len(), chars.len())
            } else {
                // Search backward for a whitespace break within `chars_per_line` without splitting leading indent.
                let limit = start + chars_per_line;
                let mut break_pos = None;
                for idx in (start + 1..=limit).rev() {
                    if chars[idx] == ' ' || chars[idx] == '\t' {
                        let has_non_ws_before = chars[start..idx].iter().any(|&c| c != ' ' && c != '\t');
                        if has_non_ws_before {
                            break_pos = Some(idx);
                            break;
                        }
                    }
                }
                if let Some(bp) = break_pos {
                    (bp, bp + 1)
                } else {
                    (limit, limit)
                }
            };
            seg.clear();
            for &ch in &chars[start..end] {
                seg.push(ch);
            }
            surf.draw_text_8x16(font, area.left, y, &seg, col, None, area);
            y += 18;
            start = next_start;
        }
    }
}

// ── Bottom Status Bar ──────────────────────────────────────────────────────

fn draw_status_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    eng: &TypeFlowEngine,
    pal: &StudioPalette,
) {
    let sb = layout::status_bar_rect();
    surf.fill_rect(sb, pal.header_bg);
    surf.fill_rect(Rect::new(sb.left, sb.top, sb.right, sb.top + 1), pal.border);

    let left_clip = Rect::new(sb.left + 12, sb.top + 2, sb.left + 440, sb.bottom);
    draw_text_left(surf, font, Weight::Regular, 12, sb.left + 12, sb.top + 4, &eng.status_msg, pal.muted, left_clip);

    let keys_hint = match eng.tab {
        ActiveTab::Practice => "Tab: Restart | Ctrl+N: Next | F1-F3: Views | Esc: Reset",
        ActiveTab::Analytics => "Up/Down: Runs | F1-F3: Views | Esc: Cancel | Alt+F4: Close",
        ActiveTab::Drills => "Up/Down: Browse | Tab: Field | Ctrl+S: Save | Enter: Play",
    };
    let hw = fonts::text_width(Weight::Regular, 12, keys_hint);
    let right_clip = Rect::new(sb.left + 446, sb.top + 2, sb.right - 12, sb.bottom);
    draw_text_left(
        surf,
        font,
        Weight::Regular,
        12,
        (sb.right - 12 - hw).max(sb.left + 446),
        sb.top + 4,
        keys_hint,
        pal.muted,
        right_clip,
    );
}

// ── Reusable Components & Geometry Primitives ──────────────────────────────

fn draw_pill_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    active: bool,
    hovered: bool,
    accent: Color,
    pal: &StudioPalette,
) {
    let (bg, border, fg) = if active {
        (accent, accent, pal.amber_ink)
    } else if hovered {
        (pal.card_hi, accent, pal.text)
    } else {
        (pal.inset, pal.border, pal.muted)
    };
    surf.fill_rounded_rect(rect, 6, bg);
    surf.draw_rounded_outline(rect, 6, border);
    draw_text_centered(
        surf,
        font,
        if active { Weight::Bold } else { Weight::Regular },
        12,
        rect,
        label,
        fg,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_kpi_card(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    title: &str,
    value: &str,
    sub: &str,
    accent: Color,
    progress_permille: Option<u32>,
    pal: &StudioPalette,
) {
    surf.fill_rounded_rect(rect, 8, pal.card);
    surf.draw_rounded_outline(rect, 8, pal.border);
    // Subtle left accent stripe
    surf.fill_rounded_rect(Rect::from_xywh(rect.left + 1, rect.top + 10, 3, rect.height() - 20), 1, accent);

    let inner = Rect::new(rect.left + 12, rect.top + 4, rect.right - 8, rect.bottom - 4);
    draw_text_left(surf, font, Weight::Bold, 12, inner.left, rect.top + 7, title, pal.muted, inner);
    draw_text_left(surf, font, Weight::Bold, 20, inner.left, rect.top + 25, value, accent, inner);

    if let Some(permille) = progress_permille {
        let sw = fonts::text_width(Weight::Regular, 12, sub);
        draw_text_left(
            surf,
            font,
            Weight::Regular,
            12,
            (inner.right - sw).max(inner.left + 72),
            rect.top + 7,
            sub,
            pal.muted,
            inner,
        );
        let track = Rect::from_xywh(inner.left, rect.bottom - 14, inner.width() - 4, 5);
        surf.fill_rounded_rect(track, 2, pal.inset);
        let fw = ((track.width() as u64 * u64::from(permille.min(1000))) / 1000) as i32;
        if fw > 0 {
            surf.fill_rounded_rect(Rect::from_xywh(track.left, track.top, fw.max(4), 5), 2, accent);
        }
    } else {
        draw_text_left(surf, font, Weight::Regular, 12, inner.left, rect.bottom - 20, sub, pal.muted, inner);
    }
}

fn draw_text_centered(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    rect: Rect,
    text: &str,
    color: Color,
) {
    let w = fonts::text_width(weight, px, text);
    let x = rect.left + ((rect.width() - w) / 2).max(2);
    let y = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, weight, px, x, y, text, color, rect);
}

#[allow(clippy::too_many_arguments)]
fn draw_text_left(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    x: i32,
    y: i32,
    text: &str,
    color: Color,
    clip: Rect,
) {
    fonts::draw_text(surf, font, weight, px, x, y, text, color, clip);
}

fn draw_line_clipped(
    surf: &mut SurfaceMut<'_>,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    color: Color,
    clip: Rect,
) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        if clip.contains_point(x0, y0) {
            surf.put_rgb(x0, y0, color);
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

fn draw_thick_line_clipped(
    surf: &mut SurfaceMut<'_>,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    color: Color,
    clip: Rect,
) {
    draw_line_clipped(surf, x0, y0, x1, y1, color, clip);
    draw_line_clipped(surf, x0, y0 + 1, x1, y1 + 1, color, clip);
}

#[allow(clippy::too_many_arguments)]
fn fill_trapezoid_alpha(
    surf: &mut SurfaceMut<'_>,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    bottom_y: i32,
    color: Color,
    alpha: u8,
    clip: Rect,
) {
    let span = (x1 - x0).max(1);
    for x in x0..x1 {
        let top_y = y0 + ((y1 - y0) * (x - x0)) / span;
        let col_rect = Rect::new(x, top_y, x + 1, bottom_y).intersect(clip);
        if !col_rect.is_empty() {
            surf.fill_rect_alpha(col_rect, color, alpha);
        }
    }
}

fn draw_cross(surf: &mut SurfaceMut<'_>, cx: i32, cy: i32, col: Color, clip: Rect) {
    for d in -2..=2 {
        if clip.contains_point(cx + d, cy + d) {
            surf.put_rgb(cx + d, cy + d, col);
        }
        if clip.contains_point(cx + d, cy - d) {
            surf.put_rgb(cx + d, cy - d, col);
        }
    }
}
