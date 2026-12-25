//! Native FreeModOS `uitk` renderer for API Client (Bruno-inspired dark-glass workbench).

use alloc::format;
use alloc::string::String;

use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H, FONT_W};
use uitk::{desktop_theme, fonts, fonts::Weight, widgets};

use crate::engine::{
    build_curl_command, char_boundary_floor, format_size, is_valid_json, resolve_template,
    short_url_subtitle, tokenize_json_line, wrap_lines, AppState, AuthKind, FocusField,
    HttpMethod, JsonTokenKind, RequestTab, ResponseTab, SidebarFilter,
};
use crate::layout::{self, HitTarget};

struct Colors {
    is_light: bool,
    surface: Color,
    sidebar_bg: Color,
    raised: Color,
    inset: Color,
    line: Color,
    text: Color,
    muted: Color,
    accent: Color,
    selection: Color,
    on_selection: Color,
    send_bg: Color,
    send_hover: Color,
    send_border: Color,
    send_fg: Color,
    hover_bg: Color,
    tok_key: Color,
    tok_str: Color,
    tok_num: Color,
    tok_bool: Color,
    tok_punct: Color,
    gutter_bg: Color,
    gutter_fg: Color,
}

impl Colors {
    fn current() -> Self {
        let theme = desktop_theme();
        let p = theme.palette();
        let surface = Color::from_xrgb_u32(p.surface);
        let luma = (surface.r as u32 + surface.g as u32 + surface.b as u32) / 3;
        let is_light = luma > 135;
        let raised = Color::from_xrgb_u32(p.raised);
        let inset = Color::from_xrgb_u32(p.inset);
        let line = Color::from_xrgb_u32(p.line);
        let text = Color::from_xrgb_u32(p.text);
        let muted = Color::from_xrgb_u32(p.muted);
        let accent = Color::from_xrgb_u32(p.accent);
        let selection = Color::from_xrgb_u32(p.selection);
        let on_selection = Color::from_xrgb_u32(p.on_selection);

        if is_light {
            Self {
                is_light: true,
                surface,
                sidebar_bg: Color::from_xrgb_u32(p.bar),
                raised,
                inset,
                line,
                text,
                muted,
                accent,
                selection,
                on_selection,
                send_bg: Color::rgb(217, 78, 12),
                send_hover: Color::rgb(234, 88, 12),
                send_border: Color::rgb(180, 62, 10),
                send_fg: Color::rgb(255, 255, 255),
                hover_bg: Color::rgb(232, 226, 214),
                tok_key: Color::rgb(12, 92, 158),
                tok_str: Color::rgb(16, 118, 76),
                tok_num: Color::rgb(168, 86, 12),
                tok_bool: Color::rgb(112, 54, 178),
                tok_punct: Color::rgb(96, 104, 112),
                gutter_bg: Color::rgb(220, 215, 205),
                gutter_fg: Color::rgb(110, 110, 105),
            }
        } else {
            Self {
                is_light: false,
                surface,
                sidebar_bg: Color::from_xrgb_u32(p.bar),
                raised,
                inset,
                line,
                text,
                muted,
                accent,
                selection,
                on_selection,
                send_bg: Color::rgb(218, 78, 14),
                send_hover: Color::rgb(238, 96, 24),
                send_border: Color::rgb(251, 146, 60),
                send_fg: Color::rgb(255, 252, 248),
                hover_bg: Color::rgb(42, 59, 80),
                tok_key: Color::rgb(125, 211, 252),
                tok_str: Color::rgb(110, 231, 183),
                tok_num: Color::rgb(252, 211, 77),
                tok_bool: Color::rgb(196, 181, 253),
                tok_punct: Color::rgb(148, 163, 184),
                gutter_bg: Color::rgb(14, 23, 35),
                gutter_fg: Color::rgb(100, 122, 146),
            }
        }
    }
}

fn method_colors(m: HttpMethod, is_light: bool) -> (Color, Color, Color) {
    // Returns (bg, border, fg)
    if is_light {
        match m {
            HttpMethod::Get => (Color::rgb(209, 250, 229), Color::rgb(16, 185, 129), Color::rgb(6, 95, 70)),
            HttpMethod::Post => (Color::rgb(254, 243, 199), Color::rgb(245, 158, 11), Color::rgb(146, 64, 14)),
            HttpMethod::Put => (Color::rgb(224, 242, 254), Color::rgb(14, 165, 233), Color::rgb(7, 89, 133)),
            HttpMethod::Patch => (Color::rgb(237, 233, 254), Color::rgb(139, 92, 246), Color::rgb(91, 33, 182)),
            HttpMethod::Delete => (Color::rgb(255, 228, 230), Color::rgb(244, 63, 94), Color::rgb(159, 18, 57)),
            HttpMethod::Head => (Color::rgb(204, 251, 241), Color::rgb(20, 184, 166), Color::rgb(17, 94, 89)),
        }
    } else {
        match m {
            HttpMethod::Get => (Color::rgb(13, 56, 44), Color::rgb(34, 177, 126), Color::rgb(74, 222, 160)),
            HttpMethod::Post => (Color::rgb(64, 42, 14), Color::rgb(234, 148, 24), Color::rgb(253, 186, 84)),
            HttpMethod::Put => (Color::rgb(17, 50, 76), Color::rgb(56, 174, 240), Color::rgb(125, 211, 252)),
            HttpMethod::Patch => (Color::rgb(45, 31, 76), Color::rgb(152, 116, 245), Color::rgb(196, 181, 253)),
            HttpMethod::Delete => (Color::rgb(72, 24, 38), Color::rgb(235, 84, 110), Color::rgb(253, 152, 168)),
            HttpMethod::Head => (Color::rgb(15, 56, 56), Color::rgb(45, 196, 180), Color::rgb(94, 234, 212)),
        }
    }
}

