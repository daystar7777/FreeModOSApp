//! Crisp dark-glass renderer for GetFlow (`no_std`, zero-float).

#![deny(clippy::float_arithmetic)]

use alloc::format;
use alloc::string::String;

use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::fonts::{self, Weight};
use uitk::{theme, widgets};

use crate::engine::{
    format_bytes, format_bytes_compact, format_eta, format_speed, format_speed_compact,
    is_valid_sha256_hex, ChecksumState, DownloadItem, DownloadStatus, FilterTab, FocusField,
    InspectorTab, Priority, QueueState,
};
use crate::layout::{self, HitTarget, QUEUE_VISIBLE_ROWS};

// Cohesive GetFlow dark-glass palette (emerald/cyan download accents over slate)
const BG_PANEL: Color = Color::rgb(24, 33, 49);
const BG_PANEL_ALT: Color = Color::rgb(20, 28, 42);
const BG_HEADER: Color = Color::rgb(17, 24, 37);
const BG_INSET: Color = Color::rgb(12, 17, 28);
const BG_ROW_HOVER: Color = Color::rgb(32, 46, 68);
const BG_ROW_SEL: Color = Color::rgb(24, 58, 76);
const BORDER_SUBTLE: Color = Color::rgb(46, 63, 90);
const BORDER_FOCUS: Color = Color::rgb(52, 211, 153);

const EMERALD: Color = Color::rgb(52, 211, 153);
const EMERALD_DARK: Color = Color::rgb(16, 86, 66);
const EMERALD_DEEP: Color = Color::rgb(10, 56, 46);
const CYAN: Color = Color::rgb(56, 189, 248);
const CYAN_DARK: Color = Color::rgb(20, 74, 114);
const AMBER: Color = Color::rgb(251, 191, 36);
const AMBER_DARK: Color = Color::rgb(92, 64, 18);
const VIOLET: Color = Color::rgb(167, 139, 250);
const VIOLET_DARK: Color = Color::rgb(58, 44, 98);
const ROSE: Color = Color::rgb(251, 113, 133);
const ROSE_DARK: Color = Color::rgb(102, 28, 46);

const TEXT_BRIGHT: Color = Color::rgb(241, 246, 252);
const TEXT_BODY: Color = Color::rgb(208, 222, 238);
const TEXT_MUTED: Color = Color::rgb(142, 164, 192);
const TEXT_DIM: Color = Color::rgb(100, 120, 148);

#[derive(Clone, Copy)]
enum BtnStyle {
    Neutral,
    Emerald,
    Cyan,
    Danger,
    ActiveTab,
}

fn fit_text(weight: Weight, px: u16, s: &str, max_w: i32) -> String {
    if max_w <= 8 {
        return String::new();
    }
    if fonts::text_width(weight, px, s) <= max_w {
        return String::from(s);
    }
    let ell_w = fonts::text_width(weight, px, "..");
    let target = (max_w - ell_w).max(0);
    let mut out = String::new();
    for ch in s.chars() {
        let mut next = out.clone();
        next.push(ch);
        if fonts::text_width(weight, px, &next) > target {
            break;
        }
        out = next;
    }
    out.push_str("..");
    out
}

fn draw_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    style: BtnStyle,
    hovered: bool,
) {
    let (bg, border, fg) = match style {
        BtnStyle::Neutral => (
            if hovered { Color::rgb(42, 56, 82) } else { theme::BTN_BG },
            if hovered { Color::rgb(88, 114, 152) } else { BORDER_SUBTLE },
            TEXT_BRIGHT,
        ),
        BtnStyle::Emerald => (
            if hovered { Color::rgb(16, 128, 92) } else { EMERALD_DARK },
            EMERALD,
            Color::rgb(236, 253, 245),
        ),
        BtnStyle::Cyan => (
            if hovered { Color::rgb(26, 98, 148) } else { CYAN_DARK },
            CYAN,
            Color::rgb(236, 248, 255),
        ),
        BtnStyle::Danger => (
            if hovered { ROSE_DARK } else { theme::BTN_BG },
            if hovered { ROSE } else { BORDER_SUBTLE },
            if hovered { Color::rgb(255, 228, 232) } else { ROSE },
        ),
        BtnStyle::ActiveTab => (
            Color::rgb(26, 56, 78),
            EMERALD,
            TEXT_BRIGHT,
        ),
    };
    surf.fill_rounded_rect(rect, 5, bg);
    surf.draw_rounded_outline(rect, 5, border);
    let weight = match style {
        BtnStyle::Emerald | BtnStyle::Cyan | BtnStyle::ActiveTab => Weight::Bold,
        _ => Weight::Regular,
    };
    let fitted = fit_text(weight, 12, label, rect.width() - 8);
    let tw = fonts::text_width(weight, 12, &fitted);
    let tx = rect.left + ((rect.width() - tw) / 2).max(3);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, weight, 12, tx, ty, &fitted, fg, rect);
}

fn draw_pill(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    bg: Color,
    border: Color,
    fg: Color,
) {
    surf.fill_rounded_rect(rect, 5, bg);
    surf.draw_rounded_outline(rect, 5, border);
    let fitted = fit_text(Weight::Bold, 12, label, rect.width() - 6);
    let tw = fonts::text_width(Weight::Bold, 12, &fitted);
    let tx = rect.left + ((rect.width() - tw) / 2).max(2);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, Weight::Bold, 12, tx, ty, &fitted, fg, rect);
}

