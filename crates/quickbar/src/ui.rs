//! Zero-float Raycast-style FreeModOS `uitk` renderer for QuickBar (`target_os = "none"`).

use alloc::format;
use alloc::string::String;
use gui_core::{Color, Font8x16, Rect, SurfaceMut};
use uitk::{
    coast::Icon,
    fonts::{self, Weight},
    widgets,
};

use crate::calc::InstantResult;
use crate::engine::{
    single_line_preview, DockItemKind, FocusField, HitTarget, InspectorBtn, Layout, QuickBarState,
    ResultRef, SearchHit, UtilityBtn, DOCK_COUNT, DOCK_ITEMS, QUICK_CHIPS,
};
use crate::model::{Scope, ThemeMode};

#[derive(Clone, Copy)]
struct Palette {
    bg: Color,
    surface: Color,
    surface_alt: Color,
    card_bg: Color,
    instant_bg: Color,
    input_bg: Color,
    border: Color,
    border_hi: Color,
    accent: Color,
    accent_soft: Color,
    accent_fg: Color,
    row_hover: Color,
    row_sel: Color,
    row_sel_border: Color,
    text: Color,
    muted: Color,
    match_hl: Color,
    badge_app: Color,
    badge_file: Color,
    badge_snip: Color,
    badge_flow: Color,
    badge_tool: Color,
    badge_calc: Color,
    pin_gold: Color,
    ok_fg: Color,
    err_fg: Color,
    btn_bg: Color,
    btn_hover: Color,
}

impl Palette {
    fn for_theme(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::DarkObsidian => Self {
                bg: Color::rgb(11, 16, 27),
                surface: Color::rgb(18, 25, 42),
                surface_alt: Color::rgb(23, 33, 54),
                card_bg: Color::rgb(16, 23, 38),
                instant_bg: Color::rgb(17, 30, 52),
                input_bg: Color::rgb(13, 19, 32),
                border: Color::rgb(41, 55, 84),
                border_hi: Color::rgb(56, 189, 248),
                accent: Color::rgb(56, 189, 248),
                accent_soft: Color::rgb(24, 52, 86),
                accent_fg: Color::rgb(11, 17, 30),
                row_hover: Color::rgb(26, 38, 62),
                row_sel: Color::rgb(25, 46, 80),
                row_sel_border: Color::rgb(56, 189, 248),
                text: Color::rgb(238, 244, 255),
                muted: Color::rgb(140, 159, 190),
                match_hl: Color::rgb(125, 211, 252),
                badge_app: Color::rgb(245, 158, 11),
                badge_file: Color::rgb(56, 189, 248),
                badge_snip: Color::rgb(167, 139, 250),
                badge_flow: Color::rgb(52, 211, 153),
                badge_tool: Color::rgb(244, 114, 182),
                badge_calc: Color::rgb(52, 211, 153),
                pin_gold: Color::rgb(251, 191, 36),
                ok_fg: Color::rgb(74, 222, 128),
                err_fg: Color::rgb(251, 113, 133),
                btn_bg: Color::rgb(28, 39, 62),
                btn_hover: Color::rgb(39, 55, 88),
            },
            ThemeMode::LightFrost => Self {
                bg: Color::rgb(241, 245, 251),
                surface: Color::rgb(255, 255, 255),
                surface_alt: Color::rgb(234, 240, 248),
                card_bg: Color::rgb(255, 255, 255),
                instant_bg: Color::rgb(235, 246, 255),
                input_bg: Color::rgb(255, 255, 255),
                border: Color::rgb(203, 213, 225),
                border_hi: Color::rgb(2, 132, 199),
                accent: Color::rgb(2, 132, 199),
                accent_soft: Color::rgb(224, 242, 254),
                accent_fg: Color::rgb(255, 255, 255),
                row_hover: Color::rgb(238, 245, 255),
                row_sel: Color::rgb(224, 242, 254),
                row_sel_border: Color::rgb(2, 132, 199),
                text: Color::rgb(15, 23, 42),
                muted: Color::rgb(100, 116, 139),
                match_hl: Color::rgb(3, 105, 161),
                badge_app: Color::rgb(217, 119, 6),
                badge_file: Color::rgb(2, 132, 199),
                badge_snip: Color::rgb(124, 58, 237),
                badge_flow: Color::rgb(5, 150, 105),
                badge_tool: Color::rgb(219, 39, 119),
                badge_calc: Color::rgb(5, 150, 105),
                pin_gold: Color::rgb(217, 119, 6),
                ok_fg: Color::rgb(21, 128, 61),
                err_fg: Color::rgb(185, 28, 28),
                btn_bg: Color::rgb(241, 245, 249),
                btn_hover: Color::rgb(226, 232, 240),
            },
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct PointerUi {
    pub hover: Option<HitTarget>,
    pub pressed: Option<HitTarget>,
}

fn draw_pill_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    bg: Color,
    border: Color,
    fg: Color,
    bold: bool,
    px: u16,
) {
    surf.fill_rounded_rect(rect, 6, bg);
    surf.draw_rounded_outline(rect, 6, border);
    let w_style = if bold { Weight::Bold } else { Weight::Regular };
    let tw = fonts::text_width(w_style, px, label);
    let tx = rect.left + ((rect.width() - tw) / 2).max(4);
    let ty = rect.top + ((rect.height() - px as i32) / 2).max(2);
    let clip = Rect::new(rect.left + 3, rect.top + 1, rect.right - 3, rect.bottom - 1);
    fonts::draw_text(surf, font, w_style, px, tx, ty, label, fg, clip);
}

fn truncate_px(weight: Weight, px: u16, s: &str, max_w: i32) -> String {
    if max_w <= 0 || s.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, s) <= max_w {
        return String::from(s);
    }
    let ell = "…";
    let ell_w = fonts::text_width(weight, px, ell);
    if ell_w >= max_w {
        return String::new();
    }
    let mut end = 0usize;
    for (idx, ch) in s.char_indices() {
        let next = idx + ch.len_utf8();
        if fonts::text_width(weight, px, &s[..next]) + ell_w > max_w {
            break;
        }
        end = next;
    }
    let mut out = String::from(s[..end].trim_end());
    out.push_str(ell);
    out
}