fn status_colors(code: u16, is_light: bool) -> (Color, Color, Color) {
    if code == 0 {
        if is_light {
            (Color::rgb(255, 228, 230), Color::rgb(225, 29, 72), Color::rgb(159, 18, 57))
        } else {
            (Color::rgb(68, 24, 34), Color::rgb(235, 84, 110), Color::rgb(253, 164, 175))
        }
    } else if code < 300 {
        method_colors(HttpMethod::Get, is_light)
    } else if code < 400 {
        method_colors(HttpMethod::Put, is_light)
    } else if code < 500 {
        method_colors(HttpMethod::Post, is_light)
    } else {
        method_colors(HttpMethod::Delete, is_light)
    }
}

pub fn paint(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active: bool,
    state: &AppState,
    hover: Option<HitTarget>,
) {
    let c = Colors::current();
    let title = if state.dirty {
        "API Client — REST Workbench *"
    } else {
        "API Client — REST Workbench"
    };
    widgets::draw_window_frame_themed(surf, font, title, active, true, desktop_theme());

    // Fill main client areas
    surf.fill_rect(layout::SIDEBAR_RECT, c.sidebar_bg);
    surf.fill_rect(layout::MAIN_RECT, c.surface);
    // Vertical splitter between sidebar and workbench
    surf.fill_rect(
        Rect::new(layout::SIDEBAR_W, layout::TITLEBAR_H, layout::SIDEBAR_W + 1, layout::CONTENT_BOTTOM),
        c.line,
    );

    draw_sidebar(surf, font, &c, state, hover);
    draw_url_bar(surf, font, &c, state, hover);
    draw_request_section(surf, font, &c, state, hover);
    draw_response_section(surf, font, &c, state, hover);
    draw_status_bar(surf, font, &c, state);

    // Outer crisp window border
    surf.draw_rect_outline(surf.bounds(), if active { c.accent } else { c.line }, 1);
}

fn draw_pill_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    r: Rect,
    label: &str,
    bg: Color,
    border: Color,
    fg: Color,
    bold: bool,
) {
    surf.fill_rounded_rect(r, 5, bg);
    surf.draw_rounded_outline(r, 5, border);
    let w = if bold { Weight::Bold } else { Weight::Regular };
    let tw = fonts::text_width(w, 12, label);
    let tx = r.left + ((r.width() - tw) / 2).max(3);
    let ty = r.top + (r.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, w, 12, tx, ty, label, fg, r);
}