fn draw_line(surf: &mut SurfaceMut<'_>, mut x0: i32, mut y0: i32, x1: i32, y1: i32, color: Color, clip: Rect) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        if clip.contains_point(x0, y0) {
            surf.put_rgb(x0, y0, color);
            if clip.contains_point(x0, y0 + 1) {
                surf.put_rgb(x0, y0 + 1, color);
            }
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = err * 2;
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

fn draw_mono_input(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    text: &str,
    placeholder: &str,
    focused: bool,
    cursor: usize,
    accent_when_nonempty: bool,
) {
    let bg = if focused {
        Color::rgb(14, 24, 36)
    } else {
        BG_INSET
    };
    let border = if focused {
        BORDER_FOCUS
    } else if accent_when_nonempty && !text.is_empty() {
        CYAN
    } else {
        BORDER_SUBTLE
    };
    surf.fill_rounded_rect(rect, 5, bg);
    surf.draw_rounded_outline(rect, 5, border);
    if focused {
        let inner_ring = Rect::new(rect.left + 1, rect.top + 1, rect.right - 1, rect.bottom - 1);
        surf.draw_rounded_outline(inner_ring, 4, BORDER_FOCUS);
    }
    let inner = Rect::new(rect.left + 6, rect.top + 2, rect.right - 6, rect.bottom - 2);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    let max_chars = ((inner.width() / 8).max(1)) as usize;

    if text.is_empty() && !focused {
        let shown: String = placeholder.chars().take(max_chars).collect();
        surf.draw_text_8x16(font, inner.left, ty, &shown, TEXT_DIM, None, inner);
        return;
    }

    let char_count = text.chars().count();
    let cur_chars = text
        .get(..cursor.min(text.len()))
        .map(|s| s.chars().count())
        .unwrap_or(char_count);
    let scroll = if cur_chars >= max_chars {
        cur_chars + 1 - max_chars
    } else {
        0
    };
    let visible: String = text.chars().skip(scroll).take(max_chars).collect();
    surf.draw_text_8x16(font, inner.left, ty, &visible, TEXT_BRIGHT, None, inner);

    if focused {
        let cx = inner.left + ((cur_chars.saturating_sub(scroll)) as i32) * 8;
        if cx >= inner.left && cx < inner.right {
            surf.fill_rect(Rect::from_xywh(cx, rect.top + 5, 2, rect.height() - 10), EMERALD);
        }
    }
}

fn status_colors(status: DownloadStatus, checksum: ChecksumState) -> (Color, Color, Color) {
    match status {
        DownloadStatus::Active => (EMERALD_DEEP, EMERALD, EMERALD),
        DownloadStatus::Queued => (AMBER_DARK, AMBER, AMBER),
        DownloadStatus::Paused => (VIOLET_DARK, VIOLET, VIOLET),
        DownloadStatus::Completed => match checksum {
            ChecksumState::Verified => (EMERALD_DARK, EMERALD, Color::rgb(220, 255, 240)),
            ChecksumState::Mismatch => (ROSE_DARK, ROSE, ROSE),
            _ => (CYAN_DARK, CYAN, CYAN),
        },
        DownloadStatus::Error => (ROSE_DARK, ROSE, ROSE),
    }
}

pub fn paint(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active: bool,
    state: &QueueState,
    hover: Option<HitTarget>,
) {
    // 1. Standard FreeModOS dark window chrome
    widgets::draw_window_frame(surf, font, "GetFlow — Download Queue Manager", active, true);

    // 2. Row 1 Action Toolbar
    paint_toolbar(surf, font, state, hover);

    // 3. Row 2 Quick URL Input Bar
    paint_url_bar(surf, font, state, hover);

    // 4. Left Sidebar (Filters + Session Telemetry + Start/Pause All)
    paint_sidebar(surf, font, state, hover);

    // 5. Upper Right Panel: Download Queue Table
    paint_queue_table(surf, font, active, state, hover);

    // 6. Lower Right Panel: Aria2 Inspector (Speed Chart / Segments / SHA-256 / Details)
    paint_inspector(surf, font, state, hover);

    // 7. Bottom Status Bar
    paint_status_bar(surf, font, state);
}

fn paint_toolbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &QueueState,
    hover: Option<HitTarget>,
) {
    let fetch_label = if state.fetching_live {
        "Fetching..."
    } else {
        "Fetch Live"
    };
    draw_btn(
        surf,
        font,
        layout::rect_fetch_live(),
        fetch_label,
        BtnStyle::Cyan,
        hover == Some(HitTarget::FetchLive),
    );

    let pause_label = match state.selected_item().map(|i| i.status) {
        Some(DownloadStatus::Active) => "Pause",
        Some(DownloadStatus::Completed) => "Restart",
        _ => "Resume",
    };
    draw_btn(
        surf,
        font,
        layout::rect_toggle_pause(),
        pause_label,
        BtnStyle::Neutral,
        hover == Some(HitTarget::TogglePause),
    );

    draw_btn(
        surf,
        font,
        layout::rect_step_tick(),
        "Step +",
        BtnStyle::Emerald,
        hover == Some(HitTarget::StepTick),
    );

    draw_btn(
        surf,
        font,
        layout::rect_verify_sha(),
        "Verify SHA",
        BtnStyle::Neutral,
        hover == Some(HitTarget::VerifySha),
    );

    draw_btn(
        surf,
        font,
        layout::rect_move_up(),
        "Up",
        BtnStyle::Neutral,
        hover == Some(HitTarget::MoveUp),
    );
    draw_btn(
        surf,
        font,
        layout::rect_move_down(),
        "Dn",
        BtnStyle::Neutral,
        hover == Some(HitTarget::MoveDown),
    );

    draw_btn(
        surf,
        font,
        layout::rect_remove_item(),
        "Remove",
        BtnStyle::Danger,
        hover == Some(HitTarget::RemoveItem),
    );

    draw_btn(
        surf,
        font,
        layout::rect_speed_cap(),
        state.speed_limit.button_label(),
        BtnStyle::Neutral,
        hover == Some(HitTarget::CycleSpeedCap),
    );

    let split_label = format!("Split: {}", state.default_conns);
    draw_btn(
        surf,
        font,
        layout::rect_conns(),
        &split_label,
        BtnStyle::Neutral,
        hover == Some(HitTarget::CycleConns),
    );

    let save_label = if state.dirty { "Save *" } else { "Save" };
    draw_btn(
        surf,
        font,
        layout::rect_save_queue(),
        save_label,
        if state.dirty { BtnStyle::Emerald } else { BtnStyle::Neutral },
        hover == Some(HitTarget::SaveQueue),
    );
}

