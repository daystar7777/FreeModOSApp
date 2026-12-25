//! FreeModOS `uitk` zero-float renderer for MailStudio Pro (`target_os = "none"`).
//!
//! Renders the 3-in-1 Mail / Calendar / Contacts PIM suite with Light & Dark themes,
//! dual top control bars, 3-pane Mail & Contacts workspaces, interactive 6x7 monthly
//! calendar with colored event dots and agenda editor, and live status bar.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use gui_core::{Color, Font8x16, Rect, SurfaceMut};
use uitk::{
    coast::Icon,
    fonts::{self, Weight},
    widgets,
};

use crate::engine::{
    AppMode, FocusField, HitTarget, Layout, MailReaderBtn, MailStudioState, StudioTheme, TopIoBtn,
    VISIBLE_AGENDA_ROWS, VISIBLE_CONTACT_ROWS, VISIBLE_MAIL_ROWS,
};
use crate::model::{
    clamp_char_boundary, display_sender_name, format_ymd, initials_for, month_name, weekday_short,
    ContactGroup, MailFolder, DEFAULT_DAY, DEFAULT_MONTH, DEFAULT_YEAR,
};

#[derive(Clone, Copy)]
struct Palette {
    top_bg: Color,
    top2_bg: Color,
    sidebar_bg: Color,
    list_bg: Color,
    detail_bg: Color,
    card_bg: Color,
    card_alt: Color,
    border: Color,
    btn_bg: Color,
    btn_hover: Color,
    btn_active: Color,
    btn_active_fg: Color,
    input_bg: Color,
    input_focus: Color,
    accent: Color,
    accent_soft: Color,
    text: Color,
    muted: Color,
    star_gold: Color,
    danger: Color,
    ok: Color,
    quote_bg: Color,
    event_dots: [Color; 4],
}

impl Palette {
    fn for_theme(theme: StudioTheme) -> Self {
        match theme {
            StudioTheme::Light => Self {
                top_bg: Color::rgb(244, 247, 252),
                top2_bg: Color::rgb(236, 241, 249),
                sidebar_bg: Color::rgb(243, 246, 251),
                list_bg: Color::rgb(250, 251, 253),
                detail_bg: Color::rgb(255, 255, 255),
                card_bg: Color::rgb(248, 250, 252),
                card_alt: Color::rgb(241, 245, 249),
                border: Color::rgb(203, 213, 225),
                btn_bg: Color::rgb(255, 255, 255),
                btn_hover: Color::rgb(226, 236, 252),
                btn_active: Color::rgb(29, 78, 216),
                btn_active_fg: Color::rgb(255, 255, 255),
                input_bg: Color::rgb(255, 255, 255),
                input_focus: Color::rgb(37, 99, 235),
                accent: Color::rgb(29, 78, 216),
                accent_soft: Color::rgb(219, 234, 254),
                text: Color::rgb(15, 23, 42),
                muted: Color::rgb(100, 116, 139),
                star_gold: Color::rgb(217, 119, 6),
                danger: Color::rgb(185, 28, 28),
                ok: Color::rgb(21, 128, 61),
                quote_bg: Color::rgb(241, 245, 249),
                event_dots: [
                    Color::rgb(37, 99, 235),
                    Color::rgb(16, 185, 129),
                    Color::rgb(217, 119, 6),
                    Color::rgb(124, 58, 237),
                ],
            },
            StudioTheme::Dark => Self {
                top_bg: Color::rgb(18, 24, 38),
                top2_bg: Color::rgb(23, 31, 49),
                sidebar_bg: Color::rgb(16, 22, 35),
                list_bg: Color::rgb(20, 27, 43),
                detail_bg: Color::rgb(24, 32, 50),
                card_bg: Color::rgb(30, 40, 62),
                card_alt: Color::rgb(25, 34, 53),
                border: Color::rgb(49, 63, 92),
                btn_bg: Color::rgb(33, 44, 67),
                btn_hover: Color::rgb(46, 62, 92),
                btn_active: Color::rgb(37, 99, 235),
                btn_active_fg: Color::rgb(248, 250, 252),
                input_bg: Color::rgb(13, 18, 29),
                input_focus: Color::rgb(96, 165, 250),
                accent: Color::rgb(96, 165, 250),
                accent_soft: Color::rgb(30, 58, 108),
                text: Color::rgb(232, 240, 252),
                muted: Color::rgb(142, 160, 188),
                star_gold: Color::rgb(251, 191, 36),
                danger: Color::rgb(251, 113, 133),
                ok: Color::rgb(74, 222, 128),
                quote_bg: Color::rgb(29, 39, 60),
                event_dots: [
                    Color::rgb(96, 165, 250),
                    Color::rgb(52, 211, 153),
                    Color::rgb(251, 191, 36),
                    Color::rgb(167, 139, 250),
                ],
            },
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct PointerUi {
    pub hover: Option<HitTarget>,
    pub pressed: Option<HitTarget>,
}

pub fn render(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active: bool,
    state: &MailStudioState,
    ptr: PointerUi,
) {
    let pal = Palette::for_theme(state.theme);
    widgets::draw_window_frame_with_icon(surf, font, "MailStudio Pro", active, true, Icon::Network);

    draw_top1(surf, font, state, ptr, &pal);
    draw_top2(surf, font, state, ptr, &pal);

    match state.mode {
        AppMode::Mail => draw_mail_workspace(surf, font, state, ptr, &pal),
        AppMode::Calendar => draw_calendar_workspace(surf, font, state, ptr, &pal),
        AppMode::Contacts => draw_contacts_workspace(surf, font, state, ptr, &pal),
    }

    draw_statusbar(surf, font, state, &pal);
}

// ===========================================================================
// Reusable Drawing Primitives
// ===========================================================================

fn ellipsize_to_width(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 0 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let ell = "...";
    let ell_w = fonts::text_width(weight, px, ell);
    if ell_w >= max_w {
        return String::new();
    }
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if fonts::text_width(weight, px, &out) + ell_w > max_w {
            out.pop();
            break;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out.push_str(ell);
    out
}

fn draw_pill_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    selected: bool,
    hovered: bool,
    enabled: bool,
    bold: bool,
    pal: &Palette,
) {
    let bg = if selected {
        pal.btn_active
    } else if hovered && enabled {
        pal.btn_hover
    } else {
        pal.btn_bg
    };
    let fg = if !enabled {
        pal.muted
    } else if selected {
        pal.btn_active_fg
    } else {
        pal.text
    };
    surf.fill_rounded_rect(rect, 4, bg);
    surf.draw_rounded_outline(rect, 4, if selected { pal.btn_active } else { pal.border });
    let weight = if bold || selected {
        Weight::Bold
    } else {
        Weight::Regular
    };
    let tw = fonts::text_width(weight, 12, label);
    let tx = rect.left + ((rect.width() - tw) / 2).max(3);
    let ty = rect.top + ((rect.height() - 16) / 2).max(1);
    fonts::draw_text(surf, font, weight, 12, tx, ty, label, fg, rect);
}

fn draw_input(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    value: &str,
    placeholder: &str,
    focused: bool,
    cursor_pos: usize,
    pal: &Palette,
) {
    surf.fill_rounded_rect(rect, 4, pal.input_bg);
    surf.draw_rounded_outline(rect, 4, if focused { pal.input_focus } else { pal.border });
    let inner = Rect::new(rect.left + 6, rect.top + 2, rect.right - 6, rect.bottom - 2);
    let ty = rect.top + ((rect.height() - 16) / 2).max(1);
    if value.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            inner.left,
            ty,
            placeholder,
            pal.muted,
            inner,
        );
        if focused {
            surf.fill_rect(
                Rect::from_xywh(inner.left, rect.top + 4, 2, rect.height() - 8),
                pal.accent,
            );
        }
    } else {
        let cpos = clamp_char_boundary(value, cursor_pos);
        if focused {
            let cw = fonts::text_width(Weight::Regular, 12, &value[..cpos]);
            let shift = (cw - inner.width() + 10).max(0);
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                inner.left - shift,
                ty,
                value,
                pal.text,
                inner,
            );
            let cx = (inner.left + cw - shift).clamp(inner.left, inner.right - 2);
            surf.fill_rect(
                Rect::from_xywh(cx, rect.top + 4, 2, rect.height() - 8),
                pal.accent,
            );
        } else {
            let disp = ellipsize_to_width(Weight::Regular, 12, value, inner.width());
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                inner.left,
                ty,
                &disp,
                pal.text,
                inner,
            );
        }
    }
}