fn draw_sidebar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    state: &AppState,
    hover: Option<HitTarget>,
) {
    // Sidebar title
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        layout::SIDEBAR_HDR_RECT.left,
        42,
        "COLLECTIONS",
        c.muted,
        layout::SIDEBAR_HDR_RECT,
    );

    // + New button
    let new_hov = hover == Some(HitTarget::NewRequest);
    draw_pill_btn(
        surf,
        font,
        layout::NEW_BTN_RECT,
        "+ New",
        if new_hov { c.hover_bg } else { c.raised },
        if new_hov { c.accent } else { c.line },
        c.text,
        true,
    );

    // Filter pills: All / Saved / History
    let filter_defs = [
        (layout::FILTER_ALL_RECT, 0usize, format!("All ({})", state.requests.len())),
        (layout::FILTER_SAVED_RECT, 1usize, String::from("Saved")),
        (layout::FILTER_HIST_RECT, 2usize, format!("Hist ({})", state.history.len())),
    ];
    for (r, idx, label) in filter_defs {
        let is_active = state.sidebar_filter.to_idx() == idx;
        let is_hov = hover == Some(HitTarget::FilterTab(idx));
        let (bg, border, fg) = if is_active {
            (c.selection, c.accent, c.on_selection)
        } else if is_hov {
            (c.hover_bg, c.accent, c.text)
        } else {
            (c.inset, c.line, c.muted)
        };
        draw_pill_btn(surf, font, r, &label, bg, border, fg, is_active);
    }

    // Request or History rows
    let indices = state.visible_sidebar_indices();
    if indices.is_empty() {
        let empty_msg = if state.sidebar_filter == SidebarFilter::History {
            "No requests sent yet"
        } else {
            "No saved requests"
        };
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            16,
            120,
            empty_msg,
            c.muted,
            layout::SIDEBAR_LIST_RECT,
        );
    } else {
        for vis_i in 0..layout::SIDEBAR_VISIBLE_ROWS {
            let abs = state.sidebar_scroll + vis_i;
            let Some(&idx) = indices.get(abs) else {
                break;
            };
            let row = layout::sidebar_row_rect(vis_i);
            let is_hov = hover == Some(HitTarget::SidebarItem(vis_i));
            let is_sel = if state.sidebar_filter == SidebarFilter::History {
                state.selected_history == Some(idx)
            } else {
                state.selected == idx
            };

            let bg = if is_sel {
                c.raised
            } else if is_hov {
                c.hover_bg
            } else {
                c.sidebar_bg
            };
            surf.fill_rounded_rect(row, 6, bg);
            if is_sel {
                surf.draw_rounded_outline(row, 6, c.accent);
                // Left accent indicator bar
                surf.fill_rounded_rect(
                    Rect::from_xywh(row.left + 2, row.top + 6, 3, row.height() - 12),
                    1,
                    c.accent,
                );
            } else if is_hov {
                surf.draw_rounded_outline(row, 6, c.line);
            }

            if state.sidebar_filter == SidebarFilter::History {
                if let Some(h) = state.history.get(idx) {
                    let (mbg, mbd, mfg) = method_colors(h.method, c.is_light);
                    let pill = Rect::from_xywh(row.left + 9, row.top + 6, 40, 16);
                    draw_pill_btn(surf, font, pill, h.method.short_label(), mbg, mbd, mfg, true);

                    let title_clip = Rect::new(pill.right + 6, row.top + 4, row.right - 46, row.top + 22);
                    fonts::draw_text(
                        surf,
                        font,
                        Weight::Bold,
                        12,
                        pill.right + 6,
                        row.top + 5,
                        &h.name,
                        c.text,
                        title_clip,
                    );
                    let st_label = if h.status > 0 {
                        format!("{}", h.status)
                    } else {
                        String::from("ERR")
                    };
                    let (_, _, sfg) = status_colors(h.status, c.is_light);
                    let st_clip = Rect::new(row.right - 42, row.top + 4, row.right - 4, row.top + 22);
                    fonts::draw_text(surf, font, Weight::Bold, 12, row.right - 38, row.top + 5, &st_label, sfg, st_clip);

                    let sub = format!("{}ms  {}", h.elapsed_ms, short_url_subtitle(&h.resolved_url));
                    let sub_clip = Rect::new(row.left + 9, row.top + 24, row.right - 6, row.bottom - 2);
                    fonts::draw_text(surf, font, Weight::Regular, 12, row.left + 9, row.top + 24, &sub, c.muted, sub_clip);
                }
            } else if let Some(req) = state.requests.get(idx) {
                let (mbg, mbd, mfg) = method_colors(req.method, c.is_light);
                let pill = Rect::from_xywh(row.left + 9, row.top + 6, 40, 16);
                draw_pill_btn(surf, font, pill, req.method.short_label(), mbg, mbd, mfg, true);

                let name_clip = Rect::new(pill.right + 6, row.top + 4, row.right - 6, row.top + 22);
                fonts::draw_text(
                    surf,
                    font,
                    if is_sel { Weight::Bold } else { Weight::Regular },
                    14,
                    pill.right + 6,
                    row.top + 5,
                    &req.name,
                    c.text,
                    name_clip,
                );

                let sub = short_url_subtitle(&resolve_template(&req.url, state.env));
                let sub_clip = Rect::new(row.left + 9, row.top + 24, row.right - 10, row.bottom - 2);
                fonts::draw_text(surf, font, Weight::Regular, 12, row.left + 9, row.top + 24, &sub, c.muted, sub_clip);
            }
        }

        // Subtle sidebar scrollbar when collection/history exceeds visible rows
        if indices.len() > layout::SIDEBAR_VISIBLE_ROWS {
            let sb_track = Rect::new(
                layout::SIDEBAR_W - 5,
                layout::SIDEBAR_LIST_RECT.top + 2,
                layout::SIDEBAR_W - 2,
                layout::SIDEBAR_LIST_RECT.bottom - 2,
            );
            surf.fill_rounded_rect(sb_track, 1, c.inset);
            let total = indices.len();
            let track_h = sb_track.height();
            let thumb_h = ((track_h as usize * layout::SIDEBAR_VISIBLE_ROWS) / total).max(20) as i32;
            let max_scroll = total.saturating_sub(layout::SIDEBAR_VISIBLE_ROWS).max(1);
            let travel = (track_h - thumb_h).max(0);
            let thumb_y = sb_track.top + ((travel as usize * state.sidebar_scroll.min(max_scroll)) / max_scroll) as i32;
            surf.fill_rounded_rect(Rect::from_xywh(sb_track.left, thumb_y, 3, thumb_h), 1, c.accent);
        }
    }

    // Sidebar bottom divider + Dup / Del / Save buttons
    surf.fill_rect(Rect::new(6, 492, layout::SIDEBAR_W - 6, 493), c.line);
    let btns = [
        (layout::SIDEBAR_DUP_RECT, HitTarget::DuplicateRequest, "Dup", false),
        (layout::SIDEBAR_DEL_RECT, HitTarget::DeleteRequest, "Del", false),
        (
            layout::SIDEBAR_SAVE_RECT,
            HitTarget::SaveCollection,
            if state.dirty { "Save*" } else { "Save" },
            state.dirty,
        ),
    ];
    for (r, tgt, lbl, highlight) in btns {
        let is_hov = hover == Some(tgt);
        let (bg, border, fg) = if highlight {
            (c.selection, c.accent, c.on_selection)
        } else if is_hov {
            (c.hover_bg, c.accent, c.text)
        } else {
            (c.raised, c.line, c.text)
        };
        draw_pill_btn(surf, font, r, lbl, bg, border, fg, highlight);
    }
}

fn draw_url_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    state: &AppState,
    hover: Option<HitTarget>,
) {
    let req = state.current();

    // Method badge button
    let (mbg, mbd, mfg) = method_colors(req.method, c.is_light);
    let m_hov = hover == Some(HitTarget::CycleMethod);
    let label = format!("{} v", req.method.as_str());
    draw_pill_btn(
        surf,
        font,
        layout::METHOD_BTN_RECT,
        &label,
        mbg,
        if m_hov { c.text } else { mbd },
        mfg,
        true,
    );

    // URL text input with caret & horizontal scroll
    let url_focused = state.focus == FocusField::Url;
    draw_mono_input(
        surf,
        font,
        c,
        layout::URL_INPUT_RECT,
        &req.url,
        url_focused,
        state.cursor,
        "https://api.freemodos.com/v1/...",
    );

    // Send button (primary orange CTA)
    let send_hov = hover == Some(HitTarget::SendRequest);
    let send_label = if state.sending { "Sending..." } else { "Send  >" };
    draw_pill_btn(
        surf,
        font,
        layout::SEND_BTN_RECT,
        send_label,
        if send_hov { c.send_hover } else { c.send_bg },
        c.send_border,
        c.send_fg,
        true,
    );
}

fn draw_mono_input(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    rect: Rect,
    text: &str,
    focused: bool,
    cursor_byte: usize,
    placeholder: &str,
) {
    draw_mono_input_impl(surf, font, c, rect, text, focused, cursor_byte, placeholder, false);
}

fn draw_mono_input_masked(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    rect: Rect,
    text: &str,
    focused: bool,
    cursor_byte: usize,
    placeholder: &str,
) {
    draw_mono_input_impl(surf, font, c, rect, text, focused, cursor_byte, placeholder, true);
}

