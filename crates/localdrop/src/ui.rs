//! LocalDrop native `uitk` dark-glass + emerald desktop renderer (`target_os = "none"`).

use alloc::{format, string::String};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    widgets,
};

use crate::engine::{
    build_manifest_preview_lines, file_type_tag, format_bytes, short_hash, truncate_end, AppState,
    HistoryFilter, Hit, InputField, Layout, PeerStatus, Protocol, QueueItemStatus, StatusTone, Tab,
    TransferDirection, BROWSER_ROWS, HISTORY_ROWS, INBOX_ROWS, OFFER_ROWS, PEER_ROWS,
    PROTOCOL_VERSION, QUEUE_ROWS, SIDEBAR_W, STATUSBAR_H, WIN_H,
};

const EMERALD: Color = Color::rgb(16, 185, 129);
const EMERALD_BRIGHT: Color = Color::rgb(52, 211, 153);
const EMERALD_TINT: Color = Color::rgb(16, 62, 54);
const EMERALD_CARD: Color = Color::rgb(18, 48, 46);
const EMERALD_INK: Color = Color::rgb(236, 253, 245);
const AMBER: Color = Color::rgb(251, 191, 36);
const AMBER_TINT: Color = Color::rgb(66, 48, 18);
const CYAN: Color = Color::rgb(56, 189, 248);
const CYAN_TINT: Color = Color::rgb(20, 52, 74);
const CORAL: Color = Color::rgb(251, 113, 133);
const CORAL_TINT: Color = Color::rgb(72, 24, 38);

struct Colors {
    bar: Color,
    surface: Color,
    raised: Color,
    inset: Color,
    line: Color,
    text: Color,
    muted: Color,
}

impl Colors {
    fn live() -> Self {
        let theme = desktop_theme();
        let p = theme.palette();
        Self {
            bar: Color::from_xrgb_u32(p.bar),
            surface: Color::from_xrgb_u32(p.surface),
            raised: Color::from_xrgb_u32(p.raised),
            inset: Color::from_xrgb_u32(p.inset),
            line: Color::from_xrgb_u32(p.line),
            text: Color::from_xrgb_u32(p.text),
            muted: Color::from_xrgb_u32(p.muted),
        }
    }
}

pub fn paint(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &AppState, active: bool) {
    let c = Colors::live();
    widgets::draw_window_frame(
        surf,
        font,
        "LocalDrop — LAN File Sharing (LocalSend v2)",
        active,
        true,
    );

    // Base workspace backdrop
    surf.fill_rect(Layout::main_rect(), c.surface);
    surf.fill_rect(Layout::sidebar_rect(), c.bar);
    surf.fill_rect(
        Rect::new(SIDEBAR_W, 32, SIDEBAR_W + 1, WIN_H as i32 - STATUSBAR_H),
        c.line,
    );

    draw_sidebar(surf, font, &c, state);

    match state.tab {
        Tab::Send => draw_send_view(surf, font, &c, state),
        Tab::Peers => draw_peers_view(surf, font, &c, state),
        Tab::Receive => draw_receive_view(surf, font, &c, state),
        Tab::History => draw_history_view(surf, font, &c, state),
        Tab::Settings => draw_settings_view(surf, font, &c, state),
    }

    draw_statusbar(surf, font, &c, state);
}

// ============================================================================
// Reusable Styled Primitives
// ============================================================================

fn draw_card(surf: &mut SurfaceMut<'_>, rect: Rect, bg: Color, border: Color) {
    surf.fill_rounded_rect(rect, 8, bg);
    surf.draw_rounded_outline(rect, 8, border);
}

fn draw_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    rect: Rect,
    label: &str,
    primary: bool,
    danger: bool,
    hovered: bool,
) {
    let (bg, border, ink) = if primary {
        (
            if hovered { EMERALD_BRIGHT } else { EMERALD },
            EMERALD_BRIGHT,
            Color::rgb(6, 28, 22),
        )
    } else if danger {
        (
            if hovered { Color::rgb(96, 28, 44) } else { CORAL_TINT },
            CORAL,
            CORAL,
        )
    } else {
        (
            if hovered { Color::rgb(46, 65, 88) } else { c.raised },
            if hovered { EMERALD_BRIGHT } else { c.line },
            c.text,
        )
    };
    let r = if rect.height() <= 24 { 5 } else { 6 };
    surf.fill_rounded_rect(rect, r, bg);
    surf.draw_rounded_outline(rect, r, border);
    let px = if rect.height() <= 22 { 12 } else { 14 };
    let weight = if primary { Weight::Bold } else { Weight::Regular };
    let tw = fonts::text_width(weight, px, label);
    let tx = rect.left + ((rect.width() - tw) / 2).max(4);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    let clip = Rect::new(rect.left + 2, rect.top + 1, rect.right - 2, rect.bottom - 1);
    fonts::draw_text(surf, font, weight, px, tx, ty, label, ink, clip);
}

fn draw_pill(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    text: &str,
    bg: Color,
    fg: Color,
) {
    surf.fill_rounded_rect(rect, 4, bg);
    let tw = fonts::text_width(Weight::Bold, 12, text);
    let tx = rect.left + ((rect.width() - tw) / 2).max(2);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, Weight::Bold, 12, tx, ty, text, fg, rect);
}

fn draw_input_box(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    rect: Rect,
    value: &str,
    placeholder: &str,
    focused: bool,
    secret: bool,
) {
    let bg = if focused {
        Color::rgb(12, 34, 40)
    } else {
        c.inset
    };
    surf.fill_rounded_rect(rect, 5, bg);
    surf.draw_rounded_outline(rect, 5, if focused { EMERALD_BRIGHT } else { c.line });
    let clip = Rect::new(rect.left + 7, rect.top + 1, rect.right - 7, rect.bottom - 1);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    let masked: String = if secret && !value.is_empty() {
        value.chars().map(|_| '*').collect()
    } else {
        String::new()
    };
    let showing = if value.is_empty() && !focused {
        placeholder
    } else if secret {
        &masked
    } else {
        value
    };
    let ink = if value.is_empty() && !focused {
        c.muted
    } else {
        c.text
    };
    let end_x = fonts::draw_text(surf, font, Weight::Regular, 14, clip.left, ty, showing, ink, clip);
    if focused {
        let cx = end_x.min(clip.right - 2).max(clip.left);
        surf.fill_rect(Rect::from_xywh(cx + 1, rect.top + 5, 2, rect.height() - 10), EMERALD_BRIGHT);
    }
}

fn draw_proto_toggle_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    rect: Rect,
    proto: Protocol,
    hovered: bool,
) {
    let is_https = proto == Protocol::Https;
    let (bg, border, ink) = if is_https {
        (
            if hovered { Color::rgb(22, 78, 66) } else { EMERALD_TINT },
            EMERALD_BRIGHT,
            EMERALD_BRIGHT,
        )
    } else {
        (
            if hovered { Color::rgb(26, 68, 96) } else { CYAN_TINT },
            if hovered { CYAN } else { c.line },
            CYAN,
        )
    };
    surf.fill_rounded_rect(rect, 6, bg);
    surf.draw_rounded_outline(rect, 6, border);
    let label = proto.label();
    let tw = fonts::text_width(Weight::Bold, 14, label);
    let tx = rect.left + ((rect.width() - tw) / 2).max(4);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    let clip = Rect::new(rect.left + 2, rect.top + 1, rect.right - 2, rect.bottom - 1);
    fonts::draw_text(surf, font, Weight::Bold, 14, tx, ty, label, ink, clip);
}

