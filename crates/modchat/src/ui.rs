//! High-contrast dark-glass `uitk` renderer for ModChat AI (`820x560`, zero-float).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::fonts::{self, Weight};
use uitk::widgets;

use crate::engine::{
    mask_secret, AppState, ProviderKind, Role, TransportMode, QUICK_PROMPTS, SYSTEM_PRESETS,
};
use crate::layout::{
    parse_message_blocks, truncate_ellipsis, wrap_composer_with_caret, wrap_inspector_line,
    EndpointField, Hit, InspectorSubTab, Layout, MessageBlock, Tab, BODY_BOT, BODY_TOP, MAIN_LEFT,
    SIDEBAR_W, WIN_W,
};

// Cohesive dark-glass AI client palette
const BG_ROOT: Color = Color::rgb(15, 22, 36);
const BG_TOOLBAR: Color = Color::rgb(20, 29, 46);
const BG_SIDEBAR: Color = Color::rgb(18, 26, 42);
const BG_INSET: Color = Color::rgb(11, 16, 27);
const BG_CARD: Color = Color::rgb(25, 36, 56);
const BG_CARD_HOVER: Color = Color::rgb(32, 46, 70);
const BG_CARD_ACTIVE: Color = Color::rgb(29, 55, 94);
const BG_USER_BUBBLE: Color = Color::rgb(26, 54, 96);
const BG_ASST_BUBBLE: Color = Color::rgb(23, 33, 52);
const BG_ERR_BUBBLE: Color = Color::rgb(62, 22, 34);
const BG_CODE: Color = Color::rgb(10, 15, 24);
const BG_CODE_BAR: Color = Color::rgb(18, 27, 43);

const BORDER_SUBTLE: Color = Color::rgb(42, 57, 84);
const BORDER_STRONG: Color = Color::rgb(64, 86, 122);
const ACCENT: Color = Color::rgb(56, 189, 248);
const ACCENT_BLUE: Color = Color::rgb(37, 99, 235);
const ACCENT_DEEP: Color = Color::rgb(28, 78, 178);
const VIOLET: Color = Color::rgb(167, 139, 250);
const EMERALD: Color = Color::rgb(52, 211, 153);
const AMBER: Color = Color::rgb(251, 191, 36);
const ROSE: Color = Color::rgb(251, 113, 133);

const TEXT_PRIMARY: Color = Color::rgb(241, 246, 252);
const TEXT_SECONDARY: Color = Color::rgb(188, 204, 226);
const TEXT_MUTED: Color = Color::rgb(138, 158, 188);
const TEXT_CODE: Color = Color::rgb(165, 233, 255);
const TEXT_ON_ACCENT: Color = Color::rgb(255, 255, 255);

#[derive(Clone, Copy, Default)]
pub struct PointerUi {
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
}

pub fn paint(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active_win: bool,
    state: &mut AppState,
    lay: &Layout,
    ptr: PointerUi,
) {
    widgets::draw_window_frame(surf, font, "ModChat AI", active_win, true);

    // Fill client body cleanly
    let client_area = Rect::new(1, BODY_TOP, WIN_W as i32 - 1, BODY_BOT);
    surf.fill_rect(client_area, BG_ROOT);

    draw_toolbar(surf, font, state, lay, ptr);
    draw_sidebar(surf, font, state, lay, ptr);

    // Vertical divider between sidebar and main content
    surf.fill_rect(
        Rect::from_xywh(SIDEBAR_W - 1, BODY_TOP, 1, BODY_BOT - BODY_TOP),
        BORDER_SUBTLE,
    );

    match state.tab {
        Tab::Chat => draw_chat_tab(surf, font, state, lay, ptr),
        Tab::Endpoints => draw_endpoints_tab(surf, font, state, lay, ptr),
        Tab::Inspector => draw_inspector_tab(surf, font, state, lay, ptr),
    }

    draw_status_bar(surf, font, state, lay);
}

fn draw_pill(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    r: Rect,
    label: &str,
    bg: Color,
    border: Color,
    fg: Color,
    weight: Weight,
    px: u16,
) {
    surf.fill_rounded_rect(r, 6, bg);
    surf.draw_rounded_outline(r, 6, border);
    let tw = fonts::text_width(weight, px, label);
    let tx = r.left + ((r.width() - tw) / 2).max(4);
    let ty = r.top + (r.height() - FONT_H) / 2;
    let clip = Rect::new(r.left + 3, r.top, r.right - 3, r.bottom);
    fonts::draw_text(surf, font, weight, px, tx, ty, label, fg, clip);
}