fn paint_url_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &QueueState,
    hover: Option<HitTarget>,
) {
    let badge = layout::rect_url_badge();
    draw_pill(surf, font, badge, "URL", BG_HEADER, BORDER_SUBTLE, EMERALD);

    draw_mono_input(
        surf,
        font,
        layout::rect_url_input(),
        &state.url_input,
        "https://example.com/archive.tar.gz",
        state.focus == FocusField::UrlInput,
        state.url_cursor,
        false,
    );

    draw_btn(
        surf,
        font,
        layout::rect_add_url(),
        "+ Enqueue",
        BtnStyle::Emerald,
        hover == Some(HitTarget::AddUrl),
    );

    draw_btn(
        surf,
        font,
        layout::rect_paste_url(),
        "Paste",
        BtnStyle::Neutral,
        hover == Some(HitTarget::PasteUrl),
    );

    draw_btn(
        surf,
        font,
        layout::rect_preset_url(),
        "Preset",
        BtnStyle::Neutral,
        hover == Some(HitTarget::CyclePresetUrl),
    );

    draw_mono_input(
        surf,
        font,
        layout::rect_search_input(),
        &state.search_query,
        "Filter... (Ctrl+F)",
        state.focus == FocusField::SearchInput,
        state.search_cursor,
        true,
    );
}

fn paint_sidebar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &QueueState,
    hover: Option<HitTarget>,
) {
    let sb = layout::rect_sidebar();
    surf.fill_rounded_rect(sb, 6, BG_PANEL);
    surf.draw_rounded_outline(sb, 6, BORDER_SUBTLE);

    // Header
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        sb.left + 10,
        sb.top + 8,
        "QUEUE FILTERS",
        TEXT_MUTED,
        sb,
    );

    let filters = [
        (FilterTab::All, CYAN),
        (FilterTab::Active, EMERALD),
        (FilterTab::Queued, AMBER),
        (FilterTab::Paused, VIOLET),
        (FilterTab::Completed, CYAN),
    ];

    for (idx, (tab, dot_color)) in filters.iter().enumerate() {
        let r = layout::rect_filter_tab(idx);
        let is_sel = state.filter == *tab;
        let is_hov = hover == Some(HitTarget::FilterTab(idx));
        let bg = if is_sel {
            BG_ROW_SEL
        } else if is_hov {
            BG_ROW_HOVER
        } else {
            BG_PANEL_ALT
        };
        surf.fill_rounded_rect(r, 5, bg);
        if is_sel {
            surf.draw_rounded_outline(r, 5, EMERALD);
            surf.fill_rect(Rect::from_xywh(r.left + 1, r.top + 4, 3, r.height() - 8), EMERALD);
        }
        surf.fill_circle(r.left + 12, r.top + r.height() / 2, 3, *dot_color, r);
        let label_clip = Rect::new(r.left + 20, r.top, r.right - 30, r.bottom);
        fonts::draw_text(
            surf,
            font,
            if is_sel { Weight::Bold } else { Weight::Regular },
            12,
            r.left + 21,
            r.top + (r.height() - FONT_H) / 2,
            tab.label(),
            if is_sel { TEXT_BRIGHT } else { TEXT_BODY },
            label_clip,
        );
        let cnt = format!("{}", state.count_for_filter(*tab));
        let pill = Rect::from_xywh(r.right - 26, r.top + 5, 22, 18);
        surf.fill_rounded_rect(pill, 4, BG_INSET);
        let cw = fonts::text_width(Weight::Bold, 12, &cnt);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            pill.left + ((pill.width() - cw) / 2).max(1),
            pill.top + (pill.height() - FONT_H) / 2,
            &cnt,
            if is_sel { EMERALD } else { TEXT_MUTED },
            pill,
        );
    }

    // Divider
    surf.fill_rect(Rect::from_xywh(sb.left + 10, 298, sb.width() - 20, 1), BORDER_SUBTLE);

    // Session Telemetry Section
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        sb.left + 10,
        306,
        "SESSION STATS",
        TEXT_MUTED,
        sb,
    );

    let tele_box = layout::rect_session_stats_box();
    surf.fill_rounded_rect(tele_box, 5, BG_INSET);
    surf.draw_rounded_outline(tele_box, 5, BORDER_SUBTLE);

    let agg_speed = state.aggregate_speed_bps();
    let agg_str = if agg_speed == 0 {
        String::from("0.00 MB/s")
    } else {
        format_speed(agg_speed)
    };
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        16,
        tele_box.left + 8,
        tele_box.top + 8,
        &agg_str,
        if agg_speed > 0 { EMERALD } else { TEXT_MUTED },
        tele_box,
    );

    let rows = [
        ("Peak", format_speed_compact(state.global_peak_bps), CYAN),
        (
            "Active",
            format!(
                "{} / {}",
                state.count_for_filter(FilterTab::Active),
                state.items.len()
            ),
            TEXT_BRIGHT,
        ),
        (
            "Done",
            format_bytes_compact(state.total_downloaded_bytes()),
            TEXT_BODY,
        ),
        (
            "Queue",
            format_bytes_compact(state.total_queue_bytes()),
            TEXT_MUTED,
        ),
        ("SHA OK", format!("{}", state.verified_count()), EMERALD),
    ];

    for (i, (k, v, val_col)) in rows.iter().enumerate() {
        let y = tele_box.top + 34 + (i as i32) * 19;
        fonts::draw_text(surf, font, Weight::Regular, 12, tele_box.left + 8, y, k, TEXT_DIM, tele_box);
        let vw = fonts::text_width(Weight::Bold, 12, v);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            (tele_box.right - 8 - vw).max(tele_box.left + 58),
            y,
            v,
            *val_col,
            tele_box,
        );
    }

    draw_btn(
        surf,
        font,
        layout::rect_start_all(),
        "Start All",
        BtnStyle::Emerald,
        hover == Some(HitTarget::StartAll),
    );
    draw_btn(
        surf,
        font,
        layout::rect_pause_all(),
        "Pause All",
        BtnStyle::Neutral,
        hover == Some(HitTarget::PauseAll),
    );
}

