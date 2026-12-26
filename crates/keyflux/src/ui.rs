//! Zero-float, theme-aware native `uitk` renderer for KeyFlux v1.0.0 (`960x620`, 5 tabs).
//! Tabs: 1. Keys | 2. Console | 3. PubSub/Strm | 4. Server :6379 | 5. Persist.

#![cfg(target_os = "none")]
#![deny(clippy::float_arithmetic)]

use crate::{
    cli::{AOF_PATH, SNAP_PATH},
    engine::{KeyFluxState, StatusTone, CMD_PRESETS},
    layout::{
        FocusTarget, Hit, TypeFilter, ViewTab, DB_PILL_COUNT, PRESET_COUNT, TYPE_FILTER_COUNT,
        VISIBLE_CLIENTS, VISIBLE_CONSOLE_LINES, VISIBLE_DETAIL_LINES, VISIBLE_INFO_ROWS,
        VISIBLE_KEYS, VISIBLE_MONITOR_ROWS, VISIBLE_PUBSUB_ROWS, VISIBLE_STREAM_ROWS,
    },
    server::SERVER_VERSION,
    store::{format_bytes_human, ValueKind},
};
use alloc::{format, string::String, vec::Vec};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::{desktop_theme, fonts, fonts::Weight, widgets};

pub struct RenderOverlay {
    pub window_active: bool,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
}

struct Palette {
    bg: Color,
    panel: Color,
    raised: Color,
    inset: Color,
    line: Color,
    zebra: Color,
    sel_bg: Color,
    hover_bg: Color,
    pressed_bg: Color,
    text: Color,
    muted: Color,
    // KeyFlux signature Redis coral-crimson + functional type badge hues
    accent: Color,
    accent_soft: Color,
    accent_text: Color,
    cyan: Color,
    cyan_soft: Color,
    emerald: Color,
    emerald_soft: Color,
    amber: Color,
    amber_soft: Color,
    violet: Color,
    violet_soft: Color,
    danger: Color,
    danger_soft: Color,
}

impl Palette {
    fn from_desktop() -> Self {
        let theme = desktop_theme();
        let p = theme.palette();
        let surf = Color::from_xrgb_u32(p.surface);
        let dark = (surf.r as u16 + surf.g as u16 + surf.b as u16) < 384;
        if dark {
            Self {
                bg: Color::from_xrgb_u32(p.bar),
                panel: Color::from_xrgb_u32(p.surface),
                raised: Color::from_xrgb_u32(p.raised),
                inset: Color::from_xrgb_u32(p.inset),
                line: Color::from_xrgb_u32(p.line),
                zebra: Color::rgb(22, 30, 44),
                sel_bg: Color::rgb(68, 24, 34),
                hover_bg: Color::rgb(38, 48, 66),
                pressed_bg: Color::rgb(28, 36, 52),
                text: Color::from_xrgb_u32(p.text),
                muted: Color::from_xrgb_u32(p.muted),
                accent: Color::rgb(248, 113, 113),
                accent_soft: Color::rgb(78, 24, 30),
                accent_text: Color::rgb(255, 250, 250),
                cyan: Color::rgb(56, 189, 248),
                cyan_soft: Color::rgb(16, 52, 80),
                emerald: Color::rgb(52, 211, 153),
                emerald_soft: Color::rgb(16, 58, 46),
                amber: Color::rgb(251, 191, 36),
                amber_soft: Color::rgb(68, 48, 18),
                violet: Color::rgb(167, 139, 250),
                violet_soft: Color::rgb(46, 36, 78),
                danger: Color::rgb(251, 113, 133),
                danger_soft: Color::rgb(82, 22, 36),
            }
        } else {
            Self {
                bg: Color::from_xrgb_u32(p.bar),
                panel: Color::from_xrgb_u32(p.surface),
                raised: Color::from_xrgb_u32(p.raised),
                inset: Color::from_xrgb_u32(p.inset),
                line: Color::from_xrgb_u32(p.line),
                zebra: Color::rgb(246, 248, 250),
                sel_bg: Color::rgb(254, 226, 226),
                hover_bg: Color::rgb(226, 232, 240),
                pressed_bg: Color::rgb(208, 218, 230),
                text: Color::from_xrgb_u32(p.text),
                muted: Color::from_xrgb_u32(p.muted),
                accent: Color::rgb(220, 38, 38),
                accent_soft: Color::rgb(254, 226, 226),
                accent_text: Color::rgb(255, 255, 255),
                cyan: Color::rgb(3, 105, 161),
                cyan_soft: Color::rgb(214, 236, 248),
                emerald: Color::rgb(21, 128, 61),
                emerald_soft: Color::rgb(214, 242, 224),
                amber: Color::rgb(180, 83, 9),
                amber_soft: Color::rgb(254, 240, 212),
                violet: Color::rgb(109, 40, 217),
                violet_soft: Color::rgb(234, 226, 252),
                danger: Color::rgb(190, 18, 60),
                danger_soft: Color::rgb(253, 224, 230),
            }
        }
    }