fn draw_input_field(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    text: &str,
    placeholder: &str,
    focused: bool,
    pal: &Palette,
    px: u16,
) {
    draw_input_field_inner(surf, font, rect, text, placeholder, focused, pal, px, false);
}

fn draw_search_input_field(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    text: &str,
    placeholder: &str,
    focused: bool,
    pal: &Palette,
    px: u16,
) {
    draw_input_field_inner(surf, font, rect, text, placeholder, focused, pal, px, true);
}

#[allow(clippy::too_many_arguments)]
fn draw_input_field_inner(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    text: &str,
    placeholder: &str,
    focused: bool,
    pal: &Palette,
    px: u16,
    with_prompt: bool,
) {
    surf.fill_rounded_rect(rect, 6, pal.input_bg);
    let bcol = if focused { pal.border_hi } else { pal.border };
    surf.draw_rounded_outline(rect, 6, bcol);
    let ty = rect.top + ((rect.height() - 16) / 2).max(1);
    let text_left = if with_prompt {
        let prompt_clip = Rect::new(rect.left + 6, rect.top + 2, rect.left + 24, rect.bottom - 2);
        let pcol = if focused { pal.accent } else { pal.muted };
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            px,
            rect.left + 10,
            ty,
            ">",
            pcol,
            prompt_clip,
        );
        rect.left + 24
    } else {
        rect.left + 8
    };
    let clip = Rect::new(text_left, rect.top + 2, rect.right - 8, rect.bottom - 2);
    let caret_h = (rect.height() - 10).clamp(12, 18);
    let caret_y = rect.top + (rect.height() - caret_h) / 2;
    if text.is_empty() {
        if focused {
            surf.fill_rect(Rect::from_xywh(text_left, caret_y, 2, caret_h), pal.accent);
        }
        let ph_x = if focused { text_left + 4 } else { text_left };
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            px,
            ph_x,
            ty,
            placeholder,
            pal.muted,
            clip,
        );
    } else {
        // Keep trailing end visible when text exceeds width
        let tw = fonts::text_width(Weight::Regular, px, text);
        let avail = (clip.width() - 4).max(16);
        let tx = if tw > avail {
            clip.right - 4 - tw
        } else {
            clip.left
        };
        fonts::draw_text(surf, font, Weight::Regular, px, tx, ty, text, pal.text, clip);
        if focused {
            let cx = (tx + tw + 1).min(clip.right - 2);
            surf.fill_rect(Rect::from_xywh(cx, caret_y, 2, caret_h), pal.accent);
        }
    }
}