fn draw_radar_emblem(surf: &mut SurfaceMut<'_>, cx: i32, cy: i32) {
    let clip = surf.bounds();
    surf.fill_circle(cx, cy, 17, EMERALD_TINT, clip);
    surf.fill_circle(cx, cy, 13, Color::rgb(12, 46, 42), clip);
    surf.fill_circle(cx, cy, 9, EMERALD_TINT, clip);
    surf.fill_circle(cx, cy, 5, EMERALD_BRIGHT, clip);
    // Tiny orbital signal node
    surf.fill_circle(cx + 9, cy - 8, 3, CYAN, clip);
}

fn draw_nav_glyph(surf: &mut SurfaceMut<'_>, tab: Tab, x: i32, y: i32, color: Color) {
    match tab {
        Tab::Send => {
            // Up-right paper plane / send arrow
            surf.fill_rect(Rect::from_xywh(x + 2, y + 6, 10, 2), color);
            surf.fill_rect(Rect::from_xywh(x + 8, y + 2, 2, 10), color);
            surf.fill_rect(Rect::from_xywh(x + 10, y + 4, 2, 6), color);
        }
        Tab::Peers => {
            // Two connected peer dots
            let clip = surf.bounds();
            surf.fill_circle(x + 4, y + 7, 3, color, clip);
            surf.fill_circle(x + 12, y + 7, 3, color, clip);
            surf.fill_rect(Rect::from_xywh(x + 6, y + 6, 4, 2), color);
        }
        Tab::Receive => {
            // Downward tray arrow
            surf.fill_rect(Rect::from_xywh(x + 6, y + 2, 2, 7), color);
            surf.fill_rect(Rect::from_xywh(x + 4, y + 7, 6, 2), color);
            surf.fill_rect(Rect::from_xywh(x + 2, y + 11, 10, 2), color);
        }
        Tab::History => {
            // Three list bars
            surf.fill_rect(Rect::from_xywh(x + 2, y + 3, 10, 2), color);
            surf.fill_rect(Rect::from_xywh(x + 2, y + 7, 8, 2), color);
            surf.fill_rect(Rect::from_xywh(x + 2, y + 11, 10, 2), color);
        }
        Tab::Settings => {
            // Gear / node frame
            surf.draw_rect_outline(Rect::from_xywh(x + 2, y + 2, 10, 10), color, 2);
            surf.fill_rect(Rect::from_xywh(x + 6, y + 6, 2, 2), color);
        }
    }
}

// ============================================================================
// Sidebar & Statusbar
// ============================================================================

fn draw_sidebar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, c: &Colors, state: &AppState) {
    // Brand Header
    let brand_clip = Rect::from_xywh(10, 38, 174, 72);
    let title_clip = Rect::from_xywh(56, 42, 83, 24);
    draw_radar_emblem(surf, 31, 68);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        16,
        56,
        46,
        "LocalDrop",
        c.text,
        title_clip,
    );
    draw_pill(
        surf,
        font,
        Rect::from_xywh(142, 47, 36, 16),
        PROTOCOL_VERSION,
        EMERALD_TINT,
        EMERALD_BRIGHT,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        56,
        66,
        "LocalSend v2 LAN",
        c.muted,
        brand_clip,
    );
    surf.fill_circle(60, 91, 3, EMERALD_BRIGHT, brand_clip);
    let port_lbl = format!(":{} • {}", state.identity.port, state.identity.protocol.label());
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        68,
        83,
        &port_lbl,
        EMERALD_BRIGHT,
        brand_clip,
    );

    // Navigation Tabs
    for tab in Tab::ALL {
        let r = Layout::nav_tab_rect(tab);
        let active = state.tab == tab;
        let hovered = state.hover == Some(Hit::NavTab(tab));
        if active {
            surf.fill_rounded_rect(r, 7, EMERALD_TINT);
            surf.draw_rounded_outline(r, 7, EMERALD);
            surf.fill_rounded_rect(Rect::from_xywh(r.left + 3, r.top + 7, 3, 20), 1, EMERALD_BRIGHT);
        } else if hovered {
            surf.fill_rounded_rect(r, 7, c.raised);
        }
        let fg = if active { EMERALD_INK } else { c.text };
        draw_nav_glyph(
            surf,
            tab,
            r.left + 12,
            r.top + 10,
            if active { EMERALD_BRIGHT } else { c.muted },
        );
        let ty = r.top + (r.height() - FONT_H) / 2;
        let label_clip = Rect::new(r.left + 30, r.top, r.right - 34, r.bottom);
        fonts::draw_text(
            surf,
            font,
            if active { Weight::Bold } else { Weight::Regular },
            14,
            r.left + 32,
            ty,
            tab.label(),
            fg,
            label_clip,
        );

        let badge = match tab {
            Tab::Send => Some(format!("{}", state.queue.len())),
            Tab::Peers => Some(format!("{}", state.peers.len())),
            Tab::Receive if !state.remote_offers.is_empty() => {
                Some(format!("{}", state.remote_offers.len()))
            }
            Tab::History => Some(format!("{}", state.history.len())),
            _ => None,
        };
        if let Some(b) = badge {
            let br = Rect::from_xywh(r.right - 30, r.top + 8, 24, 18);
            draw_pill(
                surf,
                font,
                br,
                &b,
                if active { EMERALD } else { c.raised },
                if active { Color::rgb(6, 28, 22) } else { c.muted },
            );
        }
    }

    // Active Target Peer Card
    let tc = Layout::sidebar_target_card();
    draw_card(surf, tc, c.inset, c.line);
    let tc_clip = Rect::new(tc.left + 8, tc.top + 4, tc.right - 8, tc.bottom - 4);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        tc.left + 10,
        tc.top + 6,
        "TARGET",
        c.muted,
        Rect::new(tc.left + 8, tc.top + 4, tc.right - 68, tc.top + 24),
    );
    let (target_name, target_ep, target_proto, target_status) = if let Some(p) = state.active_peer() {
        (p.alias.clone(), p.host_port(), p.protocol, p.status)
    } else {
        (
            state.send_host.clone(),
            format!("{}:{}", state.send_host, state.send_port),
            state.send_proto,
            PeerStatus::Standby,
        )
    };
    let dot_col = match target_status {
        PeerStatus::Online | PeerStatus::Registered => EMERALD_BRIGHT,
        PeerStatus::Standby => AMBER,
        PeerStatus::Offline => CORAL,
    };
    draw_pill(
        surf,
        font,
        Rect::from_xywh(tc.right - 64, tc.top + 6, 42, 16),
        target_proto.label(),
        if target_proto == Protocol::Https { EMERALD_TINT } else { CYAN_TINT },
        if target_proto == Protocol::Https { EMERALD_BRIGHT } else { CYAN },
    );
    surf.fill_circle(tc.right - 13, tc.top + 14, 4, dot_col, tc);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        14,
        tc.left + 10,
        tc.top + 26,
        &truncate_end(&target_name, 16),
        c.text,
        tc_clip,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        tc.left + 10,
        tc.top + 45,
        &truncate_end(&target_ep, 20),
        EMERALD_BRIGHT,
        tc_clip,
    );
    draw_btn(
        surf,
        font,
        c,
        Layout::sidebar_ping_btn(),
        "Ping Peer (/info)",
        false,
        false,
        state.hover == Some(Hit::SidebarPing),
    );

    // Local Device Identity Card
    let ic = Layout::sidebar_identity_card();
    draw_card(surf, ic, c.inset, c.line);
    let ic_clip = Rect::new(ic.left + 8, ic.top + 4, ic.right - 8, ic.bottom - 4);
    fonts::draw_text(surf, font, Weight::Bold, 12, ic.left + 10, ic.top + 6, "THIS DEVICE", c.muted, ic_clip);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        14,
        ic.left + 10,
        ic.top + 24,
        &truncate_end(&state.identity.alias, 17),
        c.text,
        ic_clip,
    );
    let fp_short = format!("FP {}", short_hash(&state.identity.fingerprint));
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        ic.left + 10,
        ic.top + 41,
        &fp_short,
        c.muted,
        ic_clip,
    );
    draw_btn(
        surf,
        font,
        c,
        Layout::sidebar_copy_fp_btn(),
        "Copy Fingerprint",
        false,
        false,
        state.hover == Some(Hit::SidebarCopyFp),
    );
}