fn wrap_lines(text: &str, max_w: i32) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let usable = max_w.max(40);
    for raw_line in text.split('\n') {
        let is_quote = raw_line.trim_start().starts_with('>');
        if raw_line.is_empty() {
            out.push((String::new(), false));
            continue;
        }
        let mut cur = String::new();
        for ch in raw_line.chars() {
            cur.push(ch);
            if fonts::text_width(Weight::Regular, 12, &cur) > usable && cur.chars().count() > 1 {
                cur.pop();
                // Try breaking cleanly on last space
                if let Some(sp) = cur.rfind(' ') {
                    if sp > 0 {
                        let tail = String::from(&cur[sp + 1..]);
                        cur.truncate(sp);
                        out.push((cur, is_quote));
                        cur = tail;
                        cur.push(ch);
                        continue;
                    }
                }
                out.push((cur, is_quote));
                cur = String::new();
                cur.push(ch);
            }
        }
        out.push((cur, is_quote));
    }
    if out.is_empty() {
        out.push((String::new(), false));
    }
    out
}

fn draw_multiline_box(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    value: &str,
    placeholder: &str,
    focused: bool,
    pal: &Palette,
) {
    surf.fill_rounded_rect(rect, 4, pal.input_bg);
    surf.draw_rounded_outline(rect, 4, if focused { pal.input_focus } else { pal.border });
    let inner = Rect::new(rect.left + 7, rect.top + 5, rect.right - 7, rect.bottom - 5);
    if value.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            inner.left,
            inner.top,
            placeholder,
            pal.muted,
            inner,
        );
        if focused {
            surf.fill_rect(Rect::from_xywh(inner.left, inner.top, 2, 16), pal.accent);
        }
        return;
    }

    let lines = wrap_lines(value, inner.width() - 4);
    let max_rows = (inner.height() / 17).max(1) as usize;
    let start = lines.len().saturating_sub(max_rows);
    let mut y = inner.top;
    for (idx, (line, _)) in lines[start..].iter().enumerate() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            inner.left,
            y,
            line,
            pal.text,
            inner,
        );
        if focused && start + idx + 1 == lines.len() {
            let lw = fonts::text_width(Weight::Regular, 12, line);
            let cx = (inner.left + lw + 1).clamp(inner.left, inner.right - 2);
            surf.fill_rect(Rect::from_xywh(cx, y, 2, 16), pal.accent);
        }
        y += 17;
    }
}

// ===========================================================================
// Top Control Bars
// ===========================================================================

fn draw_top1(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &MailStudioState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let bar = Layout::top1_bar();
    surf.fill_rect(bar, pal.top_bg);
    surf.fill_rect(Rect::new(bar.left, bar.bottom - 1, bar.right, bar.bottom), pal.border);

    for m in AppMode::ALL {
        let r = Layout::mode_tab(m);
        let lbl = match m {
            AppMode::Mail => {
                let u = state.total_unread_count();
                if u > 0 {
                    format!("Mail ({u})")
                } else {
                    String::from("Mail")
                }
            }
            AppMode::Calendar => String::from("Calendar"),
            AppMode::Contacts => String::from("Contacts"),
        };
        draw_pill_btn(
            surf,
            font,
            r,
            &lbl,
            state.mode == m,
            ptr.hover == Some(HitTarget::ModeTab(m)),
            true,
            true,
            pal,
        );
    }

    draw_input(
        surf,
        font,
        Layout::search_input(),
        &state.search_query,
        "Search mail, events, contacts... (/)",
        state.focus == FocusField::Search,
        state.cursor_pos,
        pal,
    );

    draw_pill_btn(
        surf,
        font,
        Layout::clear_search_btn(),
        "X",
        false,
        ptr.hover == Some(HitTarget::ClearSearch),
        !state.search_query.is_empty(),
        true,
        pal,
    );

    let pill = Layout::summary_pill();
    surf.fill_rounded_rect(pill, 4, pal.card_alt);
    let summary = format!(
        "{} unread · {}-{:02}",
        state.total_unread_count(),
        state.cal_year,
        state.cal_month
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        pill.left + 8,
        pill.top + 5,
        &summary,
        pal.muted,
        pill,
    );

    draw_pill_btn(
        surf,
        font,
        Layout::theme_btn(),
        state.theme.label(),
        state.theme == StudioTheme::Dark,
        ptr.hover == Some(HitTarget::ThemeBtn),
        true,
        false,
        pal,
    );
}