fn draw_highlighted_title(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    x: i32,
    y: i32,
    title: &str,
    matched: &[usize],
    pal: &Palette,
    clip: Rect,
) {
    if matched.is_empty() {
        fonts::draw_text(surf, font, Weight::Bold, 13, x, y, title, pal.text, clip);
        return;
    }
    let mut cx = x;
    let mut buf = [0u8; 4];
    for (idx, ch) in title.chars().enumerate() {
        if cx >= clip.right {
            break;
        }
        let s = ch.encode_utf8(&mut buf);
        let is_hit = matched.contains(&idx);
        let col = if is_hit { pal.match_hl } else { pal.text };
        let w = if is_hit { Weight::Bold } else { Weight::Regular };
        fonts::draw_text(surf, font, w, 13, cx, y, s, col, clip);
        cx += fonts::text_width(w, 13, s);
    }
}

fn badge_color(badge: &str, pal: &Palette) -> Color {
    match badge {
        "APP" => pal.badge_app,
        "FILE" | "DIR" => pal.badge_file,
        "FLOW" => pal.badge_flow,
        "SNIP" => pal.badge_snip,
        "TOOL" => pal.badge_tool,
        _ => pal.badge_calc,
    }
}

fn draw_instant_card(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    inst: &InstantResult,
    pal: &Palette,
    ptr: PointerUi,
) {
    let card = Layout::instant_card_rect();
    surf.fill_rounded_rect(card, 8, pal.instant_bg);
    surf.draw_rounded_outline(card, 8, pal.border_hi);

    // Badge pill
    let badge_rect = Rect::from_xywh(card.left + 10, card.top + 8, 52, 18);
    surf.fill_rounded_rect(badge_rect, 4, pal.accent);
    let ibw = fonts::text_width(Weight::Bold, 11, inst.kind_badge());
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        11,
        badge_rect.left + ((badge_rect.width() - ibw) / 2).max(2),
        badge_rect.top + (badge_rect.height() - 16) / 2,
        inst.kind_badge(),
        pal.accent_fg,
        badge_rect,
    );

    let copy_r = Layout::instant_copy_primary_rect();
    let alt_r = Layout::instant_copy_alt_rect();
    let copy_bg = if ptr.hover == Some(HitTarget::InstantCopyPrimary) {
        pal.accent
    } else {
        pal.accent_soft
    };
    let copy_fg = if ptr.hover == Some(HitTarget::InstantCopyPrimary) {
        pal.accent_fg
    } else {
        pal.text
    };
    draw_pill_btn(surf, font, copy_r, "Copy", copy_bg, pal.border_hi, copy_fg, true, 11);

    let alt_lbl = match inst {
        InstantResult::Calc { .. } => "Hex",
        InstantResult::Unit { .. } => "Num",
        InstantResult::Color { .. } => "HSL",
        InstantResult::Base { .. } => "Bin",
    };
    let alt_bg = if ptr.hover == Some(HitTarget::InstantCopyAlt) {
        pal.btn_hover
    } else {
        pal.btn_bg
    };
    draw_pill_btn(surf, font, alt_r, alt_lbl, alt_bg, pal.border, pal.text, false, 11);

    let main_clip = Rect::new(card.left + 10, card.top + 6, card.right - 148, card.bottom - 6);

    match inst {
        InstantResult::Calc {
            expr,
            display_dec,
            hex_str,
            bin_str,
            oct_str,
            is_exact_int,
            ..
        } => {
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                card.left + 70,
                card.top + 10,
                &format!("{expr} ="),
                pal.muted,
                main_clip,
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                18,
                card.left + 12,
                card.top + 30,
                display_dec,
                pal.text,
                main_clip,
            );
            let radix_line = if *is_exact_int {
                format!("HEX {hex_str}  ·  OCT {oct_str}  ·  BIN {bin_str}")
            } else {
                format!("INT HEX {hex_str}  ·  BIN {bin_str}  (fixed-point 6dp)")
            };
            let full_bot = Rect::new(card.left + 12, card.top + 54, copy_r.left - 8, card.bottom - 4);
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                11,
                card.left + 12,
                card.top + 56,
                &radix_line,
                pal.match_hl,
                full_bot,
            );
        }
        InstantResult::Unit {
            category,
            input_summary,
            display_value,
            unit_label,
            formula_hint,
            ..
        } => {
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                card.left + 70,
                card.top + 10,
                &format!("{category} · {input_summary}"),
                pal.muted,
                main_clip,
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                18,
                card.left + 12,
                card.top + 30,
                &format!("{display_value} {unit_label}"),
                pal.text,
                main_clip,
            );
            let full_bot = Rect::new(card.left + 12, card.top + 54, copy_r.left - 8, card.bottom - 4);
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                11,
                card.left + 12,
                card.top + 56,
                formula_hint,
                pal.match_hl,
                full_bot,
            );
        }
        InstantResult::Color {
            hex_upper,
            rgb_str,
            hsl_str,
            cmyk_str,
            r,
            g,
            b,
            light_text_recommended,
        } => {
            // Vivid rendered color swatch box!
            let sw = Rect::from_xywh(card.left + 12, card.top + 30, 56, 38);
            surf.fill_rounded_rect(sw, 6, Color::rgb(*r, *g, *b));
            surf.draw_rounded_outline(sw, 6, pal.text);
            let contrast_fg = if *light_text_recommended {
                Color::rgb(255, 255, 255)
            } else {
                Color::rgb(15, 23, 42)
            };
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                11,
                sw.left + 12,
                sw.top + 13,
                "Aa",
                contrast_fg,
                sw,
            );

            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                card.left + 70,
                card.top + 10,
                &format!(
                    "Color Swatch · {} text best",
                    if *light_text_recommended { "Light" } else { "Dark" }
                ),
                pal.muted,
                main_clip,
            );
            let tx = card.left + 78;
            let cclip = Rect::new(tx, card.top + 28, copy_r.left - 8, card.bottom - 4);
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                15,
                tx,
                card.top + 31,
                &format!("{hex_upper}  ·  {rgb_str}"),
                pal.text,
                cclip,
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                11,
                tx,
                card.top + 54,
                &format!("{hsl_str}  ·  {cmyk_str}"),
                pal.match_hl,
                cclip,
            );
        }
        InstantResult::Base {
            input_expr,
            dec_str,
            hex_str,
            bin_str,
            oct_str,
            ascii_hint,
            ..
        } => {
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                card.left + 70,
                card.top + 10,
                &format!("Radix {input_expr} · {ascii_hint}"),
                pal.muted,
                main_clip,
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                16,
                card.left + 12,
                card.top + 31,
                &format!("DEC {dec_str}   HEX {hex_str}"),
                pal.text,
                main_clip,
            );
            let full_bot = Rect::new(card.left + 12, card.top + 54, copy_r.left - 8, card.bottom - 4);
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                11,
                card.left + 12,
                card.top + 56,
                &format!("BIN {bin_str}  ·  OCT {oct_str}"),
                pal.match_hl,
                full_bot,
            );
        }
    }
}

