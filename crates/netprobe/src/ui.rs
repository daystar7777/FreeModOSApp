//! High-contrast dark-glass `uitk` renderer for NetProbe.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::fonts::{self, Weight};
use uitk::{desktop_theme, widgets};

use crate::engine::{
    compute_latency_stats, format_count, format_ipv4, lookup_service, AppState, AppTab,
    FocusField, PortCategory, PortState, ProbeProto, ScanFilter, TlsKind, CIDR_PRESETS,
    QUICK_PREFIXES, SCAN_PROFILES, SERVICE_TABLE,
};
use crate::layout::{self, HitTarget};

const EMERALD: Color = Color::rgb(52, 211, 153);
const EMERALD_BG: Color = Color::rgb(16, 62, 52);
const SKY: Color = Color::rgb(56, 189, 248);
const SKY_BG: Color = Color::rgb(20, 56, 86);
const AMBER: Color = Color::rgb(251, 191, 36);
const AMBER_BG: Color = Color::rgb(72, 52, 18);
const CORAL: Color = Color::rgb(251, 113, 133);
const CORAL_BG: Color = Color::rgb(76, 26, 38);
const VIOLET: Color = Color::rgb(167, 139, 250);
const VIOLET_BG: Color = Color::rgb(54, 38, 86);

struct PaletteColors {
    bar: Color,
    surface: Color,
    raised: Color,
    inset: Color,
    line: Color,
    text: Color,
    muted: Color,
    accent: Color,
    selection: Color,
    on_selection: Color,
    danger: Color,
}

fn palette() -> PaletteColors {
    let theme = desktop_theme();
    let p = theme.palette();
    let c = Color::from_xrgb_u32;
    PaletteColors {
        bar: c(p.bar),
        surface: c(p.surface),
        raised: c(p.raised),
        inset: c(p.inset),
        line: c(p.line),
        text: c(p.text),
        muted: c(p.muted),
        accent: c(p.accent),
        selection: c(p.selection),
        on_selection: c(p.on_selection),
        danger: c(p.danger),
    }
}

fn draw_card(surf: &mut SurfaceMut<'_>, rect: Rect, fill: Color, border: Color) {
    surf.fill_rounded_rect(rect, 6, fill);
    surf.draw_rounded_outline(rect, 6, border);
}