fn draw_top2(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    _state: &MailStudioState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let bar = Layout::top2_bar();
    surf.fill_rect(bar, pal.top2_bg);
    surf.fill_rect(Rect::new(bar.left, bar.bottom - 1, bar.right, bar.bottom), pal.border);

    let items = [
        (TopIoBtn::ExportEml, "Export EML", false),
        (TopIoBtn::ExportMbox, "Export MBOX", false),
        (TopIoBtn::ExportIcs, "Export ICS", false),
        (TopIoBtn::ExportVcf, "Export VCF", false),
        (TopIoBtn::ImportHome, "Import /home", true),
        (TopIoBtn::SaveStore, "Save Store", false),
        (TopIoBtn::QuickMail, "+ Mail", true),
        (TopIoBtn::QuickEvent, "+ Event", false),
        (TopIoBtn::QuickContact, "+ Contact", false),
    ];

    for (btn, lbl, bold) in items {
        draw_pill_btn(
            surf,
            font,
            Layout::top_io_btn(btn),
            lbl,
            false,
            ptr.hover == Some(HitTarget::TopIo(btn)),
            true,
            bold,
            pal,
        );
    }

    for sx in [355, 548] {
        surf.fill_rect(Rect::from_xywh(sx, bar.top + 5, 1, bar.height() - 10), pal.border);
    }

    let badge = Layout::rfc_badge_rect();
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        badge.left + 4,
        badge.top + 4,
        "RFC Standard",
        pal.accent,
        badge,
    );
}

// ===========================================================================
// 1. Mail Workspace
// ===========================================================================

fn draw_mail_workspace(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &MailStudioState,
    ptr: PointerUi,
    pal: &Palette,
) {
    // Left Sidebar
    let sb = Layout::sidebar_rect();
    surf.fill_rect(sb, pal.sidebar_bg);
    surf.fill_rect(Rect::new(sb.right - 1, sb.top, sb.right, sb.bottom), pal.border);

    draw_pill_btn(
        surf,
        font,
        Layout::sidebar_primary_btn(),
        "+ Compose",
        true,
        ptr.hover == Some(HitTarget::MailComposeBtn),
        true,
        true,
        pal,
    );

    for (i, folder) in MailFolder::ALL.iter().copied().enumerate() {
        let r = Layout::mail_folder_rect(i);
        let selected = state.folder == folder;
        let hovered = ptr.hover == Some(HitTarget::MailFolder(folder));
        if selected {
            surf.fill_rounded_rect(r, 4, pal.accent_soft);
        } else if hovered {
            surf.fill_rounded_rect(r, 4, pal.btn_hover);
        }
        let fg = if selected { pal.accent } else { pal.text };
        fonts::draw_text(
            surf,
            font,
            if selected { Weight::Bold } else { Weight::Regular },
            12,
            r.left + 10,
            r.top + 6,
            folder.label(),
            fg,
            r,
        );

        let unread = state.folder_unread_count(folder);
        let total = state.folder_count(folder);
        let badge_txt = if unread > 0 {
            format!("{unread}")
        } else {
            format!("{total}")
        };
        let bw = fonts::text_width(Weight::Bold, 12, &badge_txt) + 12;
        let br = Rect::from_xywh(r.right - bw - 6, r.top + 5, bw, 18);
        surf.fill_rounded_rect(
            br,
            8,
            if unread > 0 {
                pal.btn_active
            } else {
                pal.card_alt
            },
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            br.left + 6,
            br.top + 1,
            &badge_txt,
            if unread > 0 {
                pal.btn_active_fg
            } else {
                pal.muted
            },
            br,
        );
    }

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        12,
        sb.top + 244,
        "Filter",
        pal.muted,
        sb,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::mail_filter_all_btn(),
        "All",
        !state.unread_only,
        ptr.hover == Some(HitTarget::MailFilterAll),
        true,
        false,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::mail_filter_unread_btn(),
        "Unread",
        state.unread_only,
        ptr.hover == Some(HitTarget::MailFilterUnread),
        true,
        false,
        pal,
    );

    let info = Layout::sidebar_info_card();
    surf.fill_rounded_rect(info, 5, pal.card_bg);
    surf.draw_rounded_outline(info, 5, pal.border);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        info.left + 8,
        info.top + 8,
        "Local PIM Store",
        pal.accent,
        info,
    );
    let lines = [
        format!("Mail: {} msg", state.messages.len()),
        format!("Unread: {}", state.total_unread_count()),
        format!("Events: {}", state.events.len()),
        format!("Contacts: {}", state.contacts.len()),
        String::from("Formats: .eml .mbox"),
        String::from("         .ics .vcf"),
    ];
    for (idx, line) in lines.iter().enumerate() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            info.left + 8,
            info.top + 30 + idx as i32 * 20,
            line,
            pal.muted,
            info,
        );
    }

    // Middle Message List
    let list_r = Layout::list_pane_rect();
    surf.fill_rect(list_r, pal.list_bg);
    surf.fill_rect(
        Rect::new(list_r.right - 1, list_r.top, list_r.right, list_r.bottom),
        pal.border,
    );

    let hdr = Layout::list_header_rect();
    surf.fill_rect(hdr, pal.card_alt);
    surf.fill_rect(Rect::new(hdr.left, hdr.bottom - 1, hdr.right, hdr.bottom), pal.border);

    let idxs = state.filtered_mail_indices();
    let hdr_title = format!("{} ({})", state.folder.label(), idxs.len());
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        hdr.left + 10,
        hdr.top + 7,
        &hdr_title,
        pal.text,
        hdr,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::list_up_btn(),
        "^",
        false,
        ptr.hover == Some(HitTarget::MailListUp),
        state.mail_list_scroll > 0,
        true,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::list_down_btn(),
        "v",
        false,
        ptr.hover == Some(HitTarget::MailListDown),
        state.mail_list_scroll + VISIBLE_MAIL_ROWS < idxs.len(),
        true,
        pal,
    );

    if idxs.is_empty() {
        let clip = Rect::new(list_r.left + 14, list_r.top + 48, list_r.right - 14, list_r.bottom - 8);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            clip.left,
            clip.top,
            "No messages match filter.",
            pal.muted,
            clip,
        );
    } else {
        let vis = idxs
            .len()
            .saturating_sub(state.mail_list_scroll)
            .min(VISIBLE_MAIL_ROWS);
        for slot in 0..vis {
            let m = &state.messages[idxs[state.mail_list_scroll + slot]];
            let r = Layout::list_row_rect(slot);
            let selected = state.selected_msg_id == Some(m.id);
            let hovered = ptr.hover == Some(HitTarget::MailRow(slot));
            let bg = if selected {
                pal.accent_soft
            } else if hovered {
                pal.btn_hover
            } else {
                pal.card_bg
            };
            surf.fill_rounded_rect(r, 5, bg);
            surf.draw_rounded_outline(r, 5, if selected { pal.accent } else { pal.border });

            if m.unread {
                surf.fill_rounded_rect(Rect::from_xywh(r.left + 6, r.top + 9, 7, 7), 3, pal.accent);
            }
            let sender_x = r.left + if m.unread { 18 } else { 8 };
            let date_w = fonts::text_width(Weight::Regular, 12, &m.short_date);
            let sender_weight = if m.unread { Weight::Bold } else { Weight::Regular };
            let sender_clip = Rect::new(sender_x, r.top + 4, r.right - date_w - 22, r.top + 22);
            let sender_disp = ellipsize_to_width(
                sender_weight,
                12,
                display_sender_name(&m.from),
                sender_clip.width(),
            );
            fonts::draw_text(
                surf,
                font,
                sender_weight,
                12,
                sender_x,
                r.top + 4,
                &sender_disp,
                pal.text,
                sender_clip,
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                r.right - date_w - 8,
                r.top + 4,
                &m.short_date,
                pal.muted,
                r,
            );
            if m.starred {
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Bold,
                    12,
                    r.right - date_w - 20,
                    r.top + 4,
                    "*",
                    pal.star_gold,
                    r,
                );
            }

            let subj_clip = Rect::new(r.left + 8, r.top + 22, r.right - 8, r.top + 39);
            let subj_disp = ellipsize_to_width(sender_weight, 12, &m.subject, subj_clip.width());
            fonts::draw_text(
                surf,
                font,
                sender_weight,
                12,
                subj_clip.left,
                subj_clip.top,
                &subj_disp,
                if selected { pal.accent } else { pal.text },
                subj_clip,
            );

            let snip = m.snippet();
            let snip_clip = Rect::new(r.left + 8, r.top + 39, r.right - 8, r.bottom - 2);
            let snip_disp = ellipsize_to_width(Weight::Regular, 12, &snip, snip_clip.width());
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                snip_clip.left,
                snip_clip.top,
                &snip_disp,
                pal.muted,
                snip_clip,
            );
        }
    }

    // Right Detail / Composer Pane
    let det = Layout::detail_pane_rect();
    surf.fill_rect(det, pal.detail_bg);

    if state.mail_composing {
        draw_mail_composer(surf, font, state, ptr, pal);
    } else {
        draw_mail_reader(surf, font, state, ptr, pal);
    }
}