fn draw_mono_input_impl(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    rect: Rect,
    text: &str,
    focused: bool,
    cursor_byte: usize,
    placeholder: &str,
    masked: bool,
) {
    surf.fill_rounded_rect(rect, 5, c.inset);
    surf.draw_rounded_outline(rect, 5, if focused { c.accent } else { c.line });
    if focused && rect.width() > 4 && rect.height() > 4 {
        let inner_ring = Rect::new(rect.left + 1, rect.top + 1, rect.right - 1, rect.bottom - 1);
        surf.draw_rounded_outline(inner_ring, 4, c.accent);
    }

    let inner = Rect::new(rect.left + 8, rect.top + 2, rect.right - 8, rect.bottom - 2);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    let max_cols = ((inner.width() / FONT_W).max(4)) as usize;

    if text.is_empty() && !focused {
        surf.draw_text_8x16(font, inner.left, ty, placeholder, c.muted, None, inner);
        return;
    }

    let safe_cur = char_boundary_floor(text, cursor_byte.min(text.len()));
    let cur_col = text[..safe_cur].chars().count();
    let scroll_col = if cur_col + 1 > max_cols {
        cur_col + 1 - max_cols
    } else {
        0
    };

    let visible: String = if masked {
        text.chars()
            .skip(scroll_col)
            .take(max_cols + 1)
            .map(|_| '*')
            .collect()
    } else {
        text.chars().skip(scroll_col).take(max_cols + 1).collect()
    };
    surf.draw_text_8x16(font, inner.left, ty, &visible, c.text, None, inner);

    if focused {
        let caret_col = cur_col.saturating_sub(scroll_col);
        let cx = inner.left + (caret_col as i32) * FONT_W;
        if cx >= inner.left && cx <= inner.right - 1 {
            surf.fill_rect(Rect::from_xywh(cx, rect.top + 5, 2, rect.height() - 10), c.accent);
        }
    }
}

/// Draw a crisp vector checkmark inside an 18x18 checkbox (clearly distinct from 'x' delete).
fn draw_checkmark(surf: &mut SurfaceMut<'_>, chk: Rect, fg: Color) {
    let x0 = chk.left + 4;
    let y0 = chk.top + 9;
    // Down-right short stroke
    surf.fill_rect(Rect::from_xywh(x0, y0, 2, 2), fg);
    surf.fill_rect(Rect::from_xywh(x0 + 1, y0 + 1, 2, 2), fg);
    surf.fill_rect(Rect::from_xywh(x0 + 2, y0 + 2, 2, 2), fg);
    surf.fill_rect(Rect::from_xywh(x0 + 3, y0 + 3, 2, 2), fg);
    // Up-right long stroke
    surf.fill_rect(Rect::from_xywh(x0 + 4, y0 + 2, 2, 2), fg);
    surf.fill_rect(Rect::from_xywh(x0 + 5, y0 + 1, 2, 2), fg);
    surf.fill_rect(Rect::from_xywh(x0 + 6, y0, 2, 2), fg);
    surf.fill_rect(Rect::from_xywh(x0 + 7, y0 - 1, 2, 2), fg);
    surf.fill_rect(Rect::from_xywh(x0 + 8, y0 - 2, 2, 2), fg);
    surf.fill_rect(Rect::from_xywh(x0 + 9, y0 - 3, 2, 2), fg);
}

fn draw_request_section(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    state: &AppState,
    hover: Option<HitTarget>,
) {
    let req = state.current();
    let enabled_params = state.params_cache.iter().filter(|p| p.enabled && !p.key.is_empty()).count();
    let enabled_hdrs = req.headers.iter().filter(|h| h.enabled && !h.key.is_empty()).count();
    let tab_labels = [
        format!("Params ({enabled_params})"),
        format!("Headers ({enabled_hdrs})"),
        String::from("Body"),
        String::from("Auth"),
        String::from("cURL"),
    ];

    for (i, r) in layout::REQ_TAB_RECTS.iter().enumerate() {
        let is_act = state.req_tab.to_idx() == i;
        let is_hov = hover == Some(HitTarget::ReqTab(i));
        let (bg, border, fg) = if is_act {
            (c.raised, c.accent, c.text)
        } else if is_hov {
            (c.hover_bg, c.line, c.text)
        } else {
            (c.surface, c.line, c.muted)
        };
        draw_pill_btn(surf, font, *r, &tab_labels[i], bg, border, fg, is_act);
    }

    // Environment switcher button
    let env_hov = hover == Some(HitTarget::CycleEnv);
    let (ebg, ebd, efg) = match state.env {
        crate::engine::Environment::Mock => method_colors(HttpMethod::Patch, c.is_light),
        crate::engine::Environment::Local => method_colors(HttpMethod::Put, c.is_light),
        crate::engine::Environment::Live => method_colors(HttpMethod::Get, c.is_light),
    };
    draw_pill_btn(
        surf,
        font,
        layout::ENV_BTN_RECT,
        state.env.label(),
        ebg,
        if env_hov { c.text } else { ebd },
        efg,
        true,
    );

    // Outer container card for request pane
    surf.fill_rounded_rect(layout::REQ_PANEL_RECT, 6, c.inset);
    surf.draw_rounded_outline(layout::REQ_PANEL_RECT, 6, c.line);

    // Toolbar strip inside top of REQ_PANEL_RECT
    surf.fill_rect(layout::REQ_TOOLBAR_RECT, c.raised);
    surf.fill_rect(
        Rect::new(
            layout::REQ_TOOLBAR_RECT.left,
            layout::REQ_TOOLBAR_RECT.bottom,
            layout::REQ_TOOLBAR_RECT.right,
            layout::REQ_TOOLBAR_RECT.bottom + 1,
        ),
        c.line,
    );

    match state.req_tab {
        RequestTab::Params | RequestTab::Headers => draw_kv_pane(surf, font, c, state, hover),
        RequestTab::Body => draw_body_pane(surf, font, c, state, hover),
        RequestTab::Auth => draw_auth_pane(surf, font, c, state, hover),
        RequestTab::Curl => draw_curl_pane(surf, font, c, state, hover),
    }
}

