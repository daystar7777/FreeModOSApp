//! FreeModOS `uitk` visual renderer for SciCalc (`no_std`, integer layout/painting).

use alloc::format;
use alloc::string::String;
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H, FONT_W};
use uitk::{
    coast::Icon,
    desktop_theme,
    fonts::{self, Weight},
    widgets,
};

use crate::engine::{
    BaseKind, BitQuickAction, CalcTab, HitTarget, KeyStyle, Layout, LivePreview, SciCalcState,
    BIT_OPS, HEX_KEYS, SCI_KEYS, VISIBLE_HIST_ROWS, VISIBLE_VAR_ROWS, WIN_H, WIN_W,
};
use crate::expr::{
    convert_unit, format_eval_value, format_f64, AngleMode, BitWidth, UnitCategory, BUILTIN_CONSTS,
};

#[derive(Clone, Copy)]
struct Colors {
    bar: Color,
    raised: Color,
    inset: Color,
    line: Color,
    text: Color,
    muted: Color,
    accent: Color,
    selection: Color,
    on_selection: Color,
    ok_fg: Color,
    ok_bg: Color,
    err_fg: Color,
    err_bg: Color,
    hover_bg: Color,
    pressed_bg: Color,
    card_hdr: Color,
    key_digit: Color,
    key_op: Color,
    key_fn: Color,
    key_act: Color,
    amber: Color,
    bit_on_bg: Color,
    bit_on_fg: Color,
    bit_off_bg: Color,
    bit_dim_bg: Color,
    bit_dim_fg: Color,
}