#[allow(clippy::too_many_arguments)]
fn draw_chip(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    active: bool,
    hovered: bool,
    pal: &PaletteColors,
) {
    let (bg, border, fg) = if active {
        (pal.selection, pal.accent, pal.on_selection)
    } else if hovered {
        (pal.raised, pal.accent, pal.text)
    } else {
        (pal.inset, pal.line, pal.muted)
    };
    surf.fill_rounded_rect(rect, 5, bg);
    surf.draw_rounded_outline(rect, 5, border);
    let tw = fonts::text_width(Weight::Regular, 12, label);
    let tx = rect.left + ((rect.width() - tw) / 2).max(2);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    let clip = Rect::new(rect.left + 2, rect.top, rect.right - 2, rect.bottom);
    fonts::draw_text(
        surf,
        font,
        if active { Weight::Bold } else { Weight::Regular },
        12,
        tx,
        ty,
        label,
        fg,
        clip,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_badge(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    bg: Color,
    fg: Color,
    border: Color,
) {
    surf.fill_rounded_rect(rect, 4, bg);
    surf.draw_rounded_outline(rect, 4, border);
    let tw = fonts::text_width(Weight::Bold, 12, label);
    let tx = rect.left + ((rect.width() - tw) / 2).max(2);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    let clip = Rect::new(rect.left + 2, rect.top, rect.right - 2, rect.bottom);
    fonts::draw_text(surf, font, Weight::Bold, 12, tx, ty, label, fg, clip);
}

#[allow(clippy::too_many_arguments)]
fn draw_input(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    text: &str,
    placeholder: &str,
    focused: bool,
    cursor: usize,
    pal: &PaletteColors,
) {
    surf.fill_rounded_rect(rect, 5, if focused { pal.raised } else { pal.inset });
    surf.draw_rounded_outline(rect, 5, if focused { SKY } else { pal.line });
    if focused {
        let inner_ring = Rect::new(rect.left + 1, rect.top + 1, rect.right - 1, rect.bottom - 1);
        surf.draw_rounded_outline(inner_ring, 4, SKY);
        surf.fill_rect(Rect::from_xywh(rect.left + 2, rect.top + 5, 2, rect.height() - 10), SKY);
    }
    let inner = Rect::new(rect.left + 8, rect.top + 2, rect.right - 8, rect.bottom - 2);
    let ty = rect.top + (rect.height() - FONT_H) / 2;

    if text.is_empty() && !focused {
        fonts::draw_text(surf, font, Weight::Regular, 12, inner.left, ty, placeholder, pal.muted, inner);
    } else {
        // Horizontal scroll so cursor is always visible for long URLs (UTF-8 boundary safe)
        let max_chars = ((inner.width() - 4) / 8).max(4) as usize;
        let mut cur = cursor.min(text.len());
        while cur > 0 && !text.is_char_boundary(cur) {
            cur -= 1;
        }
        let mut start = if focused && cur > max_chars {
            cur - max_chars
        } else {
            0
        };
        while start < text.len() && !text.is_char_boundary(start) {
            start += 1;
        }
        let visible = &text[start..];
        surf.draw_text_8x16(font, inner.left, ty, visible, pal.text, None, inner);
        if focused {
            let caret_x = inner.left + ((cur.saturating_sub(start)) as i32) * 8;
            if caret_x >= inner.left && caret_x < inner.right {
                surf.fill_rect(Rect::from_xywh(caret_x, rect.top + 6, 2, rect.height() - 12), SKY);
            }
        }
    }
}

fn draw_dashed_hline(surf: &mut SurfaceMut<'_>, x0: i32, x1: i32, y: i32, color: Color, clip: Rect) {
    if y < clip.top || y >= clip.bottom {
        return;
    }
    let mut x = x0.max(clip.left);
    let end = x1.min(clip.right);
    while x < end {
        let seg = (x + 4).min(end);
        surf.fill_rect(Rect::new(x, y, seg, y + 1), color);
        x += 8;
    }
}

fn draw_line(surf: &mut SurfaceMut<'_>, mut x0: i32, mut y0: i32, x1: i32, y1: i32, color: Color, clip: Rect) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    for _ in 0..1200 {
        if clip.contains_point(x0, y0) {
            surf.put_rgb(x0, y0, color);
            if clip.contains_point(x0, y0 + 1) {
                surf.put_rgb(x0, y0 + 1, color);
            }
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

fn rtt_color(ms: u32, ok: bool) -> Color {
    if !ok {
        CORAL
    } else if ms < 40 {
        EMERALD
    } else if ms < 100 {
        SKY
    } else if ms < 250 {
        AMBER
    } else {
        CORAL
    }
}

fn proto_colors(p: ProbeProto) -> (Color, Color) {
    match p {
        ProbeProto::Https => (VIOLET_BG, VIOLET),
        ProbeProto::Http => (SKY_BG, SKY),
        ProbeProto::Tcp => (EMERALD_BG, EMERALD),
    }
}

pub fn paint(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active: bool,
    state: &AppState,
    hover: Option<HitTarget>,
) {
    let pal = palette();
    widgets::draw_window_frame(
        surf,
        font,
        "NetProbe — Network Diagnostics Suite",
        active,
        true,
    );
    // Fill client body with themed surface
    surf.fill_rect(
        Rect::new(1, layout::TITLEBAR_H, (layout::WIDTH as i32) - 1, (layout::HEIGHT as i32) - 1),
        pal.surface,
    );

    draw_topbar(surf, font, state, hover, &pal);
    draw_sidebar(surf, font, state, hover, &pal);

    draw_card(surf, layout::WORKSPACE_RECT, pal.bar, pal.line);
    match state.tab {
        AppTab::Latency => draw_latency_tab(surf, font, state, hover, &pal),
        AppTab::Scanner => draw_scanner_tab(surf, font, state, hover, &pal),
        AppTab::Cidr => draw_cidr_tab(surf, font, state, hover, &pal),
        AppTab::Reference => draw_reference_tab(surf, font, state, hover, &pal),
    }

    draw_statusbar(surf, font, state, &pal);
}

fn draw_topbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    hover: Option<HitTarget>,
    pal: &PaletteColors,
) {
    surf.fill_rect(layout::TOPBAR_RECT, pal.bar);
    surf.fill_rect(
        Rect::new(1, layout::TOPBAR_RECT.bottom - 1, (layout::WIDTH as i32) - 1, layout::TOPBAR_RECT.bottom),
        pal.line,
    );

    for i in 0..4 {
        let tab = AppTab::from_idx(i);
        let r = layout::tab_rect(i);
        let is_active = state.tab == tab;
        let is_hover = hover == Some(HitTarget::Tab(i));
        let (bg, border, fg) = if is_active {
            (pal.selection, pal.accent, pal.on_selection)
        } else if is_hover {
            (pal.raised, pal.accent, pal.text)
        } else {
            (pal.surface, pal.line, pal.muted)
        };
        surf.fill_rounded_rect(r, 6, bg);
        surf.draw_rounded_outline(r, 6, border);
        let label = tab.label();
        let tw = fonts::text_width(if is_active { Weight::Bold } else { Weight::Regular }, 14, label);
        let tx = r.left + ((r.width() - tw) / 2).max(4);
        let ty = r.top + (r.height() - FONT_H) / 2;
        fonts::draw_text(
            surf,
            font,
            if is_active { Weight::Bold } else { Weight::Regular },
            14,
            tx,
            ty,
            label,
            fg,
            r,
        );
    }

    // Mode pill: BUSY / LIVE / READY
    if state.busy_label.is_some() {
        draw_badge(surf, font, layout::BADGE_RECT, "PROBING", AMBER_BG, AMBER, AMBER);
    } else if state.live_probes_run > 0 || state.nic.is_some() {
        draw_badge(surf, font, layout::BADGE_RECT, "LIVE", EMERALD_BG, EMERALD, EMERALD);
    } else {
        draw_badge(surf, font, layout::BADGE_RECT, "OFFLINE", SKY_BG, SKY, SKY);
    }

    draw_action_btn(
        surf,
        font,
        layout::BTN_NIC_INFO,
        "NIC Info",
        false,
        hover == Some(HitTarget::NicInfo),
        pal,
    );
    draw_action_btn(
        surf,
        font,
        layout::BTN_COPY,
        "Copy",
        false,
        hover == Some(HitTarget::CopyReport),
        pal,
    );
    draw_action_btn(
        surf,
        font,
        layout::BTN_SAVE,
        if state.dirty { "Save*" } else { "Save" },
        state.dirty,
        hover == Some(HitTarget::SaveState),
        pal,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_action_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    primary: bool,
    hovered: bool,
    pal: &PaletteColors,
) {
    let (bg, border, fg) = if primary {
        (pal.selection, pal.accent, pal.on_selection)
    } else if hovered {
        (pal.raised, SKY, pal.text)
    } else {
        (pal.raised, pal.line, pal.text)
    };
    surf.fill_rounded_rect(rect, 5, bg);
    surf.draw_rounded_outline(rect, 5, border);
    let tw = fonts::text_width(if primary { Weight::Bold } else { Weight::Regular }, 12, label);
    let tx = rect.left + ((rect.width() - tw) / 2).max(2);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(
        surf,
        font,
        if primary { Weight::Bold } else { Weight::Regular },
        12,
        tx,
        ty,
        label,
        fg,
        Rect::new(rect.left + 2, rect.top, rect.right - 2, rect.bottom),
    );
}

fn draw_sidebar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    hover: Option<HitTarget>,
    pal: &PaletteColors,
) {
    draw_card(surf, layout::SIDEBAR_RECT, pal.bar, pal.line);

    let hdr_clip = Rect::new(18, 86, 194, 106);
    fonts::draw_text(surf, font, Weight::Bold, 12, 20, 88, "TARGETS", pal.muted, hdr_clip);
    let cnt = if state.targets.len() > layout::SIDEBAR_VISIBLE_ROWS {
        let first = state.sidebar_scroll + 1;
        let last = (state.sidebar_scroll + layout::SIDEBAR_VISIBLE_ROWS).min(state.targets.len());
        format!("{first}-{last}/{}", state.targets.len())
    } else {
        format!("{}", state.targets.len())
    };
    let badge_w = if state.targets.len() > layout::SIDEBAR_VISIBLE_ROWS { 54 } else { 30 };
    draw_badge(
        surf,
        font,
        Rect::from_xywh(192 - badge_w, 86, badge_w, 18),
        &cnt,
        pal.inset,
        SKY,
        pal.line,
    );

    let start = state.sidebar_scroll;
    for vis_i in 0..layout::SIDEBAR_VISIBLE_ROWS {
        let idx = start + vis_i;
        let Some(t) = state.targets.get(idx) else {
            break;
        };
        let r = layout::sidebar_row_rect(vis_i);
        let selected = idx == state.selected_target;
        let hovered = hover == Some(HitTarget::SidebarTarget(vis_i));
        let (bg, border) = if selected {
            (pal.raised, SKY)
        } else if hovered {
            (pal.surface, pal.line)
        } else {
            (pal.inset, pal.bar)
        };
        surf.fill_rounded_rect(r, 5, bg);
        surf.draw_rounded_outline(r, 5, border);
        if selected {
            surf.fill_rect(Rect::from_xywh(r.left + 1, r.top + 6, 3, r.height() - 12), SKY);
        }

        let st = compute_latency_stats(&t.samples);
        let dot_col = if st.ok_count > 0 {
            rtt_color(st.avg_ms, true)
        } else if !t.samples.is_empty() {
            CORAL
        } else {
            pal.muted
        };
        surf.fill_circle(r.left + 12, r.top + 13, 4, dot_col, r);

        let name_clip = Rect::new(r.left + 21, r.top + 2, r.right - 46, r.top + 20);
        fonts::draw_text(
            surf,
            font,
            if selected { Weight::Bold } else { Weight::Regular },
            12,
            r.left + 21,
            r.top + 4,
            &t.name,
            pal.text,
            name_clip,
        );

        let rtt_lbl = t.avg_rtt_label();
        let rw = fonts::text_width(Weight::Bold, 12, &rtt_lbl);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            r.right - rw - 6,
            r.top + 4,
            &rtt_lbl,
            dot_col,
            Rect::new(r.right - 52, r.top + 2, r.right - 4, r.top + 20),
        );

        let sub = format!("{} • {} open", t.proto.as_str(), t.open_ports_count());
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            r.left + 21,
            r.top + 20,
            &sub,
            pal.muted,
            Rect::new(r.left + 21, r.top + 18, r.right - 6, r.bottom - 2),
        );
    }

    draw_action_btn(
        surf,
        font,
        layout::BTN_ADD_TARGET,
        "+ Add",
        false,
        hover == Some(HitTarget::AddTarget),
        pal,
    );
    draw_action_btn(
        surf,
        font,
        layout::BTN_DEL_TARGET,
        "Remove",
        false,
        hover == Some(HitTarget::DeleteTarget),
        pal,
    );

    // Session / NIC Telemetry Summary Card
    let tc = layout::TELEMETRY_CARD_RECT;
    draw_card(surf, tc, pal.inset, pal.line);
    let tc_clip = Rect::new(tc.left + 8, tc.top + 4, tc.right - 8, tc.bottom - 4);
    fonts::draw_text(surf, font, Weight::Bold, 12, tc.left + 8, tc.top + 6, "HOST NIC & SESSION", SKY, tc_clip);

    if let Some(nic) = &state.nic {
        let l1 = format!("IP: {}", nic.cidr_string());
        let l2 = format!("GW: {}", format_ipv4(nic.gw));
        let l3 = format!("DNS: {}", format_ipv4(nic.dns));
        fonts::draw_text(surf, font, Weight::Regular, 12, tc.left + 8, tc.top + 24, &l1, EMERALD, tc_clip);
        fonts::draw_text(surf, font, Weight::Regular, 12, tc.left + 8, tc.top + 42, &l2, pal.text, tc_clip);
        fonts::draw_text(surf, font, Weight::Regular, 12, tc.left + 8, tc.top + 60, &l3, pal.muted, tc_clip);
    } else {
        let open_total: usize = state.targets.iter().map(|t| t.open_ports_count()).sum();
        let l1 = "NIC: click NIC Info";
        let l2 = format!("Live probes: {}", state.live_probes_run);
        let l3 = format!("Catalog open: {} ports", open_total);
        fonts::draw_text(surf, font, Weight::Regular, 12, tc.left + 8, tc.top + 24, l1, pal.muted, tc_clip);
        fonts::draw_text(surf, font, Weight::Regular, 12, tc.left + 8, tc.top + 42, &l2, pal.text, tc_clip);
        fonts::draw_text(surf, font, Weight::Regular, 12, tc.left + 8, tc.top + 60, &l3, EMERALD, tc_clip);
    }
}

// =========================================================================
// Tab 0: Latency Probe (Trippy-inspired sparkline + telemetry)
// =========================================================================

fn draw_latency_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    hover: Option<HitTarget>,
    pal: &PaletteColors,
) {
    let (pbg, pfg) = proto_colors(state.probe_proto);
    draw_badge(
        surf,
        font,
        layout::PROBE_PROTO_BTN,
        state.probe_proto.as_str(),
        pbg,
        pfg,
        if hover == Some(HitTarget::ProbeCycleProto) { pal.text } else { pfg },
    );

    draw_input(
        surf,
        font,
        layout::PROBE_TARGET_INPUT,
        &state.probe_input,
        "https://example.com/ or host:port",
        state.focus == FocusField::ProbeTarget,
        state.cursor,
        pal,
    );

    draw_action_btn(
        surf,
        font,
        layout::PROBE_RUN_BTN,
        "Probe Live",
        true,
        hover == Some(HitTarget::ProbeRunLive),
        pal,
    );
    draw_action_btn(
        surf,
        font,
        layout::PROBE_CLEAR_BTN,
        "Clear",
        false,
        hover == Some(HitTarget::ProbeClear),
        pal,
    );

    let target = state.current_target();
    let stats = compute_latency_stats(&target.samples);

    // 4 KPI Cards
    let avg_main = if stats.ok_count > 0 { format!("{} ms", stats.avg_ms) } else { "--".into() };
    let avg_sub = if stats.ok_count > 0 { format!("Last: {} ms", stats.last_ms) } else { "No OK samples".into() };
    draw_kpi_card(
        surf,
        font,
        layout::kpi_card_rect(0),
        "AVG LATENCY",
        &avg_main,
        &avg_sub,
        rtt_color(stats.avg_ms, stats.ok_count > 0),
        pal,
    );

    let mm_main = if stats.ok_count > 0 {
        format!("{} / {} ms", stats.min_ms, stats.max_ms)
    } else {
        "--".into()
    };
    let mm_sub = format!("Spread: {} ms", stats.max_ms.saturating_sub(stats.min_ms));
    draw_kpi_card(surf, font, layout::kpi_card_rect(1), "MIN / MAX", &mm_main, &mm_sub, SKY, pal);

    let p95_main = if stats.ok_count > 0 { format!("{} ms", stats.p95_ms) } else { "--".into() };
    let p95_sub = format!("Jitter: +-{} ms", stats.jitter_ms);
    draw_kpi_card(surf, font, layout::kpi_card_rect(2), "P95 / JITTER", &p95_main, &p95_sub, VIOLET, pal);

    let ok_pct = 100u32.saturating_sub(stats.loss_pct);
    let reach_main = if stats.total > 0 { format!("{ok_pct}%") } else { "--".into() };
    let reach_sub = format!("{}/{} ({}% loss)", stats.ok_count, stats.total, stats.loss_pct);
    let reach_col = if stats.total == 0 {
        pal.muted
    } else if stats.loss_pct == 0 {
        EMERALD
    } else if stats.loss_pct <= 25 {
        AMBER
    } else {
        CORAL
    };
    draw_kpi_card(surf, font, layout::kpi_card_rect(3), "REACHABILITY", &reach_main, &reach_sub, reach_col, pal);

    // Sparkline & Bar Chart Card
    let cc = layout::CHART_CARD_RECT;
    draw_card(surf, cc, pal.inset, pal.line);

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        cc.left + 10,
        cc.top + 6,
        "RTT LATENCY SPARKLINE (ms)",
        pal.text,
        Rect::new(cc.left + 8, cc.top + 2, cc.left + 230, cc.top + 24),
    );

    // Selected sample pill on top right of chart
    if let Some(sel) = state.selected_sample.and_then(|i| target.samples.get(i)) {
        let info = if sel.ok {
            format!(
                "#{} {}  DNS {}ms  Conn {}ms  Tot {}ms",
                sel.seq, sel.status_label, sel.dns_ms, sel.connect_ms, sel.total_ms
            )
        } else {
            format!("#{} {}  ({})", sel.seq, sel.status_label, sel.resolved_ip)
        };
        let iw = fonts::text_width(Weight::Regular, 12, &info);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            (cc.right - iw - 10).max(cc.left + 232),
            cc.top + 6,
            &info,
            if sel.ok { SKY } else { CORAL },
            Rect::new(cc.left + 232, cc.top + 2, cc.right - 8, cc.top + 24),
        );
    }

    let plot = layout::CHART_PLOT_RECT;
    surf.fill_rect(plot, Color::rgb(10, 16, 26));
    surf.draw_rect_outline(plot, pal.line, 1);

    let total_samples = target.samples.len();
    let window_start = total_samples.saturating_sub(layout::CHART_MAX_BARS);
    let shown = &target.samples[window_start..];

    let max_val = shown
        .iter()
        .filter(|s| s.ok)
        .map(|s| s.total_ms)
        .max()
        .unwrap_or(50)
        .max(20);
    // Round scale ceiling up cleanly
    let y_max = ((max_val + 19) / 20) * 20;
    let y_mid = y_max / 2;

    // Gridlines and Y-axis ticks
    let tick_clip = Rect::new(cc.left + 4, plot.top - 4, plot.left - 3, plot.bottom + 8);
    let top_lbl = format!("{y_max}");
    let mid_lbl = format!("{y_mid}");
    fonts::draw_text(surf, font, Weight::Regular, 12, cc.left + 8, plot.top - 4, &top_lbl, pal.muted, tick_clip);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        cc.left + 8,
        plot.top + plot.height() / 2 - 8,
        &mid_lbl,
        pal.muted,
        tick_clip,
    );
    fonts::draw_text(surf, font, Weight::Regular, 12, cc.left + 16, plot.bottom - 12, "0", pal.muted, tick_clip);

    let grid_col = Color::rgb(34, 48, 68);
    draw_dashed_hline(surf, plot.left + 1, plot.right - 1, plot.top + plot.height() / 2, grid_col, plot);
    draw_dashed_hline(surf, plot.left + 1, plot.right - 1, plot.top + plot.height() / 4, grid_col, plot);
    draw_dashed_hline(surf, plot.left + 1, plot.right - 1, plot.top + (plot.height() * 3) / 4, grid_col, plot);

    // Average line
    if stats.ok_count > 0 {
        let avg_y = plot.bottom - 3 - ((stats.avg_ms.min(y_max) as i32) * (plot.height() - 10)) / (y_max as i32);
        draw_dashed_hline(surf, plot.left + 2, plot.right - 2, avg_y, AMBER, plot);
    }

    if shown.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            14,
            plot.left + 120,
            plot.top + 42,
            "No samples yet — click 'Probe Live' to measure RTT",
            pal.muted,
            plot,
        );
    } else {
        let mut pts: Vec<(i32, i32, Color)> = Vec::with_capacity(shown.len());
        for (bar_i, s) in shown.iter().enumerate() {
            let slot = layout::chart_bar_slot(bar_i, shown.len());
            let abs_idx = window_start + bar_i;
            let is_sel = state.selected_sample == Some(abs_idx);
            let is_hov = hover == Some(HitTarget::ChartSample(bar_i));

            if is_sel || is_hov {
                surf.fill_rect_alpha(slot.intersect(plot), SKY, if is_sel { 36 } else { 20 });
            }

            let cx = (slot.left + slot.right) / 2;
            let col = rtt_color(s.total_ms, s.ok);
            if s.ok {
                let h = (((s.total_ms.min(y_max) as i32) * (plot.height() - 12)) / (y_max as i32)).max(4);
                let top_y = plot.bottom - 2 - h;
                let bw = (slot.width() - 10).clamp(8, 22);
                let bx = cx - bw / 2;
                let bar_rect = Rect::new(bx, top_y, bx + bw, plot.bottom - 2).intersect(plot);
                surf.fill_rect_alpha(bar_rect, col, if is_sel { 180 } else { 110 });
                surf.fill_rect(Rect::new(bx, top_y, bx + bw, (top_y + 2).min(plot.bottom - 2)), col);
                pts.push((cx, top_y, col));
            } else {
                // Timeout / failure marker column
                let bar_rect = Rect::new(cx - 5, plot.bottom - 18, cx + 5, plot.bottom - 2).intersect(plot);
                surf.fill_rect_alpha(bar_rect, CORAL, 140);
                fonts::draw_text(surf, font, Weight::Bold, 12, cx - 3, plot.bottom - 20, "x", CORAL, plot);
            }
        }

        // Connected sparkline polyline + vertex circles
        for pair in pts.windows(2) {
            let (x0, y0, _) = pair[0];
            let (x1, y1, _) = pair[1];
            draw_line(surf, x0, y0, x1, y1, SKY, plot);
        }
        for &(cx, cy, col) in &pts {
            surf.fill_circle(cx, cy, 3, col, plot);
        }
    }

    // Chart legend footer
    let leg_y = cc.bottom - 20;
    let leg_clip = Rect::new(cc.left + 8, cc.bottom - 22, cc.right - 8, cc.bottom - 2);
    surf.fill_circle(cc.left + 16, leg_y + 8, 4, EMERALD, leg_clip);
    fonts::draw_text(surf, font, Weight::Regular, 12, cc.left + 24, leg_y, "<40ms", pal.muted, leg_clip);
    surf.fill_circle(cc.left + 80, leg_y + 8, 4, SKY, leg_clip);
    fonts::draw_text(surf, font, Weight::Regular, 12, cc.left + 88, leg_y, "40-100ms", pal.muted, leg_clip);
    surf.fill_circle(cc.left + 162, leg_y + 8, 4, AMBER, leg_clip);
    fonts::draw_text(surf, font, Weight::Regular, 12, cc.left + 170, leg_y, "Avg / >100ms", pal.muted, leg_clip);
    surf.fill_circle(cc.left + 266, leg_y + 8, 4, CORAL, leg_clip);
    fonts::draw_text(surf, font, Weight::Regular, 12, cc.left + 274, leg_y, "Err/Timeout", pal.muted, leg_clip);

    let has_live = target.samples.iter().any(|s| s.live);
    let src_tag = if has_live { "Mode: Live + Baseline" } else { "Mode: Offline Starter Trace" };
    let sw = fonts::text_width(Weight::Regular, 12, src_tag);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        cc.right - sw - 10,
        leg_y,
        src_tag,
        if has_live { EMERALD } else { pal.muted },
        leg_clip,
    );

    // Probe History Table
    let pt = layout::PROBE_TABLE_RECT;
    draw_card(surf, pt, pal.inset, pal.line);
    let hdr_r = Rect::new(pt.left + 2, pt.top + 2, pt.right - 2, pt.top + 24);
    surf.fill_rect(hdr_r, pal.surface);
    fonts::draw_text(surf, font, Weight::Bold, 12, 232, pt.top + 5, "#", pal.muted, hdr_r);
    fonts::draw_text(surf, font, Weight::Bold, 12, 264, pt.top + 5, "PROTO", pal.muted, hdr_r);
    fonts::draw_text(surf, font, Weight::Bold, 12, 326, pt.top + 5, "RESOLVED IP", pal.muted, hdr_r);
    fonts::draw_text(surf, font, Weight::Bold, 12, 444, pt.top + 5, "STATUS", pal.muted, hdr_r);
    fonts::draw_text(surf, font, Weight::Bold, 12, 574, pt.top + 5, "DNS", pal.muted, hdr_r);
    fonts::draw_text(surf, font, Weight::Bold, 12, 636, pt.top + 5, "CONN", pal.muted, hdr_r);
    fonts::draw_text(surf, font, Weight::Bold, 12, 706, pt.top + 5, "TOTAL", pal.muted, hdr_r);

    // Show newest samples first!
    let total = target.samples.len();
    if total > layout::PROBE_TABLE_VISIBLE_ROWS {
        let first = state.probe_scroll + 1;
        let last = (state.probe_scroll + layout::PROBE_TABLE_VISIBLE_ROWS).min(total);
        let rng = format!("{first}-{last}/{total}");
        let rw = fonts::text_width(Weight::Regular, 12, &rng);
        fonts::draw_text(surf, font, Weight::Regular, 12, pt.right - rw - 8, pt.top + 5, &rng, SKY, hdr_r);
    }
    for vis_i in 0..layout::PROBE_TABLE_VISIBLE_ROWS {
        let rev_off = state.probe_scroll + vis_i;
        if rev_off >= total {
            break;
        }
        let sample_idx = total - 1 - rev_off;
        let s = &target.samples[sample_idx];
        let rr = layout::probe_row_rect(vis_i);
        let is_sel = state.selected_sample == Some(sample_idx);
        let is_hov = hover == Some(HitTarget::ProbeRow(vis_i));
        if is_sel {
            surf.fill_rect(rr, pal.raised);
        } else if is_hov {
            surf.fill_rect_alpha(rr, SKY, 22);
        } else if vis_i % 2 == 1 {
            surf.fill_rect_alpha(rr, pal.surface, 120);
        }

        let ty = rr.top + (rr.height() - FONT_H) / 2;
        let seq_s = format!("#{}", s.seq);
        fonts::draw_text(surf, font, Weight::Regular, 12, 232, ty, &seq_s, pal.muted, Rect::new(228, rr.top, 262, rr.bottom));
        let (_, pc) = proto_colors(s.proto);
        fonts::draw_text(surf, font, Weight::Bold, 12, 264, ty, s.proto.as_str(), pc, Rect::new(262, rr.top, 322, rr.bottom));
        fonts::draw_text(surf, font, Weight::Regular, 12, 326, ty, &s.resolved_ip, pal.text, Rect::new(324, rr.top, 440, rr.bottom));
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            444,
            ty,
            &s.status_label,
            if s.ok { EMERALD } else { CORAL },
            Rect::new(442, rr.top, 570, rr.bottom),
        );
        let dns_s = format!("{}ms", s.dns_ms);
        let conn_s = format!("{}ms", s.connect_ms);
        let tot_s = if s.ok {
            format!("{}ms{}", s.total_ms, if s.live { " *" } else { "" })
        } else {
            "ERR".to_string()
        };
        fonts::draw_text(surf, font, Weight::Regular, 12, 574, ty, &dns_s, pal.muted, Rect::new(572, rr.top, 632, rr.bottom));
        fonts::draw_text(surf, font, Weight::Regular, 12, 636, ty, &conn_s, pal.muted, Rect::new(634, rr.top, 702, rr.bottom));
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            706,
            ty,
            &tot_s,
            rtt_color(s.total_ms, s.ok),
            Rect::new(704, rr.top, 794, rr.bottom),
        );
    }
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
    pal: &PaletteColors,
) {
    draw_card(surf, rect, pal.inset, pal.line);
    surf.fill_rect(Rect::from_xywh(rect.left + 1, rect.top + 8, 3, rect.height() - 16), accent);
    let clip = Rect::new(rect.left + 9, rect.top + 2, rect.right - 6, rect.bottom - 2);
    fonts::draw_text(surf, font, Weight::Bold, 12, rect.left + 10, rect.top + 4, title, pal.muted, clip);
    fonts::draw_text(surf, font, Weight::Bold, 16, rect.left + 10, rect.top + 20, value, accent, clip);
    fonts::draw_text(surf, font, Weight::Regular, 12, rect.left + 10, rect.top + 38, sub, pal.text, clip);
}