fn paint_queue_table(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active: bool,
    state: &QueueState,
    hover: Option<HitTarget>,
) {
    let panel = layout::rect_queue_panel();
    surf.fill_rounded_rect(panel, 6, BG_PANEL);
    let panel_border = if active && state.focus == FocusField::None {
        Color::rgb(54, 96, 122)
    } else {
        BORDER_SUBTLE
    };
    surf.draw_rounded_outline(panel, 6, panel_border);

    // Table header bar
    let hdr = layout::rect_queue_header();
    surf.fill_rect(hdr, BG_HEADER);
    surf.fill_rect(Rect::from_xywh(hdr.left, hdr.bottom, hdr.width(), 1), BORDER_SUBTLE);

    let cols = [
        (180, "FILE / ARCHIVE"),
        (392, "SIZE"),
        (480, "PROGRESS"),
        (622, "SPEED"),
        (706, "STATUS"),
    ];
    for (x, title) in cols {
        fonts::draw_text(surf, font, Weight::Bold, 12, x, hdr.top + 5, title, TEXT_MUTED, hdr);
    }

    let vis = state.visible_indices();
    if vis.is_empty() {
        let msg = if !state.search_query.is_empty() {
            format!(
                "No downloads match '{}' — press Esc to clear search filter",
                state.search_query
            )
        } else {
            String::from("No downloads match this filter — click 'All Downloads' or '+ Enqueue'")
        };
        let fitted = fit_text(Weight::Regular, 14, &msg, panel.width() - 24);
        let tw = fonts::text_width(Weight::Regular, 14, &fitted);
        let cx = panel.left + ((panel.width() - tw) / 2).max(12);
        fonts::draw_text(surf, font, Weight::Regular, 14, cx, panel.top + 100, &fitted, TEXT_MUTED, panel);
        return;
    }

    for row_slot in 0..QUEUE_VISIBLE_ROWS {
        let Some(&item_idx) = vis.get(state.queue_scroll + row_slot) else {
            break;
        };
        let item = &state.items[item_idx];
        let r = layout::rect_queue_row(row_slot);
        let is_sel = state.selected_id == Some(item.id);
        let is_hov = hover == Some(HitTarget::QueueRow(row_slot));

        let bg = if is_sel {
            BG_ROW_SEL
        } else if is_hov {
            BG_ROW_HOVER
        } else if row_slot % 2 == 1 {
            BG_PANEL_ALT
        } else {
            BG_PANEL
        };
        surf.fill_rounded_rect(r, 4, bg);
        if is_sel {
            surf.fill_rect(Rect::from_xywh(r.left, r.top + 3, 3, r.height() - 6), EMERALD);
            surf.draw_rounded_outline(r, 4, Color::rgb(42, 118, 134));
        }

        // Priority micro-dot + filename
        let pri_col = match item.priority {
            Priority::High => EMERALD,
            Priority::Normal => CYAN,
            Priority::Low => TEXT_DIM,
        };
        surf.fill_circle(r.left + 11, r.top + 15, 3, pri_col, r);

        let name_clip = Rect::new(190, r.top, 384, r.bottom);
        let name_fit = fit_text(
            if is_sel { Weight::Bold } else { Weight::Regular },
            12,
            &item.name,
            name_clip.width(),
        );
        let row_ty = r.top + (r.height() - FONT_H) / 2;
        fonts::draw_text(
            surf,
            font,
            if is_sel { Weight::Bold } else { Weight::Regular },
            12,
            190,
            row_ty,
            &name_fit,
            if is_sel { TEXT_BRIGHT } else { TEXT_BODY },
            name_clip,
        );

        // Size column
        let size_str = format!(
            "{}/{}",
            format_bytes_compact(item.downloaded_bytes),
            format_bytes_compact(item.total_bytes)
        );
        let size_clip = Rect::new(392, r.top, 476, r.bottom);
        let size_fit = fit_text(Weight::Regular, 12, &size_str, size_clip.width());
        fonts::draw_text(surf, font, Weight::Regular, 12, 392, row_ty, &size_fit, TEXT_MUTED, size_clip);

        // Progress bar + %
        let pct = item.percent();
        let bar = Rect::from_xywh(480, r.top + 10, 92, 10);
        surf.fill_rounded_rect(bar, 4, BG_INSET);
        surf.draw_rounded_outline(bar, 4, BORDER_SUBTLE);
        let fill_w = ((bar.width() - 2) * (pct as i32)) / 100;
        if fill_w > 0 {
            let fill_col = match item.status {
                DownloadStatus::Active => EMERALD,
                DownloadStatus::Completed => CYAN,
                DownloadStatus::Paused => VIOLET,
                DownloadStatus::Error => ROSE,
                DownloadStatus::Queued => AMBER,
            };
            surf.fill_rounded_rect(
                Rect::from_xywh(bar.left + 1, bar.top + 1, fill_w.max(3), bar.height() - 2),
                3,
                fill_col,
            );
        }
        let pct_str = format!("{pct:3}%");
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            577,
            row_ty,
            &pct_str,
            TEXT_BODY,
            Rect::new(576, r.top, 618, r.bottom),
        );

        // Speed column
        let spd_str = format_speed_compact(item.speed_bps);
        let spd_col = if item.speed_bps > 0 { EMERALD } else { TEXT_DIM };
        fonts::draw_text(
            surf,
            font,
            if item.speed_bps > 0 { Weight::Bold } else { Weight::Regular },
            12,
            622,
            row_ty,
            &spd_str,
            spd_col,
            Rect::new(620, r.top, 702, r.bottom),
        );

        // Status pill badge
        let (pbg, pbd, pfg) = status_colors(item.status, item.checksum_state);
        draw_pill(
            surf,
            font,
            Rect::from_xywh(706, r.top + 5, 76, 20),
            item.status.badge_label(item.checksum_state),
            pbg,
            pbd,
            pfg,
        );
    }

    // Compact scroll track + buttons on right edge of queue table
    let track = Rect::from_xywh(790, 156, 18, 138);
    surf.fill_rounded_rect(track, 4, BG_INSET);
    let total = vis.len().max(1);
    let thumb_h = ((track.height() * (QUEUE_VISIBLE_ROWS.min(total) as i32)) / (total as i32)).max(20);
    let max_scroll = vis.len().saturating_sub(QUEUE_VISIBLE_ROWS);
    let thumb_y = if max_scroll == 0 {
        track.top + 2
    } else {
        track.top + 2 + ((track.height() - thumb_h - 4) * (state.queue_scroll as i32)) / (max_scroll as i32)
    };
    surf.fill_rounded_rect(Rect::from_xywh(track.left + 4, thumb_y, 10, thumb_h), 4, BORDER_SUBTLE);

    draw_btn(
        surf,
        font,
        layout::rect_queue_scroll_up(),
        "^",
        BtnStyle::Neutral,
        hover == Some(HitTarget::QueueScrollUp),
    );
    draw_btn(
        surf,
        font,
        layout::rect_queue_scroll_down(),
        "v",
        BtnStyle::Neutral,
        hover == Some(HitTarget::QueueScrollDown),
    );
}