fn draw_mail_reader(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &MailStudioState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let abar = Layout::detail_action_bar();
    surf.fill_rect(abar, pal.card_alt);
    surf.fill_rect(Rect::new(abar.left, abar.bottom - 1, abar.right, abar.bottom), pal.border);

    let sel = state.selected_mail();
    let has_sel = sel.is_some();
    let is_starred = sel.map(|m| m.starred).unwrap_or(false);
    let is_unread = sel.map(|m| m.unread).unwrap_or(false);
    let is_draft = sel.map(|m| m.folder == MailFolder::Drafts).unwrap_or(false);

    let btns = [
        (MailReaderBtn::Reply, "Reply", false),
        (MailReaderBtn::Forward, "Fwd", false),
        (MailReaderBtn::Star, if is_starred { "*Star" } else { "Star" }, is_starred),
        (
            MailReaderBtn::ToggleRead,
            if is_unread { "Read" } else { "Unread" },
            is_unread,
        ),
        (MailReaderBtn::Archive, "Archive", false),
        (MailReaderBtn::Delete, "Delete", false),
        (
            MailReaderBtn::SaveEmlOrEdit,
            if is_draft { "Edit" } else { "Save EML" },
            is_draft,
        ),
    ];

    for (btn, lbl, active_st) in btns {
        draw_pill_btn(
            surf,
            font,
            Layout::mail_reader_btn(btn),
            lbl,
            active_st,
            ptr.hover == Some(HitTarget::MailReaderAction(btn)),
            has_sel,
            btn == MailReaderBtn::Reply,
            pal,
        );
    }

    let hcard = Layout::mail_header_card();
    surf.fill_rounded_rect(hcard, 5, pal.card_bg);
    surf.draw_rounded_outline(hcard, 5, pal.border);

    let body_r = Layout::mail_body_rect();
    surf.fill_rounded_rect(body_r, 5, pal.detail_bg);
    surf.draw_rounded_outline(body_r, 5, pal.border);

    if let Some(m) = sel {
        let subj_clip = Rect::new(hcard.left + 10, hcard.top + 6, hcard.right - 10, hcard.top + 26);
        let subj_disp = ellipsize_to_width(Weight::Bold, 14, &m.subject, subj_clip.width());
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            14,
            subj_clip.left,
            subj_clip.top,
            &subj_disp,
            pal.text,
            subj_clip,
        );
        let hdr_clip = Rect::new(hcard.left + 10, hcard.top + 26, hcard.right - 10, hcard.bottom - 2);
        let from_line = ellipsize_to_width(
            Weight::Regular,
            12,
            &format!("From: {}", m.from),
            hdr_clip.width(),
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            hcard.left + 10,
            hcard.top + 29,
            &from_line,
            pal.text,
            hdr_clip,
        );
        let to_date = ellipsize_to_width(
            Weight::Regular,
            12,
            &format!("To: {}  |  {}", m.to, m.date),
            hdr_clip.width(),
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            hcard.left + 10,
            hcard.top + 49,
            &to_date,
            pal.muted,
            hdr_clip,
        );

        // Build full thread conversation text
        let thread = state.thread_messages_for_selected();
        let mut combined = String::new();
        for (ti, tm) in thread.iter().enumerate() {
            if thread.len() > 1 {
                if ti > 0 {
                    combined.push_str("\n----------------------------------------\n");
                }
                combined.push_str(&format!(
                    "[{}] {} ({})\n\n",
                    tm.folder.label(),
                    display_sender_name(&tm.from),
                    tm.short_date
                ));
            }
            combined.push_str(&tm.body);
            combined.push('\n');
        }

        let inner = Rect::new(body_r.left + 10, body_r.top + 8, body_r.right - 10, body_r.bottom - 8);
        let lines = wrap_lines(&combined, inner.width() - 6);
        let start = state.reader_scroll.min(lines.len().saturating_sub(1));
        let mut y = inner.top;
        for (line, is_quote) in lines[start..].iter() {
            if y + 16 > inner.bottom {
                break;
            }
            if *is_quote {
                let qr = Rect::from_xywh(inner.left, y, inner.width(), 17).intersect(inner);
                surf.fill_rect(qr, pal.quote_bg);
                surf.fill_rect(Rect::from_xywh(inner.left, y, 3, 17).intersect(inner), pal.accent);
            }
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                inner.left + if *is_quote { 7 } else { 0 },
                y,
                line,
                if *is_quote { pal.muted } else { pal.text },
                inner,
            );
            y += 18;
        }
    } else {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            body_r.left + 14,
            body_r.top + 16,
            "Select a message from the list or press N to compose.",
            pal.muted,
            body_r,
        );
    }

    draw_pill_btn(
        surf,
        font,
        Layout::mail_reader_up_btn(),
        "^",
        false,
        ptr.hover == Some(HitTarget::MailReaderScrollUp),
        state.reader_scroll > 0,
        true,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::mail_reader_down_btn(),
        "v",
        false,
        ptr.hover == Some(HitTarget::MailReaderScrollDown),
        has_sel,
        true,
        pal,
    );

    // Quick Reply Area
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        Layout::quick_reply_input().left,
        Layout::quick_reply_input().top - 18,
        "Quick Reply:",
        pal.muted,
        Layout::detail_pane_rect(),
    );
    draw_multiline_box(
        surf,
        font,
        Layout::quick_reply_input(),
        &state.quick_reply,
        "Write a quick reply to this thread... (Ctrl+Enter to Send)",
        state.focus == FocusField::QuickReply,
        pal,
    );

    draw_pill_btn(
        surf,
        font,
        Layout::quick_reply_send_btn(),
        "Send Reply",
        true,
        ptr.hover == Some(HitTarget::QuickReplySend),
        has_sel,
        true,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::quick_reply_draft_btn(),
        "Save Draft",
        false,
        ptr.hover == Some(HitTarget::QuickReplyDraft),
        has_sel,
        false,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::quick_reply_popout_btn(),
        "Full Composer",
        false,
        ptr.hover == Some(HitTarget::QuickReplyPopout),
        has_sel,
        false,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::mail_mark_all_read_btn(),
        "Mark All Read",
        false,
        ptr.hover == Some(HitTarget::MailMarkAllRead),
        true,
        false,
        pal,
    );
}