fn draw_kv_pane(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    state: &AppState,
    hover: Option<HitTarget>,
) {
    let is_params = state.req_tab == RequestTab::Params;
    let ty = layout::REQ_TOOLBAR_RECT.top + (layout::REQ_TOOLBAR_RECT.height() - FONT_H) / 2;
    let key_title = if is_params { "QUERY KEY" } else { "HEADER NAME" };
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        layout::KV_KEY_X0 + 4,
        ty,
        key_title,
        c.muted,
        layout::REQ_TOOLBAR_RECT,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        layout::KV_VAL_X0 + 4,
        ty,
        "VALUE",
        c.muted,
        layout::REQ_TOOLBAR_RECT,
    );

    let add_hov = hover == Some(HitTarget::KvAdd);
    draw_pill_btn(
        surf,
        font,
        layout::KV_ADD_BTN_RECT,
        "+ Add",
        if add_hov { c.hover_bg } else { c.surface },
        if add_hov { c.accent } else { c.line },
        c.text,
        true,
    );

    let rows = state.kv_rows();
    if rows.len() > layout::KV_VISIBLE_ROWS {
        let end = (state.kv_scroll + layout::KV_VISIBLE_ROWS).min(rows.len());
        let range_lbl = format!("Rows {}-{}/{}", state.kv_scroll + 1, end, rows.len());
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            636,
            ty,
            &range_lbl,
            c.muted,
            layout::REQ_TOOLBAR_RECT,
        );
    }
    if rows.is_empty() {
        let msg = if is_params {
            "No query parameters. Click '+ Add' or append ?key=value to the URL."
        } else {
            "No custom headers. Click '+ Add' to attach HTTP headers."
        };
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            layout::KV_KEY_X0,
            layout::REQ_INNER_RECT.top + 16,
            msg,
            c.muted,
            layout::REQ_INNER_RECT,
        );
        return;
    }

    let key_placeholder = if is_params { "param_key" } else { "Header-Name" };
    for vis_i in 0..layout::KV_VISIBLE_ROWS {
        let abs = state.kv_scroll + vis_i;
        let Some(row) = rows.get(abs) else {
            break;
        };
        let top = layout::kv_row_top(vis_i);
        let row_h = layout::KV_ROW_H - 2;

        // Enable toggle checkbox (with crisp vector checkmark)
        let chk = Rect::from_xywh(layout::KV_TOGGLE_X0, top + 2, 18, 18);
        let chk_hov = hover == Some(HitTarget::KvToggle(vis_i));
        surf.fill_rounded_rect(chk, 3, if row.enabled { c.selection } else { c.surface });
        surf.draw_rounded_outline(
            chk,
            3,
            if row.enabled || chk_hov { c.accent } else { c.line },
        );
        if row.enabled {
            draw_checkmark(surf, chk, c.on_selection);
        }

        // Key cell
        let kr = Rect::from_xywh(layout::KV_KEY_X0, top, layout::KV_KEY_W, row_h);
        let k_foc = state.focus == FocusField::KvKey(abs);
        draw_mono_input(surf, font, c, kr, &row.key, k_foc, state.cursor, key_placeholder);

        // Value cell
        let vr = Rect::from_xywh(layout::KV_VAL_X0, top, layout::KV_VAL_W, row_h);
        let v_foc = state.focus == FocusField::KvValue(abs);
        draw_mono_input(surf, font, c, vr, &row.value, v_foc, state.cursor, "value");

        // Delete button (danger-tinted on hover)
        let dr = Rect::from_xywh(layout::KV_DEL_X0, top + 1, layout::KV_DEL_W, row_h - 2);
        let d_hov = hover == Some(HitTarget::KvDelete(vis_i));
        let (dbg, dbd, dfg) = if d_hov {
            method_colors(HttpMethod::Delete, c.is_light)
        } else {
            (c.raised, c.line, c.muted)
        };
        draw_pill_btn(surf, font, dr, "x", dbg, dbd, dfg, d_hov);
    }
}

