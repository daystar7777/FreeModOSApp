//! High-contrast dark-glass `uitk` renderer for CraftStudio Pro (`860x580`, zero-float).
//!
//! CRITICAL SECURITY INVARIANT:
//! The BYOK API Key input box ALWAYS renders masked vector dots (`••••`) and NEVER draws
//! raw plaintext characters of `ByokProfile::api_key`.

use alloc::format;
use alloc::string::String;
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::fonts::{self, Weight};
use uitk::widgets;

use crate::engine::{
    truncate_ellipsis, wrap_lines, AppTab, CraftState, FocusField, Hit, Layout, BODY_BOT, BODY_TOP,
    SIDEBAR_W, WIN_W,
};
use crate::formats::{build_redacted_envelope_preview, sanitize_crate_id};
use crate::model::{
    BlueprintSubView, ByokKind, CreativeMedium, PipelineStage, BLUEPRINT_PRESET_NAMES,
    CURATED_RECIPES,
};

// CraftStudio Pro dark-glass studio palette
const BG_ROOT: Color = Color::rgb(14, 20, 33);
const BG_TOOLBAR: Color = Color::rgb(19, 28, 45);
const BG_SIDEBAR: Color = Color::rgb(17, 25, 40);
const BG_INSET: Color = Color::rgb(10, 15, 26);
const BG_CARD: Color = Color::rgb(24, 35, 55);
const BG_CARD_HOVER: Color = Color::rgb(31, 45, 70);
const BG_CARD_ACTIVE: Color = Color::rgb(28, 54, 92);
const BG_CODE: Color = Color::rgb(9, 14, 24);

const BORDER_SUBTLE: Color = Color::rgb(42, 57, 84);
const BORDER_STRONG: Color = Color::rgb(68, 92, 130);
const ACCENT: Color = Color::rgb(56, 189, 248);
const ACCENT_BLUE: Color = Color::rgb(37, 99, 235);
const ACCENT_DEEP: Color = Color::rgb(26, 70, 162);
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
    state: &CraftState,
    lay: &Layout,
    ptr: PointerUi,
) {
    widgets::draw_window_frame(surf, font, "CraftStudio Pro", active_win, true);

    let body = Rect::new(1, BODY_TOP, WIN_W as i32 - 1, BODY_BOT);
    surf.fill_rect(body, BG_ROOT);

    draw_toolbar(surf, font, state, lay, ptr);

    // Sidebar backdrop + vertical divider
    surf.fill_rect(lay.sidebar, BG_SIDEBAR);
    surf.fill_rect(
        Rect::from_xywh(SIDEBAR_W, BODY_TOP, 1, BODY_BOT - BODY_TOP),
        BORDER_SUBTLE,
    );

    match state.tab {
        AppTab::Pipeline => draw_pipeline_tab(surf, font, state, lay, ptr),
        AppTab::Blueprint => draw_blueprint_tab(surf, font, state, lay, ptr),
        AppTab::Providers => draw_providers_tab(surf, font, state, lay, ptr),
    }

    draw_status_bar(surf, font, state, lay);
}

fn fit_text(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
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
    let disp = fit_text(weight, px, label, (r.width() - 8).max(0));
    let tw = fonts::text_width(weight, px, &disp);
    let tx = r.left + ((r.width() - tw) / 2).max(4);
    let ty = r.top + (r.height() - FONT_H) / 2;
    let clip = Rect::new(r.left + 3, r.top, r.right - 3, r.bottom);
    fonts::draw_text(surf, font, weight, px, tx, ty, &disp, fg, clip);
}

fn draw_input_box(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    r: Rect,
    value: &str,
    placeholder: &str,
    focused: bool,
    cursor: usize,
) {
    surf.fill_rounded_rect(r, 6, BG_INSET);
    surf.draw_rounded_outline(r, 6, if focused { ACCENT } else { BORDER_SUBTLE });
    let clip = Rect::new(r.left + 8, r.top + 2, r.right - 8, r.bottom - 2);
    let ty = r.top + (r.height() - FONT_H) / 2;
    if value.is_empty() {
        let ph = fit_text(Weight::Regular, 12, placeholder, clip.width());
        fonts::draw_text(surf, font, Weight::Regular, 12, r.left + 8, ty, &ph, TEXT_MUTED, clip);
        if focused {
            surf.fill_rect(Rect::from_xywh(r.left + 9, r.top + 5, 2, r.height() - 10), ACCENT);
        }
    } else if !focused {
        let disp = fit_text(Weight::Regular, 12, value, clip.width());
        fonts::draw_text(surf, font, Weight::Regular, 12, r.left + 8, ty, &disp, TEXT_PRIMARY, clip);
    } else {
        let max_w = (clip.width() - 4).max(16);
        let cbyte = value
            .char_indices()
            .nth(cursor)
            .map(|(i, _)| i)
            .unwrap_or(value.len());
        let before_w = fonts::text_width(Weight::Regular, 12, &value[..cbyte]);
        let start = if before_w <= max_w {
            0
        } else {
            let mut s = cbyte;
            for (idx, _) in value[..cbyte].char_indices() {
                if fonts::text_width(Weight::Regular, 12, &value[idx..cbyte]) <= max_w {
                    s = idx;
                    break;
                }
            }
            s
        };
        let disp = &value[start..];
        fonts::draw_text(surf, font, Weight::Regular, 12, r.left + 8, ty, disp, TEXT_PRIMARY, clip);
        let caret_rel = fonts::text_width(Weight::Regular, 12, &value[start..cbyte]);
        let cx = (r.left + 8 + caret_rel).clamp(r.left + 8, r.right - 6);
        surf.fill_rect(Rect::from_xywh(cx, r.top + 5, 2, r.height() - 10), ACCENT);
    }
}

