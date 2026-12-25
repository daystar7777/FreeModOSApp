//! Crisp zero-float `uitk` + `gui-core` renderer for DayPlan.

#![cfg(target_os = "none")]

use alloc::{format, string::String, vec::Vec};
use gui_core::{appearance::Palette, Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::{
    coast::Icon,
    desktop_theme,
    fonts::{self, Weight},
    widgets,
};

use crate::{
    engine::{
        format_hhmm, month_grid, month_name, truncate_chars, Category, IcsScope, PlannerState,
        PomodoroPhase, PomodoroPreset, Priority, TaskFilter, ViewTab,
    },
    layout::{self, Hit, FOCUS_PICKER_ROWS, ICS_PREVIEW_LINES, TASK_VISIBLE_ROWS},
};

const COL_HIGH: Color = Color::rgb(248, 113, 133);
const COL_MED: Color = Color::rgb(251, 191, 36);
const COL_LOW: Color = Color::rgb(56, 189, 248);
const COL_DONE: Color = Color::rgb(52, 211, 153);
const COL_VIOLET: Color = Color::rgb(167, 139, 250);

const ATAN_OCTANT: [u16; 33] = [
    0, 5, 10, 15, 20, 25, 29, 34, 39, 44, 48, 53, 57, 61, 66, 70, 74, 78, 82, 85, 89, 92, 96, 99,
    102, 106, 109, 112, 114, 117, 120, 122, 125,
];

#[derive(Clone, Copy, Default)]
pub struct PointerUi {
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
}

fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

fn priority_color(p: Priority) -> Color {
    match p {
        Priority::High => COL_HIGH,
        Priority::Medium => COL_MED,
        Priority::Low => COL_LOW,
    }
}

fn category_color(cat: Category) -> Color {
    match cat {
        Category::Work => COL_LOW,
        Category::Dev => COL_VIOLET,
        Category::Study => COL_MED,
        Category::Life => COL_DONE,
    }
}

fn phase_color(phase: PomodoroPhase) -> Color {
    match phase {
        PomodoroPhase::Focus => COL_HIGH,
        PomodoroPhase::ShortBreak => COL_DONE,
        PomodoroPhase::LongBreak => COL_LOW,
    }
}

pub fn paint(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active: bool,
    state: &PlannerState,
    ptr: PointerUi,
) {
    let appearance = desktop_theme();
    let p = appearance.palette();

    widgets::draw_window_frame_with_icon(surf, font, "DayPlan", active, true, Icon::Clock);
    draw_header(surf, font, state, ptr, p);

    match state.tab {
        ViewTab::Planner => draw_planner_tab(surf, font, state, ptr, p),
        ViewTab::Focus => draw_focus_tab(surf, font, state, ptr, p),
        ViewTab::Export => draw_export_tab(surf, font, state, ptr, p),
    }

    draw_status_bar(surf, font, state, p);
}

fn draw_header(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &PlannerState,
    ptr: PointerUi,
    p: &Palette,
) {
    s.fill_rect(layout::HEADER_BAR, c(p.bar));
    s.fill_rect(
        Rect::new(
            layout::HEADER_BAR.left,
            layout::HEADER_BAR.bottom - 1,
            layout::HEADER_BAR.right,
            layout::HEADER_BAR.bottom,
        ),
        c(p.line),
    );

    // Date heading & compact metrics on the left
    let title_clip = Rect::new(14, 34, 380, 56);
    let header_date = state.selected_date.format_header();
    fonts::draw_text(s, font, Weight::Bold, 16, 16, 37, &header_date, c(p.text), title_clip);

    let (day_total, day_done, day_mins) = state.day_counts(state.selected_date);
    let hrs = day_mins / 60;
    let rem_m = day_mins % 60;
    let sub = if hrs > 0 {
        format!(
            "{day_total} tasks · {day_done} done · {hrs}h {rem_m:02}m · {} pom",
            state.pomodoro.completed_today
        )
    } else {
        format!(
            "{day_total} tasks · {day_done} done · {rem_m}m · {} pom",
            state.pomodoro.completed_today
        )
    };
    let sub_clip = Rect::new(14, 54, 380, 74);
    fonts::draw_text(s, font, Weight::Regular, 12, 16, 56, &sub, c(p.muted), sub_clip);

    // View tabs
    for tab in ViewTab::ALL {
        let r = layout::tab_rect(tab);
        let selected = state.tab == tab;
        let hit = Hit::Tab(tab);
        draw_pill_button(s, font, r, tab.label(), selected, ptr, hit, p, false);
    }

    // Quick actions on far right
    draw_pill_button(
        s,
        font,
        layout::BTN_TODAY_TOP,
        "Today",
        false,
        ptr,
        Hit::TopToday,
        p,
        false,
    );
    let exp_hover = ptr.hover == Some(Hit::TopExport);
    let exp_down = exp_hover && ptr.pressed == Some(Hit::TopExport);
    let exp_r = if exp_down {
        Rect::new(
            layout::BTN_EXPORT_TOP.left,
            layout::BTN_EXPORT_TOP.top + 1,
            layout::BTN_EXPORT_TOP.right,
            layout::BTN_EXPORT_TOP.bottom + 1,
        )
    } else {
        layout::BTN_EXPORT_TOP
    };
    draw_colored_pill(s, font, exp_r, "Save .ics", COL_DONE, exp_hover || exp_down);
}

fn draw_planner_tab(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &PlannerState,
    ptr: PointerUi,
    p: &Palette,
) {
    draw_calendar_card(s, font, state, ptr, p);
    draw_mini_pomodoro_card(s, font, state, ptr, p);
    draw_agenda_card(s, font, state, ptr, p);
}

fn draw_calendar_card(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &PlannerState,
    ptr: PointerUi,
    p: &Palette,
) {
    draw_card(s, layout::CAL_CARD, p);

    // Month navigation header
    draw_small_btn(s, font, layout::CAL_PREV_BTN, "<", ptr, Hit::CalPrev, p, false);
    draw_small_btn(s, font, layout::CAL_NEXT_BTN, ">", ptr, Hit::CalNext, p, false);
    draw_small_btn(s, font, layout::CAL_TODAY_BTN, "Today", ptr, Hit::CalToday, p, false);

    let month_label = format!("{} {}", month_name(state.view_month), state.view_year);
    let label_rect = Rect::new(50, 88, 206, 112);
    draw_centered_text(s, font, label_rect, Weight::Bold, 14, &month_label, c(p.text));

    // Weekday headers
    const WDS: [&str; 7] = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];
    for (col, wd) in WDS.iter().enumerate() {
        let r = Rect::from_xywh(21 + (col as i32) * 39, 118, 36, 16);
        let col_ink = if col == 0 || col == 6 {
            c(p.accent)
        } else {
            c(p.muted)
        };
        draw_centered_text(s, font, r, Weight::Bold, 12, wd, col_ink);
    }

    // 42 day cells
    let grid = month_grid(state.view_year, state.view_month);
    for (idx, cell) in grid.iter().enumerate() {
        let r = layout::cal_cell_rect(idx);
        let is_selected = cell.date == state.selected_date;
        let is_today = cell.date == state.today;
        let is_hover = ptr.hover == Some(Hit::CalDay(idx));

        if is_selected {
            s.fill_rounded_rect(r, 5, c(p.selection));
            s.draw_rounded_outline(r, 5, c(p.accent));
        } else if is_hover {
            s.fill_rounded_rect(r, 5, c(p.raised));
            s.draw_rounded_outline(r, 5, c(p.accent));
        } else if is_today {
            s.fill_rounded_rect_alpha(r, 5, c(p.accent), 28);
            s.draw_rounded_outline(r, 5, c(p.accent));
        } else if cell.in_month {
            s.fill_rounded_rect(r, 4, c(p.inset));
        }

        let num_str = format!("{}", cell.date.day);
        let num_ink = if is_selected {
            c(p.on_selection)
        } else if is_today {
            c(p.accent)
        } else if cell.in_month {
            c(p.text)
        } else {
            c(p.muted)
        };
        let num_rect = Rect::from_xywh(r.left, r.top + 2, r.width(), 16);
        let weight = if is_selected || is_today {
            Weight::Bold
        } else {
            Weight::Regular
        };
        draw_centered_text(s, font, num_rect, weight, 12, &num_str, num_ink);

        // Task indicator dots along bottom of cell
        let (dots, count) = state.day_dots(cell.date);
        if count > 0 {
            let total_w = (count as i32) * 6 - 2;
            let mut dx = r.left + (r.width() - total_w) / 2 + 2;
            let cy = r.bottom - 5;
            for &tag in &dots[..count] {
                let col = match tag {
                    0 => COL_HIGH,
                    1 => COL_MED,
                    2 => COL_LOW,
                    _ => COL_DONE,
                };
                s.fill_circle(dx, cy, 2, col, r);
                dx += 6;
            }
        }
    }
}