// =========================================================================
// Tab 1: TCP Port Scanner (Nmap-inspired)
// =========================================================================

fn draw_scanner_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    hover: Option<HitTarget>,
    pal: &PaletteColors,
) {
    draw_input(
        surf,
        font,
        layout::SCAN_HOST_INPUT,
        &state.scan_host,
        "Host or IPv4",
        state.focus == FocusField::ScanHost,
        state.cursor,
        pal,
    );
    draw_input(
        surf,
        font,
        layout::SCAN_PORTS_INPUT,
        &state.scan_ports,
        "22,80,443,8080 or 8000-8005",
        state.focus == FocusField::ScanPorts,
        state.cursor,
        pal,
    );
    draw_action_btn(
        surf,
        font,
        layout::SCAN_RUN_BTN,
        "Scan Live",
        true,
        hover == Some(HitTarget::ScanRunLive),
        pal,
    );

    // Presets & state filters
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        220,
        128,
        "Presets:",
        pal.muted,
        Rect::new(220, 124, 274, 148),
    );
    for (i, &(name, spec)) in SCAN_PROFILES.iter().enumerate() {
        draw_chip(
            surf,
            font,
            layout::scan_profile_rect(i),
            name,
            state.scan_ports.trim() == spec,
            hover == Some(HitTarget::ScanProfile(i)),
            pal,
        );
    }

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        562,
        128,
        "Filter:",
        pal.muted,
        Rect::new(560, 124, 608, 148),
    );
    const FILTER_LABELS: [&str; 3] = ["All", "Open", "Closed"];
    for (i, &lbl) in FILTER_LABELS.iter().enumerate() {
        draw_chip(
            surf,
            font,
            layout::scan_filter_rect(i),
            lbl,
            state.scan_filter == ScanFilter::from_idx(i),
            hover == Some(HitTarget::ScanFilter(i)),
            pal,
        );
    }

    // Summary KPI bar
    let target = state.current_target();
    let total_n = target.scan_rows.len();
    let open_n = target.scan_rows.iter().filter(|r| r.state == PortState::Open).count();
    let other_n = total_n.saturating_sub(open_n);
    let sr = layout::SCAN_SUMMARY_RECT;
    draw_card(surf, sr, pal.inset, pal.line);
    let sy = sr.top + (sr.height() - FONT_H) / 2;
    let ip_lbl = format!("Target IP: {}", target.resolved_ip);
    fonts::draw_text(surf, font, Weight::Bold, 12, sr.left + 10, sy, &ip_lbl, pal.text, Rect::new(sr.left + 8, sr.top, sr.left + 190, sr.bottom));
    let sc_lbl = format!("Ports: {total_n}");
    fonts::draw_text(surf, font, Weight::Regular, 12, sr.left + 196, sy, &sc_lbl, pal.muted, Rect::new(sr.left + 194, sr.top, sr.left + 286, sr.bottom));
    draw_badge(surf, font, Rect::from_xywh(sr.left + 290, sr.top + 9, 86, 22), &format!("{open_n} OPEN"), EMERALD_BG, EMERALD, EMERALD);
    draw_badge(surf, font, Rect::from_xywh(sr.left + 382, sr.top + 9, 98, 22), &format!("{other_n} CLOSED"), AMBER_BG, AMBER, pal.line);
    let mode_lbl = if target.scan_is_live { "LIVE SCAN" } else { "SAMPLE" };
    draw_badge(
        surf,
        font,
        Rect::from_xywh(sr.right - 92, sr.top + 9, 82, 22),
        mode_lbl,
        if target.scan_is_live { SKY_BG } else { pal.surface },
        if target.scan_is_live { SKY } else { pal.muted },
        pal.line,
    );

    // Port Scan Table
    let tbl = layout::SCAN_TABLE_RECT;
    draw_card(surf, tbl, pal.inset, pal.line);
    let hdr_r = Rect::new(tbl.left + 2, tbl.top + 2, tbl.right - 2, tbl.top + 24);
    surf.fill_rect(hdr_r, pal.surface);
    fonts::draw_text(surf, font, Weight::Bold, 12, 232, tbl.top + 5, "PORT", pal.muted, hdr_r);
    fonts::draw_text(surf, font, Weight::Bold, 12, 294, tbl.top + 5, "PROTO", pal.muted, hdr_r);
    fonts::draw_text(surf, font, Weight::Bold, 12, 352, tbl.top + 5, "STATE", pal.muted, hdr_r);
    fonts::draw_text(surf, font, Weight::Bold, 12, 440, tbl.top + 5, "RTT", pal.muted, hdr_r);
    fonts::draw_text(surf, font, Weight::Bold, 12, 498, tbl.top + 5, "SERVICE", pal.muted, hdr_r);
    fonts::draw_text(surf, font, Weight::Bold, 12, 594, tbl.top + 5, "NOTES / BANNER", pal.muted, hdr_r);

    let filtered = state.filtered_scan_indices();
    if filtered.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            14,
            tbl.left + 120,
            tbl.top + 96,
            "No matching port scan entries — click 'Scan Live' or switch filter",
            pal.muted,
            tbl,
        );
    } else {
        for vis_i in 0..layout::SCAN_TABLE_VISIBLE_ROWS {
            let f_idx = state.scan_scroll + vis_i;
            let Some(&row_idx) = filtered.get(f_idx) else {
                break;
            };
            let row = &target.scan_rows[row_idx];
            let rr = layout::scan_row_rect(vis_i);
            let is_sel = f_idx == state.scan_selected;
            let is_hov = hover == Some(HitTarget::ScanRow(vis_i));
            if is_sel {
                surf.fill_rect(rr, pal.raised);
            } else if is_hov {
                surf.fill_rect_alpha(rr, SKY, 22);
            } else if vis_i % 2 == 1 {
                surf.fill_rect_alpha(rr, pal.surface, 120);
            }

            let ty = rr.top + (rr.height() - FONT_H) / 2;
            let p_str = format!("{}", row.port);
            fonts::draw_text(surf, font, Weight::Bold, 12, 232, ty, &p_str, pal.text, Rect::new(228, rr.top, 290, rr.bottom));
            fonts::draw_text(surf, font, Weight::Regular, 12, 294, ty, "TCP", pal.muted, Rect::new(292, rr.top, 348, rr.bottom));

            let (sbg, sfg) = match row.state {
                PortState::Open => (EMERALD_BG, EMERALD),
                PortState::Closed => (pal.surface, pal.muted),
                PortState::Timeout => (AMBER_BG, AMBER),
                PortState::Filtered => (CORAL_BG, CORAL),
            };
            draw_badge(surf, font, Rect::from_xywh(350, rr.top + 2, 78, 18), row.state.label(), sbg, sfg, sfg);

            let rtt_s = if row.rtt_ms > 0 { format!("{}ms", row.rtt_ms) } else { "--".into() };
            fonts::draw_text(surf, font, Weight::Regular, 12, 440, ty, &rtt_s, pal.text, Rect::new(436, rr.top, 494, rr.bottom));
            fonts::draw_text(surf, font, Weight::Bold, 12, 498, ty, row.service, SKY, Rect::new(496, rr.top, 590, rr.bottom));
            fonts::draw_text(surf, font, Weight::Regular, 12, 594, ty, &row.note, pal.muted, Rect::new(592, rr.top, 792, rr.bottom));
        }
    }

    // Bottom Service Inspector Footer
    let fr = layout::SCAN_FOOTER_RECT;
    draw_card(surf, fr, pal.inset, pal.line);
    if let Some(&row_idx) = filtered.get(state.scan_selected) {
        let row = &target.scan_rows[row_idx];
        let desc = lookup_service(row.port)
            .map(|e| format!("Port {} ({}) [{}]: {}", e.port, e.name, e.tls.badge(), e.description))
            .unwrap_or_else(|| format!("Port {} (Custom TCP service) — {}", row.port, row.note));
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            fr.left + 10,
            fr.top + 7,
            &format!("SELECTED PORT {}/TCP — {}", row.port, row.state.label()),
            SKY,
            Rect::new(fr.left + 8, fr.top + 2, 672, fr.top + 24),
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            fr.left + 10,
            fr.top + 25,
            &desc,
            pal.text,
            Rect::new(fr.left + 8, fr.top + 22, 672, fr.bottom - 2),
        );
    } else {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            fr.left + 10,
            fr.top + 16,
            "Select a scanned port row to inspect service details or probe latency",
            pal.muted,
            Rect::new(fr.left + 8, fr.top, 672, fr.bottom),
        );
    }

    draw_action_btn(
        surf,
        font,
        layout::SCAN_PROBE_PORT_BTN,
        "Probe Port",
        false,
        hover == Some(HitTarget::ScanProbeSelected),
        pal,
    );
}