    fn badge_colors(&self, kind: ValueKind) -> (Color, Color) {
        match kind {
            ValueKind::String => (self.cyan_soft, self.cyan),
            ValueKind::Hash => (self.violet_soft, self.violet),
            ValueKind::List => (self.emerald_soft, self.emerald),
            ValueKind::Set => (self.amber_soft, self.amber),
            ValueKind::ZSet => (self.accent_soft, self.accent),
            ValueKind::Stream => (self.emerald_soft, self.emerald),
            ValueKind::HyperLogLog => (self.violet_soft, self.violet),
        }
    }
}

#[derive(Clone, Copy)]
enum BtnTone {
    Accent,
    Cyan,
    Success,
    Warning,
    Violet,
    Danger,
    Neutral,
}

pub fn paint(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &KeyFluxState,
    ov: &RenderOverlay,
) {
    let c = Palette::from_desktop();

    widgets::draw_window_frame_themed(
        surf,
        font,
        "KeyFlux v1.0.0 — Redis RESP2/RESP3 Server :6379 · Streams · Lua · Studio",
        ov.window_active,
        true,
        desktop_theme(),
    );

    let client = Rect::new(1, 32, (surf.width as i32) - 1, (surf.height as i32) - 1);
    surf.fill_rect(client, c.bg);

    draw_mode_bar(surf, font, &c, state, ov);
    draw_toolbar(surf, font, &c, state, ov);
    draw_sidebar(surf, font, &c, state, ov);

    match state.tab {
        ViewTab::KeyExplorer => draw_key_explorer(surf, font, &c, state, ov),
        ViewTab::RespConsole => draw_resp_console(surf, font, &c, state, ov),
        ViewTab::PubSubStreams => draw_pubsub_streams(surf, font, &c, state, ov),
        ViewTab::Server6379 => draw_server_6379(surf, font, &c, state, ov),
        ViewTab::PersistStats => draw_persist_stats(surf, font, &c, state, ov),
    }

    draw_status_bar(surf, font, &c, state);
}

fn draw_mode_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &KeyFluxState,
    ov: &RenderOverlay,
) {
    let lay = &state.layout;
    surf.fill_rect(lay.mode_bar, c.panel);
    surf.fill_rect(
        Rect::new(lay.mode_bar.left, lay.mode_bar.bottom - 1, lay.mode_bar.right, lay.mode_bar.bottom),
        c.line,
    );

    for (i, tab) in ViewTab::ALL.iter().enumerate() {
        let rect = lay.tabs[i];
        let active = state.tab == *tab;
        let hit = Hit::Tab(*tab);
        let fill = if active {
            c.accent_soft
        } else if ov.pressed == Some(hit) {
            c.pressed_bg
        } else if ov.hover == Some(hit) {
            c.hover_bg
        } else {
            c.raised
        };
        surf.fill_rounded_rect(rect, 5, fill);
        surf.draw_rounded_outline(rect, 5, if active { c.accent } else { c.line });
        if active {
            surf.fill_rect(
                Rect::new(rect.left + 6, rect.bottom - 2, rect.right - 6, rect.bottom),
                c.accent,
            );
        }
        let fg = if active {
            c.accent
        } else if *tab == ViewTab::Server6379 && state.tcp_running {
            c.emerald
        } else {
            c.text
        };
        draw_centered_text(surf, font, rect, tab.label(), Weight::Bold, 11, fg);
    }

    // Engine badge
    let b = lay.engine_badge;
    surf.fill_rounded_rect(b, 5, c.inset);
    surf.draw_rounded_outline(b, 5, if state.tcp_running { c.emerald } else { c.line });
    let badge_txt = format!(
        "DB{} | {}k | {} | {} ops",
        state.active_db,
        state.server.ks.db_size_peek(state.active_db),
        if state.tcp_running { ":6379 ON" } else { ":6379 OFF" },
        state.server.total_commands
    );
    draw_centered_text(
        surf,
        font,
        b,
        &badge_txt,
        Weight::Bold,
        11,
        if state.tcp_running { c.emerald } else { c.cyan },
    );
}