fn draw_toolbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    lay: &Layout,
    ptr: PointerUi,
) {
    surf.fill_rect(lay.toolbar, BG_TOOLBAR);
    surf.fill_rect(
        Rect::from_xywh(1, lay.toolbar.bottom - 1, lay.toolbar.width(), 1),
        BORDER_SUBTLE,
    );

    // Brand badge "AI" + app label
    surf.fill_rounded_vgrad(lay.brand_pill, 6, ACCENT, ACCENT_BLUE);
    let tw = fonts::text_width(Weight::Bold, 14, "AI");
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        14,
        lay.brand_pill.left + (lay.brand_pill.width() - tw) / 2,
        lay.brand_pill.top + (lay.brand_pill.height() - FONT_H) / 2,
        "AI",
        TEXT_ON_ACCENT,
        lay.brand_pill,
    );

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        14,
        48,
        42,
        "ModChat",
        TEXT_PRIMARY,
        Rect::from_xywh(46, 36, 165, 28),
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        118,
        42,
        "v0.2",
        TEXT_MUTED,
        Rect::from_xywh(116, 36, 90, 28),
    );

    // Mode tabs
    let tab_defs = [
        (Tab::Chat, "Chat"),
        (Tab::Endpoints, "Endpoints"),
        (Tab::Inspector, "Inspector"),
    ];
    for (i, (kind, label)) in tab_defs.iter().enumerate() {
        let r = lay.tabs[i];
        let active = state.tab == *kind;
        let hovered = ptr.hover == Some(Hit::Tab(*kind));
        let (bg, border, fg, wt) = if active {
            (BG_CARD_ACTIVE, ACCENT, TEXT_PRIMARY, Weight::Bold)
        } else if hovered {
            (BG_CARD_HOVER, BORDER_STRONG, TEXT_PRIMARY, Weight::Regular)
        } else {
            (BG_CARD, BORDER_SUBTLE, TEXT_SECONDARY, Weight::Regular)
        };
        draw_pill(surf, font, r, label, bg, border, fg, wt, 14);
    }

    // Provider quick-cycle chip
    let prov = state.active_provider;
    let prov_hover = ptr.hover == Some(Hit::QuickProviderCycle);
    let prov_dot = match prov {
        ProviderKind::LlamaCpp => AMBER,
        ProviderKind::OpenAi => EMERALD,
        ProviderKind::Gemini => ACCENT,
    };
    let pr = lay.quick_provider;
    surf.fill_rounded_rect(pr, 6, if prov_hover { BG_CARD_HOVER } else { BG_CARD });
    surf.draw_rounded_outline(
        pr,
        6,
        if prov_hover { ACCENT } else { BORDER_STRONG },
    );
    surf.fill_circle(pr.left + 12, pr.top + pr.height() / 2, 4, prov_dot, pr);
    let prov_label = format!("{} >", prov.short_name());
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        pr.left + 22,
        pr.top + (pr.height() - FONT_H) / 2,
        &prov_label,
        TEXT_PRIMARY,
        Rect::new(pr.left + 20, pr.top, pr.right - 6, pr.bottom),
    );

    // Transport toggle pill (Demo vs Live HTTP)
    let tr = lay.transport_toggle;
    let is_live = state.transport == TransportMode::LiveHttp;
    let tr_hover = ptr.hover == Some(Hit::TransportToggle);
    let (bg, border, dot, label) = if is_live {
        (
            if tr_hover { Color::rgb(26, 74, 58) } else { Color::rgb(18, 56, 44) },
            EMERALD,
            EMERALD,
            "Live HTTP",
        )
    } else {
        (
            if tr_hover { Color::rgb(48, 38, 78) } else { Color::rgb(35, 29, 58) },
            VIOLET,
            VIOLET,
            "Demo Mode",
        )
    };
    surf.fill_rounded_rect(tr, 6, bg);
    surf.draw_rounded_outline(tr, 6, border);
    surf.fill_circle(tr.left + 12, tr.top + tr.height() / 2, 4, dot, tr);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        tr.left + 22,
        tr.top + (tr.height() - FONT_H) / 2,
        label,
        TEXT_PRIMARY,
        Rect::new(tr.left + 20, tr.top, tr.right - 4, tr.bottom),
    );
}

fn draw_sidebar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    lay: &Layout,
    ptr: PointerUi,
) {
    surf.fill_rect(lay.sidebar, BG_SIDEBAR);

    // Header: CHATS + pager + "+ New"
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        12,
        80,
        "CHATS",
        TEXT_MUTED,
        Rect::from_xywh(10, 74, 74, 24),
    );

    let (start, end) = state.visible_thread_range();
    let has_prev = start > 0;
    let has_next = end < state.conversations.len();

    draw_pill(
        surf,
        font,
        lay.thread_prev,
        "<",
        if ptr.hover == Some(Hit::ThreadPrevPage) && has_prev {
            BG_CARD_HOVER
        } else {
            BG_CARD
        },
        if has_prev { BORDER_STRONG } else { BORDER_SUBTLE },
        if has_prev { TEXT_PRIMARY } else { TEXT_MUTED },
        Weight::Bold,
        12,
    );
    draw_pill(
        surf,
        font,
        lay.thread_next,
        ">",
        if ptr.hover == Some(Hit::ThreadNextPage) && has_next {
            BG_CARD_HOVER
        } else {
            BG_CARD
        },
        if has_next { BORDER_STRONG } else { BORDER_SUBTLE },
        if has_next { TEXT_PRIMARY } else { TEXT_MUTED },
        Weight::Bold,
        12,
    );

    let new_hover = ptr.hover == Some(Hit::NewChat);
    draw_pill(
        surf,
        font,
        lay.new_chat,
        "+ New",
        if new_hover { ACCENT_BLUE } else { ACCENT_DEEP },
        ACCENT,
        TEXT_ON_ACCENT,
        Weight::Bold,
        12,
    );

    // Focus indicator when keyboard focus is on the conversation list
    if state.sidebar_focused {
        surf.draw_rounded_outline(lay.thread_list_box, 8, ACCENT);
    }

    // Conversation rows
    for vis_i in 0..(end - start) {
        let abs_i = start + vis_i;
        let conv = &state.conversations[abs_i];
        let r = lay.thread_rows[vis_i];
        let selected = abs_i == state.active_conv;
        let hovered = ptr.hover == Some(Hit::ThreadRow(vis_i));
        let bg = if selected {
            BG_CARD_ACTIVE
        } else if hovered {
            BG_CARD_HOVER
        } else {
            BG_CARD
        };
        let border = if selected { ACCENT } else { BORDER_SUBTLE };
        surf.fill_rounded_rect(r, 7, bg);
        surf.draw_rounded_outline(r, 7, border);

        if selected {
            surf.fill_rounded_rect(Rect::from_xywh(r.left + 2, r.top + 8, 3, 30), 1, ACCENT);
        }

        let title_right = if selected { r.right - 26 } else { r.right - 8 };
        let title_clip = Rect::new(r.left + 10, r.top + 4, title_right, r.top + 24);
        let title_disp = truncate_ellipsis(&conv.title, 20);
        fonts::draw_text(
            surf,
            font,
            if selected { Weight::Bold } else { Weight::Regular },
            14,
            r.left + 10,
            r.top + 6,
            &title_disp,
            if selected { TEXT_PRIMARY } else { TEXT_SECONDARY },
            title_clip,
        );

        let sub = format!(
            "{} · {} msg · ~{}t",
            conv.provider.short_name(),
            conv.messages.len(),
            conv.estimated_tokens()
        );
        let sub_clip = Rect::new(r.left + 10, r.top + 24, r.right - 8, r.bottom - 2);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            r.left + 10,
            r.top + 25,
            &sub,
            TEXT_MUTED,
            sub_clip,
        );

        if selected {
            let dr = lay.thread_deletes[vis_i];
            let d_hov = ptr.hover == Some(Hit::ThreadDelete(vis_i));
            draw_pill(
                surf,
                font,
                dr,
                "x",
                if d_hov { Color::rgb(130, 32, 52) } else { BG_INSET },
                if d_hov { ROSE } else { BORDER_SUBTLE },
                if d_hov { TEXT_PRIMARY } else { TEXT_MUTED },
                Weight::Bold,
                12,
            );
        }
    }

    // Divider above presets
    surf.fill_rect(Rect::from_xywh(10, 374, SIDEBAR_W - 22, 1), BORDER_SUBTLE);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        12,
        380,
        "SYSTEM PRESET",
        TEXT_MUTED,
        Rect::from_xywh(10, 378, 196, 20),
    );

    let active_preset = state.current_conv().preset_idx;
    for (i, preset) in SYSTEM_PRESETS.iter().enumerate() {
        let r = lay.preset_btns[i];
        let sel = i == active_preset;
        let hov = ptr.hover == Some(Hit::Preset(i));
        let bg = if sel {
            Color::rgb(31, 46, 76)
        } else if hov {
            BG_CARD_HOVER
        } else {
            BG_CARD
        };
        let border = if sel { VIOLET } else { BORDER_SUBTLE };
        surf.fill_rounded_rect(r, 6, bg);
        surf.draw_rounded_outline(r, 6, border);

        let dot = if sel { VIOLET } else { BORDER_STRONG };
        surf.fill_circle(r.left + 12, r.top + r.height() / 2, 3, dot, r);
        fonts::draw_text(
            surf,
            font,
            if sel { Weight::Bold } else { Weight::Regular },
            12,
            r.left + 22,
            r.top + (r.height() - FONT_H) / 2,
            preset.name,
            if sel { TEXT_PRIMARY } else { TEXT_SECONDARY },
            Rect::new(r.left + 20, r.top, r.right - 6, r.bottom),
        );
    }
}