fn draw_statusbar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, c: &Colors, state: &AppState) {
    let sb = Layout::statusbar_rect();
    surf.fill_rect(sb, c.bar);
    surf.fill_rect(Rect::new(sb.left, sb.top, sb.right, sb.top + 1), c.line);
    let dot_col = match state.status_tone {
        StatusTone::Ok => EMERALD_BRIGHT,
        StatusTone::Info => CYAN,
        StatusTone::Warn => AMBER,
        StatusTone::Error => CORAL,
    };
    surf.fill_circle(sb.left + 12, sb.top + sb.height() / 2, 4, dot_col, sb);
    let ty = sb.top + (sb.height() - FONT_H) / 2;
    let left_clip = Rect::new(sb.left + 22, sb.top + 2, sb.right - 264, sb.bottom - 2);
    fonts::draw_text(surf, font, Weight::Regular, 12, left_clip.left, ty, &state.status_text, c.text, left_clip);

    let hint = "1-5 Tabs  Tab Focus  H Hash  S Send";
    let right_clip = Rect::new(sb.right - 258, sb.top + 2, sb.right - 8, sb.bottom - 2);
    fonts::draw_text(surf, font, Weight::Regular, 12, right_clip.left, ty, hint, c.muted, right_clip);
}

// ============================================================================
// View 0: Send Files
// ============================================================================

