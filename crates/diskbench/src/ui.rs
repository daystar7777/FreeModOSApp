//! CrystalDiskMark-inspired dark-glass UI renderer for DiskBench (`no_std + alloc`, zero float).

use crate::engine::{
    format_delta_pct, format_iops, format_latency_us, format_mbps_x100, format_metric_primary,
    format_metric_secondary, format_u64_commas, layout, sem_id, AppState, DisplayUnit, Hit, Tab,
    TestKind, REFERENCE_TIERS, VISIBLE_HISTORY_ROWS, WIN_H, WIN_W,
};
use alloc::format;
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::{fonts, fonts::Weight, widgets};

// Cohesive high-contrast dark-glass DiskBench palette (matches DiskBench amber/cyan identity).
const BG_APP: Color = Color::rgb(15, 21, 33);
const BG_HEADER: Color = Color::rgb(20, 29, 46);
const BG_CARD: Color = Color::rgb(24, 34, 52);
const BG_CARD_ALT: Color = Color::rgb(29, 41, 62);
const BG_WELL: Color = Color::rgb(11, 16, 26);
const BG_TRACK: Color = Color::rgb(20, 29, 45);
const BG_STATUS: Color = Color::rgb(12, 17, 28);

const BORDER: Color = Color::rgb(46, 63, 92);
const BORDER_BRIGHT: Color = Color::rgb(78, 106, 148);
const GRID_LINE: Color = Color::rgb(35, 49, 72);

const INK_PRI: Color = Color::rgb(241, 246, 252);
const INK_SEC: Color = Color::rgb(186, 203, 224);
const INK_MUTED: Color = Color::rgb(134, 154, 184);
const INK_DARK: Color = Color::rgb(14, 20, 32);

const READ_HI: Color = Color::rgb(56, 189, 248);
const READ_LO: Color = Color::rgb(2, 132, 199);
const READ_SOFT: Color = Color::rgb(22, 62, 92);

const WRITE_HI: Color = Color::rgb(251, 191, 36);
const WRITE_LO: Color = Color::rgb(217, 119, 6);
const WRITE_SOFT: Color = Color::rgb(78, 52, 16);

const EMERALD: Color = Color::rgb(52, 211, 153);
const EMERALD_BG: Color = Color::rgb(16, 62, 50);
const DANGER_HI: Color = Color::rgb(244, 63, 94);
const DANGER_LO: Color = Color::rgb(190, 18, 60);
const VIOLET: Color = Color::rgb(167, 139, 250);

const BTN_TOP: Color = Color::rgb(34, 47, 70);
const BTN_BOT: Color = Color::rgb(26, 36, 55);
const BTN_HOV_TOP: Color = Color::rgb(46, 64, 96);
const BTN_HOV_BOT: Color = Color::rgb(35, 50, 76);

const CTA_TOP: Color = Color::rgb(245, 158, 11);
const CTA_BOT: Color = Color::rgb(180, 83, 9);
const CTA_HOV_TOP: Color = Color::rgb(251, 191, 36);
const CTA_HOV_BOT: Color = Color::rgb(217, 119, 6);
const FOCUS_RING: Color = Color::rgb(125, 211, 252);

#[inline]
fn draw_focus_ring(surf: &mut SurfaceMut<'_>, rect: Rect, radius: i32) {
    let outer = Rect::new(rect.left - 1, rect.top - 1, rect.right + 1, rect.bottom + 1);
    surf.draw_rounded_outline(outer, radius + 1, FOCUS_RING);
    surf.draw_rounded_outline(rect, radius, READ_HI);
}

#[inline]
fn text_cy(r: Rect) -> i32 {
    (r.top + r.bottom) / 2 - FONT_H / 2
}

fn draw_centered_text(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    rect: Rect,
    text: &str,
    ink: Color,
) {
    let w = fonts::text_width(weight, px, text);
    let x = rect.left + ((rect.width() - w) / 2).max(2);
    fonts::draw_text(surf, font, weight, px, x, text_cy(rect), text, ink, rect);
}

fn draw_right_text(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    rect: Rect,
    y_cell: i32,
    pad_right: i32,
    text: &str,
    ink: Color,
) {
    let w = fonts::text_width(weight, px, text);
    let x = (rect.right - pad_right - w).max(rect.left + 2);
    fonts::draw_text(surf, font, weight, px, x, y_cell, text, ink, rect);
}

fn draw_pill_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    hovered: bool,
    accent: bool,
    disabled: bool,
    focused: bool,
) {
    let (top, bot, border, ink) = if disabled {
        (BG_CARD, BG_CARD, BORDER, INK_MUTED)
    } else if accent {
        if hovered {
            (CTA_HOV_TOP, CTA_HOV_BOT, WRITE_HI, INK_DARK)
        } else {
            (CTA_TOP, CTA_BOT, WRITE_HI, INK_DARK)
        }
    } else if hovered {
        (BTN_HOV_TOP, BTN_HOV_BOT, BORDER_BRIGHT, INK_PRI)
    } else {
        (BTN_TOP, BTN_BOT, BORDER, INK_PRI)
    };
    surf.fill_rounded_vgrad(rect, 6, top, bot);
    surf.draw_rounded_outline(rect, 6, border);
    if focused {
        draw_focus_ring(surf, rect, 6);
    }
    draw_centered_text(
        surf,
        font,
        if accent { Weight::Bold } else { Weight::Regular },
        14,
        rect,
        label,
        ink,
    );
}

fn draw_stop_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    hovered: bool,
    focused: bool,
) {
    let top = if hovered { Color::rgb(251, 113, 133) } else { DANGER_HI };
    surf.fill_rounded_vgrad(rect, 6, top, DANGER_LO);
    surf.draw_rounded_outline(rect, 6, Color::rgb(253, 164, 175));
    if focused {
        draw_focus_ring(surf, rect, 6);
    }
    draw_centered_text(surf, font, Weight::Bold, 14, rect, "Stop", INK_PRI);
}

#[allow(clippy::too_many_arguments)]
fn draw_kv_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    k: &str,
    v: &str,
    hovered: bool,
    disabled: bool,
    focused: bool,
) {
    let (top, bot, border) = if disabled {
        (BG_CARD, BG_CARD, BORDER)
    } else if hovered {
        (BTN_HOV_TOP, BTN_HOV_BOT, BORDER_BRIGHT)
    } else {
        (BTN_TOP, BTN_BOT, BORDER)
    };
    surf.fill_rounded_vgrad(rect, 6, top, bot);
    surf.draw_rounded_outline(rect, 6, border);
    if focused {
        draw_focus_ring(surf, rect, 6);
    }
    let top_rect = Rect::new(rect.left + 8, rect.top + 2, rect.right - 6, rect.top + 17);
    let bot_rect = Rect::new(rect.left + 8, rect.top + 16, rect.right - 6, rect.bottom - 2);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        top_rect.left,
        text_cy(top_rect),
        k,
        INK_MUTED,
        top_rect,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        bot_rect.left,
        text_cy(bot_rect),
        v,
        if disabled { INK_MUTED } else { INK_PRI },
        bot_rect,
    );
}