fn draw_mini_pomodoro_card(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &PlannerState,
    ptr: PointerUi,
    p: &Palette,
) {
    draw_card(s, layout::MINI_POMO_CARD, p);

    let title_clip = Rect::new(22, 356, 212, 376);
    fonts::draw_text(s, font, Weight::Bold, 14, 22, 358, "Pomodoro Focus", c(p.text), title_clip);

    // Phase pill badge
    let badge_rect = Rect::from_xywh(224, 358, 66, 20);
    let ph_col = phase_color(state.pomodoro.phase);
    s.fill_rounded_rect_alpha(badge_rect, 4, ph_col, 42);
    s.draw_rounded_outline(badge_rect, 4, ph_col);
    draw_centered_text(s, font, badge_rect, Weight::Bold, 12, state.pomodoro.phase.short_label(), ph_col);

    // Active linked task
    let linked_raw = format!("Focus: {}", state.active_focus_title());
    let linked = ellipsize_to_width(&linked_raw, Weight::Regular, 12, 268);
    let linked_clip = Rect::new(22, 381, 290, 398);
    fonts::draw_text(s, font, Weight::Regular, 12, 22, 381, &linked, c(p.muted), linked_clip);

    // Digital readout box
    let clock_box = Rect::from_xywh(22, 402, 152, 44);
    s.fill_rounded_rect(clock_box, 5, c(p.inset));
    s.draw_rounded_outline(
        clock_box,
        5,
        if state.pomodoro.running { ph_col } else { c(p.line) },
    );
    let mmss = state.pomodoro.format_mmss();
    draw_digital_clock(
        s,
        clock_box,
        &mmss,
        4,
        if state.pomodoro.running { ph_col } else { c(p.text) },
    );

    // Cycle dots + daily count on right of clock box
    let dot_y = 414;
    for i in 0..4u8 {
        let cx = 192 + i32::from(i) * 18;
        let filled = i < state.pomodoro.cycle_count;
        if filled {
            s.fill_circle(cx, dot_y, 5, ph_col, layout::MINI_POMO_CARD);
        } else {
            s.fill_circle(cx, dot_y, 5, c(p.inset), layout::MINI_POMO_CARD);
            s.draw_rounded_outline(Rect::from_xywh(cx - 5, dot_y - 5, 11, 11), 5, c(p.line));
        }
    }
    let stats_line = format!("{} done · {}m", state.pomodoro.completed_today, state.pomodoro.focus_minutes_today);
    let stats_clip = Rect::new(182, 426, 294, 446);
    fonts::draw_text(s, font, Weight::Regular, 12, 184, 428, &stats_line, c(p.muted), stats_clip);

    // Progress bar
    let bar = Rect::from_xywh(22, 454, 268, 8);
    s.fill_rounded_rect(bar, 4, c(p.inset));
    let permille = state.pomodoro.progress_permille();
    let fill_w = ((bar.width() as u32 * permille) / 1000) as i32;
    if fill_w > 0 {
        s.fill_rounded_rect(Rect::from_xywh(bar.left, bar.top, fill_w.max(6), bar.height()), 4, ph_col);
    }

    // Buttons
    let run_label = if state.pomodoro.running { "Pause" } else { "Start" };
    draw_pill_button(s, font, layout::MINI_POMO_START, run_label, true, ptr, Hit::PomoToggle, p, true);
    draw_small_btn(s, font, layout::MINI_POMO_RESET, "Reset", ptr, Hit::PomoReset, p, false);
    draw_small_btn(s, font, layout::MINI_POMO_SKIP, "Skip", ptr, Hit::PomoSkip, p, false);
    draw_small_btn(s, font, layout::MINI_POMO_FULL, "Full", ptr, Hit::PomoOpenFull, p, false);

    let hint = format!(
        "P: Start/Pause · {}/{}/{}m",
        state.pomodoro.focus_min, state.pomodoro.short_min, state.pomodoro.long_min
    );
    fonts::draw_text(
        s,
        font,
        Weight::Regular,
        12,
        22,
        506,
        &hint,
        c(p.muted),
        Rect::new(22, 505, 294, 523),
    );
}