fn draw_send_view(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, c: &Colors, state: &AppState) {
    let hdr_clip = Rect::from_xywh(200, 38, 412, 42);
    fonts::draw_text(surf, font, Weight::Bold, 16, 202, 40, "Send Files over LAN", c.text, hdr_clip);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        202,
        60,
        "Browse /home, compute SHA-256 manifests, and send via LocalSend v2",
        c.muted,
        hdr_clip,
    );
    draw_btn(
        surf,
        font,
        c,
        Layout::send_hash_all_btn(),
        "Hash All",
        false,
        false,
        state.hover == Some(Hit::SendHashAll),
    );
    draw_btn(
        surf,
        font,
        c,
        Layout::send_push_btn(),
        "Send Now",
        true,
        false,
        state.hover == Some(Hit::SendPushNow),
    );

    // ---- Left Card: Local File Browser ----
    let bc = Layout::browser_card();
    draw_card(surf, bc, c.raised, c.line);
    surf.fill_rect(Rect::new(bc.left + 1, bc.top + 32, bc.right - 1, bc.top + 33), c.line);
    let path_clip = Rect::new(bc.left + 10, bc.top + 4, 366, bc.top + 30);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        bc.left + 10,
        bc.top + 10,
        &truncate_end(&state.current_dir, 22),
        EMERALD_BRIGHT,
        path_clip,
    );
    draw_btn(surf, font, c, Layout::browser_up_btn(), "Up", false, false, state.hover == Some(Hit::BrowserUp));
    draw_btn(surf, font, c, Layout::browser_refresh_btn(), "Ref", false, false, state.hover == Some(Hit::BrowserRefresh));
    draw_btn(surf, font, c, Layout::browser_new_sample_btn(), "+Note", false, false, state.hover == Some(Hit::BrowserNewSample));

    for i in 0..BROWSER_ROWS {
        let idx = state.browser_scroll + i;
        let Some(entry) = state.browser_entries.get(idx) else {
            break;
        };
        let r = Layout::browser_row_rect(i);
        let queued = !entry.is_dir && state.is_path_queued(&entry.full_path);
        let selected = idx == state.selected_browser && state.focused_input.is_none();
        let hovered = state.hover == Some(Hit::BrowserRow(idx));
        let bg = if queued {
            EMERALD_CARD
        } else if hovered {
            Color::rgb(46, 62, 84)
        } else if i % 2 == 0 {
            c.inset
        } else {
            c.surface
        };
        surf.fill_rounded_rect(r, 5, bg);
        if queued {
            surf.draw_rounded_outline(r, 5, EMERALD);
        } else if selected {
            surf.draw_rounded_outline(r, 5, CYAN);
        }
        let tag_r = Rect::from_xywh(r.left + 5, r.top + 5, 36, 18);
        if entry.is_dir {
            draw_pill(surf, font, tag_r, "DIR", AMBER_TINT, AMBER);
        } else {
            draw_pill(
                surf,
                font,
                tag_r,
                file_type_tag(&entry.name),
                if queued { EMERALD_TINT } else { CYAN_TINT },
                if queued { EMERALD_BRIGHT } else { CYAN },
            );
        }
        let ty = r.top + (r.height() - FONT_H) / 2;
        let name_clip = Rect::new(r.left + 46, r.top + 2, r.right - 74, r.bottom - 2);
        fonts::draw_text(
            surf,
            font,
            if queued { Weight::Bold } else { Weight::Regular },
            14,
            name_clip.left,
            ty,
            &truncate_end(&entry.name, 20),
            if queued { EMERALD_INK } else { c.text },
            name_clip,
        );
        let right_txt = if entry.is_dir {
            String::from("OPEN")
        } else if queued {
            format!("+ {}", format_bytes(entry.size))
        } else {
            format_bytes(entry.size)
        };
        let sz_clip = Rect::new(r.right - 72, r.top + 2, r.right - 4, r.bottom - 2);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            sz_clip.left,
            ty,
            &right_txt,
            if queued { EMERALD_BRIGHT } else { c.muted },
            sz_clip,
        );
    }

    let bfoot_clip = Rect::new(bc.left + 10, 398, 428, 422);
    let bfoot = format!(
        "{} items (click file to queue)",
        state.browser_entries.len()
    );
    fonts::draw_text(surf, font, Weight::Regular, 12, bfoot_clip.left, 402, &bfoot, c.muted, bfoot_clip);
    draw_btn(surf, font, c, Layout::browser_prev_btn(), "<", false, false, state.hover == Some(Hit::BrowserPrev));
    draw_btn(surf, font, c, Layout::browser_next_btn(), ">", false, false, state.hover == Some(Hit::BrowserNext));

    // ---- Right Card: Transfer Queue & Manifest Preview ----
    let qc = Layout::queue_card();
    draw_card(surf, qc, c.raised, c.line);
    surf.fill_rect(Rect::new(qc.left + 1, qc.top + 32, qc.right - 1, qc.top + 33), c.line);
    let qhdr_clip = Rect::new(qc.left + 10, qc.top + 4, 700, qc.top + 30);
    let qtitle = format!(
        "Queue ({} • {})",
        state.queue.len(),
        format_bytes(state.queue_total_bytes())
    );
    fonts::draw_text(surf, font, Weight::Bold, 14, qc.left + 10, qc.top + 9, &qtitle, c.text, qhdr_clip);
    draw_btn(surf, font, c, Layout::queue_save_btn(), "Save", false, false, state.hover == Some(Hit::QueueSaveManifest));
    draw_btn(surf, font, c, Layout::queue_clear_btn(), "Clear", false, true, state.hover == Some(Hit::QueueClear));

    if state.queue.is_empty() {
        let emp = Rect::from_xywh(520, 180, 276, 56);
        draw_card(surf, emp, c.inset, c.line);
        fonts::draw_text(surf, font, Weight::Bold, 14, emp.left + 16, emp.top + 12, "No files queued yet", c.muted, emp);
        fonts::draw_text(surf, font, Weight::Regular, 12, emp.left + 16, emp.top + 32, "Click any file on the left to add", c.muted, emp);
    } else {
        for i in 0..QUEUE_ROWS {
            let idx = state.queue_scroll + i;
            let Some(item) = state.queue.get(idx) else {
                break;
            };
            let r = Layout::queue_row_rect(i);
            draw_card(surf, r, c.inset, if item.status == QueueItemStatus::Sent { EMERALD } else { c.line });
            let nclip = Rect::new(r.left + 8, r.top + 3, r.right - 88, r.top + 22);
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                14,
                nclip.left,
                r.top + 4,
                &truncate_end(&item.name, 20),
                c.text,
                nclip,
            );
            let (pbg, pfg) = match item.status {
                QueueItemStatus::Hashed => (EMERALD_TINT, EMERALD_BRIGHT),
                QueueItemStatus::Sent => (EMERALD, Color::rgb(6, 28, 22)),
                QueueItemStatus::Pending => (AMBER_TINT, AMBER),
                QueueItemStatus::Failed => (CORAL_TINT, CORAL),
            };
            draw_pill(
                surf,
                font,
                Rect::from_xywh(r.right - 82, r.top + 4, 54, 18),
                item.status.label(),
                pbg,
                pfg,
            );
            draw_btn(
                surf,
                font,
                c,
                Layout::queue_remove_btn(i),
                "x",
                false,
                true,
                state.hover == Some(Hit::QueueRemove(idx)),
            );

            let sub_clip = Rect::new(r.left + 8, r.top + 24, r.right - 8, r.bottom - 2);
            let sha_str = if item.sha256.is_empty() {
                String::from("sha256: click Hash All")
            } else {
                format!("sha256: {}", short_hash(&item.sha256))
            };
            let line2 = format!("{}  •  {}", format_bytes(item.size), sha_str);
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                sub_clip.left,
                r.top + 24,
                &line2,
                if item.sha256.is_empty() { AMBER } else { EMERALD_BRIGHT },
                sub_clip,
            );
        }
    }

    // Queue summary + scroll buttons
    let qsum_clip = Rect::new(514, 312, 742, 332);
    let qsum = format!(
        "SHA-256: {}/{} verified",
        state.queue_hashed_count(),
        state.queue.len()
    );
    fonts::draw_text(surf, font, Weight::Regular, 12, 514, 314, &qsum, c.muted, qsum_clip);
    draw_btn(surf, font, c, Layout::queue_prev_btn(), "^", false, false, state.hover == Some(Hit::QueuePrev));
    draw_btn(surf, font, c, Layout::queue_next_btn(), "v", false, false, state.hover == Some(Hit::QueueNext));

    // Manifest Preview Inset Box
    let mb = Layout::manifest_box();
    draw_card(surf, mb, c.inset, c.line);
    draw_btn(
        surf,
        font,
        c,
        Layout::copy_manifest_btn(),
        "Copy JSON",
        false,
        false,
        state.hover == Some(Hit::CopyManifestJson),
    );
    let preview = build_manifest_preview_lines(&state.identity, &state.queue);
    for (idx, line) in preview.iter().enumerate() {
        let ly = mb.top + 6 + (idx as i32) * 18;
        let max_r = if idx == 0 { mb.right - 82 } else { mb.right - 6 };
        let lclip = Rect::new(mb.left + 8, ly, max_r, ly + 17);
        let col = if idx == 0 { CYAN } else if idx == 2 { EMERALD_BRIGHT } else { c.muted };
        fonts::draw_text(surf, font, Weight::Regular, 12, lclip.left, ly, line, col, lclip);
    }

    // ---- Bottom Destination Strip ----
    let ts = Layout::target_strip_card();
    draw_card(surf, ts, c.raised, c.line);
    fonts::draw_text(surf, font, Weight::Bold, 12, 208, 445, "Peers:", c.muted, ts);
    for (i, peer) in state.peers.iter().take(4).enumerate() {
        let cr = Layout::quick_peer_chip(i);
        let selected = i == state.selected_peer;
        let hovered = state.hover == Some(Hit::QuickPeerChip(i));
        surf.fill_rounded_rect(
            cr,
            5,
            if selected {
                EMERALD_TINT
            } else if hovered {
                Color::rgb(46, 65, 88)
            } else {
                c.inset
            },
        );
        surf.draw_rounded_outline(cr, 5, if selected { EMERALD_BRIGHT } else { c.line });
        let ty = cr.top + (cr.height() - FONT_H) / 2;
        let cclip = Rect::new(cr.left + 6, cr.top + 1, cr.right - 6, cr.bottom - 1);
        fonts::draw_text(
            surf,
            font,
            if selected { Weight::Bold } else { Weight::Regular },
            12,
            cclip.left,
            ty,
            &truncate_end(&peer.alias, 17),
            if selected { EMERALD_INK } else { c.text },
            cclip,
        );
    }

    fonts::draw_text(surf, font, Weight::Regular, 12, 208, 471, "Peer Host / IP", c.muted, ts);
    fonts::draw_text(surf, font, Weight::Regular, 12, 426, 471, "Port", c.muted, ts);
    fonts::draw_text(surf, font, Weight::Regular, 12, 506, 471, "Proto", c.muted, ts);
    fonts::draw_text(surf, font, Weight::Regular, 12, 584, 471, "PIN (opt)", c.muted, ts);

    draw_input_box(
        surf,
        font,
        c,
        Layout::send_host_input(),
        &state.send_host,
        "192.168.1.42",
        state.focused_input == Some(InputField::SendHost),
        false,
    );
    draw_input_box(
        surf,
        font,
        c,
        Layout::send_port_input(),
        &state.send_port,
        "53317",
        state.focused_input == Some(InputField::SendPort),
        false,
    );
    draw_proto_toggle_btn(
        surf,
        font,
        c,
        Layout::send_proto_btn(),
        state.send_proto,
        state.hover == Some(Hit::SendProtoToggle),
    );
    draw_input_box(
        surf,
        font,
        c,
        Layout::send_pin_input(),
        &state.send_pin,
        "None",
        state.focused_input == Some(InputField::SendPin),
        true,
    );
    draw_btn(
        surf,
        font,
        c,
        Layout::send_announce_btn(),
        "Register /v2",
        false,
        false,
        state.hover == Some(Hit::SendAnnounce),
    );
}