// =========================================================================
// Tab 2: IPv4 CIDR Subnet Calculator & VLSM Splitter (100% Offline)
// =========================================================================

fn draw_cidr_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    hover: Option<HitTarget>,
    pal: &PaletteColors,
) {
    draw_input(
        surf,
        font,
        layout::CIDR_INPUT_RECT,
        &state.cidr_input,
        "192.168.10.42/24",
        state.focus == FocusField::CidrInput,
        state.cursor,
        pal,
    );
    draw_action_btn(surf, font, layout::CIDR_PREFIX_DEC, "-", false, hover == Some(HitTarget::CidrPrefixDec), pal);
    draw_action_btn(surf, font, layout::CIDR_PREFIX_INC, "+", false, hover == Some(HitTarget::CidrPrefixInc), pal);
    draw_action_btn(surf, font, layout::CIDR_PREV_NET, "< Prev", false, hover == Some(HitTarget::CidrPrevNet), pal);
    draw_action_btn(surf, font, layout::CIDR_NEXT_NET, "Next >", false, hover == Some(HitTarget::CidrNextNet), pal);
    draw_action_btn(surf, font, layout::CIDR_USE_TARGET, "Use Target", true, hover == Some(HitTarget::CidrUseTarget), pal);

    let active_prefix = state.cidr_info.as_ref().map(|i| i.prefix);
    for (i, &p) in QUICK_PREFIXES.iter().enumerate() {
        let lbl = format!("/{p}");
        draw_chip(
            surf,
            font,
            layout::cidr_quick_prefix_rect(i),
            &lbl,
            active_prefix == Some(p),
            hover == Some(HitTarget::CidrQuickPrefix(i)),
            pal,
        );
    }

    for (i, &(name, preset_cidr)) in CIDR_PRESETS.iter().enumerate() {
        draw_chip(
            surf,
            font,
            layout::cidr_preset_rect(i),
            name,
            state.cidr_input.trim() == preset_cidr,
            hover == Some(HitTarget::CidrPreset(i)),
            pal,
        );
    }

    let Some(info) = &state.cidr_info else {
        draw_card(surf, layout::CIDR_BITS_CARD, CORAL_BG, CORAL);
        let msg = state
            .cidr_error
            .as_deref()
            .unwrap_or("Enter a valid IPv4 CIDR such as 10.0.2.15/24");
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            14,
            layout::CIDR_BITS_CARD.left + 14,
            layout::CIDR_BITS_CARD.top + 24,
            msg,
            CORAL,
            layout::CIDR_BITS_CARD,
        );
        return;
    };

    // 32-Bit Binary Prefix Map Card
    let bc = layout::CIDR_BITS_CARD;
    draw_card(surf, bc, pal.inset, pal.line);
    let hdr_clip = Rect::new(bc.left + 10, bc.top + 4, bc.right - 10, bc.top + 24);
    fonts::draw_text(surf, font, Weight::Bold, 12, bc.left + 10, bc.top + 6, "32-BIT IPV4 PREFIX MAP", pal.text, hdr_clip);
    let net_lbl = format!("Network: {} bits", info.prefix);
    let host_lbl = format!("Host: {} bits", 32 - info.prefix);
    fonts::draw_text(surf, font, Weight::Bold, 12, bc.left + 192, bc.top + 6, &net_lbl, SKY, hdr_clip);
    fonts::draw_text(surf, font, Weight::Bold, 12, bc.left + 326, bc.top + 6, &host_lbl, AMBER, hdr_clip);
    fonts::draw_text(surf, font, Weight::Regular, 12, bc.right - 116, bc.top + 6, &info.hex_ip, pal.muted, hdr_clip);

    // 32 bit cells (4 octets * 8 bits, 15px each + 10px octet gap = 510px)
    let start_x = bc.left + (bc.width() - 510) / 2;
    let bit_y = bc.top + 28;
    for bit_i in 0..32usize {
        let octet = bit_i / 8;
        let x = start_x + (bit_i as i32) * 15 + (octet as i32) * 10;
        let cell = Rect::from_xywh(x, bit_y, 14, 24);
        let is_net = (bit_i as u8) < info.prefix;
        let (bg, border, fg) = if is_net {
            (SKY_BG, SKY, pal.text)
        } else {
            (AMBER_BG, AMBER, AMBER)
        };
        surf.fill_rounded_rect(cell, 3, bg);
        surf.draw_rounded_outline(cell, 3, border);
        let ch = if info.bits[bit_i] == 1 { "1" } else { "0" };
        fonts::draw_text(surf, font, Weight::Bold, 12, x + 3, bit_y + 4, ch, fg, cell);
    }
    // Octet dot separators
    for oct in 0..3 {
        let dx = start_x + ((oct + 1) * 8) as i32 * 15 + oct as i32 * 10 + 4;
        surf.fill_circle(dx, bit_y + 18, 2, pal.muted, bc);
    }

    // Two-column Computed Properties Grid
    let lc = layout::CIDR_LEFT_CARD;
    let rc = layout::CIDR_RIGHT_CARD;
    draw_card(surf, lc, pal.inset, pal.line);
    draw_card(surf, rc, pal.inset, pal.line);

    let left_rows = [
        ("Network ID", format_ipv4(info.network), SKY),
        ("Broadcast", format_ipv4(info.broadcast), AMBER),
        ("Subnet Mask", format_ipv4(info.netmask), pal.text),
        ("Wildcard Mask", format_ipv4(info.wildcard), pal.muted),
        ("Scope", String::from(info.scope), EMERALD),
    ];
    for (i, (k, v, col)) in left_rows.iter().enumerate() {
        let y = lc.top + 10 + (i as i32) * 24;
        fonts::draw_text(surf, font, Weight::Regular, 12, lc.left + 10, y, k, pal.muted, Rect::new(lc.left + 8, y, lc.left + 104, y + 20));
        fonts::draw_text(surf, font, Weight::Bold, 12, lc.left + 106, y, v, *col, Rect::new(lc.left + 104, y, lc.right - 8, y + 20));
    }

    let canon = format!("{}/{}", format_ipv4(info.network), info.prefix);
    let short_class = match info.ip_class {
        "Class D (Multicast)" => "Class D",
        "Class E (Reserved)" => "Class E",
        other => other,
    };
    let right_rows = [
        ("First Usable", format_ipv4(info.first_host), EMERALD),
        ("Last Usable", format_ipv4(info.last_host), EMERALD),
        ("Total IPs", format_count(info.total_addrs), pal.text),
        ("Usable Hosts", format_count(info.usable_hosts), SKY),
        ("Canonical", format!("{} ({})", canon, short_class), VIOLET),
    ];
    for (i, (k, v, col)) in right_rows.iter().enumerate() {
        let y = rc.top + 10 + (i as i32) * 24;
        fonts::draw_text(surf, font, Weight::Regular, 12, rc.left + 10, y, k, pal.muted, Rect::new(rc.left + 8, y, rc.left + 104, y + 20));
        fonts::draw_text(surf, font, Weight::Bold, 12, rc.left + 106, y, v, *col, Rect::new(rc.left + 104, y, rc.right - 8, y + 20));
    }

    // VLSM Child Subnet Splitter Card
    let sc = layout::CIDR_SPLIT_CARD;
    draw_card(surf, sc, pal.inset, pal.line);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        sc.left + 10,
        sc.top + 10,
        "VLSM SUBNET SPLITTER (CLICK SUBNET TO LOAD)",
        pal.text,
        Rect::new(sc.left + 8, sc.top + 4, 638, sc.top + 30),
    );

    const SPLIT_OPT: [(u8, &str); 3] = [(2, "/2"), (4, "/4"), (8, "/8")];
    for (i, &(ways, lbl)) in SPLIT_OPT.iter().enumerate() {
        draw_chip(
            surf,
            font,
            layout::cidr_split_btn_rect(i),
            lbl,
            state.cidr_split_ways == ways,
            hover == Some(HitTarget::CidrSplitWays(i)),
            pal,
        );
    }

    let children = state.cidr_child_subnets();
    if children.len() > layout::CIDR_SPLIT_VISIBLE_ROWS {
        let first = state.cidr_split_scroll + 1;
        let last = (state.cidr_split_scroll + layout::CIDR_SPLIT_VISIBLE_ROWS).min(children.len());
        let rng = format!("{first}-{last}/{}", children.len());
        let rw = fonts::text_width(Weight::Regular, 12, &rng);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            638 - rw,
            sc.top + 10,
            &rng,
            SKY,
            Rect::new(560, sc.top + 4, 640, sc.top + 30),
        );
    }
    if children.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            sc.left + 12,
            sc.top + 52,
            "Prefix too narrow to split further — choose a smaller prefix (e.g. /24) or fewer splits",
            pal.muted,
            sc,
        );
    } else {
        for vis_i in 0..layout::CIDR_SPLIT_VISIBLE_ROWS {
            let idx = state.cidr_split_scroll + vis_i;
            let Some(child) = children.get(idx) else {
                break;
            };
            let rr = layout::cidr_split_row_rect(vis_i);
            let is_hov = hover == Some(HitTarget::CidrSplitRow(vis_i));
            if is_hov {
                surf.fill_rounded_rect(rr, 4, pal.raised);
            } else if vis_i % 2 == 1 {
                surf.fill_rect_alpha(rr, pal.surface, 120);
            }
            let ty = rr.top + (rr.height() - FONT_H) / 2;
            let c_idx = format!("#{}", idx + 1);
            let c_cidr = format!("{}/{}", format_ipv4(child.network), child.prefix);
            let c_rng = format!("{} - {}", format_ipv4(child.first_host), format_ipv4(child.last_host));
            let c_bcast = format_ipv4(child.broadcast);
            let c_cnt = format!("{} hosts", format_count(child.usable_hosts));
            fonts::draw_text(surf, font, Weight::Regular, 12, 230, ty, &c_idx, pal.muted, Rect::new(228, rr.top, 254, rr.bottom));
            fonts::draw_text(surf, font, Weight::Bold, 12, 256, ty, &c_cidr, SKY, Rect::new(254, rr.top, 388, rr.bottom));
            fonts::draw_text(surf, font, Weight::Regular, 12, 392, ty, &c_rng, pal.text, Rect::new(390, rr.top, 616, rr.bottom));
            fonts::draw_text(surf, font, Weight::Regular, 12, 620, ty, &c_bcast, pal.muted, Rect::new(618, rr.top, 718, rr.bottom));
            fonts::draw_text(surf, font, Weight::Bold, 12, 720, ty, &c_cnt, EMERALD, Rect::new(718, rr.top, 792, rr.bottom));
        }
    }
}