fn draw_agenda_card(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &PlannerState,
    ptr: PointerUi,
    p: &Palette,
) {
    draw_card(s, layout::AGENDA_CARD, p);

    // Day heading + completion badge
    let day_title = state.selected_date.format_day_title();
    let title_w = fonts::text_width(Weight::Bold, 16, &day_title);
    fonts::draw_text(
        s,
        font,
        Weight::Bold,
        16,
        322,
        89,
        &day_title,
        c(p.text),
        Rect::new(320, 86, 540, 114),
    );
    let (total, done, _) = state.day_counts(state.selected_date);
    let pct = if total > 0 { (done * 100) / total } else { 0 };
    let prog_label = format!("{done}/{total} ({pct}%)");
    let badge_w = (fonts::text_width(Weight::Bold, 12, &prog_label) + 14).max(74);
    let badge_x = (322 + title_w + 10).min(598 - badge_w);
    let badge_r = Rect::from_xywh(badge_x, 91, badge_w, 20);
    if badge_r.right < 602 {
        s.fill_rounded_rect_alpha(badge_r, 4, COL_DONE, 32);
        draw_centered_text(s, font, badge_r, Weight::Bold, 12, &prog_label, COL_DONE);
    }

    // Filter pills
    for f in TaskFilter::ALL {
        let r = layout::filter_rect(f);
        let active = state.filter == f;
        draw_small_btn(s, font, r, f.label(), ptr, Hit::Filter(f), p, active);
    }

    // Completion progress strip
    let pstrip = Rect::from_xywh(320, 118, 478, 5);
    s.fill_rounded_rect(pstrip, 2, c(p.inset));
    if total > 0 && done > 0 {
        let fw = ((pstrip.width() as usize * done) / total) as i32;
        s.fill_rounded_rect(Rect::from_xywh(pstrip.left, pstrip.top, fw.max(6), 5), 2, COL_DONE);
    }

    // Quick-add input row
    let ir = layout::QUICK_INPUT_RECT;
    s.fill_rounded_rect(ir, 5, c(p.inset));
    if state.draft_focused {
        s.fill_rounded_rect_alpha(ir, 5, c(p.accent), 20);
    }
    let input_border = if state.draft_focused {
        c(p.accent)
    } else if ptr.hover == Some(Hit::QuickInput) {
        c(p.text)
    } else {
        c(p.line)
    };
    s.draw_rounded_outline(ir, 5, input_border);
    if state.draft_focused {
        let inner = Rect::new(ir.left + 1, ir.top + 1, ir.right - 1, ir.bottom - 1);
        s.draw_rounded_outline(inner, 4, c(p.accent));
    }
    let text_clip = Rect::new(ir.left + 8, ir.top + 2, ir.right - 8, ir.bottom - 2);
    let ty = ir.top + (ir.height() - FONT_H) / 2;
    if state.draft_title.is_empty() && !state.draft_focused {
        fonts::draw_text(
            s,
            font,
            Weight::Regular,
            14,
            text_clip.left,
            ty,
            "Add task (e.g. 14:30 Design sync)...",
            c(p.muted),
            text_clip,
        );
    } else if state.draft_title.is_empty() && state.draft_focused {
        s.fill_rect(Rect::from_xywh(text_clip.left, ir.top + 6, 2, ir.height() - 12), c(p.accent));
        fonts::draw_text(
            s,
            font,
            Weight::Regular,
            14,
            text_clip.left + 6,
            ty,
            "Type task title, Enter to add...",
            c(p.muted),
            text_clip,
        );
    } else {
        // Show trailing characters safely on UTF-8 char boundaries if longer than box
        let char_count = state.draft_title.chars().count();
        let vis_text = if char_count > 32 {
            let start_byte = state
                .draft_title
                .char_indices()
                .nth(char_count - 32)
                .map(|(i, _)| i)
                .unwrap_or(0);
            &state.draft_title[start_byte..]
        } else {
            state.draft_title.as_str()
        };
        let pen = fonts::draw_text(s, font, Weight::Regular, 14, text_clip.left, ty, vis_text, c(p.text), text_clip);
        if state.draft_focused {
            let cx = pen.min(text_clip.right - 2);
            s.fill_rect(Rect::from_xywh(cx + 1, ir.top + 6, 2, ir.height() - 12), c(p.accent));
        }
    }

    // Time slot, Priority, and + Add buttons
    let time_str = match state.draft_time {
        Some(m) => format_hhmm(m),
        None => String::from("Todo"),
    };
    draw_small_btn(s, font, layout::QUICK_TIME_BTN, &time_str, ptr, Hit::QuickTime, p, false);

    let prio_col = priority_color(state.draft_priority);
    draw_colored_pill(
        s,
        font,
        layout::QUICK_PRIO_BTN,
        state.draft_priority.label(),
        prio_col,
        ptr.hover == Some(Hit::QuickPrio),
    );
    draw_pill_button(s, font, layout::QUICK_ADD_BTN, "+ Add", true, ptr, Hit::QuickAdd, p, true);

    // Category tag selector row
    fonts::draw_text(
        s,
        font,
        Weight::Regular,
        12,
        320,
        166,
        "Tag:",
        c(p.muted),
        Rect::new(318, 164, 354, 184),
    );
    for cat in Category::ALL {
        let r = layout::draft_cat_rect(cat);
        let selected = state.draft_category == cat;
        let col = category_color(cat);
        if selected {
            s.fill_rounded_rect_alpha(r, 4, col, 48);
            s.draw_rounded_outline(r, 4, col);
            draw_centered_text(s, font, r, Weight::Bold, 12, cat.label(), col);
        } else {
            s.fill_rounded_rect(r, 4, c(p.inset));
            if ptr.hover == Some(Hit::DraftCategory(cat)) {
                s.draw_rounded_outline(r, 4, col);
            }
            draw_centered_text(s, font, r, Weight::Regular, 12, cat.label(), c(p.muted));
        }
    }
    fonts::draw_text(
        s,
        font,
        Weight::Regular,
        12,
        616,
        166,
        "N: New · Space: Done · F: Focus",
        c(p.muted),
        Rect::new(612, 164, 800, 184),
    );

    // Task list rows
    let vis = state.visible_task_indices();
    if vis.is_empty() {
        let empty_box = Rect::from_xywh(320, 210, 478, 96);
        s.fill_rounded_rect(empty_box, 6, c(p.inset));
        s.draw_rounded_outline(empty_box, 6, c(p.line));
        draw_centered_text(
            s,
            font,
            Rect::from_xywh(320, 230, 478, 22),
            Weight::Bold,
            14,
            "No tasks matching this view",
            c(p.text),
        );
        draw_centered_text(
            s,
            font,
            Rect::from_xywh(320, 256, 478, 20),
            Weight::Regular,
            12,
            "Click the input above or press N to schedule a task for this date",
            c(p.muted),
        );
    } else {
        for (row_idx, &task_idx) in vis
            .iter()
            .skip(state.task_scroll)
            .take(TASK_VISIBLE_ROWS)
            .enumerate()
        {
            let task = &state.tasks[task_idx];
            let r = layout::task_row_rect(row_idx);
            let selected = state.selected_task_id == Some(task.id);
            let is_focus_target = state.pomodoro.active_task_id == Some(task.id);
            let row_hover = matches!(
                ptr.hover,
                Some(Hit::TaskSelect(id))
                    | Some(Hit::TaskCheck(id))
                    | Some(Hit::TaskPrio(id))
                    | Some(Hit::TaskFocus(id))
                    | Some(Hit::TaskDelete(id))
                    if id == task.id
            );

            let bg = if selected {
                c(p.raised)
            } else {
                c(p.inset)
            };
            s.fill_rounded_rect(r, 5, bg);
            if selected {
                s.draw_rounded_outline(r, 5, c(p.accent));
                if !state.draft_focused {
                    s.fill_rounded_rect_alpha(r, 5, c(p.accent), 14);
                }
            } else if row_hover {
                s.draw_rounded_outline(r, 5, c(p.line));
            }

            // Left priority color bar
            let pcol = if task.done { COL_DONE } else { priority_color(task.priority) };
            s.fill_rounded_rect(Rect::from_xywh(r.left + 2, r.top + 4, 3, r.height() - 8), 1, pcol);

            // Checkbox
            let chk_hit = layout::task_check_rect(row_idx);
            let chk_box = Rect::from_xywh(chk_hit.left + 2, chk_hit.top + 2, 18, 18);
            if task.done {
                s.fill_rounded_rect(chk_box, 4, COL_DONE);
                draw_checkmark(s, chk_box, Color::rgb(12, 24, 20));
            } else {
                s.fill_rounded_rect(chk_box, 4, c(p.surface));
                let chk_border = if ptr.hover == Some(Hit::TaskCheck(task.id)) {
                    c(p.accent)
                } else {
                    c(p.line)
                };
                s.draw_rounded_outline(chk_box, 4, chk_border);
            }

            // Time pill
            let time_r = Rect::from_xywh(r.left + 38, r.top + 10, 52, 20);
            s.fill_rounded_rect(time_r, 4, c(p.surface));
            let t_label = task.format_time_slot();
            let t_ink = if task.start_min.is_some() {
                c(p.accent)
            } else {
                c(p.muted)
            };
            draw_centered_text(s, font, time_r, Weight::Bold, 12, &t_label, t_ink);

            // Title & metadata subline
            let title_clip = Rect::new(r.left + 98, r.top + 2, r.left + 364, r.top + 22);
            let title_ink = if task.done { c(p.muted) } else { c(p.text) };
            let title_weight = if task.done { Weight::Regular } else { Weight::Bold };
            let disp_title = ellipsize_to_width(&task.title, title_weight, 14, title_clip.width());
            let title_end = fonts::draw_text(
                s,
                font,
                title_weight,
                14,
                title_clip.left,
                r.top + 4,
                &disp_title,
                title_ink,
                title_clip,
            );
            if task.done {
                let strike_w = (title_end - title_clip.left).clamp(0, title_clip.width());
                s.fill_rect(Rect::from_xywh(title_clip.left, r.top + 12, strike_w, 1), c(p.muted));
            }

            let meta = format!(
                "{} · {}m · {}/{} pom{}",
                task.category.label(),
                task.duration_min,
                task.pomodoros_done,
                task.pomodoros_est,
                if is_focus_target { " · ACTIVE" } else { "" }
            );
            let meta_clip = Rect::new(r.left + 98, r.top + 22, r.left + 364, r.bottom - 1);
            let meta_ink = if is_focus_target { COL_HIGH } else { c(p.muted) };
            fonts::draw_text(s, font, Weight::Regular, 12, meta_clip.left, r.top + 22, &meta, meta_ink, meta_clip);

            // Priority badge button
            let pr = layout::task_prio_rect(row_idx);
            draw_colored_pill(
                s,
                font,
                pr,
                task.priority.label(),
                priority_color(task.priority),
                ptr.hover == Some(Hit::TaskPrio(task.id)),
            );

            // Focus link button
            let fr = layout::task_focus_rect(row_idx);
            let f_hover = ptr.hover == Some(Hit::TaskFocus(task.id));
            s.fill_rounded_rect_alpha(
                fr,
                4,
                if is_focus_target { COL_HIGH } else { c(p.accent) },
                if is_focus_target || f_hover { 55 } else { 22 },
            );
            if is_focus_target || f_hover {
                s.draw_rounded_outline(fr, 4, if is_focus_target { COL_HIGH } else { c(p.accent) });
            }
            draw_play_icon(
                s,
                (fr.left + fr.right) / 2,
                (fr.top + fr.bottom) / 2,
                if is_focus_target { COL_HIGH } else { c(p.accent) },
            );

            // Delete button
            let dr = layout::task_delete_rect(row_idx);
            let d_hover = ptr.hover == Some(Hit::TaskDelete(task.id));
            if d_hover {
                s.fill_rounded_rect_alpha(dr, 4, COL_HIGH, 48);
                s.draw_rounded_outline(dr, 4, COL_HIGH);
            } else {
                s.fill_rounded_rect(dr, 4, c(p.surface));
            }
            draw_x_icon(
                s,
                (dr.left + dr.right) / 2,
                (dr.top + dr.bottom) / 2,
                if d_hover { COL_HIGH } else { c(p.muted) },
            );
        }

        // Scrollbar if needed
        if vis.len() > TASK_VISIBLE_ROWS {
            let track = Rect::from_xywh(801, 192, 4, 266);
            s.fill_rounded_rect(track, 2, c(p.inset));
            let thumb_h = ((track.height() as usize * TASK_VISIBLE_ROWS) / vis.len()).max(24) as i32;
            let max_scroll = vis.len().saturating_sub(TASK_VISIBLE_ROWS).max(1);
            let thumb_y = track.top + (((track.height() - thumb_h) as usize * state.task_scroll) / max_scroll) as i32;
            s.fill_rounded_rect(Rect::from_xywh(track.left, thumb_y, track.width(), thumb_h), 2, c(p.accent));
        }
    }

    // Selected Task Detail Footer
    s.fill_rounded_rect(layout::DETAIL_CARD, 5, c(p.inset));
    s.draw_rounded_outline(layout::DETAIL_CARD, 5, c(p.line));
    if let Some(sel) = state.selected_task() {
        let summary_raw = format!(
            "Selected: {} ({}, {}m, {})",
            sel.title,
            sel.format_time_slot(),
            sel.duration_min,
            sel.category.label()
        );
        let summary = ellipsize_to_width(&summary_raw, Weight::Bold, 12, 462);
        fonts::draw_text(
            s,
            font,
            Weight::Bold,
            12,
            328,
            474,
            &summary,
            c(p.text),
            Rect::new(326, 472, 792, 491),
        );
        draw_small_btn(s, font, layout::DETAIL_DEC_DUR, "-15m", ptr, Hit::DetailDecDur, p, false);
        draw_small_btn(s, font, layout::DETAIL_INC_DUR, "+15m", ptr, Hit::DetailIncDur, p, false);
        draw_small_btn(s, font, layout::DETAIL_TAG_BTN, sel.category.label(), ptr, Hit::DetailTag, p, false);
        draw_small_btn(s, font, layout::DETAIL_TIME_BTN, &sel.format_time_slot(), ptr, Hit::DetailTime, p, false);
        draw_small_btn(s, font, layout::DETAIL_NEXT_DAY, "Move +1d", ptr, Hit::DetailNextDay, p, false);
        draw_pill_button(s, font, layout::DETAIL_FOCUS_BTN, "Focus This", true, ptr, Hit::DetailFocus, p, true);
        let tgl = if sel.done { "Undo" } else { "Done" };
        draw_small_btn(s, font, layout::DETAIL_TOGGLE_BTN, tgl, ptr, Hit::DetailToggle, p, sel.done);
    } else {
        draw_centered_text(
            s,
            font,
            layout::DETAIL_CARD,
            Weight::Regular,
            12,
            "Select a task row to adjust duration, time slot, tag, or reschedule",
            c(p.muted),
        );
    }
}