impl Colors {
    fn current() -> Self {
        let theme = desktop_theme();
        let p = theme.palette();
        let c = Color::from_xrgb_u32;
        let surf = c(p.surface);
        let dark = (surf.r as u16 + surf.g as u16 + surf.b as u16) < 384;
        if dark {
            Self {
                bar: c(p.bar),
                raised: c(p.raised),
                inset: c(p.inset),
                line: c(p.line),
                text: c(p.text),
                muted: c(p.muted),
                accent: c(p.accent),
                selection: c(p.selection),
                on_selection: c(p.on_selection),
                ok_fg: Color::rgb(52, 211, 153),
                ok_bg: Color::rgb(16, 56, 46),
                err_fg: Color::rgb(251, 113, 133),
                err_bg: Color::rgb(68, 22, 34),
                hover_bg: Color::rgb(46, 66, 92),
                pressed_bg: Color::rgb(28, 44, 68),
                card_hdr: Color::rgb(24, 34, 50),
                key_digit: Color::rgb(34, 46, 68),
                key_op: Color::rgb(28, 52, 86),
                key_fn: Color::rgb(26, 36, 56),
                key_act: Color::rgb(68, 36, 44),
                amber: Color::rgb(251, 191, 36),
                bit_on_bg: Color::rgb(24, 84, 128),
                bit_on_fg: Color::rgb(125, 226, 255),
                bit_off_bg: Color::rgb(18, 25, 38),
                bit_dim_bg: Color::rgb(14, 19, 28),
                bit_dim_fg: Color::rgb(96, 114, 140),
            }
        } else {
            Self {
                bar: c(p.bar),
                raised: c(p.raised),
                inset: c(p.inset),
                line: c(p.line),
                text: c(p.text),
                muted: c(p.muted),
                accent: c(p.accent),
                selection: c(p.selection),
                on_selection: c(p.on_selection),
                ok_fg: Color::rgb(14, 118, 72),
                ok_bg: Color::rgb(212, 242, 226),
                err_fg: Color::rgb(176, 30, 48),
                err_bg: Color::rgb(250, 222, 226),
                hover_bg: Color::rgb(220, 226, 236),
                pressed_bg: Color::rgb(202, 212, 226),
                card_hdr: Color::rgb(232, 236, 242),
                key_digit: Color::rgb(246, 248, 252),
                key_op: Color::rgb(216, 232, 250),
                key_fn: Color::rgb(232, 236, 244),
                key_act: Color::rgb(248, 224, 228),
                amber: Color::rgb(180, 100, 12),
                bit_on_bg: Color::rgb(206, 232, 252),
                bit_on_fg: Color::rgb(16, 86, 160),
                bit_off_bg: Color::rgb(238, 241, 246),
                bit_dim_bg: Color::rgb(228, 230, 235),
                bit_dim_fg: Color::rgb(148, 158, 172),
            }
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
    state: &SciCalcState,
    ptr: PointerUi,
) {
    let col = Colors::current();
    widgets::draw_window_frame_with_icon(
        surf,
        font,
        "SciCalc Scientific Calculator",
        active,
        true,
        Icon::Calculator,
    );

    draw_topbar(surf, font, state, ptr, &col);
    draw_expr_bar(surf, font, state, ptr, &col);

    match state.tab {
        CalcTab::Scientific => draw_scientific_view(surf, font, state, ptr, &col),
        CalcTab::Programmer => draw_programmer_view(surf, font, state, ptr, &col),
        CalcTab::Units => draw_units_view(surf, font, state, ptr, &col),
        CalcTab::Variables => draw_variables_view(surf, font, state, ptr, &col),
    }

    draw_statusbar(surf, font, state, &col);
}

fn draw_centered_text(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    weight: Weight,
    px: u16,
    text: &str,
    fg: Color,
) {
    let tw = fonts::text_width(weight, px, text);
    let x = rect.left + ((rect.width() - tw) / 2).max(2);
    let h = px as i32;
    let y = rect.top + ((rect.height() - h) / 2).max(1) - 1;
    fonts::draw_text(surf, font, weight, px, x, y, text, fg, rect);
}

fn draw_pill_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    bg: Color,
    border: Color,
    fg: Color,
    weight: Weight,
    px: u16,
    radius: i32,
) {
    surf.fill_rounded_rect(rect, radius, bg);
    surf.draw_rounded_outline(rect, radius, border);
    draw_centered_text(surf, font, rect, weight, px, label, fg);
}

fn draw_checkbox_pill(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    checked: bool,
    hovered: bool,
    col: &Colors,
) {
    let bg = if hovered {
        col.hover_bg
    } else if checked {
        col.ok_bg
    } else {
        col.raised
    };
    let border = if checked { col.ok_fg } else { col.line };
    surf.fill_rounded_rect(rect, 6, bg);
    surf.draw_rounded_outline(rect, 6, border);

    // Draw crisp checkbox square + label centered horizontally inside the pill
    let label_w = fonts::text_width(Weight::Bold, 14, label);
    let box_sz = 14;
    let gap = 6;
    let content_w = box_sz + gap + label_w;
    let bx = rect.left + ((rect.width() - content_w) / 2).max(6);
    let by = rect.top + (rect.height() - box_sz) / 2;
    let box_r = Rect::from_xywh(bx, by, box_sz, box_sz);
    surf.fill_rounded_rect(box_r, 3, if checked { col.ok_fg } else { col.inset });
    surf.draw_rounded_outline(box_r, 3, if checked { col.ok_fg } else { col.muted });
    if checked {
        // Simple crisp integer checkmark
        let ink = col.inset;
        for i in 0..3 {
            surf.put_rgb(bx + 3 + i, by + 7 + i, ink);
            surf.put_rgb(bx + 3 + i, by + 8 + i, ink);
        }
        for i in 0..6 {
            surf.put_rgb(bx + 6 + i, by + 9 - i, ink);
            surf.put_rgb(bx + 6 + i, by + 10 - i, ink);
        }
    }

    let text_x = bx + box_sz + gap;
    let text_clip = Rect::new(text_x, rect.top, rect.right - 4, rect.bottom);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    let fg = if checked { col.ok_fg } else { col.text };
    fonts::draw_text(surf, font, Weight::Bold, 14, text_x, ty, label, fg, text_clip);
}

fn draw_topbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &SciCalcState,
    ptr: PointerUi,
    col: &Colors,
) {
    let bar = Layout::topbar_rect();
    surf.fill_rect(bar, col.bar);
    surf.fill_rect(Rect::new(bar.left, bar.bottom - 1, bar.right, bar.bottom), col.line);

    // Mode tabs
    for tab in CalcTab::ALL {
        let r = Layout::tab_rect(tab);
        let selected = state.tab == tab;
        let hovered = ptr.hover == Some(HitTarget::Tab(tab));
        let (bg, border, fg, weight) = if selected {
            (col.selection, col.accent, col.on_selection, Weight::Bold)
        } else if hovered {
            (col.hover_bg, col.line, col.text, Weight::Regular)
        } else {
            (col.raised, col.line, col.muted, Weight::Regular)
        };
        draw_pill_btn(surf, font, r, tab.label(), bg, border, fg, weight, 14, 6);
    }

    // DEG/RAD checkbox
    let deg_r = Layout::deg_checkbox_rect();
    let deg_lbl = if state.angle_mode == AngleMode::Deg { "DEG" } else { "RAD" };
    draw_checkbox_pill(
        surf,
        font,
        deg_r,
        deg_lbl,
        state.angle_mode == AngleMode::Deg,
        ptr.hover == Some(HitTarget::DegCheckbox),
        col,
    );

    // Copy Result button
    let copy_r = Layout::copy_result_rect();
    let copy_bg = if ptr.pressed == Some(HitTarget::CopyResult) {
        col.pressed_bg
    } else if ptr.hover == Some(HitTarget::CopyResult) {
        col.hover_bg
    } else {
        col.raised
    };
    draw_pill_btn(
        surf,
        font,
        copy_r,
        "Copy Result",
        copy_bg,
        col.line,
        col.text,
        Weight::Regular,
        14,
        6,
    );

    // Clear History button
    let clr_r = Layout::clear_history_rect();
    let clr_bg = if ptr.pressed == Some(HitTarget::ClearHistory) {
        col.pressed_bg
    } else if ptr.hover == Some(HitTarget::ClearHistory) {
        col.err_bg
    } else {
        col.raised
    };
    let clr_fg = if state.history.is_empty() { col.muted } else { col.text };
    draw_pill_btn(
        surf,
        font,
        clr_r,
        "Clear Hist",
        clr_bg,
        col.line,
        clr_fg,
        Weight::Regular,
        14,
        6,
    );
}