fn draw_unit_switch(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &AppState) {
    let bar = layout::UNIT_BAR;
    surf.fill_rounded_rect(bar, 6, BG_WELL);
    surf.draw_rounded_outline(bar, 6, BORDER);
    for u in [DisplayUnit::Mbps, DisplayUnit::Iops, DisplayUnit::LatencyUs] {
        let seg = layout::unit_seg_rect(u);
        let active = state.config.unit == u;
        let hovered = state.hover == Some(Hit::UnitSeg(u));
        let seg_id = match u {
            DisplayUnit::Mbps => sem_id::UNIT_MBPS,
            DisplayUnit::Iops => sem_id::UNIT_IOPS,
            DisplayUnit::LatencyUs => sem_id::UNIT_LAT,
        };
        let focused = state.focused_node == Some(seg_id);
        let inner = Rect::new(seg.left + 2, seg.top + 2, seg.right - 2, seg.bottom - 2);
        if active {
            surf.fill_rounded_vgrad(inner, 4, READ_HI, READ_LO);
        } else if hovered {
            surf.fill_rounded_rect(inner, 4, BG_CARD_ALT);
        }
        if focused {
            surf.draw_rounded_outline(inner, 4, FOCUS_RING);
        }
        let lbl = match u {
            DisplayUnit::Mbps => "MB/s",
            DisplayUnit::Iops => "IOPS",
            DisplayUnit::LatencyUs => "Lat",
        };
        draw_centered_text(
            surf,
            font,
            if active { Weight::Bold } else { Weight::Regular },
            12,
            inner,
            lbl,
            if active { INK_DARK } else { INK_SEC },
        );
    }
}

pub fn paint(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &AppState, active: bool) {
    widgets::draw_window_frame(surf, font, "DiskBench  —  Storage Benchmark", active, true);

    // Fill crisp dark-glass client body.
    let body = Rect::new(1, crate::engine::TITLEBAR_H, WIN_W as i32 - 1, WIN_H as i32 - 1);
    surf.fill_rect(body, BG_APP);

    draw_header(surf, font, state);

    match state.tab {
        Tab::Benchmark => draw_benchmark_tab(surf, font, state),
        Tab::Charts => draw_charts_tab(surf, font, state),
        Tab::History => draw_history_tab(surf, font, state),
    }

    draw_status_bar(surf, font, state);
}

fn draw_header(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &AppState) {
    let hdr = layout::HEADER_BAR;
    surf.fill_rect(hdr, BG_HEADER);
    surf.fill_rect(Rect::new(hdr.left, hdr.bottom - 1, hdr.right, hdr.bottom), BORDER);

    for t in Tab::ALL {
        let r = layout::tab_rect(t);
        let selected = state.tab == t;
        let hovered = state.hover == Some(Hit::Tab(t));
        let tab_id = match t {
            Tab::Benchmark => sem_id::TAB_BENCH,
            Tab::Charts => sem_id::TAB_CHARTS,
            Tab::History => sem_id::TAB_HISTORY,
        };
        let focused = state.focused_node == Some(tab_id);
        if selected {
            surf.fill_rounded_rect(r, 6, BG_CARD_ALT);
            surf.draw_rounded_outline(r, 6, if focused { FOCUS_RING } else { READ_HI });
            // Active bottom accent bar
            surf.fill_rect(Rect::new(r.left + 10, r.bottom - 3, r.right - 10, r.bottom - 1), READ_HI);
        } else if hovered {
            surf.fill_rounded_rect(r, 6, BG_CARD);
            surf.draw_rounded_outline(r, 6, BORDER);
        } else if focused {
            surf.draw_rounded_outline(r, 6, FOCUS_RING);
        }
        draw_centered_text(
            surf,
            font,
            if selected { Weight::Bold } else { Weight::Regular },
            14,
            r,
            t.title(),
            if selected { INK_PRI } else { INK_MUTED },
        );
    }

    // Live Volume Badge on right of header
    let vb = layout::VOLUME_BADGE;
    let hovered = state.hover == Some(Hit::VolumeBadge);
    let vol_focused = state.focused_node == Some(sem_id::VOLUME_BTN);
    surf.fill_rounded_rect(vb, 6, BG_WELL);
    surf.draw_rounded_outline(vb, 6, if vol_focused { FOCUS_RING } else if hovered { READ_HI } else { BORDER });
    let dot_col = if state.volume.read_only {
        DANGER_HI
    } else if state.volume.live {
        EMERALD
    } else {
        WRITE_HI
    };
    surf.fill_circle(vb.left + 12, (vb.top + vb.bottom) / 2, 4, dot_col, vb);
    let vol_text = format!(
        "{} ({})  •  {} / {} MiB free",
        state.volume.mount,
        state.volume.fs_type,
        state.volume.free_mib(),
        state.volume.total_mib()
    );
    let txt_r = Rect::new(vb.left + 22, vb.top, vb.right - 8, vb.bottom);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        txt_r.left,
        text_cy(txt_r),
        &vol_text,
        INK_SEC,
        txt_r,
    );
}