fn draw_toolbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &KeyFluxState,
    ov: &RenderOverlay,
) {
    let lay = &state.layout;
    surf.fill_rect(lay.toolbar, c.panel);
    surf.fill_rect(
        Rect::new(lay.toolbar.left, lay.toolbar.bottom - 1, lay.toolbar.right, lay.toolbar.bottom),
        c.line,
    );

    draw_btn(surf, font, c, lay.btn_run, "Run Cmd", BtnTone::Accent, true, ov, Hit::BtnRunCmd);
    draw_btn(surf, font, c, lay.btn_add_key, "+ Add Key", BtnTone::Cyan, true, ov, Hit::BtnAddKey);
    draw_btn(surf, font, c, lay.btn_save_snap, "Save Snap", BtnTone::Success, true, ov, Hit::BtnSaveSnap);
    draw_btn(surf, font, c, lay.btn_rewrite_aof, "Rewrite AOF", BtnTone::Violet, true, ov, Hit::BtnRewriteAof);
    draw_btn(
        surf,
        font,
        c,
        lay.btn_toggle_srv,
        if state.tcp_running { "Stop :6379" } else { "Start :6379" },
        if state.tcp_running { BtnTone::Danger } else { BtnTone::Warning },
        true,
        ov,
        Hit::BtnToggleServer,
    );
    draw_btn(surf, font, c, lay.btn_clear, "Clear", BtnTone::Neutral, true, ov, Hit::BtnClear);

    let eb = lay.exec_badge;
    surf.fill_rounded_rect(eb, 5, c.inset);
    surf.draw_rounded_outline(eb, 5, c.line);
    draw_left_text(
        surf,
        font,
        inset_rect(eb, 8, 0),
        &state.exec_status,
        Weight::Regular,
        11,
        c.muted,
    );
}

fn draw_sidebar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &KeyFluxState,
    ov: &RenderOverlay,
) {
    let lay = &state.layout;

    // 1. Database switcher card (DB 0..3)
    draw_card(surf, lay.side_db_card, c);
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.side_db_card.left + 8, lay.side_db_card.top + 4, 204, 18),
        "DATABASES (0..15)",
        Weight::Bold,
        10,
        c.muted,
    );
    for i in 0..DB_PILL_COUNT {
        let r = lay.db_pills[i];
        let active = state.active_db == i;
        let hit = Hit::DbPill(i);
        let fill = if active {
            c.accent_soft
        } else if ov.hover == Some(hit) {
            c.hover_bg
        } else {
            c.raised
        };
        surf.fill_rounded_rect(r, 4, fill);
        surf.draw_rounded_outline(r, 4, if active { c.accent } else { c.line });
        let txt = format!("DB{} ({})", i, state.server.ks.db_size_peek(i));
        draw_centered_text(
            surf,
            font,
            r,
            &txt,
            Weight::Bold,
            10,
            if active { c.accent } else { c.text },
        );
    }

    // 2. Type filter card
    draw_card(surf, lay.side_type_card, c);
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.side_type_card.left + 8, lay.side_type_card.top + 4, 204, 18),
        "TYPE FILTER",
        Weight::Bold,
        10,
        c.muted,
    );
    for i in 0..TYPE_FILTER_COUNT {
        let tf = TypeFilter::ALL[i];
        let r = lay.type_pills[i];
        let active = state.type_filter == tf;
        let hit = Hit::TypeFilterPill(i);
        let fill = if active {
            c.cyan_soft
        } else if ov.hover == Some(hit) {
            c.hover_bg
        } else {
            c.raised
        };
        surf.fill_rounded_rect(r, 4, fill);
        surf.draw_rounded_outline(r, 4, if active { c.cyan } else { c.line });
        draw_centered_text(
            surf,
            font,
            r,
            tf.label(),
            Weight::Bold,
            10,
            if active { c.cyan } else { c.text },
        );
    }

    // 3. Quick Presets card
    draw_card(surf, lay.side_presets_card, c);
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.side_presets_card.left + 8, lay.side_presets_card.top + 5, 204, 18),
        "QUICK RESP PRESETS",
        Weight::Bold,
        10,
        c.muted,
    );
    for i in 0..PRESET_COUNT {
        let r = lay.preset_btns[i];
        let hit = Hit::PresetBtn(i);
        let fill = if ov.pressed == Some(hit) {
            c.pressed_bg
        } else if ov.hover == Some(hit) {
            c.hover_bg
        } else {
            c.raised
        };
        surf.fill_rounded_rect(r, 5, fill);
        surf.draw_rounded_outline(r, 5, if ov.hover == Some(hit) { c.accent } else { c.line });
        draw_left_text(surf, font, inset_rect(r, 8, 0), CMD_PRESETS[i].0, Weight::Regular, 10, c.text);
    }
}