fn draw_mail_composer(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &MailStudioState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let abar = Layout::detail_action_bar();
    surf.fill_rect(abar, pal.card_alt);
    surf.fill_rect(Rect::new(abar.left, abar.bottom - 1, abar.right, abar.bottom), pal.border);

    draw_pill_btn(
        surf,
        font,
        Layout::compose_send_btn(),
        "Send Mail",
        true,
        ptr.hover == Some(HitTarget::ComposeSend),
        true,
        true,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::compose_draft_btn(),
        "Save Draft",
        false,
        ptr.hover == Some(HitTarget::ComposeSaveDraft),
        true,
        false,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::compose_sig_btn(),
        "+ Sign",
        false,
        ptr.hover == Some(HitTarget::ComposeSignature),
        true,
        false,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::compose_cancel_btn(),
        "Cancel",
        false,
        ptr.hover == Some(HitTarget::ComposeCancel),
        true,
        false,
        pal,
    );

    let det = Layout::detail_pane_rect();
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        472,
        Layout::compose_to_input().top + 5,
        "To:",
        pal.muted,
        det,
    );
    draw_input(
        surf,
        font,
        Layout::compose_to_input(),
        &state.compose_to,
        "recipient@freemodos.org",
        state.focus == FocusField::ComposeTo,
        state.cursor_pos,
        pal,
    );

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        472,
        Layout::compose_subject_input().top + 5,
        "Subj:",
        pal.muted,
        det,
    );
    draw_input(
        surf,
        font,
        Layout::compose_subject_input(),
        &state.compose_subject,
        "Email subject...",
        state.focus == FocusField::ComposeSubject,
        state.cursor_pos,
        pal,
    );

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        472,
        Layout::compose_body_input().top - 17,
        "Message Body (UTF-8):",
        pal.muted,
        det,
    );
    draw_multiline_box(
        surf,
        font,
        Layout::compose_body_input(),
        &state.compose_body,
        "Write your email message here... (Tab cycles fields, Ctrl+Enter sends)",
        state.focus == FocusField::ComposeBody,
        pal,
    );

    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        472,
        Layout::compose_body_input().bottom + 10,
        "Send stores in Sent + exports RFC 5322 .eml to /home",
        pal.muted,
        det,
    );
}

// ===========================================================================
// 2. Calendar Workspace
// ===========================================================================