fn draw_expr_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &SciCalcState,
    ptr: PointerUi,
    col: &Colors,
) {
    // 1. Expression Textbox
    let r = Layout::expr_input_rect();
    surf.fill_rounded_rect(r, 7, col.inset);
    surf.draw_rounded_outline(
        r,
        7,
        if state.input_focused { col.accent } else { col.line },
    );

    // Subtle "fx" prompt pill inside input left
    let badge = Rect::from_xywh(r.left + 6, r.top + 8, 24, 24);
    surf.fill_rounded_rect(badge, 4, col.raised);
    draw_centered_text(surf, font, badge, Weight::Bold, 12, "fx", col.amber);

    // Horizontal viewport scroll so cursor always remains visible
    let text_left = r.left + 36;
    let text_right = r.right - 10;
    let max_cols = ((text_right - text_left) / FONT_W).max(8) as usize;
    let cursor_col = state.expr[..state.cursor.min(state.expr.len())].chars().count();
    let scroll_col = if cursor_col >= max_cols {
        cursor_col + 1 - max_cols
    } else {
        0
    };
    let visible: String = state.expr.chars().skip(scroll_col).take(max_cols).collect();
    let ty = r.top + (r.height() - FONT_H) / 2;
    let clip = Rect::new(text_left, r.top + 2, text_right, r.bottom - 2);
    if state.expr.is_empty() {
        let placeholder = if state.tab == CalcTab::Programmer {
            "Enter hex/bin/bitwise expr, e.g. 0xFF ^ 0x0F or 1 << 8"
        } else {
            "Type expression, e.g. 45 * pi, sin(30), x = 42..."
        };
        fonts::draw_text(surf, font, Weight::Regular, 14, text_left, ty, placeholder, col.muted, clip);
    } else {
        surf.draw_text_8x16(font, text_left, ty, &visible, col.text, None, clip);
    }

    // Crisp caret when focused
    if state.input_focused {
        let vis_col = cursor_col.saturating_sub(scroll_col);
        let cx = text_left + (vis_col as i32) * FONT_W;
        if cx < text_right {
            surf.fill_rect(Rect::from_xywh(cx, r.top + 8, 2, r.height() - 16), col.accent);
        }
    }

    // 2. Live Evaluated Preview Badge
    let pr = Layout::preview_badge_rect();
    let (pbg, pborder, pfg) = match &state.preview {
        LivePreview::Ok { .. } => (col.ok_bg, col.ok_fg, col.ok_fg),
        LivePreview::Err(_) => (col.err_bg, col.err_fg, col.err_fg),
        LivePreview::Empty => (col.raised, col.line, col.muted),
    };
    let pbg_final = if ptr.hover == Some(HitTarget::PreviewBadge) {
        col.hover_bg
    } else {
        pbg
    };
    surf.fill_rounded_rect(pr, 7, pbg_final);
    surf.draw_rounded_outline(pr, 7, pborder);
    let preview_txt = state.preview_badge_text();
    let pclip = Rect::new(pr.left + 8, pr.top + 2, pr.right - 8, pr.bottom - 2);
    let pw = fonts::text_width(Weight::Bold, 14, &preview_txt);
    let px = if pw < pclip.width() {
        pclip.right - pw
    } else {
        pclip.left
    };
    let py = pr.top + (pr.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, Weight::Bold, 14, px, py, &preview_txt, pfg, pclip);

    // 3. Evaluate (=) Primary Button
    let er = Layout::eval_btn_rect();
    let ebg = if ptr.pressed == Some(HitTarget::EvalButton) {
        col.pressed_bg
    } else if ptr.hover == Some(HitTarget::EvalButton) {
        col.accent
    } else {
        col.selection
    };
    draw_pill_btn(surf, font, er, "=", ebg, col.accent, col.on_selection, Weight::Bold, 20, 7);
}

fn draw_panel_frame(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    title: &str,
    right_note: &str,
    col: &Colors,
) {
    surf.fill_rounded_rect(rect, 8, col.raised);
    surf.draw_rounded_outline(rect, 8, col.line);
    let hdr = Rect::new(rect.left + 1, rect.top + 1, rect.right - 1, rect.top + 28);
    surf.fill_rect(hdr, col.card_hdr);
    surf.fill_rect(Rect::new(rect.left + 1, rect.top + 28, rect.right - 1, rect.top + 29), col.line);
    let tclip = Rect::new(rect.left + 10, rect.top + 4, rect.right - 10, rect.top + 26);
    fonts::draw_text(surf, font, Weight::Bold, 12, rect.left + 10, rect.top + 7, title, col.muted, tclip);
    if !right_note.is_empty() {
        let rw = fonts::text_width(Weight::Regular, 12, right_note);
        let rx = (rect.right - 10 - rw).max(rect.left + 120);
        fonts::draw_text(surf, font, Weight::Regular, 12, rx, rect.top + 7, right_note, col.muted, tclip);
    }
}