/// Strictly masked password/API-key box — NEVER draws raw secret characters!
fn draw_masked_key_box(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    r: Rect,
    char_count: usize,
    focused: bool,
) {
    surf.fill_rounded_rect(r, 6, BG_INSET);
    surf.draw_rounded_outline(r, 6, if focused { EMERALD } else { BORDER_STRONG });
    let clip = Rect::new(r.left + 6, r.top + 2, r.right - 6, r.bottom - 2);
    let cy = r.top + r.height() / 2;
    if char_count == 0 {
        let ty = r.top + (r.height() - FONT_H) / 2;
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            r.left + 10,
            ty,
            "Type or paste API key (always masked as dots)",
            TEXT_MUTED,
            clip,
        );
    } else {
        let max_dots = ((r.width() - 120) / 10).max(4) as usize;
        let dots = char_count.clamp(4, 24).min(max_dots);
        for i in 0..dots {
            let cx = r.left + 14 + (i as i32) * 10;
            surf.fill_circle(cx, cy, 3, EMERALD, clip);
        }
        if focused {
            let caret_x = (r.left + 16 + (dots as i32) * 10).min(r.right - 98);
            surf.fill_rect(Rect::from_xywh(caret_x, r.top + 6, 2, r.height() - 12), ACCENT);
        }
        let tag_r = Rect::from_xywh(r.right - 92, r.top + 4, 86, r.height() - 8);
        draw_pill(
            surf,
            font,
            tag_r,
            "MASKED",
            Color::rgb(18, 52, 42),
            EMERALD,
            EMERALD,
            Weight::Bold,
            12,
        );
    }
}

fn draw_checkbox(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    r: Rect,
    label: &str,
    checked: bool,
    hovered: bool,
) {
    let bg = if checked {
        Color::rgb(22, 52, 76)
    } else if hovered {
        BG_CARD_HOVER
    } else {
        BG_CARD
    };
    let border = if checked { ACCENT } else { BORDER_SUBTLE };
    surf.fill_rounded_rect(r, 6, bg);
    surf.draw_rounded_outline(r, 6, border);

    let box_r = Rect::from_xywh(r.left + 7, r.top + (r.height() - 12) / 2, 12, 12);
    surf.fill_rounded_rect(box_r, 3, if checked { ACCENT } else { BG_INSET });
    surf.draw_rounded_outline(box_r, 3, if checked { ACCENT } else { BORDER_STRONG });
    if checked {
        surf.fill_rect(Rect::from_xywh(box_r.left + 3, box_r.top + 3, 6, 6), BG_INSET);
    }

    let clip = Rect::new(r.left + 24, r.top, r.right - 4, r.bottom);
    fonts::draw_text(
        surf,
        font,
        if checked { Weight::Bold } else { Weight::Regular },
        12,
        r.left + 24,
        r.top + (r.height() - FONT_H) / 2,
        label,
        if checked { TEXT_PRIMARY } else { TEXT_SECONDARY },
        clip,
    );
}

fn draw_toolbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &CraftState,
    lay: &Layout,
    ptr: PointerUi,
) {
    surf.fill_rect(lay.toolbar, BG_TOOLBAR);
    surf.fill_rect(
        Rect::from_xywh(1, lay.toolbar.bottom - 1, lay.toolbar.width(), 1),
        BORDER_SUBTLE,
    );

    // Brand badge "CS"
    surf.fill_rounded_vgrad(lay.brand_badge, 6, ACCENT, VIOLET);
    let tw = fonts::text_width(Weight::Bold, 14, "CS");
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        14,
        lay.brand_badge.left + (lay.brand_badge.width() - tw) / 2,
        lay.brand_badge.top + (lay.brand_badge.height() - FONT_H) / 2,
        "CS",
        TEXT_ON_ACCENT,
        lay.brand_badge,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        14,
        lay.brand_readout.left,
        lay.brand_readout.top + 5,
        "CraftStudio",
        TEXT_PRIMARY,
        lay.brand_readout,
    );

    // 3 main tabs
    let tab_labels = [(AppTab::Pipeline, "Pipeline"), (AppTab::Blueprint, "Blueprint"), (AppTab::Providers, "Providers")];
    for (i, (tab, lbl)) in tab_labels.iter().enumerate() {
        let r = lay.tabs[i];
        let active = state.tab == *tab;
        let hov = ptr.hover == Some(Hit::Tab(*tab));
        let (bg, border, fg, wt) = if active {
            (BG_CARD_ACTIVE, ACCENT, TEXT_PRIMARY, Weight::Bold)
        } else if hov {
            (BG_CARD_HOVER, BORDER_STRONG, TEXT_PRIMARY, Weight::Regular)
        } else {
            (BG_CARD, BORDER_SUBTLE, TEXT_SECONDARY, Weight::Regular)
        };
        draw_pill(surf, font, r, lbl, bg, border, fg, wt, 12);
    }

    // Global Save & Open-Format Export buttons
    for (r, hit, lbl, accent) in [
        (lay.btn_save, Hit::SaveAll, "Save", ACCENT_DEEP),
        (lay.btn_exp_json, Hit::ExportJson, ".craft", BG_CARD),
        (lay.btn_exp_md, Hit::ExportMd, ".md", BG_CARD),
        (lay.btn_exp_rs, Hit::ExportRs, ".rs", BG_CARD),
        (lay.btn_exp_pdf, Hit::ExportPdf, "PDF", Color::rgb(22, 62, 54)),
    ] {
        let hov = ptr.hover == Some(hit);
        let bg = if hov { BG_CARD_HOVER } else { accent };
        let border = if hit == Hit::ExportPdf {
            EMERALD
        } else if hov || hit == Hit::SaveAll {
            ACCENT
        } else {
            BORDER_STRONG
        };
        draw_pill(surf, font, r, lbl, bg, border, TEXT_PRIMARY, Weight::Bold, 12);
    }
}