fn paint_inspector(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &QueueState,
    hover: Option<HitTarget>,
) {
    let panel = layout::rect_inspector_panel();
    surf.fill_rounded_rect(panel, 6, BG_PANEL);
    surf.draw_rounded_outline(panel, 6, BORDER_SUBTLE);

    // Header bar background
    surf.fill_rect(Rect::from_xywh(panel.left + 1, panel.top + 1, panel.width() - 2, 31), BG_HEADER);
    surf.fill_rect(Rect::from_xywh(panel.left + 1, panel.top + 32, panel.width() - 2, 1), BORDER_SUBTLE);

    let tabs = [
        InspectorTab::SpeedChart,
        InspectorTab::Segments,
        InspectorTab::Checksum,
        InspectorTab::Details,
    ];
    for (idx, tab) in tabs.iter().enumerate() {
        let is_sel = state.inspector_tab == *tab;
        draw_btn(
            surf,
            font,
            layout::rect_inspector_tab(idx),
            tab.label(),
            if is_sel { BtnStyle::ActiveTab } else { BtnStyle::Neutral },
            hover == Some(HitTarget::InspectorTab(idx)),
        );
    }

    let Some(item) = state.selected_item() else {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            14,
            panel.left + 16,
            panel.top + 88,
            "Select a download from the queue to inspect throughput, segments, and SHA-256.",
            TEXT_MUTED,
            panel,
        );
        return;
    };

    // Selected filename badge + priority button in inspector header
    let name_clip = layout::rect_inspector_title();
    let short_name = fit_text(Weight::Bold, 12, &item.name, name_clip.width() - 4);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        name_clip.left + 2,
        name_clip.top + (name_clip.height() - FONT_H) / 2,
        &short_name,
        CYAN,
        name_clip,
    );

    draw_btn(
        surf,
        font,
        layout::rect_cycle_priority(),
        item.priority.short_label(),
        BtnStyle::Neutral,
        hover == Some(HitTarget::CyclePriority),
    );

    match state.inspector_tab {
        InspectorTab::SpeedChart => paint_tab_speed_chart(surf, font, state, item),
        InspectorTab::Segments => paint_tab_segments(surf, font, item),
        InspectorTab::Checksum => paint_tab_checksum(surf, font, state, item, hover),
        InspectorTab::Details => paint_tab_details(surf, font, item, hover),
    }
}