fn draw_result_row(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    hit: &SearchHit,
    selected: bool,
    hovered: bool,
    pal: &Palette,
) {
    let bg = if selected {
        pal.row_sel
    } else if hovered {
        pal.row_hover
    } else {
        pal.card_bg
    };
    let border = if selected { pal.row_sel_border } else { pal.border };
    surf.fill_rounded_rect(rect, 6, bg);
    surf.draw_rounded_outline(rect, 6, border);

    // Kind badge pill
    let bcol = badge_color(hit.badge, pal);
    let br = Rect::from_xywh(rect.left + 8, rect.top + 10, 42, 18);
    surf.fill_rounded_rect(br, 4, bcol);
    let bw = fonts::text_width(Weight::Bold, 10, hit.badge);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        10,
        br.left + ((br.width() - bw) / 2).max(2),
        br.top + (br.height() - 16) / 2,
        hit.badge,
        Color::rgb(12, 18, 30),
        br,
    );

    // Right tag
    let tag_w = fonts::text_width(Weight::Regular, 11, &hit.right_tag).min(130);
    let tag_x = rect.right - tag_w - 10;
    let tag_clip = Rect::new(tag_x - 2, rect.top + 2, rect.right - 6, rect.top + 20);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        11,
        tag_x,
        rect.top + 4,
        &hit.right_tag,
        pal.muted,
        tag_clip,
    );

    // Optional pin star
    let mut tx = rect.left + 58;
    if hit.pinned {
        let pr = Rect::from_xywh(tx, rect.top + 3, 14, 16);
        fonts::draw_text(surf, font, Weight::Bold, 12, tx, rect.top + 3, "*", pal.pin_gold, pr);
        tx += 12;
    }

    // Highlighted title
    let title_clip = Rect::new(tx, rect.top + 1, (tag_x - 8).max(tx + 20), rect.top + 19);
    draw_highlighted_title(surf, font, tx, rect.top + 3, &hit.title, &hit.matched_chars, pal, title_clip);

    // Subtitle line (raised with full descender clearance above row bottom)
    let sub_clip = Rect::new(rect.left + 58, rect.top + 18, rect.right - 10, rect.bottom - 1);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        11,
        rect.left + 58,
        rect.top + 19,
        &hit.subtitle,
        pal.muted,
        sub_clip,
    );
}