fn draw_key_explorer(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &KeyFluxState,
    ov: &RenderOverlay,
) {
    let lay = &state.layout;

    // Filter bar
    draw_card(surf, lay.exp_filter_card, c);
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.exp_filter_card.left + 10, lay.exp_filter_card.top + 13, 74, 20),
        "PATTERN:",
        Weight::Bold,
        11,
        c.muted,
    );
    let focused = state.focus == FocusTarget::FilterInput;
    surf.fill_rounded_rect(lay.exp_filter_input, 4, c.inset);
    surf.draw_rounded_outline(lay.exp_filter_input, 4, if focused { c.accent } else { c.line });
    let pat_txt = if focused {
        format!("{}_", state.filter_pattern)
    } else {
        state.filter_pattern.clone()
    };
    draw_left_text(
        surf,
        font,
        inset_rect(lay.exp_filter_input, 8, 0),
        &pat_txt,
        Weight::Regular,
        12,
        c.text,
    );

    // Keys table card
    draw_card(surf, lay.exp_list_card, c);
    let sum = format!(
        "DB {} — {} matching key(s) | Filter: {} | Type: {}",
        state.active_db,
        state.key_rows.len(),
        state.filter_pattern,
        state.type_filter.label()
    );
    draw_left_text(surf, font, lay.exp_summary, &sum, Weight::Bold, 11, c.text);
    draw_btn(surf, font, c, lay.exp_up, "Up", BtnTone::Neutral, state.key_scroll > 0, ov, Hit::BtnKeysUp);
    draw_btn(
        surf,
        font,
        c,
        lay.exp_down,
        "Down",
        BtnTone::Neutral,
        state.key_scroll + VISIBLE_KEYS < state.key_rows.len(),
        ov,
        Hit::BtnKeysDown,
    );

    // Column header
    let hdr = lay.exp_col_hdr;
    surf.fill_rect(hdr, c.inset);
    draw_left_text(surf, font, Rect::from_xywh(hdr.left + 6, hdr.top, 46, hdr.height()), "TYPE", Weight::Bold, 10, c.muted);
    draw_left_text(surf, font, Rect::from_xywh(hdr.left + 58, hdr.top, 194, hdr.height()), "KEY", Weight::Bold, 10, c.muted);
    draw_left_text(surf, font, Rect::from_xywh(hdr.left + 258, hdr.top, 56, hdr.height()), "TTL", Weight::Bold, 10, c.muted);
    draw_left_text(surf, font, Rect::from_xywh(hdr.left + 320, hdr.top, 64, hdr.height()), "SIZE", Weight::Bold, 10, c.muted);
    draw_left_text(surf, font, Rect::from_xywh(hdr.left + 390, hdr.top, hdr.width() - 394, hdr.height()), "VALUE PREVIEW", Weight::Bold, 10, c.muted);

    for vis in 0..VISIBLE_KEYS {
        let r = lay.exp_rows[vis];
        let abs = state.key_scroll + vis;
        if let Some(row) = state.key_rows.get(abs) {
            let selected = abs == state.selected_key_idx;
            let hit = Hit::KeyRow(vis);
            let bg = if selected {
                c.sel_bg
            } else if ov.hover == Some(hit) {
                c.hover_bg
            } else if vis % 2 == 1 {
                c.zebra
            } else {
                c.panel
            };
            surf.fill_rounded_rect(r, 3, bg);
            if selected {
                surf.draw_rounded_outline(r, 3, c.accent);
            }
            let (bbg, bfg) = c.badge_colors(row.kind);
            let badge_r = Rect::from_xywh(r.left + 4, r.top + 3, 44, r.height() - 6);
            surf.fill_rounded_rect(badge_r, 3, bbg);
            draw_centered_text(surf, font, badge_r, row.kind.short_badge(), Weight::Bold, 10, bfg);

            draw_left_text(surf, font, Rect::from_xywh(r.left + 56, r.top, 196, r.height()), &row.key, Weight::Bold, 11, c.text);
            let ttl_color = if row.ttl_text == "INF" { c.muted } else { c.amber };
            draw_left_text(surf, font, Rect::from_xywh(r.left + 258, r.top, 56, r.height()), &row.ttl_text, Weight::Regular, 10, ttl_color);
            draw_left_text(surf, font, Rect::from_xywh(r.left + 320, r.top, 64, r.height()), &row.size_text, Weight::Regular, 10, c.muted);
            draw_left_text(surf, font, Rect::from_xywh(r.left + 390, r.top, r.width() - 396, r.height()), &row.preview, Weight::Regular, 10, c.text);
        }
    }

    // Selected Key Detail Inspector Card
    let dc = lay.exp_detail_card;
    draw_card(surf, dc, c);
    let title = match state.selected_key_name() {
        Some(k) => format!("INSPECTOR: {k}"),
        None => String::from("INSPECTOR: (none)"),
    };
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(dc.left + 10, dc.top + 7, dc.width() - 294, 20),
        &title,
        Weight::Bold,
        11,
        c.accent,
    );
    let has_sel = state.selected_key_name().is_some();
    draw_btn(surf, font, c, lay.btn_expire_60, "TTL 60s", BtnTone::Warning, has_sel, ov, Hit::BtnExpire60);
    draw_btn(surf, font, c, lay.btn_persist_key, "Persist", BtnTone::Success, has_sel, ov, Hit::BtnPersistKey);
    draw_btn(surf, font, c, lay.btn_delete_key, "Delete", BtnTone::Danger, has_sel, ov, Hit::BtnDeleteKey);

    let details = state.selected_key_detail_lines();
    for (i, line) in details.iter().take(VISIBLE_DETAIL_LINES).enumerate() {
        let lr = Rect::from_xywh(dc.left + 10, dc.top + 34 + (i as i32) * 20, dc.width() - 20, 19);
        draw_left_text(
            surf,
            font,
            lr,
            line,
            Weight::Regular,
            11,
            if i == 0 { c.cyan } else { c.text },
        );
    }
}