fn draw_focus_tab(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &PlannerState,
    ptr: PointerUi,
    p: &Palette,
) {
    draw_card(s, layout::FOCUS_LEFT_CARD, p);

    // Phase selector buttons
    let f_label = format!("Focus ({}m)", state.pomodoro.focus_min);
    let s_label = format!("Short ({}m)", state.pomodoro.short_min);
    let l_label = format!("Long ({}m)", state.pomodoro.long_min);
    draw_pill_button(
        s,
        font,
        layout::FOCUS_PHASE_FOCUS,
        &f_label,
        state.pomodoro.phase == PomodoroPhase::Focus,
        ptr,
        Hit::FocusPhase(0),
        p,
        false,
    );
    draw_pill_button(
        s,
        font,
        layout::FOCUS_PHASE_SHORT,
        &s_label,
        state.pomodoro.phase == PomodoroPhase::ShortBreak,
        ptr,
        Hit::FocusPhase(1),
        p,
        false,
    );
    draw_pill_button(
        s,
        font,
        layout::FOCUS_PHASE_LONG,
        &l_label,
        state.pomodoro.phase == PomodoroPhase::LongBreak,
        ptr,
        Hit::FocusPhase(2),
        p,
        false,
    );

    // Circular progress ring
    let ph_col = phase_color(state.pomodoro.phase);
    let permille = state.pomodoro.progress_permille();
    draw_progress_ring(
        s,
        layout::FOCUS_RING_CX,
        layout::FOCUS_RING_CY,
        layout::FOCUS_RING_R_OUTER,
        layout::FOCUS_RING_R_INNER,
        permille,
        c(p.inset),
        ph_col,
        if state.pomodoro.running { ph_col } else { c(p.line) },
    );

    // Center content inside ring
    let phase_rect = Rect::from_xywh(layout::FOCUS_RING_CX - 76, layout::FOCUS_RING_CY - 62, 152, 20);
    draw_centered_text(s, font, phase_rect, Weight::Bold, 12, state.pomodoro.phase.label(), ph_col);

    let clock_rect = Rect::from_xywh(layout::FOCUS_RING_CX - 78, layout::FOCUS_RING_CY - 28, 156, 54);
    let mmss = state.pomodoro.format_mmss();
    draw_digital_clock(s, clock_rect, &mmss, 5, c(p.text));

    let run_state = if state.pomodoro.running {
        "RUNNING"
    } else if state.pomodoro.progress_permille() > 0 {
        "PAUSED"
    } else {
        "READY"
    };
    let st_col = if state.pomodoro.running {
        COL_DONE
    } else if state.pomodoro.progress_permille() > 0 {
        COL_MED
    } else {
        c(p.muted)
    };
    let st_rect = Rect::from_xywh(layout::FOCUS_RING_CX - 60, layout::FOCUS_RING_CY + 32, 120, 18);
    draw_centered_text(s, font, st_rect, Weight::Bold, 12, run_state, st_col);

    // 4 cycle dots inside bottom of ring
    let dot_y = layout::FOCUS_RING_CY + 58;
    for i in 0..4u8 {
        let cx = layout::FOCUS_RING_CX - 27 + i32::from(i) * 18;
        if i < state.pomodoro.cycle_count {
            s.fill_circle(cx, dot_y, 5, ph_col, layout::FOCUS_LEFT_CARD);
        } else {
            s.fill_circle(cx, dot_y, 5, c(p.inset), layout::FOCUS_LEFT_CARD);
            s.draw_rounded_outline(Rect::from_xywh(cx - 5, dot_y - 5, 11, 11), 5, c(p.line));
        }
    }

    // Primary timer controls
    let start_label = if state.pomodoro.running {
        "Pause Timer"
    } else {
        "Start Focus"
    };
    draw_pill_button(s, font, layout::FOCUS_START_BTN, start_label, true, ptr, Hit::PomoToggle, p, true);
    draw_small_btn(s, font, layout::FOCUS_RESET_BTN, "Reset", ptr, Hit::PomoReset, p, false);
    draw_small_btn(s, font, layout::FOCUS_SKIP_BTN, "Skip", ptr, Hit::PomoSkip, p, false);
    draw_small_btn(s, font, layout::FOCUS_MINUS5_BTN, "-5m", ptr, Hit::FocusMinus5, p, false);
    draw_small_btn(s, font, layout::FOCUS_PLUS5_BTN, "+5m", ptr, Hit::FocusPlus5, p, false);

    // Preset row
    for preset in PomodoroPreset::ALL {
        let r = layout::focus_preset_rect(preset);
        let active = state.pomodoro.preset == preset;
        draw_small_btn(s, font, r, preset.label(), ptr, Hit::FocusPreset(preset), p, active);
    }

    let tip = "Space/Enter: Start · R: Reset · Up/Down: Task · Left/Right: Phase";
    draw_centered_text(
        s,
        font,
        Rect::from_xywh(20, 476, 432, 24),
        Weight::Regular,
        12,
        tip,
        c(p.muted),
    );

    // Right Column Card 1: Active Linked Task
    draw_card(s, layout::FOCUS_ACTIVE_CARD, p);
    fonts::draw_text(
        s,
        font,
        Weight::Bold,
        12,
        484,
        92,
        "ACTIVE FOCUS TASK",
        c(p.accent),
        Rect::new(484, 88, 700, 108),
    );
    if let Some(task) = state.active_focus_task() {
        let pcol = priority_color(task.priority);
        draw_colored_pill(s, font, Rect::from_xywh(746, 90, 48, 20), task.priority.label(), pcol, false);

        let active_title = ellipsize_to_width(&task.title, Weight::Bold, 16, 310);
        fonts::draw_text(
            s,
            font,
            Weight::Bold,
            16,
            484,
            116,
            &active_title,
            c(p.text),
            Rect::new(484, 112, 796, 138),
        );
        let meta = format!(
            "{} · {} ({}m) · {} · {}/{} pomodoros",
            task.date.format_iso(),
            task.format_time_slot(),
            task.duration_min,
            task.category.label(),
            task.pomodoros_done,
            task.pomodoros_est
        );
        fonts::draw_text(
            s,
            font,
            Weight::Regular,
            12,
            484,
            144,
            &meta,
            c(p.muted),
            Rect::new(484, 140, 796, 162),
        );
        let done_lbl = if task.done { "Reopen Task" } else { "Mark Task Done" };
        draw_pill_button(
            s,
            font,
            layout::FOCUS_MARK_DONE_BTN,
            done_lbl,
            !task.done,
            ptr,
            Hit::FocusMarkDone,
            p,
            false,
        );
        draw_small_btn(s, font, layout::FOCUS_LOG_POM_BTN, "Log +1 Pom", ptr, Hit::FocusLogPom, p, false);
    } else {
        fonts::draw_text(
            s,
            font,
            Weight::Regular,
            14,
            484,
            122,
            "Pick a task below to link your session",
            c(p.muted),
            Rect::new(484, 118, 796, 150),
        );
    }

    // Right Column Card 2: Task Picker
    draw_card(s, layout::FOCUS_PICKER_CARD, p);
    fonts::draw_text(
        s,
        font,
        Weight::Bold,
        14,
        484,
        234,
        "Switch Focus Target",
        c(p.text),
        Rect::new(484, 232, 796, 252),
    );
    let picker = state.focus_picker_indices();
    if picker.is_empty() {
        draw_centered_text(
            s,
            font,
            Rect::from_xywh(482, 286, 314, 40),
            Weight::Regular,
            12,
            "All tasks completed! Great job.",
            COL_DONE,
        );
    } else {
        for (i, &task_idx) in picker.iter().take(FOCUS_PICKER_ROWS).enumerate() {
            let task = &state.tasks[task_idx];
            let r = layout::focus_picker_row(i);
            let linked = state.pomodoro.active_task_id == Some(task.id);
            let hover = ptr.hover == Some(Hit::FocusPickTask(task.id));
            s.fill_rounded_rect(r, 5, if linked { c(p.raised) } else { c(p.inset) });
            if linked {
                s.draw_rounded_outline(r, 5, COL_HIGH);
            } else if hover {
                s.draw_rounded_outline(r, 5, c(p.accent));
            }
            s.fill_rounded_rect(
                Rect::from_xywh(r.left + 3, r.top + 5, 3, r.height() - 10),
                1,
                priority_color(task.priority),
            );
            let pick_w = if linked { Weight::Bold } else { Weight::Regular };
            let pick_title = ellipsize_to_width(&task.title, pick_w, 12, (r.right - 56) - (r.left + 12));
            fonts::draw_text(
                s,
                font,
                pick_w,
                12,
                r.left + 12,
                r.top + 7,
                &pick_title,
                c(p.text),
                Rect::new(r.left + 12, r.top + 2, r.right - 56, r.bottom - 2),
            );
            let pcnt = format!("{}/{}", task.pomodoros_done, task.pomodoros_est);
            draw_centered_text(
                s,
                font,
                Rect::from_xywh(r.right - 48, r.top + 4, 42, 22),
                Weight::Bold,
                12,
                &pcnt,
                if linked { COL_HIGH } else { c(p.muted) },
            );
        }
    }

    // Right Column Card 3: Stats & Session Log
    draw_card(s, layout::FOCUS_STATS_CARD, p);
    let stat_tiles = [
        (
            "Sessions",
            format!("{}", state.pomodoro.completed_today),
            COL_HIGH,
        ),
        (
            "Focus Min",
            format!("{}m", state.pomodoro.focus_minutes_today),
            COL_DONE,
        ),
        (
            "Cycle",
            format!("{}/4", state.pomodoro.cycle_count),
            COL_LOW,
        ),
    ];
    for (idx, (lbl, val, col)) in stat_tiles.iter().enumerate() {
        let tr = Rect::from_xywh(482 + (idx as i32) * 106, 418, 100, 44);
        s.fill_rounded_rect(tr, 5, c(p.inset));
        draw_centered_text(s, font, Rect::from_xywh(tr.left, tr.top + 4, tr.width(), 20), Weight::Bold, 16, val, *col);
        draw_centered_text(s, font, Rect::from_xywh(tr.left, tr.top + 24, tr.width(), 16), Weight::Regular, 12, lbl, c(p.muted));
    }

    // Recent session log (up to 2 lines)
    for (i, entry) in state.pomodoro.log.iter().take(2).enumerate() {
        let y = 472 + (i as i32) * 20;
        let raw_line = format!("• {}m — {}", entry.minutes, entry.task_title);
        let line = ellipsize_to_width(&raw_line, Weight::Regular, 12, 310);
        fonts::draw_text(
            s,
            font,
            Weight::Regular,
            12,
            484,
            y,
            &line,
            c(p.muted),
            Rect::new(482, y - 2, 798, y + 18),
        );
    }
}