fn paint_tab_speed_chart(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &QueueState,
    item: &DownloadItem,
) {
    let chart_box = layout::rect_chart_box();
    surf.fill_rounded_rect(chart_box, 5, BG_INSET);
    surf.draw_rounded_outline(chart_box, 5, BORDER_SUBTLE);

    let plot = layout::rect_chart_plot();

    // Determine Y-axis max scale in KiB/s across both global & selected item histories
    let mut max_kib: u32 = 1024; // minimum 1.0 MB/s scale
    for &v in &state.global_speed_history_kib {
        if v > max_kib { max_kib = v; }
    }
    for &v in &item.speed_history_kib {
        if v > max_kib { max_kib = v; }
    }
    // Round up cleanly to nearest 2048 KiB/s (2 MB/s) step
    let scale_kib = (((max_kib + 2047) / 2048) * 2048).max(2048);

    // Draw horizontal gridlines & Y-axis labels
    for step in 0..=4 {
        let y = plot.bottom - (plot.height() * step) / 4;
        let line_col = if step == 0 { BORDER_SUBTLE } else { Color::rgb(26, 36, 54) };
        surf.fill_rect(Rect::from_xywh(plot.left, y, plot.width(), 1), line_col);

        if step == 0 || step == 2 || step == 4 {
            let val_kib = (scale_kib as u64 * step as u64) / 4;
            let lbl = if val_kib == 0 {
                String::from("0.0M")
            } else {
                format!("{}.{}M", val_kib / 1024, ((val_kib % 1024) * 10) / 1024)
            };
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                chart_box.left + 6,
                y - 7,
                &lbl,
                TEXT_DIM,
                chart_box,
            );
        }
    }

    // Draw legend in top-left of chart (cleanly above plot.top)
    surf.fill_rect(Rect::from_xywh(plot.left + 4, chart_box.top + 6, 10, 4), CYAN);
    fonts::draw_text(surf, font, Weight::Regular, 12, plot.left + 18, chart_box.top + 1, "Aggregate", TEXT_MUTED, chart_box);
    surf.fill_rect(Rect::from_xywh(plot.left + 92, chart_box.top + 6, 10, 4), EMERALD);
    fonts::draw_text(surf, font, Weight::Regular, 12, plot.left + 106, chart_box.top + 1, "Selected Item", TEXT_MUTED, chart_box);

    // Plot aggregate throughput as subtle vertical bars + cyan curve
    let n_glob = state.global_speed_history_kib.len().max(2);
    let mut prev_g: Option<(i32, i32)> = None;
    for (i, &kib) in state.global_speed_history_kib.iter().enumerate() {
        let x = plot.left + ((i as i32) * (plot.width() - 6)) / ((n_glob - 1) as i32) + 3;
        let h = (((kib as i64) * (plot.height() as i64 - 4)) / (scale_kib as i64)) as i32;
        let y = (plot.bottom - h).clamp(plot.top, plot.bottom);
        if h > 1 {
            surf.fill_rect_alpha(Rect::from_xywh(x - 3, y, 6, plot.bottom - y), CYAN, 34);
        }
        if let Some((px, py)) = prev_g {
            draw_line(surf, px, py, x, y, CYAN, plot);
        }
        prev_g = Some((x, y));
    }

    // Plot selected item throughput as filled emerald bars + bright emerald polyline
    let n_sel = item.speed_history_kib.len().max(2);
    let mut prev_s: Option<(i32, i32)> = None;
    for (i, &kib) in item.speed_history_kib.iter().enumerate() {
        let x = plot.left + ((i as i32) * (plot.width() - 6)) / ((n_sel - 1) as i32) + 3;
        let h = (((kib as i64) * (plot.height() as i64 - 4)) / (scale_kib as i64)) as i32;
        let y = (plot.bottom - h).clamp(plot.top, plot.bottom);
        if h > 1 {
            surf.fill_rect_alpha(Rect::from_xywh(x - 2, y, 4, plot.bottom - y), EMERALD, 62);
        }
        if let Some((px, py)) = prev_s {
            draw_line(surf, px, py, x, y, EMERALD, plot);
        }
        if i + 1 == n_sel && h > 0 {
            surf.fill_circle(x, y, 3, EMERALD, chart_box);
        }
        prev_s = Some((x, y));
    }

    // Bottom X-axis labels
    let axis_y = chart_box.bottom - FONT_H;
    fonts::draw_text(surf, font, Weight::Regular, 12, plot.left, axis_y, "-32t", TEXT_DIM, chart_box);
    fonts::draw_text(surf, font, Weight::Regular, 12, plot.left + plot.width() / 2 - 14, axis_y, "-16t", TEXT_DIM, chart_box);
    fonts::draw_text(surf, font, Weight::Regular, 12, plot.right - 28, axis_y, "Now", TEXT_DIM, chart_box);

    // Right Telemetry Mini-Card
    let tb = layout::rect_telemetry_box();
    surf.fill_rounded_rect(tb, 5, BG_INSET);
    surf.draw_rounded_outline(tb, 5, BORDER_SUBTLE);

    fonts::draw_text(surf, font, Weight::Bold, 12, tb.left + 8, tb.top + 5, "ITEM TELEMETRY", TEXT_MUTED, tb);

    let metrics = [
        ("Rate", format_speed(item.speed_bps), if item.speed_bps > 0 { EMERALD } else { TEXT_MUTED }),
        ("Avg", format_speed(item.avg_speed_bps()), CYAN),
        ("Peak", format_speed(item.peak_bps), TEXT_BRIGHT),
        ("ETA", format_eta(item.remaining_bytes(), item.speed_bps), AMBER),
    ];
    for (i, (k, v, col)) in metrics.iter().enumerate() {
        let y = tb.top + 23 + (i as i32) * 18;
        fonts::draw_text(surf, font, Weight::Regular, 12, tb.left + 8, y, k, TEXT_DIM, tb);
        let vw = fonts::text_width(Weight::Bold, 12, v);
        fonts::draw_text(surf, font, Weight::Bold, 12, (tb.right - 8 - vw).max(tb.left + 48), y, v, *col, tb);
    }

    // Mini segment strip inside telemetry card
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        tb.left + 8,
        tb.top + 97,
        &format!("Segments ({})", item.segments.len()),
        TEXT_DIM,
        tb,
    );
    let seg_count = item.segments.len().max(1);
    let strip_x = tb.left + 8;
    let strip_w = tb.width() - 16;
    let gap = 2;
    let cell_w = ((strip_w - gap * (seg_count as i32 - 1)) / (seg_count as i32)).max(4);
    for (i, seg) in item.segments.iter().enumerate() {
        let x = strip_x + (i as i32) * (cell_w + gap);
        let cell = Rect::from_xywh(x, tb.top + 114, cell_w, 7);
        surf.fill_rect(cell, BG_PANEL);
        let fill = ((cell.width()) * (seg.percent() as i32)) / 100;
        if fill > 0 {
            let c = if seg.is_done() { CYAN } else { EMERALD };
            surf.fill_rect(Rect::from_xywh(cell.left, cell.top, fill, cell.height()), c);
        }
    }

    // Mini checksum line (with comfortable bottom padding inside telemetry box)
    let chk_col = match item.checksum_state {
        ChecksumState::Verified => EMERALD,
        ChecksumState::Mismatch => ROSE,
        ChecksumState::Unchecked => AMBER,
        ChecksumState::NoDigest => TEXT_DIM,
    };
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        tb.left + 8,
        tb.top + 126,
        &format!("SHA: {}", item.checksum_state.short_label()),
        chk_col,
        tb,
    );
}