fn draw_benchmark_tab(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &AppState) {
    // 1. Control toolbar
    let run_focused = state.focused_node == Some(sem_id::RUN_ALL);
    if state.progress.running {
        draw_stop_btn(surf, font, layout::RUN_ALL_BTN, state.hover == Some(Hit::RunAll), run_focused);
    } else {
        draw_pill_btn(
            surf,
            font,
            layout::RUN_ALL_BTN,
            "Run All",
            state.hover == Some(Hit::RunAll),
            true,
            false,
            run_focused,
        );
    }
    let disabled = state.progress.running;
    draw_kv_btn(
        surf,
        font,
        layout::PASSES_BTN,
        "PASSES",
        &format!("{}x", state.config.passes),
        state.hover == Some(Hit::PassesBtn),
        disabled,
        state.focused_node == Some(sem_id::PASSES),
    );
    draw_kv_btn(
        surf,
        font,
        layout::SIZE_BTN,
        "TEST SIZE",
        &format!("{} MiB", state.config.size_mib),
        state.hover == Some(Hit::SizeBtn),
        disabled,
        state.focused_node == Some(sem_id::SIZE),
    );
    draw_kv_btn(
        surf,
        font,
        layout::PATTERN_BTN,
        "PATTERN",
        state.config.pattern.label(),
        state.hover == Some(Hit::PatternBtn),
        disabled,
        state.focused_node == Some(sem_id::PATTERN),
    );
    draw_unit_switch(surf, font, state);
    draw_pill_btn(
        surf,
        font,
        layout::EXPORT_BTN,
        "Copy Report",
        state.hover == Some(Hit::ExportBtn),
        false,
        false,
        state.focused_node == Some(sem_id::EXPORT),
    );

    // 2. Column headers (y = 120..138)
    let hdr_y = 120;
    let clip_hdr = Rect::new(14, hdr_y, WIN_W as i32 - 14, hdr_y + 18);
    fonts::draw_text(surf, font, Weight::Bold, 12, 18, hdr_y + 1, "TEST PROFILE", INK_MUTED, clip_hdr);

    surf.fill_circle(184, hdr_y + 9, 4, READ_HI, clip_hdr);
    let r_hdr = format!("READ  ({})", state.config.unit.label());
    fonts::draw_text(surf, font, Weight::Bold, 12, 194, hdr_y + 1, &r_hdr, READ_HI, clip_hdr);

    surf.fill_circle(492, hdr_y + 9, 4, WRITE_HI, clip_hdr);
    let w_hdr = format!("WRITE  ({})", state.config.unit.label());
    fonts::draw_text(surf, font, Weight::Bold, 12, 502, hdr_y + 1, &w_hdr, WRITE_HI, clip_hdr);

    // Compute scale max across all 4 workloads for proportional bars.
    let scale_max = state.active_run.max_value(state.config.unit).max(100);

    // 3. The 4 CrystalDiskMark benchmark rows
    for kind in TestKind::ALL {
        let res = state.active_run.results[kind.index()];
        let is_active_row = state.progress.running && state.progress.active_test == Some(kind);

        // Left clickable profile trigger button
        let btn = layout::row_btn_rect(kind);
        let hovered = state.hover == Some(Hit::RunSingle(kind));
        let row_focused = state.focused_node == Some(sem_id::RUN_SEQ1M + kind.index() as u32);
        let (top, bot, border) = if is_active_row {
            (READ_SOFT, BG_CARD, READ_HI)
        } else if hovered || row_focused {
            (BTN_HOV_TOP, BTN_HOV_BOT, BORDER_BRIGHT)
        } else {
            (BG_CARD_ALT, BG_CARD, BORDER)
        };
        surf.fill_rounded_vgrad(btn, 6, top, bot);
        surf.draw_rounded_outline(btn, 6, border);
        if row_focused {
            draw_focus_ring(surf, btn, 6);
        }

        // Left colored accent stripe
        let stripe_col = if is_active_row {
            READ_HI
        } else if kind.is_random() {
            VIOLET
        } else {
            WRITE_HI
        };
        surf.fill_rounded_rect(
            Rect::from_xywh(btn.left + 4, btn.top + 8, 4, btn.height() - 16),
            2,
            stripe_col,
        );
        let title_r = Rect::new(btn.left + 15, btn.top + 5, btn.right - 26, btn.top + 27);
        let sub_r = Rect::new(btn.left + 15, btn.top + 27, btn.right - 8, btn.bottom - 5);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            16,
            title_r.left,
            text_cy(title_r),
            kind.short_name(),
            INK_PRI,
            title_r,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            sub_r.left,
            text_cy(sub_r),
            kind.sub_label(),
            INK_MUTED,
            sub_r,
        );
        // Right trigger badge ">" or active dot
        if is_active_row {
            surf.fill_circle(btn.right - 14, btn.top + 17, 4, EMERALD, btn);
        } else {
            let play_r = Rect::new(btn.right - 22, btn.top + 6, btn.right - 6, btn.top + 26);
            draw_centered_text(surf, font, Weight::Bold, 12, play_r, ">", INK_MUTED);
        }

        // Read metric box
        let read_r = layout::row_read_rect(kind);
        let active_read = is_active_row && !state.progress.is_write;
        draw_metric_card(
            surf,
            font,
            read_r,
            res.read,
            state.config.unit,
            scale_max,
            READ_HI,
            READ_LO,
            active_read,
            state.progress.phase_pct,
        );

        // Write metric box
        let write_r = layout::row_write_rect(kind);
        let active_write = is_active_row && state.progress.is_write;
        draw_metric_card(
            surf,
            font,
            write_r,
            res.write,
            state.config.unit,
            scale_max,
            WRITE_HI,
            WRITE_LO,
            active_write,
            state.progress.phase_pct,
        );
    }

    // 4. Lower Split Dashboard
    draw_bench_chart_card(surf, font, state);
    draw_bench_health_card(surf, font, state);
}

#[allow(clippy::too_many_arguments)]
fn draw_metric_card(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    metric: crate::engine::IoMetric,
    unit: DisplayUnit,
    scale_max: u64,
    bar_hi: Color,
    bar_lo: Color,
    is_active_phase: bool,
    phase_pct: u32,
) {
    surf.fill_rounded_rect(rect, 6, BG_WELL);
    surf.draw_rounded_outline(rect, 6, if is_active_phase { bar_hi } else { BORDER });

    let (val_str, suffix) = format_metric_primary(metric, unit);
    let val_clip = Rect::new(rect.left + 10, rect.top + 2, rect.left + 150, rect.top + 32);
    let end_x = fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        20,
        val_clip.left,
        text_cy(val_clip),
        &val_str,
        if metric.is_measured() { INK_PRI } else { INK_MUTED },
        val_clip,
    );
    let suffix_end = fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        end_x + 5,
        rect.top + 11,
        suffix,
        INK_MUTED,
        Rect::new(end_x + 2, rect.top + 2, rect.right - 8, rect.top + 32),
    );

    // Secondary telemetry right-aligned on top row (clipped safely away from primary readout)
    let sec = if is_active_phase {
        format!("Testing {phase_pct}%...")
    } else {
        format_metric_secondary(metric, unit)
    };
    let sec_clip = Rect::new(
        (suffix_end + 6).min(rect.right - 20),
        rect.top + 2,
        rect.right - 2,
        rect.top + 32,
    );
    draw_right_text(
        surf,
        font,
        Weight::Regular,
        12,
        sec_clip,
        rect.top + 10,
        8,
        &sec,
        if is_active_phase { bar_hi } else { INK_MUTED },
    );

    // Bottom horizontal bar track
    let track = Rect::new(rect.left + 10, rect.bottom - 14, rect.right - 10, rect.bottom - 6);
    surf.fill_rounded_rect(track, 4, BG_TRACK);

    let fill_w = if is_active_phase {
        ((track.width() as u64 * phase_pct as u64) / 100) as i32
    } else if metric.is_measured() && scale_max > 0 {
        let v = metric.value_for_unit(unit);
        ((track.width() as u128 * v as u128) / (scale_max as u128))
            .clamp(4, track.width() as u128) as i32
    } else {
        0
    };
    if fill_w > 0 {
        let fill = Rect::from_xywh(track.left, track.top, fill_w.min(track.width()), track.height());
        surf.fill_rounded_vgrad(fill, 4, bar_hi, bar_lo);
    }
}