fn draw_calendar_workspace(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &MailStudioState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let gpane = Layout::cal_grid_pane();
    surf.fill_rect(gpane, pal.list_bg);
    surf.fill_rect(
        Rect::new(gpane.right - 1, gpane.top, gpane.right, gpane.bottom),
        pal.border,
    );

    draw_pill_btn(
        surf,
        font,
        Layout::cal_prev_btn(),
        "< Prev",
        false,
        ptr.hover == Some(HitTarget::CalPrevMonth),
        true,
        false,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::cal_today_btn(),
        "Today",
        false,
        ptr.hover == Some(HitTarget::CalToday),
        true,
        false,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::cal_next_btn(),
        "Next >",
        false,
        ptr.hover == Some(HitTarget::CalNextMonth),
        true,
        false,
        pal,
    );

    let mrect = Layout::cal_month_title_rect();
    let mtitle = format!("{} {}", month_name(state.cal_month), state.cal_year);
    let mw = fonts::text_width(Weight::Bold, 14, &mtitle);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        14,
        mrect.left + ((mrect.width() - mw) / 2).max(2),
        mrect.top + 3,
        &mtitle,
        pal.text,
        mrect,
    );

    draw_pill_btn(
        surf,
        font,
        Layout::cal_new_event_btn(),
        "+ New Event",
        true,
        ptr.hover == Some(HitTarget::CalNewEvent),
        true,
        true,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::cal_export_ics_btn(),
        ".ics",
        false,
        ptr.hover == Some(HitTarget::CalExportIcs),
        true,
        false,
        pal,
    );

    for col in 0..7 {
        let wr = Layout::cal_weekday_rect(col);
        surf.fill_rounded_rect(wr, 3, pal.card_alt);
        let wd = weekday_short(col as u32);
        let wdw = fonts::text_width(Weight::Bold, 12, wd);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            wr.left + (wr.width() - wdw) / 2,
            wr.top + 3,
            wd,
            if col == 0 || col == 6 { pal.accent } else { pal.muted },
            wr,
        );
    }

    let today_ymd = format_ymd(DEFAULT_YEAR, DEFAULT_MONTH, DEFAULT_DAY);
    let grid = state.month_grid();
    for (idx, cell) in grid.iter().enumerate() {
        let r = Layout::cal_day_cell(idx);
        let ymd = cell.ymd_string();
        let is_selected = state.selected_date == ymd;
        let is_today = ymd == today_ymd;
        let hovered = ptr.hover == Some(HitTarget::CalDayCell(idx));

        let bg = if is_selected {
            pal.accent_soft
        } else if hovered {
            pal.btn_hover
        } else if cell.in_current_month {
            pal.detail_bg
        } else {
            pal.card_alt
        };
        surf.fill_rounded_rect(r, 4, bg);
        surf.draw_rounded_outline(
            r,
            4,
            if is_selected {
                pal.accent
            } else if is_today {
                pal.ok
            } else {
                pal.border
            },
        );

        let dstr = format!("{}", cell.day);
        if is_today {
            let pill = Rect::from_xywh(r.left + 4, r.top + 4, 24, 17);
            surf.fill_rounded_rect(pill, 8, pal.btn_active);
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                pill.left + 5,
                pill.top + 1,
                &dstr,
                pal.btn_active_fg,
                pill,
            );
        } else {
            fonts::draw_text(
                surf,
                font,
                if is_selected { Weight::Bold } else { Weight::Regular },
                12,
                r.left + 6,
                r.top + 4,
                &dstr,
                if cell.in_current_month { pal.text } else { pal.muted },
                r,
            );
        }

        let evs = state.events_on_date(&ymd);
        if !evs.is_empty() {
            // Draw colored event dots on top-right of cell
            for (di, ev) in evs.iter().take(3).enumerate() {
                let dot_c = pal.event_dots[(ev.color_idx as usize) % 4];
                let dx = r.right - 10 - (di as i32) * 9;
                surf.fill_rounded_rect(Rect::from_xywh(dx, r.top + 8, 6, 6), 3, dot_c);
            }
            // Show compact title chip for first event
            let chip = Rect::from_xywh(r.left + 4, r.top + 25, r.width() - 8, 17);
            let dot_c = pal.event_dots[(evs[0].color_idx as usize) % 4];
            surf.fill_rounded_rect(chip, 3, pal.card_alt);
            surf.fill_rect(Rect::from_xywh(chip.left, chip.top, 3, chip.height()), dot_c);
            let tclip = Rect::new(chip.left + 5, chip.top, chip.right - 2, chip.bottom);
            let chip_disp = ellipsize_to_width(Weight::Regular, 12, &evs[0].title, tclip.width());
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                tclip.left,
                tclip.top + 1,
                &chip_disp,
                pal.text,
                tclip,
            );
            if evs.len() > 1 {
                let more = format!("+{} more", evs.len() - 1);
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Regular,
                    12,
                    r.left + 6,
                    r.top + 44,
                    &more,
                    pal.muted,
                    r,
                );
            }
        }
    }

    // Right Agenda & Event Editor Panel
    let ap = Layout::cal_agenda_pane();
    surf.fill_rect(ap, pal.detail_bg);

    let ahdr = Rect::from_xywh(ap.left, ap.top, ap.width(), 30);
    surf.fill_rect(ahdr, pal.card_alt);
    surf.fill_rect(Rect::new(ahdr.left, ahdr.bottom - 1, ahdr.right, ahdr.bottom), pal.border);

    let day_ids = state.selected_day_event_ids();
    let atitle = format!("Agenda · {} ({})", state.selected_date, day_ids.len());
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        ahdr.left + 10,
        ahdr.top + 7,
        &atitle,
        pal.text,
        ahdr,
    );

    if day_ids.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            ap.left + 12,
            ap.top + 46,
            "No events on this day. Add one below!",
            pal.muted,
            ap,
        );
    } else {
        let vis = day_ids
            .len()
            .saturating_sub(state.agenda_scroll)
            .min(VISIBLE_AGENDA_ROWS);
        for slot in 0..vis {
            let eid = day_ids[state.agenda_scroll + slot];
            if let Some(ev) = state.events.iter().find(|e| e.id == eid) {
                let r = Layout::agenda_row_rect(slot);
                let selected = state.selected_event_id == Some(ev.id);
                let hovered = ptr.hover == Some(HitTarget::AgendaRow(slot));
                surf.fill_rounded_rect(
                    r,
                    4,
                    if selected {
                        pal.accent_soft
                    } else if hovered {
                        pal.btn_hover
                    } else {
                        pal.card_bg
                    },
                );
                surf.draw_rounded_outline(r, 4, if selected { pal.accent } else { pal.border });
                let dot_c = pal.event_dots[(ev.color_idx as usize) % 4];
                surf.fill_rect(Rect::from_xywh(r.left + 1, r.top + 3, 4, r.height() - 6), dot_c);

                let line1 = format!("{}-{}  {}", ev.start_time, ev.end_time, ev.title);
                let c1 = Rect::new(r.left + 10, r.top + 2, r.right - 6, r.top + 18);
                let line1_disp = ellipsize_to_width(Weight::Bold, 12, &line1, c1.width());
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Bold,
                    12,
                    c1.left,
                    c1.top,
                    &line1_disp,
                    pal.text,
                    c1,
                );
                let c2 = Rect::new(r.left + 10, r.top + 18, r.right - 6, r.bottom - 1);
                let loc_disp = ellipsize_to_width(Weight::Regular, 12, &ev.location, c2.width());
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Regular,
                    12,
                    c2.left,
                    c2.top,
                    &loc_disp,
                    pal.muted,
                    c2,
                );
            }
        }
    }

    // Event Editor Form
    surf.fill_rect(Rect::from_xywh(ap.left + 8, ap.top + 188, ap.width() - 16, 1), pal.border);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        ap.left + 10,
        ap.top + 196,
        if state.selected_event_id.is_some() {
            "Edit Event"
        } else {
            "New Event"
        },
        pal.accent,
        ap,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::ev_form_new_btn(),
        "New",
        false,
        ptr.hover == Some(HitTarget::EventFormNew),
        true,
        false,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::ev_form_save_btn(),
        "Save",
        true,
        ptr.hover == Some(HitTarget::EventFormSave),
        true,
        true,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::ev_form_del_btn(),
        "Del",
        false,
        ptr.hover == Some(HitTarget::EventFormDelete),
        state.selected_event_id.is_some(),
        false,
        pal,
    );

    let labels = [
        ("Title:", Layout::ev_title_input().top + 4),
        ("Date:", Layout::ev_date_input().top + 4),
        ("Start:", Layout::ev_start_input().top + 4),
        ("Loc:", Layout::ev_location_input().top + 4),
    ];
    for (lbl, y) in labels {
        fonts::draw_text(surf, font, Weight::Bold, 12, ap.left + 10, y, lbl, pal.muted, ap);
    }
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        Layout::ev_end_input().left - 34,
        Layout::ev_end_input().top + 4,
        "End:",
        pal.muted,
        ap,
    );

    draw_input(
        surf,
        font,
        Layout::ev_title_input(),
        &state.ev_title,
        "Meeting title...",
        state.focus == FocusField::EventTitle,
        state.cursor_pos,
        pal,
    );
    draw_input(
        surf,
        font,
        Layout::ev_date_input(),
        &state.ev_date,
        "YYYY-MM-DD",
        state.focus == FocusField::EventDate,
        state.cursor_pos,
        pal,
    );
    draw_input(
        surf,
        font,
        Layout::ev_start_input(),
        &state.ev_start,
        "10:00",
        state.focus == FocusField::EventStart,
        state.cursor_pos,
        pal,
    );
    draw_input(
        surf,
        font,
        Layout::ev_end_input(),
        &state.ev_end,
        "11:00",
        state.focus == FocusField::EventEnd,
        state.cursor_pos,
        pal,
    );
    draw_input(
        surf,
        font,
        Layout::ev_location_input(),
        &state.ev_location,
        "Room / Video link",
        state.focus == FocusField::EventLocation,
        state.cursor_pos,
        pal,
    );

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        ap.left + 10,
        Layout::ev_notes_input().top - 16,
        "Notes:",
        pal.muted,
        ap,
    );
    draw_multiline_box(
        surf,
        font,
        Layout::ev_notes_input(),
        &state.ev_notes,
        "Agenda notes...",
        state.focus == FocusField::EventNotes,
        pal,
    );

    draw_pill_btn(
        surf,
        font,
        Layout::ev_bottom_save_btn(),
        "Save Event",
        true,
        ptr.hover == Some(HitTarget::EventFormSave),
        true,
        true,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::ev_bottom_del_btn(),
        "Delete Event",
        false,
        ptr.hover == Some(HitTarget::EventFormDelete),
        state.selected_event_id.is_some(),
        false,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::ev_bottom_ics_btn(),
        "Export .ics",
        false,
        ptr.hover == Some(HitTarget::CalExportIcs),
        true,
        false,
        pal,
    );
}