fn draw_export_tab(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &PlannerState,
    ptr: PointerUi,
    p: &Palette,
) {
    let (ics_text, stats) = state.build_ics();

    // Left Control Card
    draw_card(s, layout::EXPORT_LEFT_CARD, p);
    fonts::draw_text(
        s,
        font,
        Weight::Bold,
        14,
        24,
        88,
        "Export Scope",
        c(p.text),
        Rect::new(24, 86, 270, 106),
    );
    for scope in IcsScope::ALL {
        let r = layout::export_scope_rect(scope);
        let active = state.ics_options.scope == scope;
        draw_pill_button(s, font, r, scope.label(), active, ptr, Hit::ExportScope(scope), p, false);
    }

    fonts::draw_text(
        s,
        font,
        Weight::Bold,
        14,
        24,
        204,
        "RFC 5545 Components",
        c(p.text),
        Rect::new(24, 202, 270, 222),
    );
    draw_checkbox_row(
        s,
        font,
        layout::EXPORT_OPT_VEVENT,
        "Timed Events (VEVENT)",
        state.ics_options.include_vevent,
        ptr.hover == Some(Hit::ExportToggleVevent),
        p,
    );
    draw_checkbox_row(
        s,
        font,
        layout::EXPORT_OPT_VTODO,
        "Tasks & Checklists (VTODO)",
        state.ics_options.include_vtodo,
        ptr.hover == Some(Hit::ExportToggleVtodo),
        p,
    );
    draw_checkbox_row(
        s,
        font,
        layout::EXPORT_OPT_DONE,
        "Include Completed Items",
        state.ics_options.include_completed,
        ptr.hover == Some(Hit::ExportToggleDone),
        p,
    );

    // Summary stats inset
    let sum_box = Rect::from_xywh(24, 310, 248, 38);
    s.fill_rounded_rect(sum_box, 5, c(p.inset));
    s.draw_rounded_outline(sum_box, 5, c(p.line));
    let sum_txt = format!(
        "{} VEVENT · {} VTODO · {} B",
        stats.vevent_count, stats.vtodo_count, stats.byte_len
    );
    draw_centered_text(s, font, sum_box, Weight::Bold, 12, &sum_txt, c(p.accent));

    // Action buttons
    draw_pill_button(
        s,
        font,
        layout::EXPORT_WRITE_BTN,
        "Export schedule.ics",
        true,
        ptr,
        Hit::ExportWriteFile,
        p,
        true,
    );
    draw_small_btn(
        s,
        font,
        layout::EXPORT_COPY_BTN,
        "Copy .ics to Clipboard",
        ptr,
        Hit::ExportCopyClip,
        p,
        false,
    );
    draw_small_btn(s, font, layout::EXPORT_SAVE_BTN, "Save State", ptr, Hit::ExportSaveNow, p, false);
    draw_small_btn(s, font, layout::EXPORT_RESET_BTN, "Reset Demo", ptr, Hit::ExportResetSample, p, false);

    // Saved files list
    fonts::draw_text(
        s,
        font,
        Weight::Bold,
        12,
        24,
        460,
        "/home/.appdata/dayplan/",
        c(p.muted),
        Rect::new(24, 458, 272, 476),
    );
    if state.saved_files.is_empty() {
        fonts::draw_text(
            s,
            font,
            Weight::Regular,
            12,
            24,
            480,
            "(No files written yet — click Export)",
            c(p.muted),
            Rect::new(24, 478, 272, 500),
        );
    } else {
        for (i, f) in state.saved_files.iter().take(2).enumerate() {
            let y = 478 + (i as i32) * 18;
            let row = format!("{} ({} B)", truncate_chars(&f.name, 20), f.size);
            fonts::draw_text(
                s,
                font,
                Weight::Regular,
                12,
                24,
                y,
                &row,
                COL_DONE,
                Rect::new(24, y - 2, 274, y + 16),
            );
        }
    }

    // Right Preview Card
    draw_card(s, layout::EXPORT_PREVIEW_CARD, p);
    fonts::draw_text(
        s,
        font,
        Weight::Bold,
        14,
        304,
        92,
        "RFC 5545 iCalendar Preview (schedule.ics)",
        c(p.text),
        Rect::new(304, 88, 706, 114),
    );
    draw_small_btn(s, font, layout::EXPORT_SCROLL_UP, "Up", ptr, Hit::ExportScrollUp, p, false);
    draw_small_btn(s, font, layout::EXPORT_SCROLL_DOWN, "Dn", ptr, Hit::ExportScrollDown, p, false);

    let code_r = layout::EXPORT_CODE_VIEW;
    s.fill_rounded_rect(code_r, 5, c(p.inset));
    s.draw_rounded_outline(code_r, 5, c(p.line));

    let lines: Vec<&str> = ics_text.split("\r\n").filter(|l| !l.is_empty()).collect();
    let total_lines = lines.len();
    let max_scroll = total_lines.saturating_sub(ICS_PREVIEW_LINES);
    let scroll = state.ics_scroll.min(max_scroll);

    let line_clip_base = Rect::new(code_r.left + 8, code_r.top + 6, code_r.right - 8, code_r.bottom - 6);
    for (idx, line) in lines.iter().skip(scroll).take(ICS_PREVIEW_LINES).enumerate() {
        let y = code_r.top + 8 + (idx as i32) * 17;
        let row_clip = Rect::new(line_clip_base.left, y, line_clip_base.right, y + 16).intersect(line_clip_base);
        if line.starts_with("BEGIN:") || line.starts_with("END:") {
            s.draw_text_8x16(font, row_clip.left, y, line, COL_VIOLET, None, row_clip);
        } else if let Some((key, val)) = line.split_once(':') {
            let key_with_colon = format!("{key}:");
            s.draw_text_8x16(font, row_clip.left, y, &key_with_colon, COL_LOW, None, row_clip);
            let val_x = row_clip.left + (key_with_colon.len() as i32) * 8;
            let val_col = if key == "SUMMARY" {
                COL_DONE
            } else if key == "DTSTART" || key == "DTEND" || key == "DUE" {
                COL_MED
            } else {
                c(p.text)
            };
            s.draw_text_8x16(font, val_x, y, val, val_col, None, row_clip);
        } else {
            s.draw_text_8x16(font, row_clip.left, y, line, c(p.muted), None, row_clip);
        }
    }

    let first_shown = if total_lines == 0 { 0 } else { scroll + 1 };
    let last_shown = (scroll + ICS_PREVIEW_LINES).min(total_lines);
    let footer = format!(
        "Lines {first_shown}-{last_shown} of {total_lines} · CRLF · 75-octet RFC 5545 folding · Up/Down to scroll"
    );
    fonts::draw_text(
        s,
        font,
        Weight::Regular,
        12,
        306,
        502,
        &footer,
        c(p.muted),
        Rect::new(304, 500, 798, 520),
    );
}