fn draw_pipeline_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &CraftState,
    lay: &Layout,
    ptr: PointerUi,
) {
    // Sidebar: 6 curated prompt recipes
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        12,
        78,
        "OFFLINE RECIPES (6)",
        TEXT_MUTED,
        Rect::from_xywh(10, 74, 204, 20),
    );

    for (i, rec) in CURATED_RECIPES.iter().enumerate() {
        let r = lay.recipe_cards[i];
        let sel = state.active_recipe == i;
        let hov = ptr.hover == Some(Hit::Recipe(i));
        let bg = if sel {
            BG_CARD_ACTIVE
        } else if hov {
            BG_CARD_HOVER
        } else {
            BG_CARD
        };
        surf.fill_rounded_rect(r, 7, bg);
        surf.draw_rounded_outline(r, 7, if sel { ACCENT } else { BORDER_SUBTLE });
        if sel {
            surf.fill_rounded_rect(Rect::from_xywh(r.left + 2, r.top + 8, 3, 40), 1, ACCENT);
        }
        fonts::draw_text(
            surf,
            font,
            if sel { Weight::Bold } else { Weight::Regular },
            14,
            r.left + 10,
            r.top + 7,
            rec.name,
            if sel { TEXT_PRIMARY } else { TEXT_SECONDARY },
            Rect::new(r.left + 8, r.top + 4, r.right - 6, r.top + 26),
        );
        let meta = format!("{} | {} | {} steps", rec.badge, rec.aspect.label(), rec.steps);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            r.left + 10,
            r.top + 30,
            &meta,
            if sel { ACCENT } else { TEXT_MUTED },
            Rect::new(r.left + 8, r.top + 26, r.right - 6, r.bottom - 4),
        );
    }

    surf.fill_rect(Rect::from_xywh(10, 472, 204, 1), BORDER_SUBTLE);
    for (r, hit, lbl, bg) in [
        (lay.btn_new_pipe, Hit::NewBlankPipe, "New Blank", BG_CARD),
        (lay.btn_dup_pipe, Hit::DupPipe, "Duplicate", BG_CARD),
        (lay.btn_reset_recipe, Hit::ResetRecipe, "Reset Active Recipe", ACCENT_DEEP),
    ] {
        let hov = ptr.hover == Some(hit);
        draw_pill(
            surf,
            font,
            r,
            lbl,
            if hov { BG_CARD_HOVER } else { bg },
            if hov || hit == Hit::ResetRecipe { ACCENT } else { BORDER_STRONG },
            TEXT_PRIMARY,
            Weight::Bold,
            12,
        );
    }

    // Main Workspace: Visual 5-stage connected pipeline
    for (i, st) in PipelineStage::ALL.iter().enumerate() {
        let r = lay.stage_pills[i];
        let active = state.active_stage == *st;
        let hov = ptr.hover == Some(Hit::Stage(*st));
        let (bg, border, fg) = if active {
            (BG_CARD_ACTIVE, ACCENT, TEXT_PRIMARY)
        } else if hov {
            (BG_CARD_HOVER, BORDER_STRONG, TEXT_PRIMARY)
        } else {
            (BG_CARD, BORDER_SUBTLE, TEXT_SECONDARY)
        };
        draw_pill(surf, font, r, st.short_label(), bg, border, fg, Weight::Bold, 12);
        // Connector arrow to next stage
        if i + 1 < PipelineStage::ALL.len() {
            let cy = r.top + r.height() / 2;
            surf.fill_rect(Rect::from_xywh(r.right + 1, cy - 1, 10, 2), ACCENT);
            surf.fill_rect(Rect::from_xywh(r.right + 8, cy - 3, 3, 6), ACCENT);
        }
    }

    // Row 1: Title & Stage hint
    draw_input_box(
        surf,
        font,
        lay.in_pipe_title,
        &state.pipeline.title,
        "Pipeline title...",
        state.focus == Some(FocusField::PipeTitle),
        state.cursor,
    );
    surf.fill_rounded_rect(lay.lbl_stage_hint, 6, Color::rgb(20, 32, 50));
    surf.draw_rounded_outline(lay.lbl_stage_hint, 6, BORDER_SUBTLE);
    let hint_clip = Rect::new(
        lay.lbl_stage_hint.left + 8,
        lay.lbl_stage_hint.top,
        lay.lbl_stage_hint.right - 6,
        lay.lbl_stage_hint.bottom,
    );
    let hint = fit_text(Weight::Regular, 12, state.active_stage.hint(), hint_clip.width());
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        hint_clip.left,
        lay.lbl_stage_hint.top + 5,
        &hint,
        AMBER,
        hint_clip,
    );

    // Row 2: Prompt Spec
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        235,
        154,
        "STAGE 1: PROMPT SPEC",
        TEXT_MUTED,
        Rect::from_xywh(235, 152, 260, 18),
    );
    draw_input_box(
        surf,
        font,
        lay.in_prompt_spec,
        &state.pipeline.prompt_spec,
        "Describe subject, lighting, framing...",
        state.focus == Some(FocusField::PromptSpec),
        state.cursor,
    );

    // Row 3: Style & Negative
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        235,
        204,
        "STAGE 2: STYLE & LIGHTING",
        TEXT_MUTED,
        Rect::from_xywh(235, 202, 260, 18),
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        547,
        204,
        "NEGATIVE / AVOID",
        ROSE,
        Rect::from_xywh(547, 202, 260, 18),
    );
    draw_input_box(
        surf,
        font,
        lay.in_style_mod,
        &state.pipeline.style_modifiers,
        "Style modifiers...",
        state.focus == Some(FocusField::StyleModifiers),
        state.cursor,
    );
    draw_input_box(
        surf,
        font,
        lay.in_negative,
        &state.pipeline.negative_prompt,
        "Negative exclusions...",
        state.focus == Some(FocusField::NegativePrompt),
        state.cursor,
    );

    // Row 4: Target Medium pills
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        235,
        251,
        "STAGE 3: TARGET MEDIUM",
        TEXT_MUTED,
        Rect::from_xywh(235, 249, 260, 18),
    );
    for (i, m) in CreativeMedium::ALL.iter().enumerate() {
        let r = lay.medium_btns[i];
        let sel = state.pipeline.medium == *m;
        let hov = ptr.hover == Some(Hit::Medium(*m));
        draw_pill(
            surf,
            font,
            r,
            m.label(),
            if sel {
                Color::rgb(35, 42, 86)
            } else if hov {
                BG_CARD_HOVER
            } else {
                BG_CARD
            },
            if sel { VIOLET } else { BORDER_SUBTLE },
            if sel { TEXT_PRIMARY } else { TEXT_SECONDARY },
            if sel { Weight::Bold } else { Weight::Regular },
            12,
        );
    }

    // Row 5: Parameters Card
    surf.fill_rounded_rect(lay.params_card, 8, BG_CARD);
    surf.draw_rounded_outline(lay.params_card, 8, BORDER_SUBTLE);

    let aspect_lbl = format!("Aspect: {}", state.pipeline.aspect.label());
    draw_pill(
        surf,
        font,
        lay.btn_aspect,
        &aspect_lbl,
        if ptr.hover == Some(Hit::AspectCycle) { BG_CARD_HOVER } else { BG_INSET },
        ACCENT,
        TEXT_PRIMARY,
        Weight::Bold,
        12,
    );
    draw_pill(surf, font, lay.btn_seed_dec, "-", BG_INSET, BORDER_STRONG, TEXT_PRIMARY, Weight::Bold, 12);
    let seed_lbl = format!("S:{}", state.pipeline.seed);
    draw_pill(surf, font, lay.lbl_seed_val, &seed_lbl, BG_INSET, BORDER_SUBTLE, TEXT_CODE, Weight::Regular, 12);
    draw_pill(surf, font, lay.btn_seed_inc, "+", BG_INSET, BORDER_STRONG, TEXT_PRIMARY, Weight::Bold, 12);
    draw_pill(
        surf,
        font,
        lay.btn_seed_rand,
        "Rand",
        if ptr.hover == Some(Hit::SeedRand) { ACCENT_BLUE } else { ACCENT_DEEP },
        ACCENT,
        TEXT_ON_ACCENT,
        Weight::Bold,
        12,
    );
    let out_lbl = format!("Out: {}", truncate_ellipsis(&state.pipeline.output_asset, 26));
    draw_pill(
        surf,
        font,
        lay.btn_output,
        &out_lbl,
        if ptr.hover == Some(Hit::OutputCycle) { BG_CARD_HOVER } else { BG_INSET },
        EMERALD,
        TEXT_PRIMARY,
        Weight::Bold,
        12,
    );

    draw_pill(surf, font, lay.btn_steps_dec, "-", BG_INSET, BORDER_STRONG, TEXT_PRIMARY, Weight::Bold, 12);
    let st_lbl = format!("{} stp", state.pipeline.steps);
    draw_pill(surf, font, lay.lbl_steps_val, &st_lbl, BG_INSET, BORDER_SUBTLE, TEXT_PRIMARY, Weight::Regular, 12);
    draw_pill(surf, font, lay.btn_steps_inc, "+", BG_INSET, BORDER_STRONG, TEXT_PRIMARY, Weight::Bold, 12);

    draw_pill(surf, font, lay.btn_cfg_dec, "-", BG_INSET, BORDER_STRONG, TEXT_PRIMARY, Weight::Bold, 12);
    let cfg_lbl = format!("CFG {}", state.pipeline.cfg_display());
    draw_pill(surf, font, lay.lbl_cfg_val, &cfg_lbl, BG_INSET, BORDER_SUBTLE, TEXT_PRIMARY, Weight::Regular, 12);
    draw_pill(surf, font, lay.btn_cfg_inc, "+", BG_INSET, BORDER_STRONG, TEXT_PRIMARY, Weight::Bold, 12);

    let tok_lbl = format!("Est: ~{} tokens", state.estimated_tokens);
    draw_pill(surf, font, lay.lbl_token_est, &tok_lbl, Color::rgb(18, 46, 40), EMERALD, EMERALD, Weight::Bold, 12);
    draw_pill(
        surf,
        font,
        lay.btn_compile,
        "Compile",
        if ptr.hover == Some(Hit::CompilePrompt) { ACCENT_BLUE } else { ACCENT_DEEP },
        ACCENT,
        TEXT_ON_ACCENT,
        Weight::Bold,
        12,
    );
    draw_pill(
        surf,
        font,
        lay.btn_copy_prompt,
        "Copy",
        if ptr.hover == Some(Hit::CopyPrompt) { BG_CARD_HOVER } else { BG_INSET },
        BORDER_STRONG,
        TEXT_PRIMARY,
        Weight::Bold,
        12,
    );

    // Row 6: Live Compiled Structured Prompt Preview
    let pr = lay.doc_prompt_preview;
    surf.fill_rounded_rect(pr, 8, BG_CODE);
    surf.draw_rounded_outline(pr, 8, BORDER_STRONG);
    surf.fill_rect(Rect::from_xywh(pr.left + 1, pr.top + 1, pr.width() - 2, 22), BG_TOOLBAR);
    let hdr = format!(
        "LIVE STRUCTURED PROMPT PREVIEW  |  {} ({})  |  ~{} tok",
        state.pipeline.medium.label(),
        state.pipeline.aspect.dimensions_hint(),
        state.estimated_tokens
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        pr.left + 10,
        pr.top + 4,
        &hdr,
        ACCENT,
        Rect::from_xywh(pr.left + 6, pr.top, pr.width() - 12, 22),
    );
    let content_clip = Rect::new(pr.left + 8, pr.top + 26, pr.right - 8, pr.bottom - 6);
    let mut ly = pr.top + 28;
    for line in wrap_lines(&state.compiled_prompt, 84) {
        if ly + 15 > content_clip.bottom {
            break;
        }
        let col = if line.starts_with('[') || line.starts_with('#') {
            AMBER
        } else {
            TEXT_CODE
        };
        fonts::draw_text(surf, font, Weight::Regular, 12, pr.left + 10, ly, &line, col, content_clip);
        ly += 15;
    }
}