fn draw_resp_console(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &KeyFluxState,
    ov: &RenderOverlay,
) {
    let lay = &state.layout;

    // Editor card
    draw_card(surf, lay.con_editor_card, c);
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.con_editor_card.left + 10, lay.con_editor_card.top + 5, 520, 18),
        "RESP2 / RESP3 COMMAND CONSOLE  (Ctrl+Enter or 'Run Cmd' — separate with ';')",
        Weight::Bold,
        10,
        c.muted,
    );
    let focused = state.focus == FocusTarget::CmdInput;
    surf.fill_rounded_rect(lay.con_editor_box, 5, c.inset);
    surf.draw_rounded_outline(lay.con_editor_box, 5, if focused { c.accent } else { c.line });

    // Wrap command text across 4 clean lines inside editor box
    let display = if focused {
        format!("{}_", state.cmd_input)
    } else {
        state.cmd_input.clone()
    };
    let wrapped = wrap_chars(&display, 84);
    for (i, line) in wrapped.iter().take(4).enumerate() {
        let lr = Rect::from_xywh(
            lay.con_editor_box.left + 8,
            lay.con_editor_box.top + 6 + (i as i32) * 21,
            lay.con_editor_box.width() - 16,
            20,
        );
        draw_left_text(surf, font, lr, line, Weight::Regular, 12, c.text);
    }

    // Output card
    draw_card(surf, lay.con_out_card, c);
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.con_out_card.left + 10, lay.con_out_card.top + 7, 460, 18),
        &format!("OUTPUT LOG ({} lines)", state.console_lines.len()),
        Weight::Bold,
        11,
        c.cyan,
    );
    draw_btn(surf, font, c, lay.con_up, "Up", BtnTone::Neutral, state.console_scroll > 0, ov, Hit::BtnConsoleUp);
    draw_btn(surf, font, c, lay.con_down, "Down", BtnTone::Neutral, true, ov, Hit::BtnConsoleDown);

    for i in 0..VISIBLE_CONSOLE_LINES {
        let idx = state.console_scroll + i;
        let r = lay.con_out_rows[i];
        if let Some(line) = state.console_lines.get(idx) {
            if i % 2 == 1 {
                surf.fill_rect(r, c.zebra);
            }
            let fg = if line.starts_with("db") && line.contains("> ") {
                c.accent
            } else if line.starts_with("(error)") {
                c.danger
            } else if line.starts_with("(integer)") || line.starts_with("OK") {
                c.emerald
            } else {
                c.text
            };
            draw_left_text(surf, font, inset_rect(r, 6, 0), line, Weight::Regular, 11, fg);
        }
    }
}

fn draw_pubsub_streams(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &KeyFluxState,
    ov: &RenderOverlay,
) {
    let lay = &state.layout;

    // Top: Pub/Sub Broker Card
    draw_card(surf, lay.ps_card, c);
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.ps_card.left + 10, lay.ps_card.top + 8, 410, 20),
        &format!(
            "PUB/SUB BROKER  |  Channel: {}  |  Listener: {}",
            state.pubsub_channel,
            if state.local_sub_active { "SUBSCRIBED" } else { "PAUSED" }
        ),
        Weight::Bold,
        11,
        c.cyan,
    );
    draw_btn(surf, font, c, lay.btn_ps_publish, "Publish Event", BtnTone::Accent, true, ov, Hit::BtnPublishSample);
    draw_btn(
        surf,
        font,
        c,
        lay.btn_ps_sub_toggle,
        if state.local_sub_active { "Unsubscribe" } else { "Subscribe" },
        if state.local_sub_active { BtnTone::Success } else { BtnTone::Neutral },
        true,
        ov,
        Hit::BtnSubToggle,
    );
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.ps_card.left + 10, lay.ps_card.top + 34, lay.ps_card.width() - 20, 18),
        "Live PUBLISH Feed (real TCP SUBSCRIBE/PSUBSCRIBE clients receive instant push frames):",
        Weight::Regular,
        10,
        c.muted,
    );

    for (i, ev) in state
        .server
        .pubsub_log
        .iter()
        .rev()
        .take(VISIBLE_PUBSUB_ROWS)
        .enumerate()
    {
        let r = lay.ps_rows[i];
        surf.fill_rounded_rect(r, 4, if i == 0 { c.sel_bg } else { c.inset });
        let txt = format!("[{}]  {}   (delivered -> {} sub)", ev.channel, ev.payload, ev.receivers);
        draw_left_text(surf, font, inset_rect(r, 8, 0), &txt, Weight::Regular, 11, c.text);
    }

    // Bottom: Streams & Consumer Groups Card
    draw_card(surf, lay.strm_card, c);
    let (elen, pel, rows) = state.stream_panel_summary();
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.strm_card.left + 10, lay.strm_card.top + 8, 340, 20),
        &format!("STREAMS: stream:agent_events ({elen} entries, {pel} PEL)"),
        Weight::Bold,
        11,
        c.emerald,
    );
    draw_btn(surf, font, c, lay.btn_strm_add, "XADD Event", BtnTone::Cyan, true, ov, Hit::BtnStreamAdd);
    draw_btn(surf, font, c, lay.btn_strm_read, "XREADGROUP", BtnTone::Violet, true, ov, Hit::BtnStreamReadGroup);
    draw_btn(surf, font, c, lay.btn_strm_ack, "XACK Next", BtnTone::Success, pel > 0, ov, Hit::BtnStreamAck);
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.strm_card.left + 10, lay.strm_card.top + 36, lay.strm_card.width() - 20, 18),
        "Consumer Group 'workers' (worker-1) — [PEL] = Pending Entry List awaiting XACK:",
        Weight::Regular,
        10,
        c.muted,
    );

    for (i, line) in rows.iter().take(VISIBLE_STREAM_ROWS).enumerate() {
        let r = lay.strm_rows[i];
        let is_pel = line.contains("[PEL]");
        surf.fill_rounded_rect(r, 4, if is_pel { c.amber_soft } else { c.inset });
        draw_left_text(
            surf,
            font,
            inset_rect(r, 8, 0),
            line,
            Weight::Regular,
            11,
            if is_pel { c.amber } else { c.text },
        );
    }
}