// ============================================================================
// View 1: LAN Peers
// ============================================================================

fn draw_peers_view(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, c: &Colors, state: &AppState) {
    let hdr_clip = Rect::from_xywh(200, 38, 400, 42);
    fonts::draw_text(surf, font, Weight::Bold, 16, 202, 40, "LAN Peer Directory", c.text, hdr_clip);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        202,
        60,
        "Configure LocalSend v2 endpoints, verify /info capability, and register",
        c.muted,
        hdr_clip,
    );
    draw_btn(
        surf,
        font,
        c,
        Layout::peers_probe_btn(),
        "Probe /info",
        false,
        false,
        state.hover == Some(Hit::PeersProbeSelected),
    );
    draw_btn(
        surf,
        font,
        c,
        Layout::peers_add_btn(),
        "+ Add Peer",
        true,
        false,
        state.hover == Some(Hit::PeersAddNew),
    );

    let lc = Layout::peers_list_card();
    draw_card(surf, lc, c.raised, c.line);
    surf.fill_rect(Rect::new(lc.left + 1, lc.top + 26, lc.right - 1, lc.top + 27), c.line);
    fonts::draw_text(surf, font, Weight::Bold, 12, 216, 90, "DEVICE ALIAS", c.muted, lc);
    fonts::draw_text(surf, font, Weight::Bold, 12, 376, 90, "ENDPOINT", c.muted, lc);
    fonts::draw_text(surf, font, Weight::Bold, 12, 540, 90, "TYPE", c.muted, lc);
    fonts::draw_text(surf, font, Weight::Bold, 12, 608, 90, "PROTO", c.muted, lc);
    fonts::draw_text(surf, font, Weight::Bold, 12, 686, 90, "STATUS", c.muted, lc);
    draw_btn(surf, font, c, Layout::peers_prev_btn(), "<", false, false, state.hover == Some(Hit::PeersPrev));
    draw_btn(surf, font, c, Layout::peers_next_btn(), ">", false, false, state.hover == Some(Hit::PeersNext));

    for i in 0..PEER_ROWS {
        let idx = state.peer_scroll + i;
        let Some(peer) = state.peers.get(idx) else {
            break;
        };
        let r = Layout::peer_row_rect(i);
        let selected = idx == state.selected_peer;
        let hovered = state.hover == Some(Hit::PeerRow(idx));
        let bg = if selected {
            EMERALD_CARD
        } else if hovered {
            Color::rgb(46, 62, 84)
        } else if i % 2 == 0 {
            c.inset
        } else {
            c.surface
        };
        surf.fill_rounded_rect(r, 5, bg);
        if selected {
            surf.draw_rounded_outline(r, 5, EMERALD_BRIGHT);
        }
        let ty = r.top + (r.height() - FONT_H) / 2;
        fonts::draw_text(
            surf,
            font,
            if selected { Weight::Bold } else { Weight::Regular },
            14,
            216,
            ty,
            &truncate_end(&peer.alias, 18),
            if selected { EMERALD_INK } else { c.text },
            Rect::new(214, r.top, 370, r.bottom),
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            376,
            ty,
            &truncate_end(&peer.host_port(), 20),
            CYAN,
            Rect::new(374, r.top, 534, r.bottom),
        );
        draw_pill(
            surf,
            font,
            Rect::from_xywh(540, r.top + 5, 50, 19),
            peer.device_type.badge(),
            c.raised,
            c.muted,
        );
        draw_pill(
            surf,
            font,
            Rect::from_xywh(608, r.top + 5, 54, 19),
            peer.protocol.label(),
            if peer.protocol == Protocol::Https { EMERALD_TINT } else { CYAN_TINT },
            if peer.protocol == Protocol::Https { EMERALD_BRIGHT } else { CYAN },
        );
        let (sbg, sfg) = match peer.status {
            PeerStatus::Online | PeerStatus::Registered => (EMERALD_TINT, EMERALD_BRIGHT),
            PeerStatus::Standby => (AMBER_TINT, AMBER),
            PeerStatus::Offline => (CORAL_TINT, CORAL),
        };
        draw_pill(
            surf,
            font,
            Rect::from_xywh(686, r.top + 5, 96, 19),
            peer.status.label(),
            sbg,
            sfg,
        );
    }

    // Peer Editor Card
    let ec = Layout::peer_editor_card();
    draw_card(surf, ec, c.raised, c.line);
    fonts::draw_text(surf, font, Weight::Bold, 14, 212, 330, "Peer Configuration", c.text, ec);
    if let Some(p) = state.active_peer() {
        let note = format!("{} • FP {}", p.last_note, short_hash(&p.fingerprint));
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            380,
            332,
            &truncate_end(&note, 52),
            c.muted,
            Rect::new(380, 326, 800, 350),
        );
    }

    fonts::draw_text(surf, font, Weight::Regular, 12, 212, 351, "Alias", c.muted, ec);
    fonts::draw_text(surf, font, Weight::Regular, 12, 444, 351, "Host / IPv4", c.muted, ec);
    fonts::draw_text(surf, font, Weight::Regular, 12, 656, 351, "Port", c.muted, ec);
    fonts::draw_text(surf, font, Weight::Regular, 12, 740, 351, "Proto", c.muted, ec);

    draw_input_box(
        surf,
        font,
        c,
        Layout::peer_alias_input(),
        &state.edit_peer_alias,
        "Peer Alias",
        state.focused_input == Some(InputField::PeerAlias),
        false,
    );
    draw_input_box(
        surf,
        font,
        c,
        Layout::peer_host_input(),
        &state.edit_peer_host,
        "192.168.1.42",
        state.focused_input == Some(InputField::PeerHost),
        false,
    );
    draw_input_box(
        surf,
        font,
        c,
        Layout::peer_port_input(),
        &state.edit_peer_port,
        "53317",
        state.focused_input == Some(InputField::PeerPort),
        false,
    );
    draw_proto_toggle_btn(
        surf,
        font,
        c,
        Layout::peer_proto_btn(),
        state.edit_peer_proto,
        state.hover == Some(Hit::PeerProtoToggle),
    );

    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        212,
        403,
        "Device Type",
        c.muted,
        Rect::new(212, 400, 354, 419),
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        364,
        403,
        "Model / Description",
        c.muted,
        Rect::new(364, 400, 798, 419),
    );
    draw_btn(
        surf,
        font,
        c,
        Layout::peer_type_btn(),
        state.edit_peer_type.as_str(),
        false,
        false,
        state.hover == Some(Hit::PeerTypeToggle),
    );
    draw_input_box(
        surf,
        font,
        c,
        Layout::peer_model_input(),
        &state.edit_peer_model,
        "OS / LocalSend version",
        state.focused_input == Some(InputField::PeerModel),
        false,
    );

    draw_btn(surf, font, c, Layout::peer_save_btn(), "Save Peer", true, false, state.hover == Some(Hit::PeerSave));
    draw_btn(surf, font, c, Layout::peer_ping_btn(), "Ping /info", false, false, state.hover == Some(Hit::PeerPing));
    draw_btn(surf, font, c, Layout::peer_register_btn(), "Register", false, false, state.hover == Some(Hit::PeerRegister));
    draw_btn(surf, font, c, Layout::peer_use_btn(), "Use in Send", false, false, state.hover == Some(Hit::PeerUseInSend));
    draw_btn(surf, font, c, Layout::peer_delete_btn(), "Delete", false, true, state.hover == Some(Hit::PeerDelete));
}