fn paint_tab_segments(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    item: &DownloadItem,
) {
    let hdr_clip = Rect::new(178, 368, 802, 386);
    let done_segs = item.segments.iter().filter(|s| s.is_done()).count();
    let header_text = format!(
        "Multi-Connection Piece Map — {} / {} segments complete ({} split workers)",
        done_segs,
        item.segments.len(),
        item.connections
    );
    fonts::draw_text(surf, font, Weight::Bold, 12, 178, 369, &header_text, TEXT_BODY, hdr_clip);

    // 64-block contiguous aria2 piece map bar
    let map_rect = layout::rect_piece_map();
    surf.fill_rounded_rect(map_rect, 4, BG_INSET);
    surf.draw_rounded_outline(map_rect, 4, BORDER_SUBTLE);
    let total = item.total_bytes.max(1);
    let blocks: i32 = 64;
    let inner_w = map_rect.width() - 4;
    for b in 0..blocks {
        let bx0 = map_rect.left + 2 + (b * inner_w) / blocks;
        let bx1 = map_rect.left + 2 + ((b + 1) * inner_w) / blocks;
        let bw = (bx1 - bx0 - 1).max(2);
        let byte_pos = (total * (b as u64)) / (blocks as u64);
        let filled = item.segments.iter().any(|s| {
            byte_pos >= s.start_byte && byte_pos < s.start_byte.saturating_add(s.downloaded)
        });
        let active_seg = item.segments.iter().any(|s| {
            s.active && byte_pos >= s.start_byte && byte_pos < s.end_byte
        });
        let col = if filled {
            if item.status == DownloadStatus::Completed { CYAN } else { EMERALD }
        } else if active_seg {
            Color::rgb(26, 62, 68)
        } else {
            Color::rgb(22, 30, 44)
        };
        surf.fill_rect(Rect::from_xywh(bx0, map_rect.top + 2, bw, map_rect.height() - 4), col);
    }

    // Individual segment cards (2 cols for <=8 segments, 4 cols for 16 segments)
    let cols = if item.segments.len() > 8 { 4 } else { 2 };
    let max_cards = if cols == 4 { 16 } else { 8 };
    for (i, seg) in item.segments.iter().take(max_cards).enumerate() {
        let card = layout::rect_segment_card(i, cols);
        surf.fill_rounded_rect(card, 4, BG_INSET);
        surf.draw_rounded_outline(
            card,
            4,
            if seg.is_done() {
                CYAN_DARK
            } else if seg.active {
                EMERALD_DARK
            } else {
                BORDER_SUBTLE
            },
        );
        let pct = seg.percent();
        let tag = format!("C{:02}", seg.id);
        fonts::draw_text(surf, font, Weight::Bold, 12, card.left + 6, card.top + 6, &tag, TEXT_MUTED, card);

        if cols == 2 {
            let range_str = format!(
                "{}-{}",
                format_bytes_compact(seg.start_byte),
                format_bytes_compact(seg.end_byte)
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                card.left + 36,
                card.top + 6,
                &range_str,
                TEXT_DIM,
                Rect::new(card.left + 36, card.top, card.left + 132, card.bottom),
            );
            let bar = Rect::from_xywh(card.left + 134, card.top + 8, 108, 10);
            surf.fill_rounded_rect(bar, 3, BG_PANEL);
            let fw = (bar.width() * (pct as i32)) / 100;
            if fw > 0 {
                surf.fill_rounded_rect(
                    Rect::from_xywh(bar.left, bar.top, fw.max(3), bar.height()),
                    3,
                    if seg.is_done() { CYAN } else { EMERALD },
                );
            }
            let st_lbl = if seg.is_done() {
                "OK"
            } else if seg.active {
                "DL"
            } else {
                "--"
            };
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                card.right - 58,
                card.top + 6,
                &format!("{pct:3}% {st_lbl}"),
                if seg.is_done() { CYAN } else if seg.active { EMERALD } else { TEXT_DIM },
                card,
            );
        } else {
            let bar = Rect::from_xywh(card.left + 34, card.top + 8, card.width() - 74, 10);
            surf.fill_rounded_rect(bar, 3, BG_PANEL);
            let fw = (bar.width() * (pct as i32)) / 100;
            if fw > 0 {
                surf.fill_rounded_rect(
                    Rect::from_xywh(bar.left, bar.top, fw.max(2), bar.height()),
                    3,
                    if seg.is_done() { CYAN } else { EMERALD },
                );
            }
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                card.right - 36,
                card.top + 6,
                &format!("{pct:3}%"),
                if seg.is_done() { CYAN } else { EMERALD },
                card,
            );
        }
    }
}

fn paint_tab_checksum(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &QueueState,
    item: &DownloadItem,
    hover: Option<HitTarget>,
) {
    let top_clip = Rect::new(178, 368, 802, 390);
    let target_line = format!(
        "File: {}  ({}{})",
        item.save_path,
        format_bytes(item.downloaded_bytes),
        if item.saved_on_disk { " on disk" } else { " queued" }
    );
    let fitted = fit_text(Weight::Regular, 12, &target_line, top_clip.width());
    fonts::draw_text(surf, font, Weight::Regular, 12, 178, 372, &fitted, TEXT_BODY, top_clip);

    // Row 2: Computed SHA-256
    fonts::draw_text(surf, font, Weight::Bold, 12, 178, 400, "SHA:", TEXT_MUTED, Rect::new(178, 394, 214, 420));
    let comp_box = layout::rect_computed_sha_box();
    surf.fill_rounded_rect(comp_box, 5, BG_INSET);
    surf.draw_rounded_outline(comp_box, 5, BORDER_SUBTLE);
    let comp_inner = Rect::new(comp_box.left + 6, comp_box.top + 2, comp_box.right - 6, comp_box.bottom - 2);
    let comp_ty = comp_box.top + (comp_box.height() - FONT_H) / 2;
    if item.computed_sha256.is_empty() {
        surf.draw_text_8x16(
            font,
            comp_inner.left,
            comp_ty,
            "(not computed yet — click Verify Checksum or Fetch Live)",
            TEXT_DIM,
            None,
            comp_inner,
        );
    } else {
        surf.draw_text_8x16(
            font,
            comp_inner.left,
            comp_ty,
            &item.computed_sha256,
            EMERALD,
            None,
            comp_inner,
        );
    }
    draw_btn(
        surf,
        font,
        layout::rect_copy_sha_btn(),
        "Copy",
        BtnStyle::Neutral,
        hover == Some(HitTarget::CopySha),
    );

    // Row 3: Expected SHA-256 input
    fonts::draw_text(surf, font, Weight::Bold, 12, 178, 432, "Exp:", TEXT_MUTED, Rect::new(178, 426, 214, 452));
    draw_mono_input(
        surf,
        font,
        layout::rect_expected_sha_input(),
        &item.expected_sha256,
        "Click to type or paste 64-char expected SHA-256 hex...",
        state.focus == FocusField::ExpectedSha,
        state.sha_cursor,
        false,
    );
    draw_btn(
        surf,
        font,
        layout::rect_paste_sha_btn(),
        "Paste",
        BtnStyle::Neutral,
        hover == Some(HitTarget::PasteSha),
    );

    // Row 4: Action buttons & Verification Result Pill
    draw_btn(
        surf,
        font,
        layout::rect_verify_sha_btn(),
        "Verify Checksum",
        BtnStyle::Emerald,
        hover == Some(HitTarget::VerifyShaBtn),
    );
    draw_btn(
        surf,
        font,
        layout::rect_pin_sha_btn(),
        "Pin Expected",
        BtnStyle::Neutral,
        hover == Some(HitTarget::PinExpectedSha),
    );
    draw_btn(
        surf,
        font,
        layout::rect_clear_sha_btn(),
        "Clear Exp",
        BtnStyle::Neutral,
        hover == Some(HitTarget::ClearExpectedSha),
    );

    let (bbg, bbd, bfg) = match item.checksum_state {
        ChecksumState::Verified => (EMERALD_DARK, EMERALD, Color::rgb(230, 255, 242)),
        ChecksumState::Mismatch => (ROSE_DARK, ROSE, Color::rgb(255, 228, 234)),
        ChecksumState::Unchecked => (AMBER_DARK, AMBER, AMBER),
        ChecksumState::NoDigest => (BG_INSET, BORDER_SUBTLE, TEXT_MUTED),
    };
    draw_pill(surf, font, layout::rect_sha_badge(), item.checksum_state.label(), bbg, bbd, bfg);

    let hex_note = if item.expected_sha256.is_empty() {
        String::from("Tip: Hashes real local files under /home/.appdata/getflow/downloads/ (FIPS 180-4).")
    } else if is_valid_sha256_hex(&item.expected_sha256) {
        String::from("Expected SHA-256 format valid (64/64 hex) — click Verify Checksum.")
    } else {
        format!(
            "Expected SHA-256 incomplete ({}/64 hex characters).",
            item.expected_sha256.len()
        )
    };
    let note_clip = Rect::new(178, 498, 802, 520);
    let note_fit = fit_text(Weight::Regular, 12, &hex_note, note_clip.width());
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        178,
        500,
        &note_fit,
        TEXT_DIM,
        note_clip,
    );
}