fn draw_server_6379(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &KeyFluxState,
    ov: &RenderOverlay,
) {
    let lay = &state.layout;

    // Top control & KPI card
    draw_card(surf, lay.srv_ctrl_card, c);
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.srv_ctrl_card.left + 10, lay.srv_ctrl_card.top + 10, 380, 20),
        &format!("RESP2/RESP3 TCP SERVER  |  tcp://{}", state.tcp_bind_addr),
        Weight::Bold,
        11,
        if state.tcp_running { c.emerald } else { c.text },
    );
    draw_btn(
        surf,
        font,
        c,
        lay.btn_srv_start_stop,
        if state.tcp_running { "Stop TCP :6379" } else { "Start TCP :6379" },
        if state.tcp_running { BtnTone::Danger } else { BtnTone::Success },
        true,
        ov,
        Hit::BtnServerStartStop,
    );
    draw_btn(
        surf,
        font,
        c,
        lay.btn_srv_selftest,
        "Run Live TCP Self-Test",
        BtnTone::Accent,
        true,
        ov,
        Hit::BtnServerSelfTest,
    );

    let kpis = [
        (
            "STATUS",
            if state.tcp_running { "ONLINE :6379" } else { "STOPPED" },
            if state.tcp_running { c.emerald } else { c.amber },
        ),
        (
            "CLIENTS",
            &format!("{} TCP / {} total", state.tcp_clients_count, state.server.clients.len()),
            c.cyan,
        ),
        (
            "COMMANDS / HIT%",
            &format!("{} ops ({}%)", state.server.total_commands, state.server.hit_rate_pct()),
            c.violet,
        ),
        (
            "WIRE RX / TX",
            &format!(
                "{} / {}",
                format_bytes_human(state.tcp_bytes_rx as usize),
                format_bytes_human(state.tcp_bytes_tx as usize)
            ),
            c.accent,
        ),
    ];
    for (i, (label, val, col)) in kpis.iter().enumerate() {
        let r = lay.srv_kpi_cards[i];
        surf.fill_rounded_rect(r, 5, c.inset);
        surf.draw_rounded_outline(r, 5, c.line);
        draw_left_text(surf, font, Rect::from_xywh(r.left + 8, r.top + 8, r.width() - 16, 16), label, Weight::Bold, 10, c.muted);
        draw_left_text(surf, font, Rect::from_xywh(r.left + 8, r.top + 30, r.width() - 16, 22), val, Weight::Bold, 12, *col);
    }

    // Connected Clients card
    draw_card(surf, lay.srv_clients_card, c);
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.srv_clients_card.left + 10, lay.srv_clients_card.top + 6, 460, 18),
        &format!("ACTIVE SESSIONS ({} / 16 max — CLIENT LIST)", state.server.clients.len()),
        Weight::Bold,
        10,
        c.muted,
    );
    for (i, cli) in state.server.clients.iter().take(VISIBLE_CLIENTS).enumerate() {
        let r = lay.srv_client_rows[i];
        surf.fill_rounded_rect(r, 3, if i % 2 == 1 { c.zebra } else { c.inset });
        let txt = format!(
            "#{}  {:<18}  db={}  RESP{}  sub={}  cmds={}  last={}",
            cli.id,
            cli.peer,
            cli.db,
            if cli.resp3 { 3 } else { 2 },
            cli.subscription_count(),
            cli.cmds_run,
            if cli.last_cmd.is_empty() { "-" } else { &cli.last_cmd },
        );
        draw_left_text(surf, font, inset_rect(r, 8, 0), &txt, Weight::Regular, 10, c.text);
    }

    // Live MONITOR traffic log
    draw_card(surf, lay.srv_monitor_card, c);
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.srv_monitor_card.left + 10, lay.srv_monitor_card.top + 6, 520, 18),
        "LIVE MONITOR STREAM (most recent commands & TCP wire activity)",
        Weight::Bold,
        10,
        c.muted,
    );
    for (i, m) in state
        .server
        .wire_log
        .iter()
        .rev()
        .take(VISIBLE_MONITOR_ROWS)
        .enumerate()
    {
        let r = lay.srv_monitor_rows[i];
        surf.fill_rect(r, if i % 2 == 1 { c.zebra } else { c.panel });
        let txt = format!("[#{} db{} {}]  {}", m.client_id, m.db, m.peer, m.cmd_summary);
        draw_left_text(
            surf,
            font,
            inset_rect(r, 8, 0),
            &txt,
            Weight::Regular,
            10,
            if m.is_error { c.danger } else { c.text },
        );
    }
}