fn draw_chat_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &mut AppState,
    lay: &Layout,
    ptr: PointerUi,
) {
    // Sub-header
    surf.fill_rect(lay.chat_header, Color::rgb(18, 26, 40));
    surf.fill_rect(
        Rect::from_xywh(
            lay.chat_header.left,
            lay.chat_header.bottom - 1,
            lay.chat_header.width(),
            1,
        ),
        BORDER_SUBTLE,
    );

    let conv_title = truncate_ellipsis(&state.current_conv().title, 22);
    let model_sub = truncate_ellipsis(&state.active_profile().model, 22);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        14,
        MAIN_LEFT + 12,
        lay.chat_header.top + 9,
        &conv_title,
        TEXT_PRIMARY,
        Rect::new(MAIN_LEFT + 10, lay.chat_header.top, 404, lay.chat_header.bottom),
    );
    let badge_w = fonts::text_width(Weight::Regular, 12, &model_sub);
    let badge_box_w = (badge_w + 16).clamp(64, 166);
    let badge_r = Rect::from_xywh(578 - badge_box_w, lay.chat_header.top + 6, badge_box_w, 22);
    surf.fill_rounded_rect(badge_r, 5, BG_INSET);
    surf.draw_rounded_outline(badge_r, 5, BORDER_SUBTLE);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        badge_r.left + 8,
        badge_r.top + 3,
        &model_sub,
        ACCENT,
        Rect::new(badge_r.left + 5, badge_r.top, badge_r.right - 5, badge_r.bottom),
    );

    // Header action buttons: Copy, Clear, Save
    for (r, hit, label) in [
        (lay.copy_last, Hit::CopyLast, "Copy"),
        (lay.clear_chat, Hit::ClearChat, "Clear"),
        (lay.save_now, Hit::SaveNow, "Save"),
    ] {
        let hov = ptr.hover == Some(hit);
        draw_pill(
            surf,
            font,
            r,
            label,
            if hov { BG_CARD_HOVER } else { BG_CARD },
            if hov { ACCENT } else { BORDER_SUBTLE },
            TEXT_PRIMARY,
            Weight::Regular,
            12,
        );
    }

    // Message Feed Viewport
    let feed = lay.chat_feed;
    surf.fill_rounded_rect(feed, 8, BG_INSET);
    surf.draw_rounded_outline(feed, 8, BORDER_SUBTLE);

    let content_clip = Rect::new(feed.left + 8, feed.top + 6, feed.right - 18, feed.bottom - 6);

    // Pre-calculate laid-out bubbles so scrolling and clamping are exact.
    struct RenderedBubble {
        role: Role,
        model_tag: String,
        meta_tag: String,
        blocks: Vec<MessageBlock>,
        height: i32,
    }

    let sys_snippet = truncate_ellipsis(&state.current_conv().system_prompt, 74);
    let preset_name = SYSTEM_PRESETS[state.current_conv().preset_idx.min(SYSTEM_PRESETS.len() - 1)].name;
    let sys_banner_h = 44i32;

    let mut rendered: Vec<RenderedBubble> = Vec::new();
    let mut total_h: i32 = 8 + sys_banner_h + 10;

    for msg in &state.current_conv().messages {
        let max_prose = if msg.role == Role::User { 58 } else { 66 };
        let blocks = parse_message_blocks(&msg.content, max_prose, 72);
        let mut h = 28i32; // header + top/bottom pad
        for b in &blocks {
            match b {
                MessageBlock::Prose(lines) => {
                    h += (lines.len() as i32) * 17 + 4;
                }
                MessageBlock::Code { lines, .. } => {
                    h += 20 + (lines.len() as i32) * 15 + 12;
                }
            }
        }
        h += 8;
        total_h += h + 10;
        rendered.push(RenderedBubble {
            role: msg.role,
            model_tag: msg.model_tag.clone(),
            meta_tag: msg.meta_tag.clone(),
            blocks,
            height: h,
        });
    }

    if rendered.is_empty() {
        total_h += 84;
    }

    let view_h = content_clip.height().max(1);
    let max_scroll = (total_h - view_h).max(0);
    state.chat_scroll_max = max_scroll;
    if state.chat_stick_bottom {
        state.chat_scroll_px = max_scroll;
    } else {
        state.chat_scroll_px = state.chat_scroll_px.clamp(0, max_scroll);
    }

    let mut cur_y = content_clip.top + 6 - state.chat_scroll_px;

    // Draw System Prompt Banner
    let sys_rect = Rect::from_xywh(
        content_clip.left + 2,
        cur_y,
        content_clip.width() - 4,
        sys_banner_h,
    );
    if sys_rect.bottom > content_clip.top && sys_rect.top < content_clip.bottom {
        let vis = sys_rect.intersect(content_clip);
        surf.fill_rect(vis, Color::rgb(20, 27, 44));
        surf.draw_rect_outline(vis, Color::rgb(46, 56, 86), 1);
        let head = format!("SYSTEM · {preset_name}");
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            sys_rect.left + 10,
            sys_rect.top + 5,
            &head,
            VIOLET,
            content_clip,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            sys_rect.left + 10,
            sys_rect.top + 22,
            &sys_snippet,
            TEXT_MUTED,
            content_clip,
        );
    }
    cur_y += sys_banner_h + 10;

    if rendered.is_empty() {
        let empty_r = Rect::from_xywh(
            content_clip.left + 24,
            cur_y + 12,
            content_clip.width() - 48,
            64,
        );
        if empty_r.bottom > content_clip.top && empty_r.top < content_clip.bottom {
            surf.fill_rounded_rect(empty_r.intersect(content_clip), 8, BG_CARD);
            surf.draw_rounded_outline(empty_r.intersect(content_clip), 8, BORDER_SUBTLE);
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                14,
                empty_r.left + 14,
                empty_r.top + 12,
                "Start a new conversation",
                TEXT_PRIMARY,
                content_clip,
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                empty_r.left + 14,
                empty_r.top + 34,
                "Type a message below or click a quick-prompt chip to begin.",
                TEXT_MUTED,
                content_clip,
            );
        }
    }

    // Draw each message bubble
    for b in &rendered {
        let (bx, bw, bg, border, role_color) = match b.role {
            Role::User => (
                content_clip.left + 68,
                content_clip.width() - 70,
                BG_USER_BUBBLE,
                Color::rgb(52, 122, 210),
                ACCENT,
            ),
            Role::Assistant => (
                content_clip.left + 2,
                content_clip.width() - 22,
                BG_ASST_BUBBLE,
                BORDER_SUBTLE,
                EMERALD,
            ),
            Role::Error => (
                content_clip.left + 2,
                content_clip.width() - 22,
                BG_ERR_BUBBLE,
                ROSE,
                ROSE,
            ),
        };
        let bubble = Rect::from_xywh(bx, cur_y, bw, b.height);
        if bubble.bottom > content_clip.top && bubble.top < content_clip.bottom {
            let vis = bubble.intersect(content_clip);
            surf.fill_rect(vis, bg);
            // Subtle accent bar on left edge of bubble
            let accent_strip = Rect::from_xywh(bubble.left, bubble.top, 3, bubble.height())
                .intersect(content_clip);
            surf.fill_rect(accent_strip, role_color);
            surf.draw_rect_outline(vis, border, 1);

            // Header line inside bubble
            let hdr_y = bubble.top + 6;
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                bubble.left + 12,
                hdr_y,
                &b.model_tag,
                role_color,
                content_clip,
            );
            let meta_w = fonts::text_width(Weight::Regular, 12, &b.meta_tag);
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                (bubble.right - meta_w - 10).max(bubble.left + 160),
                hdr_y,
                &b.meta_tag,
                TEXT_MUTED,
                content_clip,
            );

            let mut ly = bubble.top + 26;
            for block in &b.blocks {
                match block {
                    MessageBlock::Prose(lines) => {
                        for line in lines {
                            if ly + 16 > content_clip.top && ly < content_clip.bottom {
                                fonts::draw_text(
                                    surf,
                                    font,
                                    Weight::Regular,
                                    14,
                                    bubble.left + 12,
                                    ly,
                                    line,
                                    TEXT_PRIMARY,
                                    content_clip,
                                );
                            }
                            ly += 17;
                        }
                        ly += 4;
                    }
                    MessageBlock::Code { lang, lines } => {
                        let code_h = 18 + (lines.len() as i32) * 15 + 8;
                        let code_r = Rect::from_xywh(
                            bubble.left + 10,
                            ly,
                            bubble.width() - 20,
                            code_h,
                        );
                        let code_vis = code_r.intersect(content_clip);
                        if !code_vis.is_empty() {
                            surf.fill_rect(code_vis, BG_CODE);
                            let bar_r = Rect::from_xywh(code_r.left, code_r.top, code_r.width(), 18)
                                .intersect(content_clip);
                            if !bar_r.is_empty() {
                                surf.fill_rect(bar_r, BG_CODE_BAR);
                            }
                            surf.draw_rect_outline(code_vis, BORDER_SUBTLE, 1);
                            let tag = if lang.is_empty() { "code" } else { lang.as_str() };
                            fonts::draw_text(
                                surf,
                                font,
                                Weight::Bold,
                                12,
                                code_r.left + 8,
                                code_r.top + 1,
                                tag,
                                AMBER,
                                content_clip,
                            );
                        }
                        let mut cy = code_r.top + 21;
                        for cl in lines {
                            if cy + 15 > content_clip.top && cy < content_clip.bottom {
                                fonts::draw_text(
                                    surf,
                                    font,
                                    Weight::Regular,
                                    12,
                                    code_r.left + 8,
                                    cy,
                                    cl,
                                    TEXT_CODE,
                                    content_clip,
                                );
                            }
                            cy += 15;
                        }
                        ly += code_h + 6;
                    }
                }
            }
        }
        cur_y += b.height + 10;
    }

    // Draw custom scrollbar & Up/Down arrows on right of chat feed
    draw_scrollbar(
        surf,
        font,
        lay.chat_scroll_up,
        lay.chat_scroll_down,
        state.chat_scroll_px,
        state.chat_scroll_max,
        view_h,
        total_h,
        ptr.hover == Some(Hit::ChatScrollUp),
        ptr.hover == Some(Hit::ChatScrollDown),
    );

    // Quick prompt suggestion chips
    for (i, (label, _)) in QUICK_PROMPTS.iter().enumerate() {
        let r = lay.quick_chips[i];
        let hov = ptr.hover == Some(Hit::QuickChip(i));
        draw_pill(
            surf,
            font,
            r,
            label,
            if hov { BG_CARD_ACTIVE } else { BG_CARD },
            if hov { ACCENT } else { BORDER_SUBTLE },
            if hov { TEXT_PRIMARY } else { TEXT_SECONDARY },
            Weight::Regular,
            12,
        );
    }

    // Prompt Composer box
    let comp = lay.composer;
    let comp_active = state.composer_focused && !state.sidebar_focused;
    surf.fill_rounded_rect(comp, 8, BG_INSET);
    surf.draw_rounded_outline(
        comp,
        8,
        if comp_active {
            ACCENT
        } else {
            BORDER_STRONG
        },
    );
    let comp_clip = Rect::new(comp.left + 10, comp.top + 6, comp.right - 10, comp.bottom - 6);
    if state.composer.is_empty() {
        if comp_active {
            surf.fill_rect(Rect::from_xywh(comp_clip.left, comp_clip.top + 4, 2, 16), ACCENT);
        }
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            14,
            comp_clip.left + 6,
            comp_clip.top + 4,
            "Ask ModChat AI anything... (Enter to send)",
            TEXT_MUTED,
            comp_clip,
        );
    } else {
        let (wrapped, caret_line, caret_col) =
            wrap_composer_with_caret(&state.composer, 56, state.composer_cursor);
        let vis_max = 3usize;
        let skip = if wrapped.len() <= vis_max {
            0
        } else if caret_line + 1 > vis_max {
            (caret_line + 1 - vis_max).min(wrapped.len() - vis_max)
        } else {
            0
        };
        let mut cy = comp_clip.top + 1;
        for (rel_idx, line) in wrapped.iter().skip(skip).take(vis_max).enumerate() {
            let abs_line = skip + rel_idx;
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                14,
                comp_clip.left,
                cy,
                line,
                TEXT_PRIMARY,
                comp_clip,
            );
            if comp_active && abs_line == caret_line {
                let prefix: String = line.chars().take(caret_col).collect();
                let lw = fonts::text_width(Weight::Regular, 14, &prefix);
                let cx = (comp_clip.left + lw).clamp(comp_clip.left, comp_clip.right - 3);
                surf.fill_rect(Rect::from_xywh(cx, cy + 1, 2, 15), ACCENT);
            }
            cy += 16;
        }
    }

    // Send button + token estimate pill
    let send_hov = ptr.hover == Some(Hit::SendBtn);
    surf.fill_rounded_vgrad(
        lay.send_btn,
        7,
        if send_hov { ACCENT } else { ACCENT_BLUE },
        if send_hov { ACCENT_BLUE } else { ACCENT_DEEP },
    );
    surf.draw_rounded_outline(lay.send_btn, 7, ACCENT);
    let stw = fonts::text_width(Weight::Bold, 14, "Send");
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        14,
        lay.send_btn.left + (lay.send_btn.width() - stw) / 2,
        lay.send_btn.top + (lay.send_btn.height() - FONT_H) / 2,
        "Send",
        TEXT_ON_ACCENT,
        lay.send_btn,
    );

    let est_comp = crate::engine::estimate_tokens(&state.composer);
    let tok_label = if est_comp > 0 {
        format!("~{est_comp} tok")
    } else {
        format!("~{} ctx", state.current_conv().estimated_tokens())
    };
    draw_pill(
        surf,
        font,
        lay.token_pill,
        &tok_label,
        BG_CARD,
        BORDER_SUBTLE,
        TEXT_MUTED,
        Weight::Regular,
        12,
    );
}