fn draw_blueprint_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &CraftState,
    lay: &Layout,
    ptr: PointerUi,
) {
    let bp = &state.blueprint;
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        12,
        78,
        "APP BLUEPRINTS (4)",
        TEXT_MUTED,
        Rect::from_xywh(10, 74, 204, 20),
    );

    for (i, (name, sub)) in BLUEPRINT_PRESET_NAMES.iter().enumerate() {
        let r = lay.bp_preset_cards[i];
        let sel = bp.preset_idx == i;
        let hov = ptr.hover == Some(Hit::BpPreset(i));
        surf.fill_rounded_rect(
            r,
            7,
            if sel {
                BG_CARD_ACTIVE
            } else if hov {
                BG_CARD_HOVER
            } else {
                BG_CARD
            },
        );
        surf.draw_rounded_outline(r, 7, if sel { EMERALD } else { BORDER_SUBTLE });
        fonts::draw_text(
            surf,
            font,
            if sel { Weight::Bold } else { Weight::Regular },
            14,
            r.left + 10,
            r.top + 8,
            name,
            if sel { TEXT_PRIMARY } else { TEXT_SECONDARY },
            Rect::new(r.left + 8, r.top + 4, r.right - 6, r.top + 28),
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            r.left + 10,
            r.top + 32,
            sub,
            if sel { EMERALD } else { TEXT_MUTED },
            Rect::new(r.left + 8, r.top + 28, r.right - 6, r.bottom - 4),
        );
    }

    surf.fill_rect(Rect::from_xywh(10, 356, 204, 1), BORDER_SUBTLE);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        12,
        365,
        "LOCAL INSPECTOR",
        TEXT_MUTED,
        Rect::from_xywh(10, 362, 204, 18),
    );
    draw_input_box(
        surf,
        font,
        lay.in_bp_path,
        &bp.inspect_path,
        "/home",
        state.focus == Some(FocusField::BpInspectPath),
        state.cursor,
    );
    draw_pill(
        surf,
        font,
        lay.btn_scan_home,
        "Scan Local Folder",
        if ptr.hover == Some(Hit::ScanHome) { BG_CARD_HOVER } else { BG_CARD },
        ACCENT,
        TEXT_PRIMARY,
        Weight::Bold,
        12,
    );

    surf.fill_rounded_rect(lay.lbl_scan_summary, 6, BG_INSET);
    surf.draw_rounded_outline(lay.lbl_scan_summary, 6, BORDER_SUBTLE);
    let s1 = if bp.discovered_entries.is_empty() {
        String::from("Built-in architecture active")
    } else {
        format!("Scanned {} item(s)", bp.discovered_entries.len())
    };
    let s2 = format!("{} modules | {} formats", bp.modules.len(), bp.data_formats.len());
    fonts::draw_text(surf, font, Weight::Bold, 12, lay.lbl_scan_summary.left + 8, lay.lbl_scan_summary.top + 8, &s1, TEXT_PRIMARY, lay.lbl_scan_summary);
    fonts::draw_text(surf, font, Weight::Regular, 12, lay.lbl_scan_summary.left + 8, lay.lbl_scan_summary.top + 28, &s2, TEXT_MUTED, lay.lbl_scan_summary);

    draw_pill(
        surf,
        font,
        lay.btn_gen_scaffold,
        "Generate Rust Scaffold",
        if ptr.hover == Some(Hit::GenScaffold) { Color::rgb(20, 120, 90) } else { Color::rgb(18, 86, 66) },
        EMERALD,
        TEXT_ON_ACCENT,
        Weight::Bold,
        12,
    );

    // Main workspace top form
    fonts::draw_text(surf, font, Weight::Bold, 12, 235, 76, "APP NAME", TEXT_MUTED, Rect::from_xywh(235, 74, 200, 16));
    fonts::draw_text(surf, font, Weight::Bold, 12, 463, 76, "CRATE ID", TEXT_MUTED, Rect::from_xywh(463, 74, 150, 16));
    fonts::draw_text(surf, font, Weight::Bold, 12, 635, 76, "PRIMARY FORMAT STACK", TEXT_MUTED, Rect::from_xywh(635, 74, 210, 16));

    draw_input_box(surf, font, lay.in_bp_name, &bp.app_name, "App name...", state.focus == Some(FocusField::BpAppName), state.cursor);
    draw_input_box(surf, font, lay.in_bp_crate, &bp.crate_id, "crate_id", state.focus == Some(FocusField::BpCrateId), state.cursor);
    let fmt_disp = truncate_ellipsis(bp.primary_format(), 26);
    draw_pill(
        surf,
        font,
        lay.btn_bp_format,
        &fmt_disp,
        if ptr.hover == Some(Hit::BpFormatCycle) { BG_CARD_HOVER } else { BG_CARD },
        VIOLET,
        TEXT_PRIMARY,
        Weight::Bold,
        12,
    );

    draw_checkbox(surf, font, lay.chk_cap_home, "home-files", bp.caps.home_files, ptr.hover == Some(Hit::CapHome));
    draw_checkbox(surf, font, lay.chk_cap_net, "network", bp.caps.network, ptr.hover == Some(Hit::CapNet));
    draw_checkbox(surf, font, lay.chk_cap_audio, "audio", bp.caps.audio, ptr.hover == Some(Hit::CapAudio));
    draw_checkbox(surf, font, lay.chk_cap_clip, "clipboard", bp.caps.clipboard, ptr.hover == Some(Hit::CapClip));

    let kpi = format!("{} mods | {} UI zones", bp.modules.len(), bp.ui_regions.len());
    draw_pill(surf, font, lay.lbl_bp_modules, &kpi, BG_INSET, BORDER_SUBTLE, ACCENT, Weight::Bold, 12);

    // Sub-view tabs + scroll + copy
    for (i, sub) in BlueprintSubView::ALL.iter().enumerate() {
        let r = lay.bp_sub_tabs[i];
        let active = state.bp_sub == *sub;
        let hov = ptr.hover == Some(Hit::BpSub(*sub));
        draw_pill(
            surf,
            font,
            r,
            sub.label(),
            if active { BG_CARD_ACTIVE } else if hov { BG_CARD_HOVER } else { BG_CARD },
            if active { ACCENT } else { BORDER_SUBTLE },
            if active { TEXT_PRIMARY } else { TEXT_SECONDARY },
            if active { Weight::Bold } else { Weight::Regular },
            12,
        );
    }
    draw_pill(surf, font, lay.btn_bp_copy, "Copy", if ptr.hover == Some(Hit::BpCopy) { BG_CARD_HOVER } else { BG_CARD }, BORDER_STRONG, TEXT_PRIMARY, Weight::Bold, 12);
    draw_pill(surf, font, lay.btn_bp_up, "Up", if ptr.hover == Some(Hit::BpScrollUp) { BG_CARD_HOVER } else { BG_CARD }, BORDER_STRONG, TEXT_PRIMARY, Weight::Bold, 12);
    draw_pill(surf, font, lay.btn_bp_down, "Dn", if ptr.hover == Some(Hit::BpScrollDown) { BG_CARD_HOVER } else { BG_CARD }, BORDER_STRONG, TEXT_PRIMARY, Weight::Bold, 12);

    // Generated architecture/code document preview
    let pr = lay.doc_bp_preview;
    surf.fill_rounded_rect(pr, 8, BG_CODE);
    surf.draw_rounded_outline(pr, 8, BORDER_STRONG);
    let content = state.blueprint_view_text();
    let clip = Rect::new(pr.left + 8, pr.top + 6, pr.right - 8, pr.bottom - 6);
    let mut ly = pr.top + 8;
    for line in wrap_lines(&content, 84).into_iter().skip(state.bp_scroll) {
        if ly + 15 > clip.bottom {
            break;
        }
        let col = if line.starts_with('#') || line.starts_with("==") || line.starts_with('[') {
            AMBER
        } else if line.starts_with("pub ") || line.starts_with("use ") {
            EMERALD
        } else {
            TEXT_CODE
        };
        fonts::draw_text(surf, font, Weight::Regular, 12, pr.left + 10, ly, &line, col, clip);
        ly += 15;
    }

    // Bottom info chips
    let sem_info = format!("fmos-bus plan: {} controls | 64 KiB stack safe", bp.semantic_controls.len());
    let exp_info = format!("Exports: blueprint.md + {}.rs", sanitize_crate_id(&bp.crate_id));
    draw_pill(surf, font, lay.lbl_bp_semantic, &sem_info, BG_CARD, BORDER_SUBTLE, TEXT_SECONDARY, Weight::Regular, 12);
    draw_pill(surf, font, lay.lbl_bp_exports, &exp_info, BG_CARD, BORDER_SUBTLE, EMERALD, Weight::Regular, 12);
}