fn draw_body_pane(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    state: &AppState,
    hover: Option<HitTarget>,
) {
    let body = &state.current().body;
    let valid = is_valid_json(body);
    let ty = layout::REQ_TOOLBAR_RECT.top + (layout::REQ_TOOLBAR_RECT.height() - FONT_H) / 2;
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        238,
        ty,
        "JSON BODY",
        c.muted,
        layout::REQ_TOOLBAR_RECT,
    );

    // Valid/Invalid JSON badge
    let (bbg, bbd, bfg, blbl) = if body.trim().is_empty() {
        (c.inset, c.line, c.muted, "Empty")
    } else if valid {
        let (bg, bd, fg) = method_colors(HttpMethod::Get, c.is_light);
        (bg, bd, fg, "Valid JSON")
    } else {
        let (bg, bd, fg) = method_colors(HttpMethod::Delete, c.is_light);
        (bg, bd, fg, "Invalid JSON")
    };
    draw_pill_btn(surf, font, layout::BODY_BADGE_RECT, blbl, bbg, bbd, bfg, true);

    let total_lines = body.split('\n').count();
    if !body.is_empty() {
        let line_info = if total_lines > 7 {
            let end = (state.body_scroll + 7).min(total_lines);
            format!("Ln {}-{}/{total_lines}", state.body_scroll + 1, end)
        } else {
            format!("{total_lines} lines")
        };
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            422,
            ty,
            &line_info,
            c.muted,
            layout::REQ_TOOLBAR_RECT,
        );
    }

    // Format / Minify / Clear toolbar buttons
    let tool_btns = [
        (layout::BODY_FMT_BTN_RECT, HitTarget::BodyFormat, "Format"),
        (layout::BODY_MIN_BTN_RECT, HitTarget::BodyMinify, "Minify"),
        (layout::BODY_CLR_BTN_RECT, HitTarget::BodyClear, "Clear"),
    ];
    for (r, tgt, lbl) in tool_btns {
        let hov = hover == Some(tgt);
        draw_pill_btn(
            surf,
            font,
            r,
            lbl,
            if hov { c.hover_bg } else { c.surface },
            if hov { c.accent } else { c.line },
            c.text,
            false,
        );
    }

    // Gutter + multiline JSON body
    let gutter = Rect::new(
        layout::REQ_INNER_RECT.left,
        layout::REQ_INNER_RECT.top,
        layout::REQ_INNER_RECT.left + 32,
        layout::REQ_INNER_RECT.bottom,
    );
    surf.fill_rect(gutter, c.gutter_bg);
    surf.fill_rect(Rect::new(gutter.right, gutter.top, gutter.right + 1, gutter.bottom), c.line);

    let focused = state.focus == FocusField::Body;
    if focused {
        surf.draw_rect_outline(layout::REQ_INNER_RECT, c.accent, 2);
    }

    let code_clip = Rect::new(
        gutter.right + 6,
        layout::REQ_INNER_RECT.top + 2,
        layout::REQ_INNER_RECT.right - 14,
        layout::REQ_INNER_RECT.bottom - 2,
    );

    if body.is_empty() && !focused {
        surf.draw_text_8x16(
            font,
            code_clip.left,
            code_clip.top + 8,
            "// Click here to enter JSON body, or click 'Format' for sample JSON",
            c.muted,
            None,
            code_clip,
        );
        return;
    }

    let (cur_line, cur_col) = line_col_of_byte(body, state.cursor);
    let visible_lines = 7usize;
    let line_h = 18i32;

    for (vis_idx, (line_no, line_str)) in body
        .split('\n')
        .enumerate()
        .skip(state.body_scroll)
        .take(visible_lines)
        .enumerate()
    {
        let y = code_clip.top + 2 + (vis_idx as i32) * line_h;
        let ln = format!("{:>2}", line_no + 1);
        surf.draw_text_8x16(font, gutter.left + 6, y, &ln, c.gutter_fg, None, gutter);
        draw_json_highlighted_line(surf, font, c, code_clip.left, y, line_str, code_clip);

        if focused && line_no == cur_line {
            let cx = code_clip.left + (cur_col as i32) * FONT_W;
            if cx >= code_clip.left && cx <= code_clip.right - 2 {
                surf.fill_rect(Rect::from_xywh(cx, y, 2, FONT_H), c.accent);
            }
        }
    }

    // Subtle vertical scrollbar when body exceeds 7 visible lines
    if total_lines > visible_lines {
        let track = Rect::new(
            layout::REQ_INNER_RECT.right - 9,
            layout::REQ_INNER_RECT.top + 6,
            layout::REQ_INNER_RECT.right - 3,
            layout::REQ_INNER_RECT.bottom - 6,
        );
        surf.fill_rounded_rect(track, 2, c.gutter_bg);
        let track_h = track.height();
        let thumb_h = ((track_h as usize * visible_lines) / total_lines).max(18) as i32;
        let max_scroll = total_lines.saturating_sub(visible_lines).max(1);
        let travel = (track_h - thumb_h).max(0);
        let thumb_y = track.top + ((travel as usize * state.body_scroll.min(max_scroll)) / max_scroll) as i32;
        surf.fill_rounded_rect(Rect::from_xywh(track.left + 1, thumb_y, 4, thumb_h), 2, c.accent);
    }
}

fn line_col_of_byte(s: &str, byte_idx: usize) -> (usize, usize) {
    let safe = char_boundary_floor(s, byte_idx.min(s.len()));
    let prefix = &s[..safe];
    let line = prefix.bytes().filter(|&b| b == b'\n').count();
    let last_nl = prefix.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let col = prefix[last_nl..].chars().count();
    (line, col)
}

fn draw_auth_pane(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    state: &AppState,
    hover: Option<HitTarget>,
) {
    let ty = layout::REQ_TOOLBAR_RECT.top + (layout::REQ_TOOLBAR_RECT.height() - FONT_H) / 2;
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        238,
        ty,
        "AUTHENTICATION",
        c.muted,
        layout::REQ_TOOLBAR_RECT,
    );

    let auth = &state.current().auth;
    for i in 0..4 {
        let kind = AuthKind::from_idx(i);
        let is_act = auth.kind == kind;
        let is_hov = hover == Some(HitTarget::AuthType(i));
        let (bg, border, fg) = if is_act {
            (c.selection, c.accent, c.on_selection)
        } else if is_hov {
            (c.hover_bg, c.accent, c.text)
        } else {
            (c.raised, c.line, c.muted)
        };
        draw_pill_btn(surf, font, layout::AUTH_TYPE_RECTS[i], kind.label(), bg, border, fg, is_act);
    }

    match auth.kind {
        AuthKind::None => {
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                14,
                240,
                194,
                "No authentication header will be injected automatically.",
                c.muted,
                layout::REQ_INNER_RECT,
            );
        }
        AuthKind::Bearer => {
            fonts::draw_text(surf, font, Weight::Bold, 12, 240, 187, "Bearer Token", c.text, layout::REQ_INNER_RECT);
            draw_mono_input(
                surf,
                font,
                c,
                layout::AUTH_FIELD1_RECT,
                &auth.primary,
                state.focus == FocusField::AuthPrimary,
                state.cursor,
                "{{token}} or eyJhbGci...",
            );
            let preview = auth
                .header_pair()
                .map(|(k, v)| format!("Preview: {k}: {}", resolve_template(&v, state.env)))
                .unwrap_or_else(|| String::from("Preview: (enter token above)"));
            fonts::draw_text(surf, font, Weight::Regular, 12, 240, 224, &preview, c.muted, layout::REQ_INNER_RECT);
        }
        AuthKind::Basic => {
            fonts::draw_text(surf, font, Weight::Bold, 12, 240, 187, "Username", c.text, layout::REQ_INNER_RECT);
            draw_mono_input(
                surf,
                font,
                c,
                layout::AUTH_FIELD1_RECT,
                &auth.primary,
                state.focus == FocusField::AuthPrimary,
                state.cursor,
                "username",
            );
            fonts::draw_text(surf, font, Weight::Bold, 12, 240, 221, "Password", c.text, layout::REQ_INNER_RECT);
            draw_mono_input_masked(
                surf,
                font,
                c,
                layout::AUTH_FIELD2_RECT,
                &auth.secondary,
                state.focus == FocusField::AuthSecondary,
                state.cursor,
                "password",
            );
        }
        AuthKind::ApiKey => {
            fonts::draw_text(surf, font, Weight::Bold, 12, 240, 187, "Key Value", c.text, layout::REQ_INNER_RECT);
            draw_mono_input(
                surf,
                font,
                c,
                layout::AUTH_FIELD1_RECT,
                &auth.primary,
                state.focus == FocusField::AuthPrimary,
                state.cursor,
                "fmos_api_key_...",
            );
            fonts::draw_text(surf, font, Weight::Bold, 12, 240, 221, "Header Name", c.text, layout::REQ_INNER_RECT);
            draw_mono_input(
                surf,
                font,
                c,
                layout::AUTH_FIELD2_RECT,
                &auth.secondary,
                state.focus == FocusField::AuthSecondary,
                state.cursor,
                "X-API-Key",
            );
        }
    }
}