fn draw_persist_stats(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &KeyFluxState,
    ov: &RenderOverlay,
) {
    let lay = &state.layout;

    draw_card(surf, lay.per_ctrl_card, c);
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.per_ctrl_card.left + 10, lay.per_ctrl_card.top + 10, lay.per_ctrl_card.width() - 20, 20),
        &format!("CRASH-SAFE PERSISTENCE  |  Snapshot: {SNAP_PATH}  |  AOF: {AOF_PATH}"),
        Weight::Bold,
        10,
        c.cyan,
    );
    draw_btn(surf, font, c, lay.btn_per_save, "SAVE KFSNAP01", BtnTone::Success, true, ov, Hit::BtnPersistSave);
    draw_btn(surf, font, c, lay.btn_per_rewrite, "BGREWRITEAOF", BtnTone::Violet, true, ov, Hit::BtnPersistRewrite);
    draw_btn(surf, font, c, lay.btn_per_reseed, "Reseed Starter", BtnTone::Cyan, true, ov, Hit::BtnReseedSample);
    draw_btn(surf, font, c, lay.btn_per_flush, "Flush Active DB", BtnTone::Danger, true, ov, Hit::BtnFlushDb);

    draw_card(surf, lay.per_info_card, c);
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.per_info_card.left + 10, lay.per_info_card.top + 6, 460, 18),
        "SERVER INFO / MEMORY / KEYSPACE / PERSISTENCE METRICS",
        Weight::Bold,
        10,
        c.muted,
    );

    let info_lines: Vec<(&str, String, Color)> = alloc::vec![
        ("Server Version", String::from(SERVER_VERSION), c.accent),
        ("Protocol Support", String::from("RESP2 + RESP3 (HELLO 2/3, Pipelining, Inline, MONITOR)"), c.cyan),
        ("Total Live Keys", format!("{} keys across 16 DBs (DB{}: {} keys)", state.server.ks.total_keys(), state.active_db, state.server.ks.db_size_peek(state.active_db)), c.emerald),
        ("Estimated Memory", format_bytes_human(state.server.ks.approx_memory_bytes()), c.text),
        ("Keyspace Hits / Misses", format!("{} hits / {} misses ({}% hit rate)", state.server.ks.keyspace_hits, state.server.ks.keyspace_misses, state.server.hit_rate_pct()), c.emerald),
        ("Expired / Evicted Keys", format!("{} expired | {} LRU evicted", state.server.ks.expired_keys, state.server.ks.evicted_keys), c.amber),
        ("AOF Buffer Size", format!("{} ({} rewrites, enabled={})", format_bytes_human(state.server.aof_buf.len()), state.server.aof_rewrites, state.server.aof_enabled), c.violet),
        ("Last Snapshot CRC32C", format!("0x{:08x} (dirty={})", state.server.last_snap_crc, state.server.dirty_persist), c.cyan),
        ("Cached Lua Scripts", format!("{} SHA-1 script(s) loaded (EVAL / EVALSHA)", state.server.scripts.len()), c.text),
        ("Supported Data Types", String::from("String, Hash, List, Set, ZSet, Stream+Groups, HyperLogLog, Bitmap"), c.text),
        ("Transactions & Locks", String::from("MULTI / EXEC / DISCARD / WATCH optimistic lock + SET NX PX"), c.text),
        ("CLI Commands", String::from("keyflux exec | serve | client | loopback-test | save | info"), c.muted),
    ];

    for (i, (k, v, col)) in info_lines.iter().take(VISIBLE_INFO_ROWS).enumerate() {
        let r = lay.per_info_rows[i];
        if i % 2 == 1 {
            surf.fill_rect(r, c.zebra);
        }
        draw_left_text(surf, font, Rect::from_xywh(r.left + 8, r.top, 190, r.height()), k, Weight::Bold, 11, c.muted);
        draw_left_text(surf, font, Rect::from_xywh(r.left + 204, r.top, r.width() - 212, r.height()), v, Weight::Regular, 11, *col);
    }
}