// ============================================================================
// View 2: Receive / Pull
// ============================================================================

fn draw_receive_view(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, c: &Colors, state: &AppState) {
    let hdr_clip = Rect::from_xywh(200, 38, 396, 42);
    fonts::draw_text(surf, font, Weight::Bold, 16, 202, 40, "Receive & Pull Files", c.text, hdr_clip);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        202,
        60,
        "Pull LocalSend v2 shares and verify SHA-256 checksums in inbox",
        c.muted,
        hdr_clip,
    );
    draw_btn(
        surf,
        font,
        c,
        Layout::receive_fetch_btn(),
        "Fetch Offer",
        false,
        false,
        state.hover == Some(Hit::ReceiveFetchOffer),
    );
    draw_btn(
        surf,
        font,
        c,
        Layout::receive_download_all_btn(),
        "Download All",
        true,
        false,
        state.hover == Some(Hit::ReceiveDownloadAll),
    );

    // Pull Source Card
    let pc = Layout::receive_pull_card();
    draw_card(surf, pc, c.raised, c.line);
    fonts::draw_text(surf, font, Weight::Regular, 12, 212, 96, "LocalSend v2 Share Endpoint (GET /prepare-download)", c.muted, pc);
    fonts::draw_text(surf, font, Weight::Regular, 12, 562, 96, "PIN", c.muted, pc);
    draw_input_box(
        surf,
        font,
        c,
        Layout::pull_endpoint_input(),
        &state.pull_endpoint,
        "http://10.0.2.2:53317",
        state.focused_input == Some(InputField::PullEndpoint),
        false,
    );
    draw_input_box(
        surf,
        font,
        c,
        Layout::pull_pin_input(),
        &state.pull_pin,
        "None",
        state.focused_input == Some(InputField::PullPin),
        true,
    );
    draw_btn(
        surf,
        font,
        c,
        Layout::receive_stage_demo_btn(),
        "Stage Demo Offer",
        false,
        false,
        state.hover == Some(Hit::ReceiveStageDemo),
    );

    // Remote Offers Card
    let oc = Layout::receive_offers_card();
    draw_card(surf, oc, c.raised, c.line);
    let offer_hdr = format!(
        "Remote Offer: {}  •  Session: {}",
        state.pull_peer_alias,
        if state.pull_session_id.is_empty() {
            "--"
        } else {
            &state.pull_session_id
        }
    );
    fonts::draw_text(surf, font, Weight::Bold, 14, 212, 175, &truncate_end(&offer_hdr, 66), c.text, oc);

    if state.remote_offers.is_empty() {
        let empty = Rect::from_xywh(212, 206, 586, 94);
        draw_card(surf, empty, c.inset, c.line);
        fonts::draw_text(surf, font, Weight::Bold, 14, empty.left + 16, empty.top + 16, "No active remote offer loaded", c.text, empty);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            empty.left + 16,
            empty.top + 40,
            "Click 'Fetch Offer' to query a LAN peer endpoint above,",
            c.muted,
            empty,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            empty.left + 16,
            empty.top + 60,
            "or 'Stage Demo Offer' to test SHA-256 verification offline.",
            c.muted,
            empty,
        );
    } else {
        for i in 0..OFFER_ROWS.min(state.remote_offers.len()) {
            let offer = &state.remote_offers[i];
            let r = Layout::offer_row_rect(i);
            draw_card(surf, r, c.inset, if offer.verified { EMERALD } else { c.line });
            let ty = r.top + (r.height() - FONT_H) / 2;
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                14,
                r.left + 10,
                ty,
                &truncate_end(&offer.file_name, 22),
                c.text,
                Rect::new(r.left + 8, r.top, r.left + 210, r.bottom),
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                r.left + 216,
                ty,
                &format_bytes(offer.size),
                CYAN,
                Rect::new(r.left + 214, r.top, r.left + 296, r.bottom),
            );
            let sha_lbl = if offer.sha256.is_empty() {
                String::from("sha256: none")
            } else {
                format!("sha256: {}", short_hash(&offer.sha256))
            };
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                r.left + 300,
                ty,
                &sha_lbl,
                if offer.verified { EMERALD_BRIGHT } else { c.muted },
                Rect::new(r.left + 298, r.top, r.right - 84, r.bottom),
            );
            draw_btn(
                surf,
                font,
                c,
                Layout::offer_pull_btn(i),
                if offer.downloaded { "Saved" } else { "Pull" },
                !offer.downloaded,
                false,
                state.hover == Some(Hit::ReceivePullOffer(i)),
            );
        }
    }

    // Inbox Card
    let ic = Layout::inbox_card();
    draw_card(surf, ic, c.raised, c.line);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        14,
        212,
        336,
        &format!("Local Inbox ({} files)", state.inbox_entries.len()),
        c.text,
        Rect::new(210, 328, 628, 360),
    );
    draw_btn(surf, font, c, Layout::inbox_verify_btn(), "Verify SHA", false, false, state.hover == Some(Hit::InboxVerifyAll));
    draw_btn(surf, font, c, Layout::inbox_refresh_btn(), "Refresh", false, false, state.hover == Some(Hit::InboxRefresh));

    if state.inbox_entries.is_empty() {
        let empty = Rect::from_xywh(212, 372, 586, 136);
        draw_card(surf, empty, c.inset, c.line);
        fonts::draw_text(surf, font, Weight::Bold, 14, empty.left + 16, empty.top + 42, "Inbox folder is empty", c.muted, empty);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            empty.left + 16,
            empty.top + 66,
            "Received files are saved safely under /home/.appdata/localdrop/inbox/",
            c.muted,
            empty,
        );
    } else {
        for i in 0..INBOX_ROWS {
            let idx = state.inbox_scroll + i;
            let Some(entry) = state.inbox_entries.get(idx) else {
                break;
            };
            let r = Layout::inbox_row_rect(i);
            let hovered = state.hover == Some(Hit::InboxRow(idx));
            draw_card(
                surf,
                r,
                if hovered { Color::rgb(46, 62, 84) } else { c.inset },
                if entry.verified { EMERALD } else { c.line },
            );
            let ty = r.top + (r.height() - FONT_H) / 2;
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                14,
                r.left + 10,
                ty,
                &truncate_end(&entry.name, 22),
                c.text,
                Rect::new(r.left + 8, r.top, r.left + 212, r.bottom),
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                r.left + 218,
                ty,
                &format_bytes(entry.size),
                c.muted,
                Rect::new(r.left + 216, r.top, r.left + 296, r.bottom),
            );
            let sha_txt = if entry.sha256.is_empty() {
                String::from("Click Verify SHA to digest")
            } else {
                format!("sha256: {}", short_hash(&entry.sha256))
            };
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                r.left + 300,
                ty,
                &sha_txt,
                if entry.verified { EMERALD_BRIGHT } else { c.muted },
                Rect::new(r.left + 298, r.top, r.right - 90, r.bottom),
            );
            draw_pill(
                surf,
                font,
                Rect::from_xywh(r.right - 82, r.top + 6, 74, 20),
                if entry.verified { "VERIFIED" } else { "SAVED" },
                if entry.verified { EMERALD_TINT } else { CYAN_TINT },
                if entry.verified { EMERALD_BRIGHT } else { CYAN },
            );
        }
    }
}