// ---------------------------------------------------------------------------
// Tab 0: Scientific View
// ---------------------------------------------------------------------------

fn draw_scientific_view(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &SciCalcState,
    ptr: PointerUi,
    col: &Colors,
) {
    // Left Panel: Scrollable Calculation History Tape
    let hp = Layout::history_panel_rect();
    let count_str = format!("{} item(s)", state.history.len());
    draw_panel_frame(surf, font, hp, "HISTORY TAPE (click to reuse)", "", col);
    // Count badge to left of scroll arrows
    let cw = fonts::text_width(Weight::Regular, 12, &count_str);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        Layout::hist_scroll_up_rect().left - cw - 8,
        hp.top + 7,
        &count_str,
        col.muted,
        hp,
    );

    // Up/Down scroll buttons
    let can_up = state.hist_scroll > 0;
    let can_dn = state.hist_scroll + VISIBLE_HIST_ROWS < state.history.len();
    for (r, lbl, enabled, target) in [
        (Layout::hist_scroll_up_rect(), "^", can_up, HitTarget::HistScrollUp),
        (Layout::hist_scroll_down_rect(), "v", can_dn, HitTarget::HistScrollDown),
    ] {
        let bg = if enabled && ptr.hover == Some(target) {
            col.hover_bg
        } else {
            col.inset
        };
        let fg = if enabled { col.text } else { col.muted };
        draw_pill_btn(surf, font, r, lbl, bg, col.line, fg, Weight::Bold, 12, 4);
    }

    if state.history.is_empty() {
        let empty_r = Rect::new(hp.left + 16, hp.top + 120, hp.right - 16, hp.top + 180);
        draw_centered_text(
            surf,
            font,
            empty_r,
            Weight::Regular,
            14,
            "No history yet. Press Enter to evaluate.",
            col.muted,
        );
    } else {
        for vis in 0..VISIBLE_HIST_ROWS {
            let hi = state.hist_scroll + vis;
            let Some(item) = state.history.get(hi) else {
                break;
            };
            let rr = Layout::history_row_rect(vis);
            let hovered = ptr.hover == Some(HitTarget::HistoryRow(hi));
            let bg = if hovered {
                col.hover_bg
            } else if hi == 0 {
                col.card_hdr
            } else {
                col.inset
            };
            let border = if hovered { col.accent } else { col.line };
            surf.fill_rounded_rect(rr, 5, bg);
            surf.draw_rounded_outline(rr, 5, border);

            // Top line: expression + angle badge
            let tag = if item.assigned_var.is_some() {
                "VAR"
            } else {
                item.angle_mode.label()
            };
            let tag_r = Rect::from_xywh(rr.right - 42, rr.top + 4, 36, 16);
            surf.fill_rounded_rect(tag_r, 3, col.raised);
            draw_centered_text(
                surf,
                font,
                tag_r,
                Weight::Bold,
                12,
                tag,
                if item.assigned_var.is_some() { col.amber } else { col.muted },
            );

            let expr_clip = Rect::new(rr.left + 8, rr.top + 3, tag_r.left - 6, rr.top + 21);
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                14,
                rr.left + 8,
                rr.top + 4,
                &item.expr,
                col.muted,
                expr_clip,
            );

            // Bottom line: = result (right-aligned bold ok/accent)
            let res_str = format!("= {}", item.result);
            let res_clip = Rect::new(rr.left + 8, rr.top + 22, rr.right - 8, rr.bottom - 2);
            let rw = fonts::text_width(Weight::Bold, 14, &res_str);
            let rx = (res_clip.right - rw).max(res_clip.left);
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                14,
                rx,
                rr.top + 23,
                &res_str,
                if hi == 0 { col.ok_fg } else { col.text },
                res_clip,
            );
        }
    }

    // Right Panel: 6x6 Scientific Keypad
    let kp = Layout::keypad_panel_rect();
    let ans_note = format!("{} | ans = {}", state.angle_mode.label(), format_eval_value(&state.env.ans));
    draw_panel_frame(surf, font, kp, "SCIENTIFIC KEYPAD", &ans_note, col);

    for (idx, key) in SCI_KEYS.iter().enumerate() {
        let kr = Layout::sci_key_rect(idx);
        let hovered = ptr.hover == Some(HitTarget::SciKey(idx));
        let pressed = ptr.pressed == Some(HitTarget::SciKey(idx));
        let (base_bg, border, fg, weight, px) = match key.style {
            KeyStyle::Digit => (col.key_digit, col.line, col.text, Weight::Bold, 16),
            KeyStyle::Operator => (col.key_op, col.line, col.accent, Weight::Bold, 16),
            KeyStyle::Function => (col.key_fn, col.line, col.text, Weight::Regular, 14),
            KeyStyle::Action => (col.key_act, col.err_fg, col.err_fg, Weight::Bold, 14),
            KeyStyle::Primary => (col.selection, col.accent, col.on_selection, Weight::Bold, 20),
        };
        let bg = if pressed {
            col.pressed_bg
        } else if hovered {
            if key.style == KeyStyle::Primary { col.accent } else { col.hover_bg }
        } else {
            base_bg
        };
        let bdr = if hovered { col.accent } else { border };
        draw_pill_btn(surf, font, kr, key.label, bg, bdr, fg, weight, px, 6);
    }
}