fn draw_curl_pane(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    state: &AppState,
    hover: Option<HitTarget>,
) {
    let ty = layout::REQ_TOOLBAR_RECT.top + (layout::REQ_TOOLBAR_RECT.height() - FONT_H) / 2;
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        238,
        ty,
        "LIVE GENERATED cURL COMMAND",
        c.muted,
        layout::REQ_TOOLBAR_RECT,
    );
    let hov = hover == Some(HitTarget::CopyCurl);
    draw_pill_btn(
        surf,
        font,
        layout::CURL_COPY_BTN_RECT,
        "Copy cURL",
        if hov { c.hover_bg } else { c.surface },
        if hov { c.accent } else { c.line },
        c.text,
        true,
    );

    let cmd = build_curl_command(state.current(), state.env);
    let clip = Rect::new(
        layout::REQ_INNER_RECT.left + 10,
        layout::REQ_INNER_RECT.top + 6,
        layout::REQ_INNER_RECT.right - 10,
        layout::REQ_INNER_RECT.bottom - 4,
    );
    let wrapped = wrap_lines(&cmd, 72);
    for (i, line) in wrapped.iter().take(7).enumerate() {
        let y = clip.top + (i as i32) * 18;
        let color = if i == 0 { c.tok_key } else { c.tok_str };
        surf.draw_text_8x16(font, clip.left, y, line, color, None, clip);
    }
}