fn draw_endpoints_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    lay: &Layout,
    ptr: PointerUi,
) {
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        14,
        228,
        76,
        "Provider & Endpoint Configuration",
        TEXT_PRIMARY,
        Rect::from_xywh(226, 72, 420, 24),
    );
    let saved_note = "Saved to /home/.appdata/modchat";
    let snw = fonts::text_width(Weight::Regular, 12, saved_note);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        (810 - snw).max(560),
        78,
        saved_note,
        TEXT_MUTED,
        Rect::from_xywh(556, 74, 256, 22),
    );

    // 3 Provider selector cards
    let sub_lines = [
        "Local OpenAI-compat server",
        "Cloud /v1/chat/completions",
        "Native :generateContent",
    ];
    for (i, prov) in ProviderKind::ALL.iter().enumerate() {
        let r = lay.provider_cards[i];
        let sel = state.active_provider == *prov;
        let hov = ptr.hover == Some(Hit::ProviderCard(i));
        let bg = if sel {
            BG_CARD_ACTIVE
        } else if hov {
            BG_CARD_HOVER
        } else {
            BG_CARD
        };
        let border = if sel { ACCENT } else { BORDER_SUBTLE };
        surf.fill_rounded_rect(r, 8, bg);
        surf.draw_rounded_outline(r, 8, border);

        let dot = match prov {
            ProviderKind::LlamaCpp => AMBER,
            ProviderKind::OpenAi => EMERALD,
            ProviderKind::Gemini => ACCENT,
        };
        surf.fill_circle(r.left + 14, r.top + 17, 4, dot, r);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            14,
            r.left + 25,
            r.top + 9,
            prov.title(),
            TEXT_PRIMARY,
            Rect::new(r.left + 22, r.top + 4, r.right - 6, r.top + 28),
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            r.left + 12,
            r.top + 31,
            sub_lines[i],
            if sel { TEXT_SECONDARY } else { TEXT_MUTED },
            Rect::new(r.left + 10, r.top + 28, r.right - 6, r.bottom - 4),
        );
    }

    // Transport mode + TLS pills
    let is_demo = state.transport == TransportMode::OfflineDemo;
    draw_pill(
        surf,
        font,
        lay.mode_offline,
        if is_demo { "* Offline Demo" } else { "Offline Demo" },
        if is_demo { Color::rgb(42, 34, 72) } else { BG_CARD },
        if is_demo { VIOLET } else { BORDER_SUBTLE },
        if is_demo { TEXT_PRIMARY } else { TEXT_SECONDARY },
        if is_demo { Weight::Bold } else { Weight::Regular },
        12,
    );
    draw_pill(
        surf,
        font,
        lay.mode_live,
        if !is_demo { "* Live HTTP (5s)" } else { "Live HTTP (5s)" },
        if !is_demo { Color::rgb(18, 58, 44) } else { BG_CARD },
        if !is_demo { EMERALD } else { BORDER_SUBTLE },
        if !is_demo { TEXT_PRIMARY } else { TEXT_SECONDARY },
        if !is_demo { Weight::Bold } else { Weight::Regular },
        12,
    );
    let insec = state.active_profile().insecure_tls;
    draw_pill(
        surf,
        font,
        lay.insecure_tls,
        if insec { "[x] Insecure TLS" } else { "[ ] Insecure TLS" },
        if insec { Color::rgb(68, 48, 22) } else { BG_CARD },
        if insec { AMBER } else { BORDER_SUBTLE },
        if insec { AMBER } else { TEXT_MUTED },
        Weight::Regular,
        12,
    );

    // Editable input rows (never expose API key in plaintext unless Show is toggled on)
    let prof = state.active_profile();
    let masked_key = if state.show_api_key {
        prof.api_key.clone()
    } else if prof.api_key.is_empty() {
        String::new()
    } else if state.active_ep_field == Some(EndpointField::ApiKey) {
        "*".repeat(prof.api_key.chars().count())
    } else {
        mask_secret(&prof.api_key)
    };

    draw_labeled_input(
        surf,
        font,
        "Endpoint URL",
        lay.ep_url,
        &prof.url,
        "http://10.0.2.2:8080/v1/chat/completions",
        state.active_ep_field == Some(EndpointField::Url),
        state.ep_cursor,
    );
    draw_labeled_input(
        surf,
        font,
        "Model ID",
        lay.ep_model,
        &prof.model,
        "gpt-4o-mini / gemini-2.5-flash",
        state.active_ep_field == Some(EndpointField::Model),
        state.ep_cursor,
    );
    draw_labeled_input(
        surf,
        font,
        "API Key",
        lay.ep_key,
        &masked_key,
        "Optional for llama.cpp; required for OpenAI/Gemini",
        state.active_ep_field == Some(EndpointField::ApiKey),
        state.ep_cursor,
    );
    draw_pill(
        surf,
        font,
        lay.toggle_show_key,
        if state.show_api_key { "Hide" } else { "Show" },
        if ptr.hover == Some(Hit::ToggleShowKey) {
            BG_CARD_HOVER
        } else {
            BG_CARD
        },
        BORDER_STRONG,
        TEXT_SECONDARY,
        Weight::Regular,
        12,
    );
    draw_labeled_input(
        surf,
        font,
        "System Prompt",
        lay.ep_system,
        &state.current_conv().system_prompt,
        "System instructions sent with every turn",
        state.active_ep_field == Some(EndpointField::SystemPrompt),
        state.ep_cursor,
    );

    // Steppers: Temperature & Max Tokens
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        228,
        358,
        "Temperature",
        TEXT_SECONDARY,
        Rect::from_xywh(226, 353, 112, 26),
    );
    draw_pill(
        surf,
        font,
        lay.temp_dec,
        "-",
        if ptr.hover == Some(Hit::TempDec) { BG_CARD_HOVER } else { BG_CARD },
        BORDER_STRONG,
        TEXT_PRIMARY,
        Weight::Bold,
        14,
    );
    let temp_str = format!("{}.{}", state.temp_tenths / 10, state.temp_tenths % 10);
    draw_pill(
        surf,
        font,
        lay.temp_val,
        &temp_str,
        BG_INSET,
        BORDER_SUBTLE,
        ACCENT,
        Weight::Bold,
        14,
    );
    draw_pill(
        surf,
        font,
        lay.temp_inc,
        "+",
        if ptr.hover == Some(Hit::TempInc) { BG_CARD_HOVER } else { BG_CARD },
        BORDER_STRONG,
        TEXT_PRIMARY,
        Weight::Bold,
        14,
    );

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        492,
        358,
        "Max Tokens",
        TEXT_SECONDARY,
        Rect::from_xywh(490, 353, 100, 26),
    );
    draw_pill(
        surf,
        font,
        lay.max_tok_dec,
        "-",
        if ptr.hover == Some(Hit::MaxTokDec) { BG_CARD_HOVER } else { BG_CARD },
        BORDER_STRONG,
        TEXT_PRIMARY,
        Weight::Bold,
        14,
    );
    let tok_str = format!("{}", state.max_tokens);
    draw_pill(
        surf,
        font,
        lay.max_tok_val,
        &tok_str,
        BG_INSET,
        BORDER_SUBTLE,
        ACCENT,
        Weight::Bold,
        14,
    );
    draw_pill(
        surf,
        font,
        lay.max_tok_inc,
        "+",
        if ptr.hover == Some(Hit::MaxTokInc) { BG_CARD_HOVER } else { BG_CARD },
        BORDER_STRONG,
        TEXT_PRIMARY,
        Weight::Bold,
        14,
    );

    // Action row
    draw_pill(
        surf,
        font,
        lay.test_endpoint,
        "Test Endpoint (5s)",
        if ptr.hover == Some(Hit::TestEndpoint) {
            Color::rgb(26, 78, 60)
        } else {
            Color::rgb(20, 60, 48)
        },
        EMERALD,
        TEXT_PRIMARY,
        Weight::Bold,
        12,
    );
    draw_pill(
        surf,
        font,
        lay.save_config,
        "Save Config",
        if ptr.hover == Some(Hit::SaveConfig) { ACCENT_BLUE } else { ACCENT_DEEP },
        ACCENT,
        TEXT_ON_ACCENT,
        Weight::Bold,
        12,
    );
    draw_pill(
        surf,
        font,
        lay.reset_provider,
        "Reset Defaults",
        if ptr.hover == Some(Hit::ResetProvider) { BG_CARD_HOVER } else { BG_CARD },
        BORDER_STRONG,
        TEXT_SECONDARY,
        Weight::Regular,
        12,
    );
    draw_pill(
        surf,
        font,
        lay.jump_inspector,
        "View Wire ->",
        if ptr.hover == Some(Hit::JumpInspector) { BG_CARD_HOVER } else { BG_CARD },
        VIOLET,
        TEXT_PRIMARY,
        Weight::Regular,
        12,
    );

    // Diagnostics card
    let dc = lay.diag_card;
    surf.fill_rounded_rect(dc, 8, BG_INSET);
    surf.draw_rounded_outline(dc, 8, BORDER_SUBTLE);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        dc.left + 12,
        dc.top + 8,
        "ACTIVE WIRE TARGET & DIAGNOSTICS",
        ACCENT,
        dc,
    );
    let target_line = format!("POST {}", truncate_ellipsis(&prof.resolved_url(), 72));
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        dc.left + 12,
        dc.top + 28,
        &target_line,
        TEXT_CODE,
        Rect::new(dc.left + 10, dc.top + 26, dc.right - 10, dc.top + 46),
    );
    let auth_line = format!(
        "Auth: {} | Probe: {}",
        prof.provider.auth_header_short(),
        truncate_ellipsis(&prof.probe_url(), 30)
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        dc.left + 12,
        dc.top + 46,
        &auth_line,
        TEXT_MUTED,
        Rect::new(dc.left + 10, dc.top + 44, dc.right - 10, dc.top + 64),
    );
    let diag_color = if state.last_probe_diag.contains("failed") || state.last_probe_diag.contains("error") {
        ROSE
    } else if state.last_probe_diag.contains("HTTP 200") {
        EMERALD
    } else {
        TEXT_SECONDARY
    };
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        dc.left + 12,
        dc.top + 65,
        &truncate_ellipsis(&state.last_probe_diag, 78),
        diag_color,
        Rect::new(dc.left + 10, dc.top + 63, dc.right - 10, dc.bottom - 4),
    );
}