fn paint_tab_details(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    item: &DownloadItem,
    hover: Option<HitTarget>,
) {
    let url_clip = Rect::new(178, 370, 718, 392);
    let url_line = fit_text(Weight::Regular, 12, &format!("URL: {}", item.url), url_clip.width());
    fonts::draw_text(surf, font, Weight::Regular, 12, 178, 373, &url_line, CYAN, url_clip);
    draw_btn(
        surf,
        font,
        layout::rect_copy_url_btn(),
        "Copy URL",
        BtnStyle::Neutral,
        hover == Some(HitTarget::CopyUrl),
    );

    let path_clip = Rect::new(178, 393, 802, 412);
    let path_line = fit_text(Weight::Regular, 12, &format!("Save Path: {}", item.save_path), path_clip.width());
    fonts::draw_text(surf, font, Weight::Regular, 12, 178, 394, &path_line, TEXT_BODY, path_clip);

    let http_str = if item.http_status > 0 {
        format!("HTTP {}", item.http_status)
    } else {
        String::from("Not fetched yet")
    };
    let meta_line = format!(
        "Transfer: {}  |  Splits: {}  |  Priority: {}  |  Progress: {} / {} ({}%)",
        http_str,
        item.connections,
        item.priority.label(),
        format_bytes(item.downloaded_bytes),
        format_bytes(item.total_bytes),
        item.percent()
    );
    let meta_clip = Rect::new(178, 412, 802, 430);
    let meta_fit = fit_text(Weight::Regular, 12, &meta_line, meta_clip.width());
    fonts::draw_text(surf, font, Weight::Regular, 12, 178, 413, &meta_fit, TEXT_MUTED, meta_clip);

    // Activity Log Box
    let log_box = layout::rect_log_box();
    surf.fill_rounded_rect(log_box, 5, BG_INSET);
    surf.draw_rounded_outline(log_box, 5, BORDER_SUBTLE);

    if item.logs.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            log_box.left + 8,
            log_box.top + 6,
            "(no activity log entries yet)",
            TEXT_DIM,
            log_box,
        );
    } else {
        let max_lines = 4usize;
        let start = item.logs.len().saturating_sub(max_lines);
        for (idx, line) in item.logs[start..].iter().enumerate() {
            let y = log_box.top + 6 + (idx as i32) * 18;
            let col = if line.contains("Error:") || line.contains("MISMATCH") {
                ROSE
            } else if line.contains("MATCH") || line.contains("Completed") || line.contains("[done]") {
                EMERALD
            } else {
                TEXT_BODY
            };
            let clipped = fit_text(Weight::Regular, 12, line, log_box.width() - 16);
            fonts::draw_text(surf, font, Weight::Regular, 12, log_box.left + 8, y, &clipped, col, log_box);
        }
    }
}

fn paint_status_bar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &QueueState) {
    let bar = layout::rect_status_bar();
    surf.fill_rect(bar, BG_HEADER);
    surf.fill_rect(Rect::from_xywh(bar.left, bar.top, bar.width(), 1), BORDER_SUBTLE);

    let left_clip = Rect::new(10, bar.top + 4, 636, bar.bottom - 2);
    let msg = fit_text(Weight::Regular, 12, &state.status_msg, left_clip.width());
    let msg_col = if state.status_msg.contains("MISMATCH") || state.status_msg.contains("failed") || state.status_msg.contains("Error") {
        ROSE
    } else if state.status_msg.contains("VERIFIED") || state.status_msg.contains("Saved") || state.status_msg.contains("Completed") {
        EMERALD
    } else {
        TEXT_BODY
    };
    fonts::draw_text(surf, font, Weight::Regular, 12, 12, bar.top + 6, &msg, msg_col, left_clip);

    let right_text = if state.dirty {
        "Queue: Unsaved * (Ctrl+S)"
    } else {
        "Queue: Persisted"
    };
    let rw = fonts::text_width(Weight::Bold, 12, right_text);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        (bar.right - 12 - rw).max(640),
        bar.top + 6,
        right_text,
        if state.dirty { AMBER } else { EMERALD },
        bar,
    );
}