fn draw_response_section(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    state: &AppState,
    hover: Option<HitTarget>,
) {
    let resp = state.active_response();

    // Status metric pill
    let (sbg, sbd, sfg) = if resp.status == 0 && resp.reason == "Ready" {
        (c.raised, c.line, c.muted)
    } else {
        status_colors(resp.status, c.is_light)
    };
    let status_txt = if resp.status > 0 {
        format!("{} {}", resp.status, resp.reason)
    } else {
        resp.reason.clone()
    };
    draw_pill_btn(surf, font, layout::RESP_STATUS_RECT, &status_txt, sbg, sbd, sfg, true);

    // Latency pill
    let time_txt = format!("{} ms", resp.elapsed_ms);
    draw_pill_btn(surf, font, layout::RESP_TIME_RECT, &time_txt, c.raised, c.line, c.text, false);

    // Size pill
    let size_txt = format_size(resp.byte_len);
    draw_pill_btn(surf, font, layout::RESP_SIZE_RECT, &size_txt, c.raised, c.line, c.text, false);

    // Protocol/source pill
    draw_pill_btn(
        surf,
        font,
        layout::RESP_PROTO_RECT,
        &resp.source_tag,
        c.inset,
        c.line,
        c.accent,
        true,
    );

    // Response tabs: Pretty / Raw / Headers / Wire
    let r_labels = ["Pretty", "Raw", "Headers", "Wire"];
    for (i, r) in layout::RESP_TAB_RECTS.iter().enumerate() {
        let is_act = state.resp_tab.to_idx() == i;
        let is_hov = hover == Some(HitTarget::RespTab(i));
        let (bg, bd, fg) = if is_act {
            (c.selection, c.accent, c.on_selection)
        } else if is_hov {
            (c.hover_bg, c.line, c.text)
        } else {
            (c.raised, c.line, c.muted)
        };
        draw_pill_btn(surf, font, *r, r_labels[i], bg, bd, fg, is_act);
    }

    // Copy response body button
    let cp_hov = hover == Some(HitTarget::CopyResponse);
    draw_pill_btn(
        surf,
        font,
        layout::RESP_COPY_BTN_RECT,
        "Copy",
        if cp_hov { c.hover_bg } else { c.raised },
        if cp_hov { c.accent } else { c.line },
        c.text,
        false,
    );

    // Response inspector box
    surf.fill_rounded_rect(layout::RESP_PANEL_RECT, 6, c.inset);
    surf.draw_rounded_outline(
        layout::RESP_PANEL_RECT,
        6,
        if state.focus == FocusField::Response { c.accent } else { c.line },
    );
    if state.focus == FocusField::Response {
        let inner = Rect::new(
            layout::RESP_PANEL_RECT.left + 1,
            layout::RESP_PANEL_RECT.top + 1,
            layout::RESP_PANEL_RECT.right - 1,
            layout::RESP_PANEL_RECT.bottom - 1,
        );
        surf.draw_rounded_outline(inner, 5, c.accent);
    }

    // Line-number gutter
    let gutter = Rect::new(
        layout::RESP_PANEL_RECT.left + 1,
        layout::RESP_PANEL_RECT.top + 1,
        layout::RESP_PANEL_RECT.left + 35,
        layout::RESP_PANEL_RECT.bottom - 1,
    );
    surf.fill_rect(gutter, c.gutter_bg);
    surf.fill_rect(Rect::new(gutter.right, gutter.top, gutter.right + 1, gutter.bottom), c.line);

    let lines = state.response_display_lines();
    let total_lines = lines.len();
    let code_clip = Rect::new(
        gutter.right + 8,
        layout::RESP_PANEL_RECT.top + 5,
        layout::RESP_PANEL_RECT.right - 26,
        layout::RESP_PANEL_RECT.bottom - 5,
    );

    let start = state.resp_scroll.min(total_lines.saturating_sub(1));
    for (vis_idx, line) in lines
        .iter()
        .enumerate()
        .skip(start)
        .take(layout::RESP_VISIBLE_LINES)
        .enumerate()
    {
        let (line_no, text) = line;
        let y = code_clip.top + (vis_idx as i32) * layout::RESP_LINE_H;
        let ln = format!("{:>3}", line_no + 1);
        surf.draw_text_8x16(font, gutter.left + 4, y, &ln, c.gutter_fg, None, gutter);

        match state.resp_tab {
            ResponseTab::Pretty if resp.is_json => {
                draw_json_highlighted_line(surf, font, c, code_clip.left, y, text, code_clip);
            }
            ResponseTab::Headers => {
                if let Some(colon) = text.find(':') {
                    let k = &text[..colon + 1];
                    let v = &text[colon + 1..];
                    surf.draw_text_8x16(font, code_clip.left, y, k, c.tok_key, None, code_clip);
                    let vx = code_clip.left + (k.chars().count() as i32) * FONT_W;
                    surf.draw_text_8x16(font, vx, y, v, c.tok_str, None, code_clip);
                } else {
                    surf.draw_text_8x16(font, code_clip.left, y, text, c.muted, None, code_clip);
                }
            }
            ResponseTab::Wire => {
                let col = if text.starts_with(">>>") || text.starts_with("<<<") {
                    c.tok_num
                } else if text.starts_with('>') {
                    c.tok_key
                } else if text.starts_with('<') {
                    c.tok_str
                } else {
                    c.text
                };
                surf.draw_text_8x16(font, code_clip.left, y, text, col, None, code_clip);
            }
            _ => {
                surf.draw_text_8x16(font, code_clip.left, y, text, c.text, None, code_clip);
            }
        }
    }

    // Scrollbar + Up/Down controls on right edge
    let track = Rect::new(812, 332, 820, 504);
    surf.fill_rounded_rect(track, 3, c.gutter_bg);
    if total_lines > layout::RESP_VISIBLE_LINES {
        let track_h = track.height();
        let thumb_h = ((track_h as usize * layout::RESP_VISIBLE_LINES) / total_lines).max(20) as i32;
        let max_scroll = total_lines - layout::RESP_VISIBLE_LINES;
        let travel = (track_h - thumb_h).max(0);
        let thumb_y = track.top + ((travel as usize * start) / max_scroll.max(1)) as i32;
        surf.fill_rounded_rect(Rect::from_xywh(track.left + 1, thumb_y, 6, thumb_h), 3, c.accent);
    } else {
        surf.fill_rounded_rect(Rect::from_xywh(track.left + 1, track.top + 2, 6, track.height() - 4), 3, c.line);
    }

    let up_hov = hover == Some(HitTarget::RespScrollUp);
    let dn_hov = hover == Some(HitTarget::RespScrollDown);
    draw_pill_btn(
        surf,
        font,
        layout::RESP_SCROLL_UP_RECT,
        "^",
        if up_hov { c.hover_bg } else { c.raised },
        c.line,
        c.text,
        false,
    );
    draw_pill_btn(
        surf,
        font,
        layout::RESP_SCROLL_DN_RECT,
        "v",
        if dn_hov { c.hover_bg } else { c.raised },
        c.line,
        c.text,
        false,
    );
}

fn draw_json_highlighted_line(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    x0: i32,
    y: i32,
    line: &str,
    clip: Rect,
) {
    let mut x = x0;
    for (a, b, kind) in tokenize_json_line(line) {
        let seg = &line[a..b];
        let col = match kind {
            JsonTokenKind::Key => c.tok_key,
            JsonTokenKind::String => c.tok_str,
            JsonTokenKind::Number => c.tok_num,
            JsonTokenKind::BoolNull => c.tok_bool,
            JsonTokenKind::Punct => c.tok_punct,
            JsonTokenKind::Plain => c.text,
        };
        surf.draw_text_8x16(font, x, y, seg, col, None, clip);
        x += (seg.chars().count() as i32) * FONT_W;
        if x >= clip.right {
            break;
        }
    }
}

fn draw_status_bar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, c: &Colors, state: &AppState) {
    surf.fill_rect(layout::STATUSBAR_RECT, c.raised);
    surf.fill_rect(
        Rect::new(
            layout::STATUSBAR_RECT.left,
            layout::STATUSBAR_RECT.top,
            layout::STATUSBAR_RECT.right,
            layout::STATUSBAR_RECT.top + 1,
        ),
        c.line,
    );

    let ty = layout::STATUSBAR_RECT.top + (layout::STATUSBAR_RECT.height() - FONT_H) / 2;
    let hints = "Ctrl+Enter: Send  Ctrl+S: Save  Ctrl+N: New  F5: Format";
    let hw = fonts::text_width(Weight::Regular, 12, hints);
    let hx = (layout::STATUSBAR_RECT.right - hw - 10).max(496);
    let left_clip = Rect::new(10, layout::STATUSBAR_RECT.top + 2, hx - 12, layout::STATUSBAR_RECT.bottom - 2);
    fonts::draw_text(surf, font, Weight::Regular, 12, 10, ty, &state.status_msg, c.text, left_clip);

    let right_clip = Rect::new(hx - 2, layout::STATUSBAR_RECT.top + 2, layout::STATUSBAR_RECT.right - 6, layout::STATUSBAR_RECT.bottom - 2);
    fonts::draw_text(surf, font, Weight::Regular, 12, hx, ty, hints, c.muted, right_clip);
}