// ---------------------------------------------------------------------------
// Tab 1: Programmer View (HEX / DEC / OCT / BIN + Interactive Bit Inspector)
// ---------------------------------------------------------------------------

fn draw_programmer_view(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &SciCalcState,
    ptr: PointerUi,
    col: &Colors,
) {
    let bases = state.prog_bases();
    let bp = Layout::prog_bases_panel_rect();
    surf.fill_rounded_rect(bp, 8, col.raised);
    surf.draw_rounded_outline(bp, 8, col.line);

    let rows = [
        (BaseKind::Hex, &bases.hex_display, col.amber),
        (BaseKind::Dec, &bases.dec_display, col.ok_fg),
        (BaseKind::Oct, &bases.oct_display, col.accent),
        (BaseKind::Bin, &bases.bin_display, col.text),
    ];

    for (kind, val_str, accent_fg) in rows {
        let rr = Layout::prog_base_row_rect(kind);
        let hovered = ptr.hover == Some(HitTarget::ProgBaseRow(kind));
        surf.fill_rounded_rect(rr, 5, if hovered { col.hover_bg } else { col.inset });
        surf.draw_rounded_outline(rr, 5, if hovered { col.accent } else { col.line });

        // Base tag pill
        let tag_r = Rect::from_xywh(rr.left + 4, rr.top + 3, 44, 20);
        surf.fill_rounded_rect(tag_r, 4, col.card_hdr);
        draw_centered_text(surf, font, tag_r, Weight::Bold, 12, kind.label(), accent_fg);

        // Value readout (monospace 8x16 for clean alignment of hex/binary digits)
        let vclip = Rect::new(tag_r.right + 10, rr.top + 2, rr.right - 64, rr.bottom - 2);
        let ty = rr.top + (rr.height() - FONT_H) / 2;
        surf.draw_text_8x16(font, vclip.left, ty, val_str, col.text, None, vclip);

        // Copy hint pill
        let copy_pill = Rect::from_xywh(rr.right - 56, rr.top + 3, 52, 20);
        surf.fill_rounded_rect(copy_pill, 4, col.raised);
        draw_centered_text(surf, font, copy_pill, Weight::Regular, 12, "Copy", col.muted);
    }

    // Middle control strip: Bit widths, Signed toggle, Bitwise operators
    for (idx, w) in BitWidth::ALL.iter().enumerate() {
        let r = Layout::bit_width_rect(idx);
        let sel = state.bit_width == *w;
        let hov = ptr.hover == Some(HitTarget::BitWidthBtn(*w));
        let (bg, border, fg) = if sel {
            (col.selection, col.accent, col.on_selection)
        } else if hov {
            (col.hover_bg, col.accent, col.text)
        } else {
            (col.raised, col.line, col.muted)
        };
        draw_pill_btn(surf, font, r, w.label(), bg, border, fg, Weight::Bold, 12, 6);
    }

    draw_checkbox_pill(
        surf,
        font,
        Layout::signed_checkbox_rect(),
        "Signed",
        state.prog_signed,
        ptr.hover == Some(HitTarget::SignedCheckbox),
        col,
    );

    for (idx, &(lbl, _, _)) in BIT_OPS.iter().enumerate() {
        let r = Layout::bit_op_rect(idx);
        let hov = ptr.hover == Some(HitTarget::BitOpBtn(idx));
        let bg = if hov { col.hover_bg } else { col.key_op };
        draw_pill_btn(
            surf,
            font,
            r,
            lbl,
            bg,
            if hov { col.accent } else { col.line },
            col.accent,
            Weight::Bold,
            14,
            6,
        );
    }

    // Bottom Left: Interactive 64-bit Bit Inspector Grid
    let gp = Layout::bit_grid_panel_rect();
    draw_panel_frame(surf, font, gp, "BIT INSPECTOR (click bits to toggle)", "", col);

    for (idx, qa) in BitQuickAction::ALL.iter().enumerate() {
        let r = Layout::bit_quick_rect(idx);
        let hov = ptr.hover == Some(HitTarget::BitQuick(*qa));
        draw_pill_btn(
            surf,
            font,
            r,
            qa.label(),
            if hov { col.hover_bg } else { col.inset },
            if hov { col.accent } else { col.line },
            col.text,
            Weight::Bold,
            12,
            4,
        );
    }

    let active_bits = state.bit_width.bits();
    let val_u64 = (state.prog_value as u64) & state.bit_width.mask();
    for bit in 0..64u8 {
        let cell = Layout::bit_cell_rect(bit);
        let enabled = (bit as u32) < active_bits;
        let is_one = enabled && ((val_u64 >> bit) & 1) != 0;
        let hov = enabled && ptr.hover == Some(HitTarget::BitCell(bit));

        // Bit index caption above every MSB/LSB of each nibble (63, 60, 59, 56, ..., 3, 0)
        if bit % 4 == 3 || bit % 4 == 0 {
            let idx_str = format!("{bit}");
            let ix = cell.left + (cell.width() - fonts::text_width(Weight::Regular, 12, &idx_str)) / 2;
            let iclip = Rect::from_xywh(cell.left - 2, cell.top - 14, cell.width() + 4, 14);
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                ix,
                cell.top - 14,
                &idx_str,
                if enabled { col.muted } else { col.bit_dim_fg },
                iclip,
            );
        }

        let (bg, border, fg) = if !enabled {
            (col.bit_dim_bg, col.line, col.bit_dim_fg)
        } else if is_one {
            (
                if hov { col.selection } else { col.bit_on_bg },
                col.accent,
                col.bit_on_fg,
            )
        } else {
            (
                if hov { col.hover_bg } else { col.bit_off_bg },
                if hov { col.accent } else { col.line },
                col.muted,
            )
        };
        draw_pill_btn(
            surf,
            font,
            cell,
            if is_one { "1" } else { "0" },
            bg,
            border,
            fg,
            if is_one { Weight::Bold } else { Weight::Regular },
            14,
            4,
        );
    }

    // Bottom Right: Hex & Digit Pad
    let hx = Layout::hex_pad_panel_rect();
    draw_panel_frame(surf, font, hx, "HEX PAD (^ = XOR)", "", col);
    for (idx, &(lbl, _)) in HEX_KEYS.iter().enumerate() {
        let kr = Layout::hex_key_rect(idx);
        let hov = ptr.hover == Some(HitTarget::HexKey(idx));
        let is_hex_alpha = idx < 6;
        let is_act = lbl == "Bksp" || lbl == "CLR";
        let (base_bg, fg) = if is_act {
            (col.key_act, col.err_fg)
        } else if is_hex_alpha {
            (col.key_op, col.amber)
        } else {
            (col.key_digit, col.text)
        };
        draw_pill_btn(
            surf,
            font,
            kr,
            lbl,
            if hov { col.hover_bg } else { base_bg },
            if hov { col.accent } else { col.line },
            fg,
            Weight::Bold,
            14,
            5,
        );
    }
}