fn draw_providers_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &CraftState,
    lay: &Layout,
    ptr: PointerUi,
) {
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        12,
        78,
        "BYOK PROFILES (4)",
        TEXT_MUTED,
        Rect::from_xywh(10, 74, 204, 20),
    );

    for (i, kind) in ByokKind::ALL.iter().enumerate() {
        let r = lay.prov_cards[i];
        let p = &state.profiles[i];
        let sel = state.active_provider == *kind;
        let hov = ptr.hover == Some(Hit::Provider(*kind));
        surf.fill_rounded_rect(
            r,
            7,
            if sel {
                BG_CARD_ACTIVE
            } else if hov {
                BG_CARD_HOVER
            } else {
                BG_CARD
            },
        );
        surf.draw_rounded_outline(r, 7, if sel { ACCENT } else { BORDER_SUBTLE });
        fonts::draw_text(
            surf,
            font,
            if sel { Weight::Bold } else { Weight::Regular },
            14,
            r.left + 10,
            r.top + 8,
            kind.title(),
            if sel { TEXT_PRIMARY } else { TEXT_SECONDARY },
            Rect::new(r.left + 8, r.top + 4, r.right - 6, r.top + 26),
        );
        let m_disp = truncate_ellipsis(&p.model, 24);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            r.left + 10,
            r.top + 28,
            &m_disp,
            TEXT_MUTED,
            Rect::new(r.left + 8, r.top + 26, r.right - 6, r.top + 44),
        );
        let key_col = if p.has_api_key() { EMERALD } else { AMBER };
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            r.left + 10,
            r.top + 44,
            p.key_status_label(),
            key_col,
            Rect::new(r.left + 8, r.top + 42, r.right - 6, r.bottom - 2),
        );
    }

    // Security guard info card
    let sg = lay.lbl_sec_guard;
    surf.fill_rounded_rect(sg, 8, Color::rgb(15, 36, 36));
    surf.draw_rounded_outline(sg, 8, EMERALD);
    fonts::draw_text(surf, font, Weight::Bold, 12, sg.left + 10, sg.top + 10, "ZERO-LEAK SECURITY", EMERALD, sg);
    for (idx, line) in [
        "1. UI field ALWAYS masked",
        "   with vector dots",
        "2. Semantic node uses",
        "   Role::Password+ST_SECRET",
        "3. .craft.json, .md & .pdf",
        "   NEVER export raw keys",
        "4. Clear volatile-zeroizes",
        "   heap secret bytes",
    ]
    .iter()
    .enumerate()
    {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            sg.left + 10,
            sg.top + 30 + (idx as i32) * 14,
            line,
            TEXT_SECONDARY,
            sg,
        );
    }

    // Main workspace: provider form
    let prof = state.active_profile();
    surf.fill_rounded_rect(lay.prov_header, 8, BG_CARD);
    surf.draw_rounded_outline(lay.prov_header, 8, BORDER_SUBTLE);
    let phdr = format!("{} Profile", prof.kind.title());
    fonts::draw_text(surf, font, Weight::Bold, 14, lay.prov_header.left + 12, lay.prov_header.top + 9, &phdr, TEXT_PRIMARY, lay.prov_header);
    draw_pill(
        surf,
        font,
        lay.lbl_key_status,
        prof.key_status_label(),
        if prof.has_api_key() { Color::rgb(18, 52, 42) } else { BG_INSET },
        if prof.has_api_key() { EMERALD } else { AMBER },
        if prof.has_api_key() { EMERALD } else { AMBER },
        Weight::Bold,
        12,
    );

    fonts::draw_text(surf, font, Weight::Bold, 12, 235, 118, "ENDPOINT URL", TEXT_MUTED, Rect::from_xywh(235, 116, 260, 18));
    draw_input_box(surf, font, lay.in_prov_url, &prof.endpoint_url, "https://...", state.focus == Some(FocusField::ProvUrl), state.cursor);

    fonts::draw_text(surf, font, Weight::Bold, 12, 235, 168, "MODEL ID", TEXT_MUTED, Rect::from_xywh(235, 166, 260, 18));
    draw_input_box(surf, font, lay.in_prov_model, &prof.model, "model identifier...", state.focus == Some(FocusField::ProvModel), state.cursor);

    fonts::draw_text(surf, font, Weight::Bold, 12, 235, 218, "API KEY (STRICTLY MASKED — NEVER EXPOSED)", EMERALD, Rect::from_xywh(235, 216, 460, 18));
    // CRITICAL SECURITY: ALWAYS masked vector dots!
    draw_masked_key_box(
        surf,
        font,
        lay.in_prov_api_key,
        prof.api_key.chars().count(),
        state.focus == Some(FocusField::ProvApiKey),
    );
    draw_pill(
        surf,
        font,
        lay.btn_clear_key,
        "Clear Key",
        if ptr.hover == Some(Hit::ClearApiKey) { Color::rgb(110, 32, 48) } else { BG_CARD },
        if prof.has_api_key() { ROSE } else { BORDER_SUBTLE },
        if prof.has_api_key() { TEXT_PRIMARY } else { TEXT_MUTED },
        Weight::Bold,
        12,
    );

    // Timeout, Max Tokens, Checkboxes, Validate & Reset
    draw_pill(surf, font, lay.btn_timeout_dec, "-", BG_CARD, BORDER_STRONG, TEXT_PRIMARY, Weight::Bold, 12);
    let to_lbl = format!("TO: {}s", prof.timeout_secs);
    draw_pill(surf, font, lay.lbl_timeout_val, &to_lbl, BG_INSET, BORDER_SUBTLE, TEXT_PRIMARY, Weight::Regular, 12);
    draw_pill(surf, font, lay.btn_timeout_inc, "+", BG_CARD, BORDER_STRONG, TEXT_PRIMARY, Weight::Bold, 12);

    draw_pill(surf, font, lay.btn_maxtok_dec, "-", BG_CARD, BORDER_STRONG, TEXT_PRIMARY, Weight::Bold, 12);
    let mt_lbl = format!("{} tok", prof.max_tokens);
    draw_pill(surf, font, lay.lbl_maxtok_val, &mt_lbl, BG_INSET, BORDER_SUBTLE, TEXT_PRIMARY, Weight::Regular, 12);
    draw_pill(surf, font, lay.btn_maxtok_inc, "+", BG_CARD, BORDER_STRONG, TEXT_PRIMARY, Weight::Bold, 12);

    draw_checkbox(surf, font, lay.chk_verify_tls, "Verify TLS Certificates", prof.verify_tls, ptr.hover == Some(Hit::ToggleVerifyTls));
    draw_checkbox(surf, font, lay.chk_pack_meta, "Include Endpoint Metadata in .craft.json", prof.include_meta_in_pack, ptr.hover == Some(Hit::TogglePackMeta));

    draw_pill(
        surf,
        font,
        lay.btn_validate_prov,
        "Validate Profile",
        if ptr.hover == Some(Hit::ValidateProv) { ACCENT_BLUE } else { ACCENT_DEEP },
        ACCENT,
        TEXT_ON_ACCENT,
        Weight::Bold,
        12,
    );
    draw_pill(
        surf,
        font,
        lay.btn_reset_prov,
        "Reset Defaults",
        if ptr.hover == Some(Hit::ResetProv) { BG_CARD_HOVER } else { BG_CARD },
        BORDER_STRONG,
        TEXT_PRIMARY,
        Weight::Bold,
        12,
    );

    // Redacted Envelope Preview
    let pr = lay.doc_auth_preview;
    surf.fill_rounded_rect(pr, 8, BG_CODE);
    surf.draw_rounded_outline(pr, 8, BORDER_STRONG);
    surf.fill_rect(Rect::from_xywh(pr.left + 1, pr.top + 1, pr.width() - 2, 22), BG_TOOLBAR);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        pr.left + 10,
        pr.top + 4,
        "REDACTED REQUEST ENVELOPE PREVIEW (API KEY ALWAYS MASKED)",
        EMERALD,
        Rect::from_xywh(pr.left + 6, pr.top, pr.width() - 12, 22),
    );
    let env_txt = build_redacted_envelope_preview(&state.pipeline, prof);
    let clip = Rect::new(pr.left + 8, pr.top + 26, pr.right - 8, pr.bottom - 6);
    let mut ly = pr.top + 28;
    for line in wrap_lines(&env_txt, 84) {
        if ly + 15 > clip.bottom {
            break;
        }
        let col = if line.contains("Authorization:") || line.contains("api-key:") || line.contains("api_key_masked") {
            EMERALD
        } else if line.starts_with("POST ") {
            AMBER
        } else {
            TEXT_CODE
        };
        fonts::draw_text(surf, font, Weight::Regular, 12, pr.left + 10, ly, &line, col, clip);
        ly += 15;
    }
}

fn draw_status_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &CraftState,
    lay: &Layout,
) {
    surf.fill_rect(lay.status_bar, BG_TOOLBAR);
    surf.fill_rect(
        Rect::from_xywh(lay.status_bar.left, lay.status_bar.top, lay.status_bar.width(), 1),
        BORDER_SUBTLE,
    );

    let msg = truncate_ellipsis(&state.status_text, 82);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        lay.status_left.left,
        lay.status_left.top + 2,
        &msg,
        if state.status_err { ROSE } else { TEXT_SECONDARY },
        lay.status_left,
    );

    let right_badge = format!(
        "{} | Zero-Leak | ~{}t",
        state.active_provider.short_name(),
        state.estimated_tokens
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        lay.status_right.left,
        lay.status_right.top + 2,
        &right_badge,
        EMERALD,
        lay.status_right,
    );
}