fn truncate_ellipsis_px(weight: Weight, px: u16, s: &str, max_w: i32) -> String {
    if max_w <= 0 || fonts::text_width(weight, px, s) <= max_w {
        return String::from(s);
    }
    let ell = "...";
    let ell_w = fonts::text_width(weight, px, ell);
    if ell_w >= max_w {
        return String::from(ell);
    }
    let mut out = String::new();
    for ch in s.chars() {
        let mut cand = out.clone();
        cand.push(ch);
        if fonts::text_width(weight, px, &cand) + ell_w > max_w {
            break;
        }
        out = cand;
    }
    out.push_str(ell);
    out
}

#[allow(clippy::too_many_arguments)]
fn draw_labeled_input(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    label: &str,
    rect: Rect,
    text: &str,
    placeholder: &str,
    focused: bool,
    cursor_char: usize,
) {
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        228,
        rect.top + (rect.height() - FONT_H) / 2,
        label,
        TEXT_SECONDARY,
        Rect::from_xywh(226, rect.top, 112, rect.height()),
    );
    surf.fill_rounded_rect(rect, 6, BG_INSET);
    surf.draw_rounded_outline(rect, 6, if focused { ACCENT } else { BORDER_STRONG });
    let inner = Rect::new(rect.left + 8, rect.top + 2, rect.right - 8, rect.bottom - 2);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    if text.is_empty() {
        fonts::draw_text(surf, font, Weight::Regular, 12, inner.left, ty, placeholder, TEXT_MUTED, inner);
        if focused {
            surf.fill_rect(Rect::from_xywh(inner.left, rect.top + 6, 2, 16), ACCENT);
        }
        return;
    }

    if !focused {
        let display = truncate_ellipsis_px(Weight::Regular, 12, text, inner.width());
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            inner.left,
            ty,
            &display,
            TEXT_PRIMARY,
            inner,
        );
        return;
    }

    // Horizontal pan so caret always stays visible on long URLs/prompts.
    let prefix: String = text.chars().take(cursor_char).collect();
    let caret_px = fonts::text_width(Weight::Regular, 12, &prefix);
    let avail = inner.width().max(24);
    let scroll_x = if caret_px > avail - 12 {
        caret_px - (avail - 12)
    } else {
        0
    };
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        inner.left - scroll_x,
        ty,
        text,
        TEXT_PRIMARY,
        inner,
    );
    let cx = (inner.left + caret_px - scroll_x).clamp(inner.left, inner.right - 2);
    surf.fill_rect(Rect::from_xywh(cx, rect.top + 6, 2, 16), ACCENT);
}