fn draw_status_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &KeyFluxState,
) {
    let sb = state.layout.status_bar;
    surf.fill_rect(sb, c.panel);
    surf.fill_rect(Rect::new(sb.left, sb.top, sb.right, sb.top + 1), c.line);
    let col = match state.status_tone {
        StatusTone::Info => c.cyan,
        StatusTone::Ok => c.emerald,
        StatusTone::Warn => c.amber,
        StatusTone::Error => c.danger,
    };
    let dot = Rect::from_xywh(sb.left + 10, sb.top + 8, 8, 8);
    surf.fill_rounded_rect(dot, 4, col);
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(sb.left + 26, sb.top + 2, sb.width() - 230, sb.height() - 4),
        &state.status_msg,
        Weight::Regular,
        11,
        c.text,
    );
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(sb.right - 196, sb.top + 2, 188, sb.height() - 4),
        "Alt+1..5 Tabs | Ctrl+Enter Run",
        Weight::Regular,
        10,
        c.muted,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    rect: Rect,
    label: &str,
    tone: BtnTone,
    enabled: bool,
    ov: &RenderOverlay,
    hit: Hit,
) {
    let hovered = enabled && ov.hover == Some(hit);
    let pressed = enabled && ov.pressed == Some(hit);
    let (bg, border, fg) = if !enabled {
        (c.inset, c.line, c.muted)
    } else {
        match tone {
            BtnTone::Accent => (
                if pressed { c.accent_soft } else { c.accent },
                c.accent,
                if pressed { c.accent } else { c.accent_text },
            ),
            BtnTone::Cyan => (
                if pressed { c.pressed_bg } else { c.cyan_soft },
                if hovered { c.cyan } else { c.line },
                c.cyan,
            ),
            BtnTone::Success => (
                if pressed { c.pressed_bg } else { c.emerald_soft },
                if hovered { c.emerald } else { c.line },
                c.emerald,
            ),
            BtnTone::Warning => (
                if pressed { c.pressed_bg } else { c.amber_soft },
                if hovered { c.amber } else { c.line },
                c.amber,
            ),
            BtnTone::Violet => (
                if pressed { c.pressed_bg } else { c.violet_soft },
                if hovered { c.violet } else { c.line },
                c.violet,
            ),
            BtnTone::Danger => (
                if pressed { c.pressed_bg } else { c.danger_soft },
                if hovered { c.danger } else { c.line },
                c.danger,
            ),
            BtnTone::Neutral => (
                if pressed { c.pressed_bg } else if hovered { c.hover_bg } else { c.raised },
                if hovered { c.accent } else { c.line },
                c.text,
            ),
        }
    };
    surf.fill_rounded_rect(rect, 5, bg);
    surf.draw_rounded_outline(rect, 5, border);
    draw_centered_text(surf, font, rect, label, Weight::Bold, 11, fg);
}

fn draw_card(surf: &mut SurfaceMut<'_>, rect: Rect, c: &Palette) {
    surf.fill_rounded_rect(rect, 6, c.panel);
    surf.draw_rounded_outline(rect, 6, c.line);
}

fn inset_rect(r: Rect, dx: i32, dy: i32) -> Rect {
    Rect::new(
        r.left + dx,
        r.top + dy,
        (r.right - dx).max(r.left + dx),
        (r.bottom - dy).max(r.top + dy),
    )
}

fn draw_left_text(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    text: &str,
    weight: Weight,
    size_px: u16,
    color: Color,
) {
    let max_w = rect.width().max(0);
    if max_w < 8 {
        return;
    }
    let clipped = ellipsize_px(text, weight, size_px, max_w);
    let cell_top = rect.top + (rect.height() - FONT_H) / 2;
    let _ = fonts::draw_text(
        surf, font, weight, size_px, rect.left, cell_top, &clipped, color, rect,
    );
}

fn draw_centered_text(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    text: &str,
    weight: Weight,
    size_px: u16,
    color: Color,
) {
    let max_w = rect.width().saturating_sub(6).max(0);
    if max_w < 6 {
        return;
    }
    let clipped = ellipsize_px(text, weight, size_px, max_w);
    let tw = fonts::text_width(weight, size_px, &clipped);
    let x = rect.left + (rect.width() - tw) / 2;
    let cell_top = rect.top + (rect.height() - FONT_H) / 2;
    let _ = fonts::draw_text(surf, font, weight, size_px, x, cell_top, &clipped, color, rect);
}

fn ellipsize_px(text: &str, weight: Weight, size_px: u16, max_w: i32) -> String {
    if fonts::text_width(weight, size_px, text) <= max_w {
        return String::from(text);
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut probe = out.clone();
        probe.push(ch);
        probe.push_str("..");
        if fonts::text_width(weight, size_px, &probe) > max_w {
            break;
        }
        out.push(ch);
    }
    if !out.is_empty() {
        out.push_str("..");
    }
    out
}

fn wrap_chars(text: &str, max_cols: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for raw in text.split('\n') {
        let mut cur = String::new();
        for ch in raw.chars() {
            if cur.chars().count() >= max_cols {
                lines.push(core::mem::take(&mut cur));
            }
            cur.push(ch);
        }
        lines.push(cur);
    }
    lines
}