fn draw_bench_chart_card(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &AppState) {
    let card = layout::BENCH_CHART_CARD;
    surf.fill_rounded_rect(card, 8, BG_CARD);
    surf.draw_rounded_outline(card, 8, BORDER);

    let title = format!("WORKLOAD CHART  ({})", state.config.unit.label());
    let hdr_r = Rect::new(card.left + 12, card.top + 6, card.right - 120, card.top + 24);
    fonts::draw_text(surf, font, Weight::Bold, 12, hdr_r.left, text_cy(hdr_r), &title, INK_SEC, hdr_r);

    // Legend
    surf.fill_circle(card.right - 114, card.top + 15, 4, READ_HI, card);
    fonts::draw_text(surf, font, Weight::Regular, 12, card.right - 106, card.top + 7, "Read", INK_MUTED, card);
    surf.fill_circle(card.right - 56, card.top + 15, 4, WRITE_HI, card);
    fonts::draw_text(surf, font, Weight::Regular, 12, card.right - 48, card.top + 7, "Write", INK_MUTED, card);

    // Plot area
    let plot = Rect::new(card.left + 54, card.top + 30, card.right - 14, card.bottom - 24);
    surf.fill_rounded_rect(plot, 4, BG_WELL);

    let max_val = state.active_run.max_value(state.config.unit).max(100);
    // 3 horizontal gridlines (100%, 50%, 0%)
    for (step, frac_num) in [(0, 2u64), (1, 1), (2, 0)] {
        let gy = plot.top + 8 + ((plot.height() - 16) * step) / 2;
        surf.fill_rect(Rect::new(plot.left + 1, gy, plot.right - 1, gy + 1), GRID_LINE);
        let gv = (max_val * frac_num) / 2;
        let lbl = match state.config.unit {
            DisplayUnit::Mbps => format!("{}", gv / 100),
            DisplayUnit::Iops => format_iops(gv),
            DisplayUnit::LatencyUs => format!("{gv}"),
        };
        let lr = Rect::new(card.left + 4, gy - 8, plot.left - 4, gy + 8);
        draw_right_text(surf, font, Weight::Regular, 12, lr, gy - 8, 2, &lbl, INK_MUTED);
    }

    // 4 paired vertical bars
    let group_w = plot.width() / 4;
    let bar_w = 24;
    let usable_h = (plot.height() - 16).max(8);
    let base_y = plot.bottom - 8;

    for (i, kind) in TestKind::ALL.iter().enumerate() {
        let gx = plot.left + (i as i32) * group_w + group_w / 2;
        let res = state.active_run.results[kind.index()];
        let rv = res.read.value_for_unit(state.config.unit);
        let wv = res.write.value_for_unit(state.config.unit);

        let rh = if rv > 0 {
            ((usable_h as u128 * rv as u128) / max_val as u128).clamp(3, usable_h as u128) as i32
        } else {
            0
        };
        let wh = if wv > 0 {
            ((usable_h as u128 * wv as u128) / max_val as u128).clamp(3, usable_h as u128) as i32
        } else {
            0
        };

        if rh > 0 {
            let rbar = Rect::from_xywh(gx - bar_w - 3, base_y - rh, bar_w, rh);
            surf.fill_rounded_vgrad(rbar, 3, READ_HI, READ_LO);
        }
        if wh > 0 {
            let wbar = Rect::from_xywh(gx + 3, base_y - wh, bar_w, wh);
            surf.fill_rounded_vgrad(wbar, 3, WRITE_HI, WRITE_LO);
        }

        // X-axis label
        let xl = Rect::new(gx - group_w / 2, plot.bottom + 2, gx + group_w / 2, card.bottom - 2);
        draw_centered_text(surf, font, Weight::Regular, 12, xl, kind.short_name(), INK_SEC);
    }
}

fn draw_bench_health_card(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &AppState) {
    let card = layout::BENCH_HEALTH_CARD;
    surf.fill_rounded_rect(card, 8, BG_CARD);
    surf.draw_rounded_outline(card, 8, BORDER);

    // Header + Live/Sample badge
    let hdr_r = Rect::new(card.left + 12, card.top + 6, card.right - 108, card.top + 24);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        hdr_r.left,
        text_cy(hdr_r),
        "STORAGE INDEX",
        INK_SEC,
        hdr_r,
    );
    let badge = Rect::from_xywh(card.right - 102, card.top + 6, 90, 18);
    let (b_bg, b_fg, b_txt) = if state.progress.running {
        (READ_SOFT, READ_HI, "RUNNING")
    } else if state.active_run.is_real {
        (EMERALD_BG, EMERALD, "REAL RUN")
    } else {
        (WRITE_SOFT, WRITE_HI, "SAMPLE REF")
    };
    surf.fill_rounded_rect(badge, 4, b_bg);
    draw_centered_text(surf, font, Weight::Bold, 12, badge, b_txt, b_fg);

    // Big Composite Score + Tier
    let score_str = format_u64_commas(state.active_run.composite_score() as u64);
    let sc_r = Rect::new(card.left + 12, card.top + 26, card.left + 132, card.top + 60);
    let end_x = fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        24,
        sc_r.left,
        text_cy(sc_r),
        &score_str,
        INK_PRI,
        sc_r,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        end_x + 4,
        card.top + 38,
        "pts",
        INK_MUTED,
        card,
    );

    let tier_r = Rect::new(card.left + 136, card.top + 28, card.right - 10, card.top + 46);
    draw_right_text(
        surf,
        font,
        Weight::Bold,
        12,
        tier_r,
        text_cy(tier_r),
        2,
        state.active_run.storage_tier(),
        READ_HI,
    );
    let run_r = Rect::new(card.left + 130, card.top + 45, card.right - 10, card.top + 62);
    draw_right_text(
        surf,
        font,
        Weight::Regular,
        12,
        run_r,
        text_cy(run_r),
        2,
        &state.active_run.label,
        INK_MUTED,
    );

    // Divider
    surf.fill_rect(Rect::new(card.left + 12, card.top + 66, card.right - 12, card.top + 67), BORDER);

    // Volume Capacity Gauge
    let cap_lbl = format!(
        "Volume {}  ({} KiB cluster)",
        state.volume.label,
        (state.volume.cluster_bytes / 1024).max(1)
    );
    let cap_clip = Rect::new(card.left + 12, card.top + 70, card.right - 74, card.top + 88);
    fonts::draw_text(surf, font, Weight::Regular, 12, cap_clip.left, card.top + 72, &cap_lbl, INK_SEC, cap_clip);
    let pct = state.volume.used_pct();
    draw_right_text(
        surf,
        font,
        Weight::Bold,
        12,
        card,
        card.top + 72,
        12,
        &format!("{pct}% used"),
        INK_MUTED,
    );
    let gauge = Rect::new(card.left + 12, card.top + 92, card.right - 12, card.top + 102);
    surf.fill_rounded_rect(gauge, 4, BG_WELL);
    let used_w = ((gauge.width() as u32 * pct) / 100) as i32;
    if used_w > 0 {
        let gcol = if pct > 85 { DANGER_HI } else { READ_HI };
        surf.fill_rounded_rect(Rect::from_xywh(gauge.left, gauge.top, used_w.max(4), gauge.height()), 4, gcol);
    }

    // Bottom overall progress bar or integrity summary
    if state.progress.running {
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            card.left + 12,
            card.top + 111,
            &format!("Overall Progress: {}%", state.progress.overall_pct),
            EMERALD,
            card,
        );
        let ptrack = Rect::new(card.left + 12, card.top + 131, card.right - 12, card.top + 141);
        surf.fill_rounded_rect(ptrack, 4, BG_WELL);
        let pw = ((ptrack.width() as u32 * state.progress.overall_pct) / 100) as i32;
        if pw > 0 {
            surf.fill_rounded_rect(Rect::from_xywh(ptrack.left, ptrack.top, pw.max(4), ptrack.height()), 4, EMERALD);
        }
    } else {
        let cap_str = format!(
            "Used: {} MiB  •  Free: {} MiB",
            state.volume.used_mib(),
            state.volume.free_mib()
        );
        fonts::draw_text(surf, font, Weight::Regular, 12, card.left + 12, card.top + 111, &cap_str, INK_MUTED, card);
        let ver_str = if state.active_run.verified {
            "Integrity: Verified  •  Temp File Clean"
        } else {
            "Integrity: Read Verification Mismatch"
        };
        let ver_col = if state.active_run.verified { EMERALD } else { DANGER_HI };
        fonts::draw_text(surf, font, Weight::Regular, 12, card.left + 12, card.top + 130, ver_str, ver_col, card);
    }
}