fn draw_status_bar(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &PlannerState,
    p: &Palette,
) {
    s.fill_rect(layout::STATUS_BAR, c(p.bar));
    s.fill_rect(
        Rect::new(
            layout::STATUS_BAR.left,
            layout::STATUS_BAR.top,
            layout::STATUS_BAR.right,
            layout::STATUS_BAR.top + 1,
        ),
        c(p.line),
    );
    let dot_col = if state.pomodoro.running {
        COL_HIGH
    } else {
        COL_DONE
    };
    s.fill_circle(16, layout::STATUS_BAR.top + 14, 4, dot_col, layout::STATUS_BAR);
    fonts::draw_text(
        s,
        font,
        Weight::Regular,
        12,
        26,
        layout::STATUS_BAR.top + 6,
        &state.status,
        c(p.text),
        Rect::new(26, layout::STATUS_BAR.top + 2, 504, layout::STATUS_BAR.bottom - 2),
    );

    let right_info = format!(
        "{} tasks · {} · Ctrl+E Export",
        state.tasks.len(),
        if state.pomodoro.running {
            format!("Focus {}", state.pomodoro.format_mmss())
        } else {
            String::from("/home/.appdata/dayplan")
        }
    );
    let w = fonts::text_width(Weight::Regular, 12, &right_info);
    fonts::draw_text(
        s,
        font,
        Weight::Regular,
        12,
        (layout::STATUS_BAR.right - w - 12).max(510),
        layout::STATUS_BAR.top + 6,
        &right_info,
        c(p.muted),
        Rect::new(508, layout::STATUS_BAR.top + 2, layout::STATUS_BAR.right - 8, layout::STATUS_BAR.bottom - 2),
    );
}