fn draw_inspector(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &QuickBarState,
    pal: &Palette,
    ptr: PointerUi,
) {
    let card = Layout::inspector_card_rect();
    surf.fill_rounded_rect(card, 8, pal.surface);
    surf.draw_rounded_outline(card, 8, pal.border);

    let clip = Rect::new(card.left + 10, card.top + 6, card.right - 10, card.top + 96);
    if let Some(hit) = state.selected_hit() {
        let title_line = format!("[{}] {}", hit.badge, hit.title);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            13,
            card.left + 10,
            card.top + 8,
            &title_line,
            pal.text,
            clip,
        );

        let (line2, line3, line4) = match hit.item {
            ResultRef::App(idx) => {
                if let Some(a) = state.apps.get(idx) {
                    (
                        format!("Exec: {}", a.exec_path),
                        format!("CWD: {}  ·  Source: {}", a.cwd, a.source.badge()),
                        a.summary.clone(),
                    )
                } else {
                    (String::new(), String::new(), String::new())
                }
            }
            ResultRef::File(idx) => {
                if let Some(f) = state.files.get(idx) {
                    (
                        format!("Path: {}", f.path),
                        format!(
                            "Type: {}  ·  Size: {}",
                            if f.is_dir { "Directory" } else { &f.ext },
                            hit.right_tag
                        ),
                        String::from("Press Enter to open in Notepad/Files or Copy Path"),
                    )
                } else {
                    (String::new(), String::new(), String::new())
                }
            }
            ResultRef::Snippet(id) => {
                if let Some(s) = state.snippet_by_id(id) {
                    (
                        format!(
                            "Alias: :{}  ·  Cat: {}  ·  {}",
                            s.alias,
                            s.category,
                            if s.pinned { "Pinned" } else { "Normal" }
                        ),
                        single_line_preview(&s.content, 44),
                        if s.is_workflow {
                            String::from("Workflow command — Copy or paste into Terminal")
                        } else {
                            String::from("Reusable snippet — Enter copies to clipboard")
                        },
                    )
                } else {
                    (String::new(), String::new(), String::new())
                }
            }
            ResultRef::Tool(idx) => {
                if let Some(t) = state.tools.get(idx) {
                    (
                        format!("Trigger: :{}", t.alias),
                        String::from(t.subtitle),
                        String::from("Press Enter to run this built-in tool"),
                    )
                } else {
                    (String::new(), String::new(), String::new())
                }
            }
        };

        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            11,
            card.left + 10,
            card.top + 30,
            &line2,
            pal.match_hl,
            clip,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            11,
            card.left + 10,
            card.top + 50,
            &line3,
            pal.text,
            clip,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            11,
            card.left + 10,
            card.top + 70,
            &line4,
            pal.muted,
            clip,
        );
    } else {
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            13,
            card.left + 10,
            card.top + 10,
            "No list matches",
            pal.text,
            clip,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            11,
            card.left + 10,
            card.top + 34,
            "Try math, units, #color, or add a custom snippet below.",
            pal.muted,
            clip,
        );
    }

    let labels = ["Launch/Run", "Copy", "Copy Alt", "Pin/Unpin", "Edit Snip", "Delete"];
    for (i, &btn) in InspectorBtn::ALL.iter().enumerate() {
        let r = Layout::inspector_btn_rect(i);
        let hovered = ptr.hover == Some(HitTarget::Inspector(btn));
        let is_primary = btn == InspectorBtn::Exec;
        let bg = if is_primary {
            if hovered { pal.border_hi } else { pal.accent }
        } else if hovered {
            pal.btn_hover
        } else {
            pal.btn_bg
        };
        let fg = if is_primary { pal.accent_fg } else { pal.text };
        let bdr = if is_primary { pal.border_hi } else { pal.border };
        draw_pill_btn(surf, font, r, labels[i], bg, bdr, fg, is_primary, 11);
    }
}