fn draw_charts_tab(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &AppState) {
    let base = state.baseline_run();
    // Sub-toolbar
    draw_kv_btn(
        surf,
        font,
        layout::CHARTS_BASELINE_BTN,
        "COMPARE BASELINE  [B]",
        &format!("vs {}", base.label),
        state.hover == Some(Hit::CycleBaseline),
        state.history.is_empty(),
        state.focused_node == Some(sem_id::CHARTS_BASELINE),
    );
    draw_pill_btn(
        surf,
        font,
        layout::CHARTS_EXPORT_BTN,
        "Copy Report",
        state.hover == Some(Hit::ExportBtn),
        false,
        false,
        state.focused_node == Some(sem_id::EXPORT),
    );
    draw_unit_switch(surf, font, state);
    let run_focused = state.focused_node == Some(sem_id::RUN_ALL);
    if state.progress.running {
        draw_stop_btn(surf, font, layout::CHARTS_RUN_BTN, state.hover == Some(Hit::RunAll), run_focused);
    } else {
        draw_pill_btn(
            surf,
            font,
            layout::CHARTS_RUN_BTN,
            "Run All",
            state.hover == Some(Hit::RunAll),
            true,
            false,
            run_focused,
        );
    }

    // 1. Main Comparison Grouped Bar Chart
    let main = layout::CHARTS_MAIN_CARD;
    surf.fill_rounded_rect(main, 8, BG_CARD);
    surf.draw_rounded_outline(main, 8, BORDER);

    let title = format!(
        "ACTIVE ({})  vs  BASELINE ({})   [{}]",
        state.active_run.label,
        base.label,
        state.config.unit.label()
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        main.left + 14,
        main.top + 8,
        &title,
        INK_PRI,
        Rect::new(main.left + 12, main.top + 4, main.right - 220, main.top + 26),
    );

    // Legend
    surf.fill_rect(Rect::from_xywh(main.right - 210, main.top + 11, 10, 8), READ_HI);
    fonts::draw_text(surf, font, Weight::Regular, 12, main.right - 196, main.top + 8, "Act R", INK_MUTED, main);
    surf.fill_rect(Rect::from_xywh(main.right - 154, main.top + 11, 10, 8), WRITE_HI);
    fonts::draw_text(surf, font, Weight::Regular, 12, main.right - 140, main.top + 8, "Act W", INK_MUTED, main);
    surf.fill_rect(Rect::from_xywh(main.right - 96, main.top + 11, 10, 8), BORDER_BRIGHT);
    fonts::draw_text(surf, font, Weight::Regular, 12, main.right - 82, main.top + 8, "Base R/W", INK_MUTED, main);

    let plot = Rect::new(main.left + 62, main.top + 32, main.right - 16, main.bottom - 26);
    surf.fill_rounded_rect(plot, 6, BG_WELL);

    let max_val = state
        .active_run
        .max_value(state.config.unit)
        .max(base.max_value(state.config.unit))
        .max(100);

    for (step, num) in [(0, 2u64), (1, 1), (2, 0)] {
        let gy = plot.top + 18 + ((plot.height() - 26) * step) / 2;
        surf.fill_rect(Rect::new(plot.left + 1, gy, plot.right - 1, gy + 1), GRID_LINE);
        let gv = (max_val * num) / 2;
        let lbl = match state.config.unit {
            DisplayUnit::Mbps => format!("{}", gv / 100),
            DisplayUnit::Iops => format_iops(gv),
            DisplayUnit::LatencyUs => format!("{gv}"),
        };
        let lr = Rect::new(main.left + 4, gy - 8, plot.left - 4, gy + 8);
        draw_right_text(surf, font, Weight::Regular, 12, lr, gy - 8, 2, &lbl, INK_MUTED);
    }

    let group_w = plot.width() / 4;
    let bar_w = 22;
    let usable_h = (plot.height() - 28).max(10);
    let base_y = plot.bottom - 8;
    let base_r_col = Color::rgb(72, 102, 132);
    let base_w_col = Color::rgb(112, 92, 62);

    for (i, kind) in TestKind::ALL.iter().enumerate() {
        let cx = plot.left + (i as i32) * group_w + group_w / 2;
        let ar = state.active_run.results[kind.index()].read.value_for_unit(state.config.unit);
        let aw = state.active_run.results[kind.index()].write.value_for_unit(state.config.unit);
        let br = base.results[kind.index()].read.value_for_unit(state.config.unit);
        let bw = base.results[kind.index()].write.value_for_unit(state.config.unit);

        let bar_h = |v: u64| -> i32 {
            if v == 0 {
                0
            } else {
                ((usable_h as u128 * v as u128) / max_val as u128).clamp(3, usable_h as u128) as i32
            }
        };

        let xs = [cx - 48, cx - 23, cx + 2, cx + 27];
        let hs = [bar_h(ar), bar_h(br), bar_h(aw), bar_h(bw)];
        if hs[0] > 0 {
            surf.fill_rounded_vgrad(Rect::from_xywh(xs[0], base_y - hs[0], bar_w, hs[0]), 3, READ_HI, READ_LO);
        }
        if hs[1] > 0 {
            surf.fill_rounded_rect(Rect::from_xywh(xs[1], base_y - hs[1], bar_w, hs[1]), 3, base_r_col);
        }
        if hs[2] > 0 {
            surf.fill_rounded_vgrad(Rect::from_xywh(xs[2], base_y - hs[2], bar_w, hs[2]), 3, WRITE_HI, WRITE_LO);
        }
        if hs[3] > 0 {
            surf.fill_rounded_rect(Rect::from_xywh(xs[3], base_y - hs[3], bar_w, hs[3]), 3, base_w_col);
        }

        // Delta badge above bar group (lower latency is better; higher MB/s & IOPS is better)
        let delta = format_delta_pct(ar, br);
        let lower_is_better = state.config.unit == DisplayUnit::LatencyUs;
        let d_col = if delta.starts_with('+') {
            if lower_is_better { DANGER_HI } else { EMERALD }
        } else if delta.starts_with('-') {
            if lower_is_better { EMERALD } else { DANGER_HI }
        } else {
            INK_MUTED
        };
        let dr = Rect::new(cx - 50, plot.top + 1, cx + 50, plot.top + 17);
        draw_centered_text(surf, font, Weight::Bold, 12, dr, &format!("R {delta}"), d_col);

        let xl = Rect::new(cx - group_w / 2, plot.bottom + 2, cx + group_w / 2, main.bottom - 2);
        draw_centered_text(surf, font, Weight::Bold, 12, xl, kind.short_name(), INK_SEC);
    }

    // 2. Bottom Left: Latency & IOPS Profile Table
    let lc = layout::CHARTS_LAT_CARD;
    surf.fill_rounded_rect(lc, 8, BG_CARD);
    surf.draw_rounded_outline(lc, 8, BORDER);
    fonts::draw_text(surf, font, Weight::Bold, 12, lc.left + 12, lc.top + 8, "LATENCY & IOPS BREAKDOWN", INK_SEC, lc);

    let th_y = lc.top + 30;
    surf.fill_rect(Rect::new(lc.left + 8, th_y, lc.right - 8, th_y + 22), BG_WELL);
    fonts::draw_text(surf, font, Weight::Bold, 12, lc.left + 14, th_y + 3, "TEST", INK_MUTED, lc);
    fonts::draw_text(surf, font, Weight::Bold, 12, lc.left + 86, th_y + 3, "R LAT", READ_HI, lc);
    fonts::draw_text(surf, font, Weight::Bold, 12, lc.left + 162, th_y + 3, "W LAT", WRITE_HI, lc);
    fonts::draw_text(surf, font, Weight::Bold, 12, lc.left + 240, th_y + 3, "R IOPS", READ_HI, lc);
    fonts::draw_text(surf, font, Weight::Bold, 12, lc.left + 314, th_y + 3, "W IOPS", WRITE_HI, lc);

    for (i, kind) in TestKind::ALL.iter().enumerate() {
        let ry = th_y + 26 + (i as i32) * 33;
        let row_r = Rect::new(lc.left + 8, ry, lc.right - 8, ry + 29);
        if i % 2 == 0 {
            surf.fill_rounded_rect(row_r, 4, BG_CARD_ALT);
        }
        let res = state.active_run.results[kind.index()];
        fonts::draw_text(surf, font, Weight::Bold, 12, lc.left + 14, text_cy(row_r), kind.short_name(), INK_PRI, row_r);
        fonts::draw_text(surf, font, Weight::Regular, 12, lc.left + 86, text_cy(row_r), &format_latency_us(res.read.avg_lat_us), INK_SEC, row_r);
        fonts::draw_text(surf, font, Weight::Regular, 12, lc.left + 162, text_cy(row_r), &format_latency_us(res.write.avg_lat_us), INK_SEC, row_r);
        fonts::draw_text(surf, font, Weight::Regular, 12, lc.left + 240, text_cy(row_r), &format_iops(res.read.iops), INK_PRI, row_r);
        fonts::draw_text(surf, font, Weight::Regular, 12, lc.left + 314, text_cy(row_r), &format_iops(res.write.iops), INK_PRI, row_r);
    }

    // 3. Bottom Right: Reference Storage Tier Ladder (SEQ1M Read in MB/s, or RND4K Read in IOPS/Lat mode)
    let tc = layout::CHARTS_TIER_CARD;
    surf.fill_rounded_rect(tc, 8, BG_CARD);
    surf.draw_rounded_outline(tc, 8, BORDER);
    let show_rnd4k = state.config.unit != DisplayUnit::Mbps;
    let ladder_title = if show_rnd4k {
        "RND4K READ vs STORAGE TIERS"
    } else {
        "SEQ1M READ vs STORAGE TIERS"
    };
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        tc.left + 12,
        tc.top + 8,
        ladder_title,
        INK_SEC,
        tc,
    );

    let active_val = if show_rnd4k {
        state.active_run.results[2].read.mbps_x100
    } else {
        state.active_run.results[0].read.mbps_x100
    };
    let tier_val = |idx: usize| -> u64 {
        if show_rnd4k {
            REFERENCE_TIERS[idx].rnd4k_read_x100
        } else {
            REFERENCE_TIERS[idx].seq1m_read_x100
        }
    };
    let scale = active_val
        .max(tier_val(0))
        .max(tier_val(1))
        .max(tier_val(2))
        .max(tier_val(3))
        .max(1);
    let mut rows: [(&str, u64, bool); 5] = [
        ("This Run", active_val, true),
        (REFERENCE_TIERS[0].name, tier_val(0), false),
        (REFERENCE_TIERS[1].name, tier_val(1), false),
        (REFERENCE_TIERS[2].name, tier_val(2), false),
        (REFERENCE_TIERS[3].name, tier_val(3), false),
    ];
    // Sort descending so ladder reads cleanly fastest -> slowest.
    rows.sort_by(|a, b| b.1.cmp(&a.1));

    for (i, (name, mb100, is_curr)) in rows.iter().enumerate() {
        let ry = tc.top + 32 + (i as i32) * 32;
        let lbl_r = Rect::new(tc.left + 12, ry, tc.left + 132, ry + 24);
        fonts::draw_text(
            surf,
            font,
            if *is_curr { Weight::Bold } else { Weight::Regular },
            12,
            lbl_r.left,
            text_cy(lbl_r),
            name,
            if *is_curr { WRITE_HI } else { INK_SEC },
            lbl_r,
        );
        let track = Rect::new(tc.left + 134, ry + 6, tc.right - 98, ry + 18);
        surf.fill_rounded_rect(track, 4, BG_WELL);
        let bw = if *mb100 > 0 {
            ((track.width() as u128 * (*mb100 as u128)) / scale as u128).clamp(4, track.width() as u128) as i32
        } else {
            0
        };
        if bw > 0 {
            let fill = Rect::from_xywh(track.left, track.top, bw, track.height());
            if *is_curr {
                surf.fill_rounded_vgrad(fill, 4, WRITE_HI, WRITE_LO);
            } else {
                surf.fill_rounded_vgrad(fill, 4, READ_HI, READ_LO);
            }
        }
        let vr = Rect::new(tc.right - 94, ry, tc.right - 10, ry + 24);
        let vtxt = if show_rnd4k {
            format!("{} MB/s", format_mbps_x100(*mb100))
        } else {
            format!("{} MB/s", mb100 / 100)
        };
        draw_right_text(
            surf,
            font,
            if *is_curr { Weight::Bold } else { Weight::Regular },
            12,
            vr,
            text_cy(vr),
            2,
            &vtxt,
            if *is_curr { INK_PRI } else { INK_MUTED },
        );
    }
}