// ---------------------------------------------------------------------------
// Tab 2: Unit Converter View
// ---------------------------------------------------------------------------

fn draw_units_view(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &SciCalcState,
    ptr: PointerUi,
    col: &Colors,
) {
    // 1. Category selector pills
    for cat in UnitCategory::ALL {
        let r = Layout::unit_cat_rect(cat);
        let sel = state.unit_cat == cat;
        let hov = ptr.hover == Some(HitTarget::UnitCategoryBtn(cat));
        let (bg, border, fg) = if sel {
            (col.selection, col.accent, col.on_selection)
        } else if hov {
            (col.hover_bg, col.accent, col.text)
        } else {
            (col.raised, col.line, col.muted)
        };
        draw_pill_btn(surf, font, r, cat.label(), bg, border, fg, Weight::Bold, 14, 6);
    }

    // 2. Live Conversion Summary Banner
    let sr = Layout::unit_summary_rect();
    surf.fill_rounded_rect(sr, 8, col.raised);
    surf.draw_rounded_outline(sr, 8, col.accent);
    let summary = state.unit_summary_text();
    let sclip = Rect::new(sr.left + 16, sr.top + 8, Layout::unit_swap_rect().left - 12, sr.bottom - 8);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        20,
        sclip.left,
        sr.top + 12,
        &summary,
        col.ok_fg,
        sclip,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        sclip.left,
        sr.top + 42,
        "Input value tracks the live expression bar above (expressions like 2^10 work!)",
        col.muted,
        sclip,
    );

    let swap_r = Layout::unit_swap_rect();
    draw_pill_btn(
        surf,
        font,
        swap_r,
        "Swap <->",
        if ptr.hover == Some(HitTarget::UnitSwap) { col.hover_bg } else { col.key_op },
        col.line,
        col.accent,
        Weight::Bold,
        14,
        6,
    );
    let copy_r = Layout::unit_copy_rect();
    draw_pill_btn(
        surf,
        font,
        copy_r,
        "Copy Converted",
        if ptr.hover == Some(HitTarget::UnitCopy) { col.accent } else { col.selection },
        col.accent,
        col.on_selection,
        Weight::Bold,
        14,
        6,
    );

    // 3. From & To Unit Lists
    let fp = Layout::unit_from_panel_rect();
    let tp = Layout::unit_to_panel_rect();
    draw_panel_frame(surf, font, fp, "FROM UNIT", state.unit_cat.label(), col);
    draw_panel_frame(surf, font, tp, "TO UNIT — ALL LIVE EQUIVALENTS", "", col);

    let units = state.unit_cat.units();
    let inp_val = state.unit_input_value();
    for (i, u) in units.iter().enumerate() {
        // From row
        let fr = Layout::unit_from_row_rect(i);
        let fsel = state.unit_from == i;
        let fhov = ptr.hover == Some(HitTarget::UnitFromRow(i));
        let fbg = if fsel {
            col.selection
        } else if fhov {
            col.hover_bg
        } else {
            col.inset
        };
        surf.fill_rounded_rect(fr, 5, fbg);
        surf.draw_rounded_outline(fr, 5, if fsel { col.accent } else { col.line });
        let ffg = if fsel { col.on_selection } else { col.text };
        let sym_clip = Rect::new(fr.left + 8, fr.top + 2, fr.left + 58, fr.bottom - 2);
        fonts::draw_text(surf, font, Weight::Bold, 14, fr.left + 10, fr.top + 5, u.symbol, if fsel { col.on_selection } else { col.amber }, sym_clip);
        let name_clip = Rect::new(fr.left + 60, fr.top + 2, fr.right - 8, fr.bottom - 2);
        fonts::draw_text(surf, font, Weight::Regular, 14, fr.left + 60, fr.top + 5, u.name, ffg, name_clip);

        // To row with live equivalent value
        let tr = Layout::unit_to_row_rect(i);
        let tsel = state.unit_to == i;
        let thov = ptr.hover == Some(HitTarget::UnitToRow(i));
        let tbg = if tsel {
            col.ok_bg
        } else if thov {
            col.hover_bg
        } else {
            col.inset
        };
        surf.fill_rounded_rect(tr, 5, tbg);
        surf.draw_rounded_outline(tr, 5, if tsel { col.ok_fg } else { col.line });

        let label_left = format!("{}  {}", u.symbol, u.name);
        let lclip = Rect::new(tr.left + 8, tr.top + 2, tr.left + 210, tr.bottom - 2);
        fonts::draw_text(
            surf,
            font,
            if tsel { Weight::Bold } else { Weight::Regular },
            14,
            tr.left + 10,
            tr.top + 5,
            &label_left,
            if tsel { col.ok_fg } else { col.text },
            lclip,
        );

        let val_str = convert_unit(state.unit_cat, state.unit_from, i, inp_val)
            .map(format_f64)
            .unwrap_or_else(|| String::from("--"));
        let rclip = Rect::new(tr.left + 214, tr.top + 2, tr.right - 8, tr.bottom - 2);
        let vw = fonts::text_width(Weight::Bold, 14, &val_str);
        let vx = (rclip.right - vw).max(rclip.left);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            14,
            vx,
            tr.top + 5,
            &val_str,
            if tsel { col.ok_fg } else { col.accent },
            rclip,
        );
    }
}