fn draw_composer(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &QuickBarState,
    pal: &Palette,
    ptr: PointerUi,
) {
    let card = Layout::composer_card_rect();
    surf.fill_rounded_rect(card, 8, pal.surface);
    surf.draw_rounded_outline(card, 8, pal.border);

    let hdr = if let Some(id) = state.editing_snippet_id {
        format!("Edit Snippet / Workflow (#{id})")
    } else {
        String::from("New Snippet & Workflow Composer")
    };
    let hclip = Rect::new(card.left + 10, card.top + 6, card.right - 10, card.top + 24);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        card.left + 10,
        card.top + 8,
        &hdr,
        pal.accent,
        hclip,
    );

    draw_input_field(
        surf,
        font,
        Layout::snip_title_rect(),
        &state.form_title,
        "Title (e.g. Deploy Release)",
        state.focus == FocusField::SnippetTitle,
        pal,
        12,
    );
    draw_input_field(
        surf,
        font,
        Layout::snip_alias_rect(),
        &state.form_alias,
        "alias",
        state.focus == FocusField::SnippetAlias,
        pal,
        12,
    );
    draw_input_field(
        surf,
        font,
        Layout::snip_cat_rect(),
        &state.form_category,
        "Category",
        state.focus == FocusField::SnippetCategory,
        pal,
        12,
    );
    draw_input_field(
        surf,
        font,
        Layout::snip_body_rect(),
        &state.form_body,
        "Command or reusable text snippet…",
        state.focus == FocusField::SnippetBody,
        pal,
        12,
    );

    // Checkboxes
    let wf_r = Layout::snip_workflow_chk_rect();
    let wf_lbl = if state.form_is_workflow {
        "[x] Workflow Cmd"
    } else {
        "[ ] Workflow Cmd"
    };
    draw_pill_btn(
        surf,
        font,
        wf_r,
        wf_lbl,
        if state.form_is_workflow { pal.accent_soft } else { pal.btn_bg },
        if ptr.hover == Some(HitTarget::SnipWorkflowChk) { pal.border_hi } else { pal.border },
        pal.text,
        false,
        11,
    );

    let pin_r = Layout::snip_pinned_chk_rect();
    let pin_lbl = if state.form_pinned {
        "[x] Pin to Top"
    } else {
        "[ ] Pin to Top"
    };
    draw_pill_btn(
        surf,
        font,
        pin_r,
        pin_lbl,
        if state.form_pinned { pal.accent_soft } else { pal.btn_bg },
        if ptr.hover == Some(HitTarget::SnipPinnedChk) { pal.border_hi } else { pal.border },
        pal.text,
        false,
        11,
    );

    // Save & Reset buttons
    let save_r = Layout::snip_save_btn_rect();
    let save_lbl = if state.editing_snippet_id.is_some() {
        "Update & Save Snippet"
    } else {
        "+ Add & Save Snippet"
    };
    draw_pill_btn(
        surf,
        font,
        save_r,
        save_lbl,
        if ptr.hover == Some(HitTarget::SnipSaveBtn) { pal.border_hi } else { pal.accent },
        pal.border_hi,
        pal.accent_fg,
        true,
        12,
    );

    let rst_r = Layout::snip_reset_btn_rect();
    draw_pill_btn(
        surf,
        font,
        rst_r,
        "Reset",
        if ptr.hover == Some(HitTarget::SnipResetBtn) { pal.btn_hover } else { pal.btn_bg },
        pal.border,
        pal.text,
        false,
        12,
    );
}