// =========================================================================
// Tab 3: Offline IANA Common Service Port Reference
// =========================================================================

fn draw_reference_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    hover: Option<HitTarget>,
    pal: &PaletteColors,
) {
    draw_input(
        surf,
        font,
        layout::REF_SEARCH_INPUT,
        &state.ref_search,
        "Filter port, service, protocol...",
        state.focus == FocusField::RefSearch,
        state.cursor,
        pal,
    );

    for i in 0..6 {
        let cat = PortCategory::from_idx(i);
        draw_chip(
            surf,
            font,
            layout::ref_category_rect(i),
            cat.label(),
            state.ref_category == cat,
            hover == Some(HitTarget::RefCategory(i)),
            pal,
        );
    }

    let tbl = layout::REF_TABLE_RECT;
    draw_card(surf, tbl, pal.inset, pal.line);
    let hdr_r = Rect::new(tbl.left + 2, tbl.top + 2, tbl.right - 2, tbl.top + 24);
    surf.fill_rect(hdr_r, pal.surface);
    fonts::draw_text(surf, font, Weight::Bold, 12, 232, tbl.top + 5, "PORT", pal.muted, hdr_r);
    fonts::draw_text(surf, font, Weight::Bold, 12, 286, tbl.top + 5, "PROTO", pal.muted, hdr_r);
    fonts::draw_text(surf, font, Weight::Bold, 12, 346, tbl.top + 5, "SERVICE", pal.muted, hdr_r);
    fonts::draw_text(surf, font, Weight::Bold, 12, 434, tbl.top + 5, "CAT", pal.muted, hdr_r);
    fonts::draw_text(surf, font, Weight::Bold, 12, 492, tbl.top + 5, "SEC", pal.muted, hdr_r);
    fonts::draw_text(surf, font, Weight::Bold, 12, 566, tbl.top + 5, "DESCRIPTION", pal.muted, hdr_r);

    let filtered = state.filtered_ref_indices();
    if filtered.len() > layout::REF_TABLE_VISIBLE_ROWS {
        let first = state.ref_scroll + 1;
        let last = (state.ref_scroll + layout::REF_TABLE_VISIBLE_ROWS).min(filtered.len());
        let rng = format!("{first}-{last}/{}", filtered.len());
        let rw = fonts::text_width(Weight::Regular, 12, &rng);
        fonts::draw_text(surf, font, Weight::Regular, 12, tbl.right - rw - 8, tbl.top + 5, &rng, SKY, hdr_r);
    }
    if filtered.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            14,
            tbl.left + 140,
            tbl.top + 110,
            "No services matched your search query",
            pal.muted,
            tbl,
        );
    } else {
        for vis_i in 0..layout::REF_TABLE_VISIBLE_ROWS {
            let f_idx = state.ref_scroll + vis_i;
            let Some(&tbl_idx) = filtered.get(f_idx) else {
                break;
            };
            let entry = SERVICE_TABLE[tbl_idx];
            let rr = layout::ref_row_rect(vis_i);
            let is_sel = f_idx == state.ref_selected;
            let is_hov = hover == Some(HitTarget::RefRow(vis_i));
            if is_sel {
                surf.fill_rect(rr, pal.raised);
            } else if is_hov {
                surf.fill_rect_alpha(rr, SKY, 22);
            } else if vis_i % 2 == 1 {
                surf.fill_rect_alpha(rr, pal.surface, 120);
            }

            let ty = rr.top + (rr.height() - FONT_H) / 2;
            let p_str = format!("{}", entry.port);
            fonts::draw_text(surf, font, Weight::Bold, 12, 232, ty, &p_str, pal.text, Rect::new(228, rr.top, 282, rr.bottom));
            fonts::draw_text(surf, font, Weight::Regular, 12, 286, ty, entry.proto, pal.muted, Rect::new(284, rr.top, 344, rr.bottom));
            fonts::draw_text(surf, font, Weight::Bold, 12, 346, ty, entry.name, SKY, Rect::new(344, rr.top, 430, rr.bottom));
            fonts::draw_text(surf, font, Weight::Regular, 12, 434, ty, entry.category.label(), pal.muted, Rect::new(432, rr.top, 488, rr.bottom));

            let (tbg, tfg) = match entry.tls {
                TlsKind::Encrypted => (EMERALD_BG, EMERALD),
                TlsKind::Optional => (AMBER_BG, AMBER),
                TlsKind::Plaintext => (CORAL_BG, CORAL),
            };
            draw_badge(surf, font, Rect::from_xywh(490, rr.top + 2, 68, 18), entry.tls.badge(), tbg, tfg, tfg);
            fonts::draw_text(surf, font, Weight::Regular, 12, 566, ty, entry.description, pal.text, Rect::new(564, rr.top, 792, rr.bottom));
        }
    }

    // Bottom Inspector Card
    let ir = layout::REF_INSPECTOR_RECT;
    draw_card(surf, ir, pal.inset, pal.line);
    if let Some(&tbl_idx) = filtered.get(state.ref_selected) {
        let e = SERVICE_TABLE[tbl_idx];
        let head = format!("PORT {}/{}  •  {}  [{}]", e.port, e.proto, e.name, e.category.label());
        fonts::draw_text(surf, font, Weight::Bold, 14, ir.left + 12, ir.top + 10, &head, SKY, Rect::new(ir.left + 10, ir.top + 6, 658, ir.top + 32));
        fonts::draw_text(surf, font, Weight::Regular, 12, ir.left + 12, ir.top + 34, e.description, pal.text, Rect::new(ir.left + 10, ir.top + 32, 658, ir.top + 54));
        let sec_note = match e.tls {
            TlsKind::Encrypted => "Transport security: Encrypted by default (TLS/SSH)",
            TlsKind::Optional => "Transport security: Opportunistic STARTTLS or optional TLS",
            TlsKind::Plaintext => "Transport security: Cleartext protocol — restrict to LAN/VPN",
        };
        fonts::draw_text(surf, font, Weight::Regular, 12, ir.left + 12, ir.top + 54, sec_note, pal.muted, Rect::new(ir.left + 10, ir.top + 52, 658, ir.bottom - 4));
    }

    draw_action_btn(
        surf,
        font,
        layout::REF_ADD_TO_SCAN_BTN,
        "Add to Scanner",
        true,
        hover == Some(HitTarget::RefAddToScanner),
        pal,
    );
}

fn draw_statusbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    pal: &PaletteColors,
) {
    let sb = layout::STATUSBAR_RECT;
    surf.fill_rect(sb, pal.bar);
    surf.fill_rect(Rect::new(sb.left, sb.top, sb.right, sb.top + 1), pal.line);

    let msg = state.busy_label.as_deref().unwrap_or(&state.status_msg);
    let ty = sb.top + (sb.height() - FONT_H) / 2;
    let col = if state.busy_label.is_some() {
        AMBER
    } else if msg.contains("failed") || msg.contains("Invalid") || msg.contains("error") {
        pal.danger
    } else {
        pal.text
    };
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        sb.left + 12,
        ty,
        msg,
        col,
        Rect::new(sb.left + 10, sb.top + 2, 560, sb.bottom - 2),
    );

    let hints = "1-4 Tabs • Ctrl+F Input • Ctrl+S Save";
    let hw = fonts::text_width(Weight::Regular, 12, hints);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        sb.right - hw - 12,
        ty,
        hints,
        pal.muted,
        Rect::new(564, sb.top + 2, sb.right - 8, sb.bottom - 2),
    );
}