fn draw_history_tab(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &AppState) {
    let has_hist = !state.history.is_empty();
    let can_del = state.history.len() > 1;
    // Action toolbar
    draw_pill_btn(
        surf,
        font,
        layout::HIST_LOAD_BTN,
        "Load View",
        state.hover == Some(Hit::HistoryLoad),
        false,
        !has_hist,
        state.focused_node == Some(sem_id::HIST_LOAD),
    );
    draw_pill_btn(
        surf,
        font,
        layout::HIST_BASE_BTN,
        "Baseline",
        state.hover == Some(Hit::HistorySetBaseline),
        false,
        !has_hist,
        state.focused_node == Some(sem_id::HIST_BASE),
    );
    draw_pill_btn(
        surf,
        font,
        layout::HIST_DEL_BTN,
        "Delete",
        state.hover == Some(Hit::HistoryDelete),
        false,
        !can_del,
        state.focused_node == Some(sem_id::HIST_DEL),
    );
    draw_pill_btn(
        surf,
        font,
        layout::HIST_EXPORT_BTN,
        "Export",
        state.hover == Some(Hit::HistoryExport),
        false,
        !has_hist,
        state.focused_node == Some(sem_id::HIST_EXPORT),
    );
    draw_pill_btn(
        surf,
        font,
        layout::HIST_PRESETS_BTN,
        "Restore Refs",
        state.hover == Some(Hit::HistoryRestorePresets),
        false,
        false,
        state.focused_node == Some(sem_id::HIST_PRESETS),
    );

    // Live History Filter Textbox (Ctrl+F)
    let fbox = layout::HIST_FILTER_BOX;
    let filter_focused = state.focused_node == Some(sem_id::HIST_FILTER);
    let filter_hovered = matches!(
        state.hover,
        Some(Hit::HistoryFilter) | Some(Hit::HistoryFilterClear)
    );
    surf.fill_rounded_rect(fbox, 6, BG_WELL);
    surf.draw_rounded_outline(
        fbox,
        6,
        if filter_focused {
            READ_HI
        } else if filter_hovered {
            BORDER_BRIGHT
        } else {
            BORDER
        },
    );
    if filter_focused {
        draw_focus_ring(surf, fbox, 6);
    }
    let ftxt_clip = Rect::new(
        fbox.left + 8,
        fbox.top + 2,
        if state.history_filter.is_empty() {
            fbox.right - 8
        } else {
            layout::HIST_FILTER_CLEAR.left - 4
        },
        fbox.bottom - 2,
    );
    if state.history_filter.is_empty() {
        let placeholder = if filter_focused {
            "Type to filter...|"
        } else {
            "Filter (Ctrl+F)..."
        };
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            ftxt_clip.left,
            text_cy(ftxt_clip),
            placeholder,
            if filter_focused { INK_SEC } else { INK_MUTED },
            ftxt_clip,
        );
    } else {
        let disp = if filter_focused {
            format!("{}|", state.history_filter)
        } else {
            state.history_filter.clone()
        };
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            ftxt_clip.left,
            text_cy(ftxt_clip),
            &disp,
            INK_PRI,
            ftxt_clip,
        );
        let clr = layout::HIST_FILTER_CLEAR;
        let clr_hov = state.hover == Some(Hit::HistoryFilterClear);
        surf.fill_rounded_rect(clr, 4, if clr_hov { BG_CARD_ALT } else { BG_CARD });
        draw_centered_text(surf, font, Weight::Bold, 12, clr, "x", INK_SEC);
    }

    let run_focused = state.focused_node == Some(sem_id::RUN_ALL);
    if state.progress.running {
        draw_stop_btn(surf, font, layout::HIST_RUN_BTN, state.hover == Some(Hit::RunAll), run_focused);
    } else {
        draw_pill_btn(
            surf,
            font,
            layout::HIST_RUN_BTN,
            "Run All",
            state.hover == Some(Hit::RunAll),
            true,
            false,
            run_focused,
        );
    }

    // History table card
    let tbl = layout::HIST_TABLE_CARD;
    surf.fill_rounded_rect(tbl, 8, BG_CARD);
    surf.draw_rounded_outline(tbl, 8, BORDER);

    // Table header row
    let th = layout::HIST_TABLE_HEADER;
    surf.fill_rounded_rect(th, 4, BG_WELL);
    fonts::draw_text(surf, font, Weight::Bold, 12, tbl.left + 14, text_cy(th), "TYPE", INK_MUTED, th);
    fonts::draw_text(surf, font, Weight::Bold, 12, tbl.left + 68, text_cy(th), "RUN LABEL", INK_MUTED, th);
    fonts::draw_text(surf, font, Weight::Bold, 12, tbl.left + 236, text_cy(th), "CONFIG", INK_MUTED, th);
    fonts::draw_text(surf, font, Weight::Bold, 12, tbl.left + 356, text_cy(th), "SEQ1M R/W", READ_HI, th);
    fonts::draw_text(surf, font, Weight::Bold, 12, tbl.left + 516, text_cy(th), "RND4K R/W", WRITE_HI, th);
    fonts::draw_text(surf, font, Weight::Bold, 12, tbl.left + 668, text_cy(th), "SCORE", INK_MUTED, th);

    let filtered = state.filtered_history_indices();
    let can_up = state.history_scroll > 0;
    let can_down = state.history_scroll + VISIBLE_HISTORY_ROWS < filtered.len();

    // Scroll buttons + subtle scrollbar track
    draw_pill_btn(
        surf,
        font,
        layout::HIST_SCROLL_UP,
        "^",
        state.hover == Some(Hit::HistoryScrollUp),
        false,
        !can_up,
        state.focused_node == Some(sem_id::HIST_SCROLL_UP),
    );
    draw_pill_btn(
        surf,
        font,
        layout::HIST_SCROLL_DOWN,
        "v",
        state.hover == Some(Hit::HistoryScrollDown),
        false,
        !can_down,
        state.focused_node == Some(sem_id::HIST_SCROLL_DOWN),
    );
    let sb_track = Rect::new(761, 148, 771, 357);
    surf.fill_rounded_rect(sb_track, 4, BG_WELL);
    if !filtered.is_empty() {
        let total = filtered.len().max(1);
        let vis_frac = VISIBLE_HISTORY_ROWS.min(total);
        let thumb_h = ((sb_track.height() as usize * vis_frac) / total).max(20) as i32;
        let max_scroll = total.saturating_sub(VISIBLE_HISTORY_ROWS);
        let travel = (sb_track.height() - thumb_h).max(0);
        let thumb_y = if max_scroll == 0 {
            sb_track.top
        } else {
            sb_track.top + ((travel as usize * state.history_scroll) / max_scroll) as i32
        };
        let thumb = Rect::from_xywh(sb_track.left + 2, thumb_y, sb_track.width() - 4, thumb_h);
        surf.fill_rounded_rect(thumb, 3, BORDER_BRIGHT);
    }

    if filtered.is_empty() {
        let empty_r = Rect::new(tbl.left + 20, tbl.top + 80, tbl.right - 46, tbl.top + 130);
        draw_centered_text(
            surf,
            font,
            Weight::Regular,
            14,
            empty_r,
            "No saved runs match filter  •  Press Esc to clear",
            INK_MUTED,
        );
    }

    for vis in 0..VISIBLE_HISTORY_ROWS {
        let pos = state.history_scroll + vis;
        let Some(&idx) = filtered.get(pos) else {
            break;
        };
        let run = &state.history[idx];
        let rr = layout::hist_row_rect(vis);
        let selected = idx == state.selected_history;
        let hovered = state.hover == Some(Hit::HistoryRow(pos));
        let row_focused = state.focused_node == Some(sem_id::HIST_ROW_BASE + vis as u32);
        let is_base = idx == state.baseline_idx;

        if selected {
            surf.fill_rounded_rect(rr, 5, READ_SOFT);
            surf.draw_rounded_outline(rr, 5, if row_focused { FOCUS_RING } else { READ_HI });
        } else if hovered {
            surf.fill_rounded_rect(rr, 5, BG_CARD_ALT);
        } else if vis % 2 == 1 {
            surf.fill_rounded_rect(rr, 5, Color::rgb(20, 29, 44));
        }
        if row_focused && !selected {
            surf.draw_rounded_outline(rr, 5, FOCUS_RING);
        }

        // Tag pill
        let tag = Rect::from_xywh(rr.left + 6, rr.top + 5, 44, 17);
        if run.is_real {
            surf.fill_rounded_rect(tag, 3, EMERALD_BG);
            draw_centered_text(surf, font, Weight::Bold, 12, tag, "REAL", EMERALD);
        } else {
            surf.fill_rounded_rect(tag, 3, WRITE_SOFT);
            draw_centered_text(surf, font, Weight::Bold, 12, tag, "REF", WRITE_HI);
        }

        let lbl = if is_base {
            format!("[B] {}", run.label)
        } else {
            run.label.clone()
        };
        let lbl_clip = Rect::new(tbl.left + 66, rr.top, tbl.left + 230, rr.bottom);
        fonts::draw_text(
            surf,
            font,
            if selected { Weight::Bold } else { Weight::Regular },
            12,
            lbl_clip.left,
            text_cy(rr),
            &lbl,
            if selected { INK_PRI } else { INK_SEC },
            lbl_clip,
        );

        let cfg = format!("{}M {}x {}", run.size_mib, run.passes, run.pattern.short());
        fonts::draw_text(surf, font, Weight::Regular, 12, tbl.left + 236, text_cy(rr), &cfg, INK_MUTED, rr);

        let s1 = format!(
            "{} / {}",
            format_mbps_x100(run.results[0].read.mbps_x100),
            format_mbps_x100(run.results[0].write.mbps_x100)
        );
        fonts::draw_text(surf, font, Weight::Regular, 12, tbl.left + 356, text_cy(rr), &s1, INK_PRI, rr);

        let r4 = format!(
            "{} / {}",
            format_mbps_x100(run.results[2].read.mbps_x100),
            format_mbps_x100(run.results[2].write.mbps_x100)
        );
        fonts::draw_text(surf, font, Weight::Regular, 12, tbl.left + 516, text_cy(rr), &r4, INK_SEC, rr);

        let sc = format_u64_commas(run.composite_score() as u64);
        fonts::draw_text(surf, font, Weight::Bold, 12, tbl.left + 668, text_cy(rr), &sc, WRITE_HI, rr);
    }

    // Selected run detail card
    let dc = layout::HIST_DETAIL_CARD;
    surf.fill_rounded_rect(dc, 8, BG_CARD);
    surf.draw_rounded_outline(dc, 8, BORDER);

    if let Some(run) = state.history.get(state.selected_history) {
        let hdr = format!(
            "SELECTED: {}   •   {}   •   {} MiB x {} pass(es)   •   Score {} pts ({})",
            run.label,
            run.timestamp,
            run.size_mib,
            run.passes,
            format_u64_commas(run.composite_score() as u64),
            run.storage_tier()
        );
        let hdr_clip = Rect::new(dc.left + 12, dc.top + 4, dc.right - 12, dc.top + 26);
        fonts::draw_text(surf, font, Weight::Bold, 12, hdr_clip.left, dc.top + 8, &hdr, INK_PRI, hdr_clip);

        let col_w = (dc.width() - 24) / 4;
        for (i, kind) in TestKind::ALL.iter().enumerate() {
            let box_r = Rect::from_xywh(dc.left + 12 + (i as i32) * col_w, dc.top + 32, col_w - 8, 84);
            surf.fill_rounded_rect(box_r, 6, BG_WELL);
            surf.draw_rounded_outline(box_r, 6, BORDER);
            let res = run.results[kind.index()];
            fonts::draw_text(surf, font, Weight::Bold, 12, box_r.left + 8, box_r.top + 6, kind.short_name(), INK_PRI, box_r);
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                box_r.left + 8,
                box_r.top + 25,
                &format!("R: {} MB/s", format_mbps_x100(res.read.mbps_x100)),
                READ_HI,
                box_r,
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                box_r.left + 8,
                box_r.top + 44,
                &format!("W: {} MB/s", format_mbps_x100(res.write.mbps_x100)),
                WRITE_HI,
                box_r,
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                box_r.left + 8,
                box_r.top + 63,
                &format!("IOPS {}/{}", format_iops(res.read.iops), format_iops(res.write.iops)),
                INK_MUTED,
                box_r,
            );
        }
    }
}

fn draw_status_bar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &AppState) {
    let sb = layout::STATUS_BAR;
    surf.fill_rect(sb, BG_STATUS);
    surf.fill_rect(Rect::new(sb.left, sb.top, sb.right, sb.top + 1), BORDER);

    let hints = match state.tab {
        Tab::Benchmark => "[Space] Run  [1-4] Test  [U] Unit  [Tab] View",
        Tab::Charts => "[B] Baseline  [U] Unit  [Ctrl+S] Save  [Tab] View",
        Tab::History => "[Up/Dn] Row  [Enter] Load  [Ctrl+F] Filter  [Tab] View",
    };
    let hints_w = fonts::text_width(Weight::Regular, 12, hints);
    let msg_right = (sb.right - hints_w - 22).max(sb.left + 120);
    let msg_clip = Rect::new(sb.left + 12, sb.top + 2, msg_right, sb.bottom - 1);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        msg_clip.left,
        text_cy(msg_clip),
        &state.status_msg,
        if state.progress.running { EMERALD } else { INK_SEC },
        msg_clip,
    );

    draw_right_text(surf, font, Weight::Regular, 12, sb, text_cy(sb), 12, hints, INK_MUTED);
}