// ---------------------------------------------------------------------------
// Tab 3: Variables & Constants Reference View
// ---------------------------------------------------------------------------

fn draw_variables_view(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &SciCalcState,
    ptr: PointerUi,
    col: &Colors,
) {
    // Left Panel: User Variables + ans
    let vp = Layout::var_panel_rect();
    draw_panel_frame(surf, font, vp, "VARIABLES (click to insert)", "", col);

    let reset_r = Layout::var_reset_rect();
    let has_user = !state.env.vars.is_empty();
    draw_pill_btn(
        surf,
        font,
        reset_r,
        "Reset Vars",
        if has_user && ptr.hover == Some(HitTarget::VarResetBtn) {
            col.err_bg
        } else {
            col.inset
        },
        col.line,
        if has_user { col.err_fg } else { col.muted },
        Weight::Regular,
        12,
        4,
    );

    let total = state.var_entry_count();
    for vis in 0..VISIBLE_VAR_ROWS {
        let vi = state.var_scroll + vis;
        if vi >= total {
            break;
        }
        let Some((name, val, removable)) = state.var_entry(vi) else {
            break;
        };
        let rr = Layout::var_row_rect(vis);
        let hov = ptr.hover == Some(HitTarget::VarRow(vi));
        let bg = if hov {
            col.hover_bg
        } else if vi == 0 {
            col.ok_bg
        } else {
            col.inset
        };
        let border = if hov {
            col.accent
        } else if vi == 0 {
            col.ok_fg
        } else {
            col.line
        };
        surf.fill_rounded_rect(rr, 5, bg);
        surf.draw_rounded_outline(rr, 5, border);

        let name_clip = Rect::new(rr.left + 10, rr.top + 2, rr.left + 140, rr.bottom - 2);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            14,
            rr.left + 10,
            rr.top + 7,
            name,
            if vi == 0 { col.ok_fg } else { col.amber },
            name_clip,
        );

        let val_str = format!("= {}", format_eval_value(val));
        let right_lim = if removable {
            Layout::var_delete_rect(vis).left - 8
        } else {
            rr.right - 10
        };
        let vclip = Rect::new(rr.left + 144, rr.top + 2, right_lim, rr.bottom - 2);
        let vw = fonts::text_width(Weight::Regular, 14, &val_str);
        let vx = (vclip.right - vw).max(vclip.left);
        fonts::draw_text(surf, font, Weight::Regular, 14, vx, rr.top + 7, &val_str, col.text, vclip);

        if removable {
            let dr = Layout::var_delete_rect(vis);
            let dhov = ptr.hover == Some(HitTarget::VarDelete(vi));
            draw_pill_btn(
                surf,
                font,
                dr,
                "x",
                if dhov { col.err_bg } else { col.raised },
                if dhov { col.err_fg } else { col.line },
                col.err_fg,
                Weight::Bold,
                12,
                4,
            );
        }
    }

    let hint_clip = Rect::new(vp.left + 10, vp.bottom - 24, vp.right - 10, vp.bottom - 4);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        vp.left + 12,
        vp.bottom - 22,
        "Assign variables via expression bar:  x = 42  or  area = pi * r^2",
        col.muted,
        hint_clip,
    );

    // Top Right Panel: Built-in Constants
    let cp = Layout::const_panel_rect();
    draw_panel_frame(surf, font, cp, "BUILT-IN CONSTANTS (click to insert)", "", col);
    for (i, c) in BUILTIN_CONSTS.iter().enumerate() {
        let cr = Layout::const_row_rect(i);
        let hov = ptr.hover == Some(HitTarget::ConstRow(i));
        surf.fill_rounded_rect(cr, 5, if hov { col.hover_bg } else { col.inset });
        surf.draw_rounded_outline(cr, 5, if hov { col.accent } else { col.line });

        let nclip = Rect::new(cr.left + 8, cr.top + 2, cr.left + 50, cr.bottom - 2);
        fonts::draw_text(surf, font, Weight::Bold, 14, cr.left + 10, cr.top + 5, c.name, col.accent, nclip);

        let dclip = Rect::new(cr.left + 54, cr.top + 2, cr.left + 230, cr.bottom - 2);
        fonts::draw_text(surf, font, Weight::Regular, 12, cr.left + 54, cr.top + 6, c.desc, col.muted, dclip);

        let vstr = format_f64(c.value);
        let vclip = Rect::new(cr.left + 232, cr.top + 2, cr.right - 8, cr.bottom - 2);
        let vw = fonts::text_width(Weight::Regular, 12, &vstr);
        let vx = (vclip.right - vw).max(vclip.left);
        fonts::draw_text(surf, font, Weight::Regular, 12, vx, cr.top + 6, &vstr, col.text, vclip);
    }

    // Bottom Right Panel: Built-in Function Reference
    let fp = Layout::func_ref_panel_rect();
    draw_panel_frame(surf, font, fp, "BUILT-IN FUNCTIONS & SYNTAX", "", col);
    let lines = [
        ("Trig:", "sin, cos, tan, asin, acos, atan, atan2"),
        ("Hyperbolic:", "sinh, cosh, tanh  |  deg(r), rad(d)"),
        ("Roots/Logs:", "sqrt, cbrt, abs, ln, log10, log2, exp, pow"),
        ("Rounding:", "floor, ceil, round"),
        ("Discrete:", "fact(n) / n!, ncr(n,k), npr(n,k), gcd, min, max"),
        ("Literals:", "0xFF (hex), 0b1010 (bin), 0o77 (oct), 1.5e-3"),
        ("Bitwise:", "&  |  ^ (XOR in Prog)  ~  <<  >>  xor(a,b)"),
    ];
    for (i, &(head, body)) in lines.iter().enumerate() {
        let y = fp.top + 35 + (i as i32) * 19;
        let hclip = Rect::new(fp.left + 10, y, fp.left + 94, y + 18);
        let bclip = Rect::new(fp.left + 96, y, fp.right - 8, y + 18);
        fonts::draw_text(surf, font, Weight::Bold, 12, fp.left + 10, y, head, col.amber, hclip);
        fonts::draw_text(surf, font, Weight::Regular, 12, fp.left + 96, y, body, col.text, bclip);
    }
}