fn draw_inspector_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &mut AppState,
    lay: &Layout,
    ptr: PointerUi,
) {
    let sub_defs = [
        (InspectorSubTab::Request, "Request JSON"),
        (InspectorSubTab::Response, "Last Response"),
        (InspectorSubTab::Trace, "HTTP Trace"),
    ];
    for (i, (sub, label)) in sub_defs.iter().enumerate() {
        let r = lay.insp_sub_tabs[i];
        let active = state.inspector_sub == *sub;
        let hov = ptr.hover == Some(Hit::InspectorSub(*sub));
        draw_pill(
            surf,
            font,
            r,
            label,
            if active {
                BG_CARD_ACTIVE
            } else if hov {
                BG_CARD_HOVER
            } else {
                BG_CARD
            },
            if active { ACCENT } else { BORDER_SUBTLE },
            if active { TEXT_PRIMARY } else { TEXT_SECONDARY },
            if active { Weight::Bold } else { Weight::Regular },
            12,
        );
    }

    draw_pill(
        surf,
        font,
        lay.copy_inspector,
        "Copy Text",
        if ptr.hover == Some(Hit::CopyInspector) { ACCENT_BLUE } else { ACCENT_DEEP },
        ACCENT,
        TEXT_ON_ACCENT,
        Weight::Bold,
        12,
    );

    // KPI Cards
    let kpis = [
        ("PROTOCOL", state.active_provider.protocol_badge().into(), ACCENT),
        ("MESSAGES", format!("{} turns", state.current_conv().messages.len()), VIOLET),
        ("EST. CONTEXT", format!("~{} tok", state.current_conv().estimated_tokens()), AMBER),
        (
            "LAST STATUS",
            match state.last_rtt_ms {
                Some(ms) => format!("{} ({ms}ms)", state.last_http_status),
                None => state.last_http_status.clone(),
            },
            if state.last_http_status.contains("Err") { ROSE } else { EMERALD },
        ),
    ];
    for (i, (title, val, col)) in kpis.iter().enumerate() {
        let r = lay.kpi_cards[i];
        surf.fill_rounded_rect(r, 7, BG_CARD);
        surf.draw_rounded_outline(r, 7, BORDER_SUBTLE);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            r.left + 10,
            r.top + 6,
            title,
            TEXT_MUTED,
            r,
        );
        let val_disp = truncate_ellipsis(val, 16);
        let val_px = if val_disp.chars().count() > 13 { 12 } else { 14 };
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            val_px,
            r.left + 10,
            r.top + 23,
            &val_disp,
            *col,
            Rect::new(r.left + 8, r.top + 20, r.right - 6, r.bottom - 2),
        );
    }

    // Wire / JSON Code Viewport
    let box_r = lay.insp_body;
    surf.fill_rounded_rect(box_r, 8, BG_CODE);
    surf.draw_rounded_outline(box_r, 8, BORDER_STRONG);

    let clip = Rect::new(box_r.left + 10, box_r.top + 8, box_r.right - 20, box_r.bottom - 8);
    let full_text = state.build_inspector_text();
    let mut lines: Vec<String> = Vec::new();
    for raw in full_text.split('\n') {
        let clean = raw.trim_end_matches('\r');
        for w in wrap_inspector_line(clean, clip.width(), |s| {
            fonts::text_width(Weight::Regular, 12, s)
        }) {
            lines.push(w);
        }
    }

    let line_h = 16i32;
    let vis_lines = ((box_r.height() - 16) / line_h).max(1) as usize;
    let max_scroll = lines.len().saturating_sub(vis_lines);
    if state.inspector_scroll_lines > max_scroll {
        state.inspector_scroll_lines = max_scroll;
    }

    let mut y = clip.top;
    for line in lines.iter().skip(state.inspector_scroll_lines).take(vis_lines) {
        let trimmed = line.trim_start();
        let color = if trimmed.starts_with("//") {
            TEXT_MUTED
        } else if trimmed.starts_with("POST ") || trimmed.starts_with("GET ") {
            EMERALD
        } else if trimmed.starts_with("Host:")
            || trimmed.starts_with("Content-")
            || trimmed.starts_with("Authorization:")
            || trimmed.starts_with("x-goog-api-key:")
            || trimmed.starts_with("User-Agent:")
            || trimmed.starts_with("Accept")
            || trimmed.starts_with("Connection:")
        {
            AMBER
        } else if trimmed.starts_with('"') && trimmed.contains("\":") {
            ACCENT
        } else {
            TEXT_CODE
        };
        fonts::draw_text(surf, font, Weight::Regular, 12, clip.left, y, line, color, clip);
        y += line_h;
    }

    draw_scrollbar(
        surf,
        font,
        lay.insp_scroll_up,
        lay.insp_scroll_down,
        state.inspector_scroll_lines as i32,
        max_scroll as i32,
        vis_lines as i32,
        lines.len().max(1) as i32,
        ptr.hover == Some(Hit::InspectorScrollUp),
        ptr.hover == Some(Hit::InspectorScrollDown),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_scrollbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    up_r: Rect,
    dn_r: Rect,
    scroll_pos: i32,
    scroll_max: i32,
    view_span: i32,
    total_span: i32,
    up_hov: bool,
    dn_hov: bool,
) {
    draw_pill(
        surf,
        font,
        up_r,
        "^",
        if up_hov { BG_CARD_HOVER } else { BG_CARD },
        BORDER_SUBTLE,
        TEXT_MUTED,
        Weight::Bold,
        12,
    );
    draw_pill(
        surf,
        font,
        dn_r,
        "v",
        if dn_hov { BG_CARD_HOVER } else { BG_CARD },
        BORDER_SUBTLE,
        TEXT_MUTED,
        Weight::Bold,
        12,
    );

    let track = Rect::new(up_r.left + 4, up_r.bottom + 4, up_r.right - 4, dn_r.top - 4);
    if track.height() <= 8 {
        return;
    }
    surf.fill_rounded_rect(track, 3, Color::rgb(17, 24, 39));
    let total = total_span.max(view_span).max(1);
    let thumb_h = ((track.height() * view_span) / total).clamp(22, track.height());
    let movable = (track.height() - thumb_h).max(0);
    let thumb_off = if scroll_max > 0 {
        (movable * scroll_pos.clamp(0, scroll_max)) / scroll_max
    } else {
        0
    };
    let thumb = Rect::from_xywh(track.left, track.top + thumb_off, track.width(), thumb_h);
    surf.fill_rounded_rect(thumb, 3, if scroll_max > 0 { BORDER_STRONG } else { BORDER_SUBTLE });
}

fn draw_status_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    lay: &Layout,
) {
    let sb = lay.status_bar;
    surf.fill_rect(sb, BG_TOOLBAR);
    surf.fill_rect(Rect::from_xywh(sb.left, sb.top, sb.width(), 1), BORDER_SUBTLE);

    let dot_col = if state.status_is_error {
        ROSE
    } else if state.transport == TransportMode::LiveHttp {
        EMERALD
    } else {
        ACCENT
    };
    surf.fill_circle(sb.left + 12, sb.top + sb.height() / 2, 4, dot_col, sb);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        sb.left + 22,
        sb.top + (sb.height() - FONT_H) / 2,
        &truncate_ellipsis(&state.status_text, 66),
        if state.status_is_error { ROSE } else { TEXT_SECONDARY },
        Rect::new(sb.left + 20, sb.top, 534, sb.bottom),
    );

    let hint = "Tab:Focus  Ctrl+S:Save  Ctrl+1-3:Tabs";
    let hw = fonts::text_width(Weight::Regular, 12, hint);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        (sb.right - hw - 10).max(540),
        sb.top + (sb.height() - FONT_H) / 2,
        hint,
        TEXT_MUTED,
        Rect::new(536, sb.top, sb.right - 6, sb.bottom),
    );
}