// === Primitive UI Helpers (all zero-float integer math) ===

fn ellipsize_to_width(text: &str, weight: Weight, px: u16, max_w: i32) -> String {
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let dots = "...";
    let dots_w = fonts::text_width(weight, px, dots);
    let budget = (max_w - dots_w).max(0);
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if fonts::text_width(weight, px, &out) > budget {
            out.pop();
            break;
        }
    }
    out.push_str(dots);
    out
}

fn draw_card(s: &mut SurfaceMut<'_>, r: Rect, p: &Palette) {
    s.fill_rounded_rect(r, 7, c(p.raised));
    s.draw_rounded_outline(r, 7, c(p.line));
}

fn draw_centered_text(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    r: Rect,
    weight: Weight,
    px: u16,
    text: &str,
    ink: Color,
) {
    let w = fonts::text_width(weight, px, text);
    let x = r.left + ((r.width() - w) / 2).max(2);
    let y = r.top + (r.height() - FONT_H) / 2;
    fonts::draw_text(s, font, weight, px, x, y, text, ink, r);
}

#[allow(clippy::too_many_arguments)]
fn draw_pill_button(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    r: Rect,
    label: &str,
    selected: bool,
    ptr: PointerUi,
    hit: Hit,
    p: &Palette,
    accent_primary: bool,
) {
    let hover = ptr.hover == Some(hit);
    let down = hover && ptr.pressed == Some(hit);
    let (bg, border, ink) = if down || selected || accent_primary {
        (c(p.selection), c(p.accent), c(p.on_selection))
    } else if hover {
        (c(p.raised), c(p.accent), c(p.text))
    } else {
        (c(p.inset), c(p.line), c(p.text))
    };
    s.fill_rounded_rect(r, 5, bg);
    s.draw_rounded_outline(r, 5, border);
    let tr = if down {
        Rect::new(r.left, r.top + 1, r.right, r.bottom + 1)
    } else {
        r
    };
    draw_centered_text(
        s,
        font,
        tr,
        if selected || accent_primary { Weight::Bold } else { Weight::Regular },
        14,
        label,
        ink,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_small_btn(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    r: Rect,
    label: &str,
    ptr: PointerUi,
    hit: Hit,
    p: &Palette,
    active: bool,
) {
    let hover = ptr.hover == Some(hit);
    let down = hover && ptr.pressed == Some(hit);
    let (bg, border, ink) = if down || active {
        (c(p.selection), c(p.accent), c(p.on_selection))
    } else if hover {
        (c(p.raised), c(p.accent), c(p.text))
    } else {
        (c(p.inset), c(p.line), c(p.text))
    };
    s.fill_rounded_rect(r, 4, bg);
    s.draw_rounded_outline(r, 4, border);
    draw_centered_text(
        s,
        font,
        r,
        if active { Weight::Bold } else { Weight::Regular },
        12,
        label,
        ink,
    );
}

fn draw_colored_pill(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    r: Rect,
    label: &str,
    col: Color,
    hover: bool,
) {
    s.fill_rounded_rect_alpha(r, 4, col, if hover { 64 } else { 36 });
    s.draw_rounded_outline(r, 4, col);
    draw_centered_text(s, font, r, Weight::Bold, 12, label, col);
}

fn draw_checkbox_row(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    r: Rect,
    label: &str,
    checked: bool,
    hover: bool,
    p: &Palette,
) {
    if hover {
        s.fill_rounded_rect(r, 4, c(p.inset));
    }
    let box_r = Rect::from_xywh(r.left + 2, r.top + 3, 18, 18);
    if checked {
        s.fill_rounded_rect(box_r, 4, COL_DONE);
        draw_checkmark(s, box_r, Color::rgb(12, 24, 20));
    } else {
        s.fill_rounded_rect(box_r, 4, c(p.inset));
        s.draw_rounded_outline(box_r, 4, if hover { c(p.accent) } else { c(p.line) });
    }
    fonts::draw_text(
        s,
        font,
        Weight::Regular,
        12,
        r.left + 28,
        r.top + 4,
        label,
        c(p.text),
        Rect::new(r.left + 26, r.top, r.right, r.bottom),
    );
}

fn draw_checkmark(s: &mut SurfaceMut<'_>, r: Rect, ink: Color) {
    let x = r.left + 4;
    let y = r.top + 9;
    for i in 0..4 {
        s.fill_rect(Rect::from_xywh(x + i, y + i, 2, 2), ink);
    }
    for i in 0..7 {
        s.fill_rect(Rect::from_xywh(x + 3 + i, y + 3 - i, 2, 2), ink);
    }
}

fn draw_play_icon(s: &mut SurfaceMut<'_>, cx: i32, cy: i32, ink: Color) {
    for col in 0..6 {
        let half = (5 - col).max(0);
        s.fill_rect(Rect::from_xywh(cx - 2 + col, cy - half, 1, half * 2 + 1), ink);
    }
}

fn draw_x_icon(s: &mut SurfaceMut<'_>, cx: i32, cy: i32, ink: Color) {
    for d in -3..=3 {
        s.fill_rect(Rect::from_xywh(cx + d, cy + d, 2, 2), ink);
        s.fill_rect(Rect::from_xywh(cx + d, cy - d, 2, 2), ink);
    }
}

/// Crisp vector 7-segment clock readout for `"MM:SS"` at integer scale `u`.
fn draw_digital_clock(s: &mut SurfaceMut<'_>, rect: Rect, text: &str, u: i32, ink: Color) {
    let total_w: i32 = text
        .bytes()
        .map(|b| if b == b':' { 2 * u } else { 5 * u } + u)
        .sum::<i32>()
        - u;
    let mut x = rect.left + (rect.width() - total_w) / 2;
    let y = rect.top + (rect.height() - 9 * u) / 2;
    for ch in text.bytes() {
        if ch == b':' {
            s.fill_rounded_rect(Rect::from_xywh(x + u / 2, y + 2 * u, u, u), 1, ink);
            s.fill_rounded_rect(Rect::from_xywh(x + u / 2, y + 6 * u, u, u), 1, ink);
            x += 3 * u;
        } else if ch.is_ascii_digit() {
            draw_seven_seg(s, ch - b'0', x, y, u, ink);
            x += 6 * u;
        }
    }
}

fn draw_seven_seg(s: &mut SurfaceMut<'_>, digit: u8, x: i32, y: i32, u: i32, ink: Color) {
    const MASKS: [u8; 10] = [0x3F, 0x06, 0x5B, 0x4F, 0x66, 0x6D, 0x7D, 0x07, 0x7F, 0x6F];
    let mask = MASKS[(digit as usize).min(9)];
    let seg_len = 3 * u;
    let t = u.max(2);
    // 0:top, 1:upper-right, 2:lower-right, 3:bottom, 4:lower-left, 5:upper-left, 6:middle
    if mask & (1 << 0) != 0 {
        s.fill_rounded_rect(Rect::from_xywh(x + u, y, seg_len, t), 1, ink);
    }
    if mask & (1 << 1) != 0 {
        s.fill_rounded_rect(Rect::from_xywh(x + 4 * u, y + u, t, seg_len), 1, ink);
    }
    if mask & (1 << 2) != 0 {
        s.fill_rounded_rect(Rect::from_xywh(x + 4 * u, y + 5 * u, t, seg_len), 1, ink);
    }
    if mask & (1 << 3) != 0 {
        s.fill_rounded_rect(Rect::from_xywh(x + u, y + 8 * u, seg_len, t), 1, ink);
    }
    if mask & (1 << 4) != 0 {
        s.fill_rounded_rect(Rect::from_xywh(x, y + 5 * u, t, seg_len), 1, ink);
    }
    if mask & (1 << 5) != 0 {
        s.fill_rounded_rect(Rect::from_xywh(x, y + u, t, seg_len), 1, ink);
    }
    if mask & (1 << 6) != 0 {
        s.fill_rounded_rect(Rect::from_xywh(x + u, y + 4 * u, seg_len, t), 1, ink);
    }
}

/// Clockwise angle from 12 o'clock in permille `0..=1000` (pure integer math).
fn clockwise_permille(dx: i32, dy: i32) -> u32 {
    let ux = dx;
    let uy = -dy;
    let lut = |minor: i32, major: i32| -> u32 {
        if major <= 0 {
            return 0;
        }
        let idx = ((minor.max(0) * 32 + major / 2) / major).clamp(0, 32) as usize;
        u32::from(ATAN_OCTANT[idx])
    };
    if ux >= 0 && uy > 0 {
        if ux <= uy {
            lut(ux, uy)
        } else {
            250 - lut(uy, ux)
        }
    } else if ux > 0 && uy <= 0 {
        let ay = -uy;
        if ux >= ay {
            250 + lut(ay, ux)
        } else {
            500 - lut(ux, ay)
        }
    } else if ux <= 0 && uy < 0 {
        let ax = -ux;
        let ay = -uy;
        if ax <= ay {
            500 + lut(ax, ay)
        } else {
            750 - lut(ay, ax)
        }
    } else {
        let ax = -ux;
        if ax >= uy {
            750 + lut(uy, ax)
        } else {
            1000 - lut(ax, uy)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_progress_ring(
    s: &mut SurfaceMut<'_>,
    cx: i32,
    cy: i32,
    r_out: i32,
    r_in: i32,
    permille: u32,
    track_col: Color,
    fill_col: Color,
    rim_col: Color,
) {
    let r_rim2 = i64::from(r_out + 1) * i64::from(r_out + 1);
    let r_out2 = i64::from(r_out) * i64::from(r_out);
    let r_in2 = i64::from(r_in) * i64::from(r_in);
    let r_in_rim2 = i64::from(r_in - 1) * i64::from(r_in - 1);
    let bounds = s.bounds();
    let y0 = (cy - r_out - 1).max(bounds.top);
    let y1 = (cy + r_out + 2).min(bounds.bottom);
    let x0 = (cx - r_out - 1).max(bounds.left);
    let x1 = (cx + r_out + 2).min(bounds.right);

    for y in y0..y1 {
        let dy = y - cy;
        let dy2 = i64::from(dy) * i64::from(dy);
        for x in x0..x1 {
            let dx = x - cx;
            let d2 = i64::from(dx) * i64::from(dx) + dy2;
            if d2 <= r_out2 && d2 >= r_in2 {
                let ang = clockwise_permille(dx, dy);
                let col = if permille > 0 && ang <= permille {
                    fill_col
                } else {
                    track_col
                };
                s.put_rgb(x, y, col);
            } else if (d2 <= r_rim2 && d2 > r_out2) || (d2 < r_in2 && d2 >= r_in_rim2) {
                s.put_rgb(x, y, rim_col);
            }
        }
    }
    // Bright 12-o'clock anchor marker dot
    let r_mid = (r_out + r_in) / 2;
    s.fill_circle(cx, cy - r_mid, (r_out - r_in) / 2, fill_col, bounds);
}