// ---------------------------------------------------------------------------
// Bottom Status Bar
// ---------------------------------------------------------------------------

fn draw_statusbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &SciCalcState,
    col: &Colors,
) {
    let sb = Layout::statusbar_rect();
    surf.fill_rect(sb, col.bar);
    surf.fill_rect(Rect::new(sb.left, sb.top, sb.right, sb.top + 1), col.line);

    let right_txt = format!(
        "{} | {} | Enter=Eval  Alt+1..4=Tabs  Ctrl+C=Copy",
        state.angle_mode.label(),
        state.tab.label()
    );
    let rw = fonts::text_width(Weight::Regular, 12, &right_txt);
    let rx = (sb.right - rw - 10).max(sb.left + 320);

    let left_clip = Rect::new(sb.left + 10, sb.top + 2, rx - 10, sb.bottom - 1);
    let fg = if state.status_is_err { col.err_fg } else { col.text };
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        sb.left + 10,
        sb.top + 6,
        &state.status,
        fg,
        left_clip,
    );

    let right_clip = Rect::new(rx, sb.top + 2, sb.right - 6, sb.bottom - 1);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        rx,
        sb.top + 6,
        &right_txt,
        col.muted,
        right_clip,
    );
    let _ = (WIN_W, WIN_H);
}