// ===========================================================================
// 3. Contacts Workspace
// ===========================================================================

fn draw_contacts_workspace(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &MailStudioState,
    ptr: PointerUi,
    pal: &Palette,
) {
    // Left Sidebar
    let sb = Layout::sidebar_rect();
    surf.fill_rect(sb, pal.sidebar_bg);
    surf.fill_rect(Rect::new(sb.right - 1, sb.top, sb.right, sb.bottom), pal.border);

    draw_pill_btn(
        surf,
        font,
        Layout::sidebar_primary_btn(),
        "+ New Contact",
        true,
        ptr.hover == Some(HitTarget::ContactNewBtn),
        true,
        true,
        pal,
    );

    for (i, group) in ContactGroup::FILTERS.iter().copied().enumerate() {
        let r = Layout::contact_group_rect(i);
        let selected = state.contact_group_filter == group;
        let hovered = ptr.hover == Some(HitTarget::ContactGroupFilter(group));
        if selected {
            surf.fill_rounded_rect(r, 4, pal.accent_soft);
        } else if hovered {
            surf.fill_rounded_rect(r, 4, pal.btn_hover);
        }
        fonts::draw_text(
            surf,
            font,
            if selected { Weight::Bold } else { Weight::Regular },
            12,
            r.left + 10,
            r.top + 6,
            group.label(),
            if selected { pal.accent } else { pal.text },
            r,
        );
        let cnt = format!("{}", state.group_count(group));
        let cw = fonts::text_width(Weight::Bold, 12, &cnt) + 12;
        let br = Rect::from_xywh(r.right - cw - 6, r.top + 5, cw, 18);
        surf.fill_rounded_rect(br, 8, pal.card_alt);
        fonts::draw_text(surf, font, Weight::Bold, 12, br.left + 6, br.top + 1, &cnt, pal.muted, br);
    }

    let info = Layout::sidebar_info_card();
    surf.fill_rounded_rect(info, 5, pal.card_bg);
    surf.draw_rounded_outline(info, 5, pal.border);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        info.left + 8,
        info.top + 8,
        "vCard 3.0 / 4.0",
        pal.accent,
        info,
    );
    let tips = [
        "RFC 6350 compatible",
        "Export .vcf path:",
        "  /home/contacts.vcf",
        "Import .vcf (/home)",
        "One-click Email send",
        "Meeting scheduler",
    ];
    let tip_clip = Rect::new(info.left + 8, info.top + 28, info.right - 8, info.bottom - 4);
    for (idx, t) in tips.iter().enumerate() {
        let fitted = ellipsize_to_width(Weight::Regular, 12, t, tip_clip.width());
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            info.left + 8,
            info.top + 30 + idx as i32 * 20,
            &fitted,
            pal.muted,
            tip_clip,
        );
    }

    // Middle Directory List
    let list_r = Layout::list_pane_rect();
    surf.fill_rect(list_r, pal.list_bg);
    surf.fill_rect(
        Rect::new(list_r.right - 1, list_r.top, list_r.right, list_r.bottom),
        pal.border,
    );

    let hdr = Layout::list_header_rect();
    surf.fill_rect(hdr, pal.card_alt);
    surf.fill_rect(Rect::new(hdr.left, hdr.bottom - 1, hdr.right, hdr.bottom), pal.border);

    let idxs = state.filtered_contact_indices();
    let htxt = format!("{} Contacts ({})", state.contact_group_filter.label(), idxs.len());
    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 10, hdr.top + 7, &htxt, pal.text, hdr);
    draw_pill_btn(
        surf,
        font,
        Layout::list_up_btn(),
        "^",
        false,
        ptr.hover == Some(HitTarget::ContactListUp),
        state.contact_list_scroll > 0,
        true,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::list_down_btn(),
        "v",
        false,
        ptr.hover == Some(HitTarget::ContactListDown),
        state.contact_list_scroll + VISIBLE_CONTACT_ROWS < idxs.len(),
        true,
        pal,
    );

    let vis = idxs
        .len()
        .saturating_sub(state.contact_list_scroll)
        .min(VISIBLE_CONTACT_ROWS);
    for slot in 0..vis {
        let c = &state.contacts[idxs[state.contact_list_scroll + slot]];
        let r = Layout::list_row_rect(slot);
        let selected = state.selected_contact_id == Some(c.id);
        let hovered = ptr.hover == Some(HitTarget::ContactRow(slot));
        surf.fill_rounded_rect(
            r,
            5,
            if selected {
                pal.accent_soft
            } else if hovered {
                pal.btn_hover
            } else {
                pal.card_bg
            },
        );
        surf.draw_rounded_outline(r, 5, if selected { pal.accent } else { pal.border });

        let av = Rect::from_xywh(r.left + 8, r.top + 11, 34, 34);
        let av_col = pal.event_dots[(c.id as usize) % 4];
        surf.fill_rounded_rect(av, 17, av_col);
        let ini = initials_for(&c.full_name);
        let iw = fonts::text_width(Weight::Bold, 12, &ini);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            av.left + (av.width() - iw) / 2,
            av.top + 9,
            &ini,
            Color::rgb(255, 255, 255),
            av,
        );

        let nclip = Rect::new(av.right + 8, r.top + 5, r.right - 8, r.top + 22);
        let name_disp = ellipsize_to_width(Weight::Bold, 12, &c.full_name, nclip.width());
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            nclip.left,
            nclip.top,
            &name_disp,
            pal.text,
            nclip,
        );
        let rclip = Rect::new(av.right + 8, r.top + 22, r.right - 8, r.top + 38);
        let sub = if c.organization.is_empty() {
            c.role.clone()
        } else if c.role.is_empty() {
            c.organization.clone()
        } else {
            format!("{} · {}", c.role, c.organization)
        };
        let sub_disp = ellipsize_to_width(Weight::Regular, 12, &sub, rclip.width());
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            rclip.left,
            rclip.top,
            &sub_disp,
            pal.muted,
            rclip,
        );
        let eclip = Rect::new(av.right + 8, r.top + 39, r.right - 8, r.bottom - 2);
        let email_disp = ellipsize_to_width(Weight::Regular, 12, &c.email, eclip.width());
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            eclip.left,
            eclip.top,
            &email_disp,
            pal.accent,
            eclip,
        );
    }

    // Right Contact Card Editor
    let det = Layout::detail_pane_rect();
    surf.fill_rect(det, pal.detail_bg);

    let abar = Layout::detail_action_bar();
    surf.fill_rect(abar, pal.card_alt);
    surf.fill_rect(Rect::new(abar.left, abar.bottom - 1, abar.right, abar.bottom), pal.border);

    let has_email = !state.ct_email.trim().is_empty() || state.selected_contact().is_some();
    draw_pill_btn(
        surf,
        font,
        Layout::contact_email_btn(),
        "Email Contact",
        true,
        ptr.hover == Some(HitTarget::ContactEmailBtn),
        has_email,
        true,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::contact_save_btn(),
        "Save Contact",
        false,
        ptr.hover == Some(HitTarget::ContactSaveBtn),
        true,
        true,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::contact_del_btn(),
        "Delete",
        false,
        ptr.hover == Some(HitTarget::ContactDeleteBtn),
        state.selected_contact_id.is_some(),
        false,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::contact_vcf_btn(),
        "Export .vcf",
        false,
        ptr.hover == Some(HitTarget::ContactExportVcfBtn),
        true,
        false,
        pal,
    );

    let banner = Layout::contact_banner_rect();
    surf.fill_rounded_rect(banner, 5, pal.card_bg);
    surf.draw_rounded_outline(banner, 5, pal.border);
    let av = Rect::from_xywh(banner.left + 10, banner.top + 10, 42, 42);
    surf.fill_rounded_rect(av, 21, pal.btn_active);
    let ini = initials_for(if state.ct_name.is_empty() {
        "New"
    } else {
        &state.ct_name
    });
    let iw = fonts::text_width(Weight::Bold, 14, &ini);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        14,
        av.left + (av.width() - iw) / 2,
        av.top + 12,
        &ini,
        Color::rgb(255, 255, 255),
        av,
    );
    let display_nm = if state.ct_name.trim().is_empty() {
        "New Contact"
    } else {
        state.ct_name.trim()
    };
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        14,
        av.right + 12,
        banner.top + 10,
        display_nm,
        pal.text,
        banner,
    );
    let sub_info = format!(
        "{} · {} [{}]",
        state.ct_role,
        state.ct_org,
        state.ct_group.label()
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        av.right + 12,
        banner.top + 33,
        &sub_info,
        pal.muted,
        banner,
    );

    let field_labels = [
        ("Full Name:", Layout::contact_name_input().top + 5),
        ("Email:", Layout::contact_email_input().top + 5),
        ("Phone:", Layout::contact_phone_input().top + 5),
        ("Org:", Layout::contact_org_input().top + 5),
        ("Role:", Layout::contact_role_input().top + 5),
        ("Group:", Layout::contact_group_cycle_btn().top + 5),
    ];
    for (lbl, y) in field_labels {
        fonts::draw_text(surf, font, Weight::Bold, 12, det.left + 12, y, lbl, pal.muted, det);
    }

    draw_input(
        surf,
        font,
        Layout::contact_name_input(),
        &state.ct_name,
        "Full Name",
        state.focus == FocusField::ContactName,
        state.cursor_pos,
        pal,
    );
    draw_input(
        surf,
        font,
        Layout::contact_email_input(),
        &state.ct_email,
        "name@domain.org",
        state.focus == FocusField::ContactEmail,
        state.cursor_pos,
        pal,
    );
    draw_input(
        surf,
        font,
        Layout::contact_phone_input(),
        &state.ct_phone,
        "+82-10-0000-0000",
        state.focus == FocusField::ContactPhone,
        state.cursor_pos,
        pal,
    );
    draw_input(
        surf,
        font,
        Layout::contact_org_input(),
        &state.ct_org,
        "Organization",
        state.focus == FocusField::ContactOrg,
        state.cursor_pos,
        pal,
    );
    draw_input(
        surf,
        font,
        Layout::contact_role_input(),
        &state.ct_role,
        "Job Title / Role",
        state.focus == FocusField::ContactRole,
        state.cursor_pos,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::contact_group_cycle_btn(),
        &format!("Group: {} (Cycle)", state.ct_group.label()),
        false,
        ptr.hover == Some(HitTarget::ContactGroupCycleBtn),
        true,
        false,
        pal,
    );

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        det.left + 12,
        Layout::contact_notes_input().top - 17,
        "Notes:",
        pal.muted,
        det,
    );
    draw_multiline_box(
        surf,
        font,
        Layout::contact_notes_input(),
        &state.ct_notes,
        "Contact notes...",
        state.focus == FocusField::ContactNotes,
        pal,
    );

    draw_pill_btn(
        surf,
        font,
        Layout::contact_bottom_email_btn(),
        "Email This Contact",
        true,
        ptr.hover == Some(HitTarget::ContactEmailBtn),
        has_email,
        true,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::contact_bottom_meeting_btn(),
        "Schedule Meeting",
        false,
        ptr.hover == Some(HitTarget::ContactScheduleBtn),
        has_email,
        false,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::contact_bottom_save_btn(),
        "Save Card",
        false,
        ptr.hover == Some(HitTarget::ContactSaveBtn),
        true,
        true,
        pal,
    );
}

// ===========================================================================
// Bottom Status Bar
// ===========================================================================

fn draw_statusbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &MailStudioState,
    pal: &Palette,
) {
    let bar = Layout::statusbar_rect();
    surf.fill_rect(bar, pal.top_bg);
    surf.fill_rect(Rect::new(bar.left, bar.top, bar.right, bar.top + 1), pal.border);

    let left_r = Layout::status_left_rect();
    let badge = if state.dirty { "Modified" } else { "Synced" };
    let msg = format!("{badge} | {}", state.status_msg);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        left_r.left,
        left_r.top + 1,
        &msg,
        if state.status_is_err {
            pal.danger
        } else if !state.dirty {
            pal.ok
        } else {
            pal.text
        },
        left_r,
    );

    let right_r = Layout::status_right_rect();
    let stats = format!(
        "Mail: {} ({} unread) | Events: {} | Contacts: {} | {}",
        state.messages.len(),
        state.total_unread_count(),
        state.events.len(),
        state.contacts.len(),
        state.theme.label()
    );
    let sw = fonts::text_width(Weight::Regular, 12, &stats);
    let sx = (right_r.right - sw).max(right_r.left);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        sx,
        right_r.top + 1,
        &stats,
        pal.muted,
        right_r,
    );
}