pub fn render(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active: bool,
    state: &QuickBarState,
    ptr: PointerUi,
) {
    let pal = Palette::for_theme(state.theme());
    widgets::draw_window_frame_with_icon(
        surf,
        font,
        "QuickBar — Instant Command Launcher & Palette",
        active,
        true,
        Icon::Search,
    );

    let bounds = surf.bounds();
    let client_area = Rect::new(1, 32, bounds.right - 1, bounds.bottom - 1);
    surf.fill_rect(client_area, pal.bg);

    // 1. Scope Tabs
    for (i, &sc) in Scope::ALL_SCOPES.iter().enumerate() {
        let r = Layout::scope_tab_rect(i);
        let sel = state.scope == sc;
        let hov = ptr.hover == Some(HitTarget::ScopeTab(i));
        let bg = if sel {
            pal.accent
        } else if hov {
            pal.btn_hover
        } else {
            pal.surface
        };
        let fg = if sel { pal.accent_fg } else { pal.text };
        let bdr = if sel { pal.border_hi } else { pal.border };
        draw_pill_btn(surf, font, r, sc.label(), bg, bdr, fg, sel, 12);
    }

    // 2. Utility Toolbar Buttons
    for (i, &btn) in UtilityBtn::ALL.iter().enumerate() {
        let r = Layout::utility_btn_rect(i);
        let hov = ptr.hover == Some(HitTarget::Utility(btn));
        let bg = if hov { pal.btn_hover } else { pal.btn_bg };
        draw_pill_btn(surf, font, r, btn.label(), bg, pal.border, pal.text, false, 11);
    }

    // 3. Spotlight Hero Search Bar (dedicated static '>' prompt + offset caret/placeholder)
    draw_search_input_field(
        surf,
        font,
        Layout::query_input_rect(),
        &state.query,
        "Search apps, /home files, snippets, (128+256)*4, 100 km to mi, #38BDF8…",
        state.focus == FocusField::Query,
        &pal,
        15,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::clear_query_rect(),
        "X",
        if ptr.hover == Some(HitTarget::ClearQuery) { pal.btn_hover } else { pal.btn_bg },
        pal.border,
        pal.muted,
        true,
        13,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::run_primary_rect(),
        "Run",
        if ptr.hover == Some(HitTarget::RunPrimary) { pal.border_hi } else { pal.accent },
        pal.border_hi,
        pal.accent_fg,
        true,
        13,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::copy_primary_rect(),
        "Copy",
        if ptr.hover == Some(HitTarget::CopyPrimary) { pal.btn_hover } else { pal.btn_bg },
        pal.border,
        pal.text,
        false,
        13,
    );

    // 4. Quick-Try Instant Chips + Match Counter Pill
    for (i, &(label, expr)) in QUICK_CHIPS.iter().enumerate() {
        let r = Layout::quick_chip_rect(i);
        let active_chip = state.query.trim() == expr;
        let hov = ptr.hover == Some(HitTarget::QuickChip(i));
        let bg = if active_chip {
            pal.accent_soft
        } else if hov {
            pal.btn_hover
        } else {
            pal.surface
        };
        let bdr = if active_chip { pal.border_hi } else { pal.border };
        draw_pill_btn(surf, font, r, label, bg, bdr, pal.match_hl, active_chip, 11);
    }
    let mp = Layout::match_pill_rect();
    surf.fill_rounded_rect(mp, 6, pal.surface_alt);
    let mtxt = format!(
        "{} results · {} scope · Ctrl+K focus",
        state.hits.len(),
        state.scope.label()
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        11,
        mp.left + 8,
        mp.top + 6,
        &mtxt,
        pal.muted,
        mp,
    );

    // 5. Left Column: Optional Instant Answer Hero Card + Fuzzy Search Results
    let has_instant = state.instant.is_some();
    if let Some(inst) = &state.instant {
        draw_instant_card(surf, font, inst, &pal, ptr);
    }

    let lh = Layout::list_header_rect(has_instant);
    let lh_txt = format!(
        "COMMAND PALETTE ({} / {})",
        if state.hits.is_empty() { 0 } else { state.selected + 1 },
        state.hits.len()
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        11,
        lh.left + 2,
        lh.top + 4,
        &lh_txt,
        pal.muted,
        lh,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::scroll_up_rect(has_instant),
        "^",
        if ptr.hover == Some(HitTarget::ScrollUp) { pal.btn_hover } else { pal.btn_bg },
        pal.border,
        pal.text,
        true,
        11,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::scroll_down_rect(has_instant),
        "v",
        if ptr.hover == Some(HitTarget::ScrollDown) { pal.btn_hover } else { pal.btn_bg },
        pal.border,
        pal.text,
        true,
        11,
    );

    let vis_cap = state.visible_rows_cap();
    let vis_count = state.hits.len().saturating_sub(state.scroll).min(vis_cap);
    for vi in 0..vis_count {
        let idx = state.scroll + vi;
        if let Some(hit) = state.hits.get(idx) {
            draw_result_row(
                surf,
                font,
                Layout::result_row_rect(vi, has_instant),
                hit,
                idx == state.selected,
                ptr.hover == Some(HitTarget::ResultRow(vi)),
                &pal,
            );
        }
    }

    // 6. Right Column: Inspector & Custom Snippet Composer
    draw_inspector(surf, font, state, &pal, ptr);
    draw_composer(surf, font, state, &pal, ptr);

    // 7. Pinned Quick-Launch Dock
    for i in 0..DOCK_COUNT {
        let r = Layout::dock_btn_rect(i);
        let hov = ptr.hover == Some(HitTarget::DockBtn(i));
        let lbl = match DOCK_ITEMS[i] {
            DockItemKind::App { label, .. } => format!("> {label}"),
            DockItemKind::SnippetAlias { label, .. } => format!(": {label}"),
        };
        let bg = if hov { pal.accent_soft } else { pal.surface };
        let bdr = if hov { pal.border_hi } else { pal.border };
        draw_pill_btn(surf, font, r, &lbl, bg, bdr, pal.text, false, 12);
    }

    // 8. Status Bar
    let sl = Layout::status_left_rect();
    let sr = Layout::status_right_rect();
    surf.fill_rounded_rect(Rect::from_xywh(14, 530, 832, 24), 5, pal.surface_alt);
    let st_col = if state.status_is_err {
        pal.err_fg
    } else if state.status_text.starts_with("Copied")
        || state.status_text.starts_with("Saved")
        || state.status_text.starts_with("Exported")
        || state.status_text.starts_with("Launching")
    {
        pal.ok_fg
    } else {
        pal.muted
    };
    let st_y = sl.top + (sl.height() - 16) / 2;
    let status_fit = truncate_px(Weight::Regular, 11, &state.status_text, sl.width() - 12);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        11,
        sl.left + 8,
        st_y,
        &status_fit,
        st_col,
        sl,
    );
    let right_hint = "Up/Dn · Enter Run · ^C Copy · ^S Save · Alt+F4";
    let hint_fit = truncate_px(Weight::Regular, 11, right_hint, sr.width() - 12);
    let hw = fonts::text_width(Weight::Regular, 11, &hint_fit);
    let hx = (sr.right - 8 - hw).max(sr.left + 4);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        11,
        hx,
        sr.top + (sr.height() - 16) / 2,
        &hint_fit,
        pal.muted,
        sr,
    );
}