// ============================================================================
// View 3: Transfer History & Audit Log
// ============================================================================

fn draw_history_view(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, c: &Colors, state: &AppState) {
    let hdr_clip = Rect::from_xywh(200, 38, 412, 42);
    fonts::draw_text(surf, font, Weight::Bold, 16, 202, 40, "Transfer History & Audit Log", c.text, hdr_clip);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        202,
        60,
        "Persistent SHA-256 audit ledger for LAN pushes, pulls, and probes",
        c.muted,
        hdr_clip,
    );
    draw_btn(surf, font, c, Layout::history_export_btn(), "Export Log", false, false, state.hover == Some(Hit::HistoryExport));
    draw_btn(surf, font, c, Layout::history_clear_btn(), "Clear Log", false, true, state.hover == Some(Hit::HistoryClear));

    let (total, bytes, rate) = state.history_metrics();
    let metrics = [
        ("TOTAL EVENTS", format!("{}", total), "Logged v2 transactions", CYAN),
        ("VERIFIED DATA", format_bytes(bytes), "SHA-256 checked bytes", EMERALD_BRIGHT),
        ("PASS RATE", format!("{}%", rate), "Session success ratio", AMBER),
    ];
    for (i, (k, val, sub, accent)) in metrics.iter().enumerate() {
        let mc = Layout::history_metric_card(i);
        draw_card(surf, mc, c.raised, c.line);
        fonts::draw_text(surf, font, Weight::Bold, 12, mc.left + 12, mc.top + 4, k, c.muted, mc);
        fonts::draw_text(surf, font, Weight::Bold, 20, mc.left + 12, mc.top + 22, val, *accent, mc);
        fonts::draw_text(surf, font, Weight::Regular, 12, mc.left + 12, mc.top + 43, sub, c.muted, mc);
    }

    for (f, lbl) in [
        (HistoryFilter::All, "All"),
        (HistoryFilter::Sent, "Sent"),
        (HistoryFilter::Received, "Received"),
        (HistoryFilter::Probes, "Probes"),
    ] {
        let active = state.history_filter == f;
        draw_btn(
            surf,
            font,
            c,
            Layout::history_filter_btn(f),
            lbl,
            active,
            false,
            state.hover == Some(Hit::HistoryFilter(f)),
        );
    }
    draw_btn(surf, font, c, Layout::history_prev_btn(), "<", false, false, state.hover == Some(Hit::HistoryPrev));
    draw_btn(surf, font, c, Layout::history_next_btn(), ">", false, false, state.hover == Some(Hit::HistoryNext));

    let tc = Layout::history_table_card();
    draw_card(surf, tc, c.raised, c.line);
    surf.fill_rect(Rect::new(tc.left + 1, tc.top + 21, tc.right - 1, tc.top + 22), c.line);
    fonts::draw_text(surf, font, Weight::Bold, 12, 214, 189, "DIR", c.muted, tc);
    fonts::draw_text(surf, font, Weight::Bold, 12, 272, 189, "FILE / ACTION", c.muted, tc);
    fonts::draw_text(surf, font, Weight::Bold, 12, 456, 189, "PEER", c.muted, tc);
    fonts::draw_text(surf, font, Weight::Bold, 12, 608, 189, "SIZE", c.muted, tc);
    fonts::draw_text(surf, font, Weight::Bold, 12, 704, 189, "STATUS", c.muted, tc);

    let filtered = state.filtered_history_indices();
    for i in 0..HISTORY_ROWS {
        let fidx = state.history_scroll + i;
        let Some(&hidx) = filtered.get(fidx) else {
            break;
        };
        let Some(rec) = state.history.get(hidx) else {
            break;
        };
        let r = Layout::history_row_rect(i);
        let selected = fidx == state.selected_history;
        let hovered = state.hover == Some(Hit::HistoryRow(fidx));
        surf.fill_rounded_rect(
            r,
            5,
            if selected {
                EMERALD_CARD
            } else if hovered {
                Color::rgb(46, 62, 84)
            } else if i % 2 == 0 {
                c.inset
            } else {
                c.surface
            },
        );
        if selected {
            surf.draw_rounded_outline(r, 5, EMERALD_BRIGHT);
        }
        let (dbg, dfg) = match rec.direction {
            TransferDirection::Send => (EMERALD_TINT, EMERALD_BRIGHT),
            TransferDirection::Receive => (CYAN_TINT, CYAN),
            TransferDirection::Probe => (AMBER_TINT, AMBER),
        };
        draw_pill(surf, font, Rect::from_xywh(214, r.top + 5, 48, 19), rec.direction.tag(), dbg, dfg);
        let ty = r.top + (r.height() - FONT_H) / 2;
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            14,
            272,
            ty,
            &truncate_end(&rec.file_name, 21),
            c.text,
            Rect::new(270, r.top, 450, r.bottom),
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            456,
            ty,
            &truncate_end(&rec.peer_alias, 18),
            c.muted,
            Rect::new(454, r.top, 600, r.bottom),
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            608,
            ty,
            &format_bytes(rec.bytes),
            c.muted,
            Rect::new(606, r.top, 698, r.bottom),
        );
        draw_pill(
            surf,
            font,
            Rect::from_xywh(704, r.top + 5, 88, 19),
            &truncate_end(&rec.status_label, 10),
            if rec.ok { EMERALD_TINT } else { CORAL_TINT },
            if rec.ok { EMERALD_BRIGHT } else { CORAL },
        );
    }

    // Selected Record Inspector
    let ic = Layout::history_inspector_card();
    draw_card(surf, ic, c.raised, c.line);
    if let Some(&hidx) = filtered.get(state.selected_history) {
        if let Some(rec) = state.history.get(hidx) {
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                14,
                212,
                422,
                &format!("#{} {} — {}", rec.seq, rec.file_name, rec.peer_alias),
                c.text,
                Rect::new(210, 418, 682, 444),
            );
            draw_btn(
                surf,
                font,
                c,
                Layout::history_copy_sha_btn(),
                "Copy SHA-256",
                false,
                false,
                state.hover == Some(Hit::HistoryCopySha),
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                212,
                448,
                &format!("Endpoint: {}", truncate_end(&rec.endpoint, 68)),
                CYAN,
                Rect::new(210, 445, 798, 468),
            );
            let sha_disp = if rec.sha256.is_empty() {
                String::from("SHA-256: (none recorded)")
            } else {
                format!("SHA-256: {}", rec.sha256)
            };
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                212,
                470,
                &sha_disp,
                EMERALD_BRIGHT,
                Rect::new(210, 468, 798, 492),
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                212,
                494,
                &format!("Note: {}", rec.detail),
                c.muted,
                Rect::new(210, 492, 798, 518),
            );
        }
    } else {
        fonts::draw_text(surf, font, Weight::Regular, 14, 214, 456, "No transfer records match this filter.", c.muted, ic);
    }
}

// ============================================================================
// View 4: Identity & Network Settings
// ============================================================================

fn draw_settings_view(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, c: &Colors, state: &AppState) {
    let hdr_clip = Rect::from_xywh(200, 38, 396, 42);
    fonts::draw_text(surf, font, Weight::Bold, 16, 202, 40, "Device Identity & Network", c.text, hdr_clip);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        202,
        60,
        "LocalSend v2 profile saved in /home/.appdata/localdrop/",
        c.muted,
        hdr_clip,
    );
    draw_btn(surf, font, c, Layout::cfg_save_btn(), "Save Config", true, false, state.hover == Some(Hit::CfgSave));
    draw_btn(surf, font, c, Layout::cfg_check_lan_btn(), "Check LAN", false, false, state.hover == Some(Hit::CfgCheckLan));

    let ic = Layout::cfg_identity_card();
    draw_card(surf, ic, c.raised, c.line);
    fonts::draw_text(surf, font, Weight::Bold, 14, 216, 94, "LocalDrop Station Identity", c.text, ic);

    fonts::draw_text(surf, font, Weight::Regular, 12, 216, 116, "Device Alias", c.muted, ic);
    fonts::draw_text(surf, font, Weight::Regular, 12, 506, 116, "Device Model", c.muted, ic);
    draw_input_box(
        surf,
        font,
        c,
        Layout::cfg_alias_input(),
        &state.cfg_alias,
        "FreeModOS-Desk",
        state.focused_input == Some(InputField::CfgAlias),
        false,
    );
    draw_input_box(
        surf,
        font,
        c,
        Layout::cfg_model_input(),
        &state.cfg_model,
        "FreeModOS x86_64",
        state.focused_input == Some(InputField::CfgModel),
        false,
    );

    fonts::draw_text(surf, font, Weight::Regular, 12, 216, 176, "Default Port", c.muted, ic);
    fonts::draw_text(surf, font, Weight::Regular, 12, 328, 176, "Protocol", c.muted, ic);
    fonts::draw_text(surf, font, Weight::Regular, 12, 440, 176, "Default PIN", c.muted, ic);
    fonts::draw_text(surf, font, Weight::Regular, 12, 592, 176, "Device Type", c.muted, ic);
    draw_input_box(
        surf,
        font,
        c,
        Layout::cfg_port_input(),
        &state.cfg_port,
        "53317",
        state.focused_input == Some(InputField::CfgPort),
        false,
    );
    draw_proto_toggle_btn(
        surf,
        font,
        c,
        Layout::cfg_proto_btn(),
        state.cfg_proto,
        state.hover == Some(Hit::CfgProtoToggle),
    );
    draw_input_box(
        surf,
        font,
        c,
        Layout::cfg_pin_input(),
        &state.cfg_pin,
        "(Optional)",
        state.focused_input == Some(InputField::CfgPin),
        true,
    );
    draw_btn(
        surf,
        font,
        c,
        Layout::cfg_type_btn(),
        state.cfg_type.as_str(),
        false,
        false,
        state.hover == Some(Hit::CfgTypeToggle),
    );

    // Fingerprint Box
    let fp_box = Rect::from_xywh(216, 236, 578, 68);
    draw_card(surf, fp_box, c.inset, c.line);
    fonts::draw_text(surf, font, Weight::Bold, 12, fp_box.left + 10, fp_box.top + 6, "SHA-256 DEVICE FINGERPRINT", c.muted, fp_box);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        fp_box.left + 10,
        fp_box.top + 24,
        &state.identity.fingerprint,
        EMERALD_BRIGHT,
        Rect::new(fp_box.left + 8, fp_box.top + 22, fp_box.right - 8, fp_box.top + 44),
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        fp_box.left + 10,
        fp_box.top + 46,
        "Used for LocalSend v2 peer identity verification.",
        c.muted,
        Rect::new(fp_box.left + 8, fp_box.top + 44, 548, fp_box.bottom - 2),
    );
    draw_btn(surf, font, c, Layout::cfg_regen_fp_btn(), "Regenerate FP", false, false, state.hover == Some(Hit::CfgRegenFp));
    draw_btn(surf, font, c, Layout::cfg_copy_fp_btn(), "Copy FP", false, false, state.hover == Some(Hit::CfgCopyFp));

    // Network Diagnostics & Protocol Reference Card
    let nc = Layout::cfg_network_card();
    draw_card(surf, nc, c.raised, c.line);
    let left_box = Rect::from_xywh(216, 336, 282, 174);
    draw_card(surf, left_box, c.inset, c.line);
    fonts::draw_text(surf, font, Weight::Bold, 14, left_box.left + 12, left_box.top + 10, "LAN Adapter Status", c.text, left_box);
    let lan_rows = [
        ("IPv4 Addr", state.lan_info.ip.as_str(), if state.lan_info.online { EMERALD_BRIGHT } else { AMBER }),
        ("Netmask", state.lan_info.mask.as_str(), c.text),
        ("Gateway", state.lan_info.gateway.as_str(), c.text),
        ("DNS Server", state.lan_info.dns.as_str(), c.text),
        ("MAC Addr", state.lan_info.mac.as_str(), CYAN),
    ];
    for (i, (k, v, col)) in lan_rows.iter().enumerate() {
        let ry = left_box.top + 38 + (i as i32) * 22;
        fonts::draw_text(surf, font, Weight::Regular, 12, left_box.left + 12, ry, k, c.muted, left_box);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            left_box.left + 102,
            ry,
            v,
            *col,
            Rect::new(left_box.left + 100, ry - 2, left_box.right - 8, ry + 18),
        );
    }
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        left_box.left + 12,
        left_box.top + 150,
        &truncate_end(&state.lan_info.note, 34),
        c.muted,
        left_box,
    );

    let right_box = Rect::from_xywh(510, 336, 284, 174);
    draw_card(surf, right_box, c.inset, c.line);
    fonts::draw_text(surf, font, Weight::Bold, 14, right_box.left + 12, right_box.top + 10, "LocalSend v2 Protocol", c.text, right_box);
    let ep_lines = [
        "GET /api/localsend/v2/info",
        "POST /api/localsend/v2/register",
        "POST /api/localsend/v2/prepare-upload",
        "POST /api/localsend/v2/upload",
        "GET /api/localsend/v2/prepare-download",
        "GET /api/localsend/v2/download",
    ];
    let ep_clip = Rect::new(right_box.left + 8, right_box.top + 34, right_box.right - 8, right_box.bottom - 8);
    for (i, line) in ep_lines.iter().enumerate() {
        let ry = right_box.top + 38 + (i as i32) * 20;
        fonts::draw_text(surf, font, Weight::Regular, 12, right_box.left + 10, ry, line, EMERALD_BRIGHT, ep_clip);
    }
}
