//! Dark-glass `uitk` studio renderer for EffectStudio Pro (`#![cfg(target_os = "none")]`).
//!
//! Renders the 2-row transport/export & layer/keyframe toolbar, live 16:9 interactive VFX
//! canvas viewport with broadcast HUD, keyframe diamond timeline with glowing playhead needle,
//! 3-tab right inspector (Transform / VFX Stack / Project), and bottom status bar.

#![cfg(target_os = "none")]

use alloc::format;
use alloc::string::String;

use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::RgbaImage;
use uitk::{fonts, fonts::Weight, theme, widgets, GuiClient, ShmWindow};

use crate::engine::{
    AppState, FocusArea, Hit, InspectorTab, LayerVfxKind, Layout, PropField, FILES_VISIBLE,
    LAYER_PALETTE, TIMELINE_VISIBLE,
};

struct Palette {
    panel: Color,
    raised: Color,
    inset: Color,
    line: Color,
    text: Color,
    muted: Color,
    accent: Color,
    accent_bg: Color,
    selection: Color,
    emerald: Color,
    amber: Color,
    violet: Color,
    danger: Color,
}

fn palette() -> Palette {
    Palette {
        panel: theme::WIN_SURFACE,
        raised: theme::BTN_BG,
        inset: theme::INPUT_BG,
        line: theme::BTN_BORDER,
        text: theme::TEXT_PRIMARY,
        muted: theme::TEXT_MUTED,
        accent: theme::ACCENT,
        accent_bg: Color::rgb(26, 78, 138),
        selection: theme::SELECTION_BG,
        emerald: theme::SUCCESS,
        amber: theme::AMBER,
        violet: theme::VIOLET,
        danger: theme::DANGER,
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars || max_chars < 3 {
        return String::from(s);
    }
    let mut out = String::new();
    for ch in s.chars().take(max_chars - 2) {
        out.push(ch);
    }
    out.push_str("..");
    out
}

#[allow(clippy::too_many_arguments)]
fn draw_button(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    active: bool,
    hovered: bool,
    primary: bool,
    enabled: bool,
    pal: &Palette,
) {
    let (bg, border, fg) = if !enabled {
        (pal.inset, Color::rgb(40, 52, 70), Color::rgb(92, 108, 130))
    } else if primary {
        (
            if hovered { Color::rgb(38, 104, 178) } else { pal.accent_bg },
            pal.accent,
            Color::rgb(245, 250, 255),
        )
    } else if active {
        (pal.selection, pal.accent, pal.text)
    } else if hovered {
        (Color::rgb(44, 60, 86), pal.accent, pal.text)
    } else {
        (pal.raised, pal.line, pal.text)
    };
    surf.fill_rounded_rect(rect, 4, bg);
    surf.draw_rounded_outline(rect, 4, border);
    let tw = fonts::text_width(Weight::Bold, 11, label);
    let tx = rect.left + ((rect.width() - tw) / 2).max(2);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, Weight::Bold, 11, tx, ty, label, fg, rect);
}

/// Draw a crisp rotated diamond marker (`◆`) on the timeline at `(cx, cy)` with radius `r`.
fn draw_diamond(surf: &mut SurfaceMut<'_>, cx: i32, cy: i32, r: i32, fill: Color, border: Color, clip: Rect) {
    for dy in -r..=r {
        let py = cy + dy;
        if py < clip.top || py >= clip.bottom {
            continue;
        }
        let span = r - dy.abs();
        for dx in -span..=span {
            let px = cx + dx;
            if px < clip.left || px >= clip.right {
                continue;
            }
            let is_edge = dx.abs() == span;
            surf.put_rgb(px, py, if is_edge { border } else { fill });
        }
    }
}

/// Blit an `RgbaImage` cleanly into `dst` (exact 2x nearest scaling for 240x135 -> 480x270).
fn blit_preview(surf: &mut SurfaceMut<'_>, img: &RgbaImage, dst: Rect, clip: Rect) {
    let area = dst.intersect(clip).intersect(surf.bounds());
    if area.is_empty() || dst.width() <= 0 || dst.height() <= 0 || img.width == 0 || img.height == 0 {
        return;
    }
    let dw = dst.width() as usize;
    let dh = dst.height() as usize;
    let sw = img.width as usize;
    let sh = img.height as usize;

    for y in area.top..area.bottom {
        let sy = (((y - dst.top) as usize) * sh / dh).min(sh - 1);
        let srow = sy * sw;
        for x in area.left..area.right {
            let sx = (((x - dst.left) as usize) * sw / dw).min(sw - 1);
            let (r, g, b, _) = RgbaImage::unpack(img.pixels[srow + sx]);
            surf.put_rgb(x, y, Color::rgb(r, g, b));
        }
    }
}

pub fn draw_app(
    client: &mut GuiClient,
    win: &mut ShmWindow,
    font: &Font8x16<'_>,
    state: &AppState,
    l: &Layout,
    hovered: Option<Hit>,
) {
    let pal = palette();
    let active = state.comp.active();
    let n_layers = state.comp.layers.len();

    let mut surf = client.surface_mut(win);
    widgets::draw_window_frame(&mut surf, font, "EffectStudio Pro", win.active, true);

    // ------------------------------------------------------------------------
    // Row 1: Main Transport & Export Toolbar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.toolbar, 6, pal.panel);
    surf.draw_rounded_outline(l.toolbar, 6, pal.line);

    draw_button(&mut surf, font, l.btn_new, "New", false, hovered == Some(Hit::NewComp), false, true, &pal);
    draw_button(&mut surf, font, l.btn_save, "Save", false, hovered == Some(Hit::SaveEcomp), false, true, &pal);
    draw_button(&mut surf, font, l.btn_load, "Load", false, hovered == Some(Hit::LoadEcomp), false, true, &pal);
    draw_button(&mut surf, font, l.btn_demo, "Demo", false, hovered == Some(Hit::ResetDemo), false, true, &pal);

    draw_button(&mut surf, font, l.btn_exp_gif, "Exp GIF", false, hovered == Some(Hit::ExportGif), true, true, &pal);
    draw_button(&mut surf, font, l.btn_exp_png, "Exp PNG", false, hovered == Some(Hit::ExportPng), false, true, &pal);
    draw_button(&mut surf, font, l.btn_exp_strip, "Exp Strip", false, hovered == Some(Hit::ExportStrip), false, true, &pal);

    draw_button(&mut surf, font, l.btn_undo, "Undo", false, hovered == Some(Hit::Undo), false, state.comp.undo_len() > 0, &pal);
    draw_button(&mut surf, font, l.btn_redo, "Redo", false, hovered == Some(Hit::Redo), false, state.comp.redo_len() > 0, &pal);

    draw_button(&mut surf, font, l.btn_start, "|<", false, hovered == Some(Hit::TransportStart), false, true, &pal);
    draw_button(&mut surf, font, l.btn_prev, "<", false, hovered == Some(Hit::TransportPrev), false, true, &pal);
    draw_button(
        &mut surf,
        font,
        l.btn_play,
        if state.playing { "Pause" } else { "Play" },
        state.playing,
        hovered == Some(Hit::TransportPlay),
        false,
        true,
        &pal,
    );
    draw_button(&mut surf, font, l.btn_next, ">", false, hovered == Some(Hit::TransportNext), false, true, &pal);

    let fps_lbl = format!("{} FPS", state.comp.fps);
    draw_button(&mut surf, font, l.btn_fps, &fps_lbl, false, hovered == Some(Hit::CycleFps), false, true, &pal);

    surf.fill_rounded_rect(l.info_pill, 4, pal.inset);
    surf.draw_rounded_outline(l.info_pill, 4, pal.line);
    let info = format!("F{:02}/{} {}x{}", state.comp.playhead + 1, state.comp.frames, state.comp.width, state.comp.height);
    let iw = fonts::text_width(Weight::Bold, 10, &info);
    fonts::draw_text(
        &mut surf,
        font,
        Weight::Bold,
        10,
        l.info_pill.left + ((l.info_pill.width() - iw) / 2).max(2),
        l.info_pill.top + 4,
        &info,
        pal.accent,
        l.info_pill,
    );

    // ------------------------------------------------------------------------
    // Row 2: Layer Creation & Keyframe Quick Strip
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.strip_bar, 6, pal.panel);
    surf.draw_rounded_outline(l.strip_bar, 6, pal.line);

    for &(kind, rect) in &l.add_layer_btns {
        draw_button(
            &mut surf,
            font,
            rect,
            kind.add_short(),
            false,
            hovered == Some(Hit::AddLayer(kind)),
            false,
            n_layers < crate::comp::MAX_LAYERS,
            &pal,
        );
    }
    draw_button(&mut surf, font, l.btn_layer_dup, "Dup", false, hovered == Some(Hit::LayerDup), false, n_layers < crate::comp::MAX_LAYERS, &pal);
    draw_button(&mut surf, font, l.btn_layer_up, "Up", false, hovered == Some(Hit::LayerUp), false, state.comp.active_layer + 1 < n_layers, &pal);
    draw_button(&mut surf, font, l.btn_layer_down, "Dn", false, hovered == Some(Hit::LayerDown), false, state.comp.active_layer > 0, &pal);
    draw_button(&mut surf, font, l.btn_layer_mute, "Mute", active.muted, hovered == Some(Hit::LayerMute), false, true, &pal);
    draw_button(&mut surf, font, l.btn_layer_solo, "Solo", active.solo, hovered == Some(Hit::LayerSolo), false, true, &pal);
    draw_button(&mut surf, font, l.btn_layer_del, "Del", false, hovered == Some(Hit::LayerDel), false, n_layers > 1, &pal);

    let has_key = active.has_keyframe_at(state.comp.playhead);
    draw_button(&mut surf, font, l.btn_key_add, "+Key (K)", has_key, hovered == Some(Hit::KeyAdd), false, true, &pal);
    draw_button(&mut surf, font, l.btn_key_del, "-Key", false, hovered == Some(Hit::KeyDel), false, has_key && active.keyframes.len() > 1, &pal);
    let ease_lbl = format!("Ease: {}", state.comp.default_easing.label());
    draw_button(&mut surf, font, l.btn_easing, &ease_lbl, false, hovered == Some(Hit::CycleEasing), false, true, &pal);

    // ------------------------------------------------------------------------
    // Live Interactive 16:9 Motion Graphics Canvas Viewport
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.viewport, 6, Color::rgb(9, 13, 22));
    blit_preview(&mut surf, &state.preview, l.comp_display, l.viewport);
    surf.draw_rect_outline(l.comp_display, Color::rgb(70, 96, 136), 1);

    // Subtle broadcast corner ticks around viewport display frame
    let tc = pal.accent;
    let d = l.comp_display;
    surf.fill_rect(Rect::from_xywh(d.left - 3, d.top - 3, 10, 2), tc);
    surf.fill_rect(Rect::from_xywh(d.left - 3, d.top - 3, 2, 10), tc);
    surf.fill_rect(Rect::from_xywh(d.right - 7, d.top - 3, 10, 2), tc);
    surf.fill_rect(Rect::from_xywh(d.right + 1, d.top - 3, 2, 10), tc);
    surf.fill_rect(Rect::from_xywh(d.left - 3, d.bottom + 1, 10, 2), tc);
    surf.fill_rect(Rect::from_xywh(d.left - 3, d.bottom - 7, 2, 10), tc);
    surf.fill_rect(Rect::from_xywh(d.right - 7, d.bottom + 1, 10, 2), tc);
    surf.fill_rect(Rect::from_xywh(d.right + 1, d.bottom - 7, 2, 10), tc);

    // Top-left floating HUD badge (Active layer & Timecode), cleanly inset inside comp_display
    let sec = (state.comp.playhead as u32) / (state.comp.fps.max(1) as u32);
    let rem_f = (state.comp.playhead as u32) % (state.comp.fps.max(1) as u32);
    let hud = format!(
        "00:{:02}:{:02} | {} ({})",
        sec,
        rem_f,
        truncate_chars(&active.name, 16),
        active.blend_mode.short_label()
    );
    let hw = fonts::text_width(Weight::Bold, 11, &hud);
    let hud_pill = Rect::from_xywh(d.left + 12, d.top + 10, (hw + 14).min(270), 20);
    surf.fill_rounded_rect_alpha(hud_pill, 4, Color::rgb(10, 14, 24), 210);
    surf.draw_rounded_outline(hud_pill, 4, Color::rgb(62, 84, 118));
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, hud_pill.left + 7, hud_pill.top + 2, &hud, pal.text, hud_pill);

    // Top-right VFX active count badge, symmetrically inset inside comp_display
    let vfx_badge = format!("VFX Active: {}/7", state.comp.vfx.enabled_count());
    let vw = fonts::text_width(Weight::Bold, 11, &vfx_badge);
    let vfx_pill = Rect::from_xywh(d.right - vw - 26, d.top + 10, vw + 14, 20);
    surf.fill_rounded_rect_alpha(vfx_pill, 4, Color::rgb(10, 14, 24), 210);
    surf.draw_rounded_outline(vfx_pill, 4, pal.violet);
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, vfx_pill.left + 7, vfx_pill.top + 2, &vfx_badge, pal.violet, vfx_pill);

    surf.draw_rounded_outline(
        l.viewport,
        6,
        if state.focus == FocusArea::Canvas { pal.accent } else { pal.line },
    );

    // ------------------------------------------------------------------------
    // Keyframe Diamond Timeline
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.timeline_panel, 6, pal.panel);
    surf.draw_rounded_outline(l.timeline_panel, 6, pal.line);

    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 16, 413, "LAYERS / TIMELINE", pal.accent, l.timeline_panel);
    surf.fill_rounded_rect(l.timeline_ruler, 4, pal.inset);
    surf.draw_rounded_outline(l.timeline_ruler, 4, Color::rgb(46, 62, 88));

    // Frame ruler ticks (every 6 frames)
    let frames = state.comp.frames.max(1);
    for f in (0..frames).step_by(6) {
        let tx = state.frame_to_x(f, l.timeline_ruler);
        surf.fill_rect(Rect::from_xywh(tx, l.timeline_ruler.bottom - 6, 1, 6), pal.muted);
        let flbl = format!("{}", f + 1);
        fonts::draw_text(&mut surf, font, Weight::Regular, 10, tx + 2, l.timeline_ruler.top + 2, &flbl, pal.muted, l.timeline_ruler);
    }

    // Layer rows & keyframe diamonds
    for slot in 0..TIMELINE_VISIBLE {
        let Some(idx) = state.layer_index_for_slot(slot) else {
            break;
        };
        let layer = &state.comp.layers[idx];
        let row = l.timeline_rows[slot];
        let lane = l.timeline_lanes[slot];
        let is_sel = idx == state.comp.active_layer;
        let is_hov = hovered == Some(Hit::TimelineRow(slot));

        let row_bg = if is_sel {
            pal.selection
        } else if is_hov {
            Color::rgb(32, 44, 66)
        } else {
            Color::rgb(17, 23, 36)
        };
        surf.fill_rounded_rect(row, 4, row_bg);
        surf.draw_rounded_outline(row, 4, if is_sel { pal.accent } else { Color::rgb(40, 52, 74) });

        // Left track swatch + name + mute/solo flags
        let (lr, lg, lb, _) = RgbaImage::unpack(layer.color);
        surf.fill_rounded_rect(Rect::from_xywh(row.left + 4, row.top + 5, 8, 14), 2, Color::rgb(lr, lg, lb));
        let tag = if layer.muted {
            " [M]"
        } else if layer.solo {
            " [S]"
        } else {
            ""
        };
        let tname = format!("{}{}", truncate_chars(&layer.name, 20), tag);
        let name_col = if layer.muted { pal.muted } else if layer.solo { pal.amber } else { pal.text };
        fonts::draw_text(
            &mut surf,
            font,
            if is_sel { Weight::Bold } else { Weight::Regular },
            11,
            row.left + 16,
            row.top + 4,
            &tname,
            name_col,
            Rect::new(row.left + 14, row.top, lane.left - 2, row.bottom),
        );

        // Right keyframe lane span bar + diamonds
        surf.fill_rounded_rect(lane, 3, Color::rgb(12, 17, 28));
        if let (Some(first_k), Some(last_k)) = (layer.keyframes.first(), layer.keyframes.last()) {
            let x0 = state.frame_to_x(first_k.frame, lane);
            let x1 = state.frame_to_x(last_k.frame, lane).max(x0 + 4);
            let bar_col = if layer.muted {
                Color::rgb(44, 52, 68)
            } else if is_sel {
                Color::rgb(30, 88, 144)
            } else {
                Color::rgb(26, 56, 92)
            };
            surf.fill_rounded_rect(Rect::new(x0, lane.top + 8, x1, lane.bottom - 8), 2, bar_col);
        }
        let cy = lane.top + lane.height() / 2;
        for kf in &layer.keyframes {
            let kx = state.frame_to_x(kf.frame, lane);
            let at_head = kf.frame == state.comp.playhead;
            let fill = if at_head {
                Color::rgb(255, 255, 255)
            } else if is_sel {
                pal.amber
            } else {
                pal.accent
            };
            draw_diamond(&mut surf, kx, cy, 5, fill, Color::rgb(10, 14, 24), lane);
        }
    }

    // Playhead vertical glowing needle across ruler + all tracks
    let ph_x = state.frame_to_x(state.comp.playhead, l.timeline_ruler);
    surf.fill_rect(Rect::from_xywh(ph_x - 1, l.timeline_ruler.top, 2, 152), pal.danger);
    draw_diamond(&mut surf, ph_x, l.timeline_ruler.top + 6, 5, pal.danger, Color::rgb(255, 255, 255), l.timeline_panel);

    // ------------------------------------------------------------------------
    // Right Inspector Panel
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.sidebar, 6, pal.panel);
    surf.draw_rounded_outline(l.sidebar, 6, pal.line);

    draw_button(&mut surf, font, l.tab_transform, "Transform", state.inspector_tab == InspectorTab::Transform, hovered == Some(Hit::TabTransform), false, true, &pal);
    draw_button(&mut surf, font, l.tab_vfx, "VFX Stack", state.inspector_tab == InspectorTab::VfxStack, hovered == Some(Hit::TabVfx), false, true, &pal);
    draw_button(&mut surf, font, l.tab_project, "Project", state.inspector_tab == InspectorTab::Project, hovered == Some(Hit::TabProject), false, true, &pal);

    match state.inspector_tab {
        InspectorTab::Transform => draw_transform_tab(&mut surf, font, state, l, hovered, &pal),
        InspectorTab::VfxStack => draw_vfx_tab(&mut surf, font, state, l, hovered, &pal),
        InspectorTab::Project => draw_project_tab(&mut surf, font, state, l, hovered, &pal),
    }

    // Persistent Filename bar
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 634, 539, "File:", pal.muted, l.sidebar);
    surf.fill_rounded_rect(l.filename_box, 4, pal.inset);
    surf.draw_rounded_outline(
        l.filename_box,
        4,
        if state.focus == FocusArea::Filename { pal.accent } else { pal.line },
    );
    let disp_fn = if state.focus == FocusArea::Filename {
        format!("{}|", truncate_chars(&state.filename, 20))
    } else {
        truncate_chars(&state.filename, 22)
    };
    fonts::draw_text(&mut surf, font, Weight::Regular, 12, l.filename_box.left + 6, l.filename_box.top + 5, &disp_fn, pal.text, l.filename_box);

    // ------------------------------------------------------------------------
    // Bottom Status Bar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.status_bar, 5, pal.inset);
    surf.draw_rounded_outline(l.status_bar, 5, pal.line);
    let hints = "Space:Play  K:Key  <-/->:Step  ^Z/^Y  ^S:Save  ^G:GIF";
    let hw = fonts::text_width(Weight::Regular, 11, hints);
    let left_clip = Rect::new(
        l.status_bar.left + 8,
        l.status_bar.top,
        (l.status_bar.right - hw - 14).max(l.status_bar.left + 40),
        l.status_bar.bottom,
    );
    let st_line = format!("{}  (Undo:{})", state.status, state.comp.undo_len());
    fonts::draw_text(&mut surf, font, Weight::Regular, 11, l.status_bar.left + 8, l.status_bar.top + 4, &st_line, pal.text, left_clip);
    fonts::draw_text(&mut surf, font, Weight::Regular, 11, l.status_bar.right - hw - 8, l.status_bar.top + 4, hints, pal.muted, l.status_bar);

    drop(surf);
    let _ = client.commit_full(win);
}

fn draw_transform_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    l: &Layout,
    hovered: Option<Hit>,
    pal: &Palette,
) {
    let active = state.comp.active();
    let xf = active.evaluate(state.comp.playhead);

    let blend_lbl = format!("Blend: {} ({})", active.blend_mode.label(), active.kind.label());
    draw_button(surf, font, l.btn_blend, &blend_lbl, false, hovered == Some(Hit::BlendCycle), false, true, pal);

    for &(field, row, dec_r, inc_r) in &l.prop_rows {
        let val = match field {
            PropField::PosX => format!("{:+} px", xf.pos_x),
            PropField::PosY => format!("{:+} px", xf.pos_y),
            PropField::Scale => format!("{}%", xf.scale),
            PropField::Rotation => format!("{} deg", xf.rotation),
            PropField::Opacity => format!("{}%", xf.opacity),
        };
        surf.fill_rounded_rect(row, 4, pal.inset);
        surf.draw_rounded_outline(row, 4, Color::rgb(42, 54, 76));
        fonts::draw_text(surf, font, Weight::Bold, 11, row.left + 6, row.top + 6, field.label(), pal.muted, row);
        fonts::draw_text(surf, font, Weight::Bold, 11, row.left + 84, row.top + 6, &val, pal.text, row);
        draw_button(surf, font, dec_r, "-", false, hovered == Some(Hit::PropDec(field)), false, true, pal);
        draw_button(surf, font, inc_r, "+", false, hovered == Some(Hit::PropInc(field)), false, true, pal);
    }

    // Keyframe summary card
    surf.fill_rounded_rect(l.key_info_box, 4, pal.inset);
    surf.draw_rounded_outline(l.key_info_box, 4, pal.line);
    let is_keyed = active.has_keyframe_at(state.comp.playhead);
    let kline1 = format!(
        "Keys: {}  |  @F{:02}: {}",
        active.keyframes.len(),
        state.comp.playhead + 1,
        if is_keyed { "KEYED" } else { "INTERP" }
    );
    let kline2 = format!("Curve: {}", xf.easing.label());
    fonts::draw_text(surf, font, Weight::Bold, 11, l.key_info_box.left + 8, l.key_info_box.top + 3, &kline1, if is_keyed { pal.amber } else { pal.text }, l.key_info_box);
    fonts::draw_text(surf, font, Weight::Regular, 10, l.key_info_box.left + 8, l.key_info_box.top + 19, &kline2, pal.muted, l.key_info_box);

    // Per-Layer VFX Overrides
    fonts::draw_text(surf, font, Weight::Bold, 11, 636, 392, "PER-LAYER VFX", pal.accent, l.sidebar);
    for &(lv, rect) in &l.layer_vfx_btns {
        let on = match lv {
            LayerVfxKind::Bloom => active.vfx.bloom,
            LayerVfxKind::Chromatic => active.vfx.chromatic,
            LayerVfxKind::Blur => active.vfx.blur,
            LayerVfxKind::Wave => active.vfx.wave,
        };
        let lbl = format!("{}: {}", lv.short_label(), if on { "ON" } else { "OFF" });
        draw_button(surf, font, rect, &lbl, on, hovered == Some(Hit::LayerVfxToggle(lv)), false, true, pal);
    }

    // Layer Color Theme Swatches
    fonts::draw_text(surf, font, Weight::Bold, 11, 636, 478, "LAYER COLOR THEME", pal.accent, l.sidebar);
    for (i, &sw) in l.color_swatches.iter().enumerate() {
        let (c, a) = LAYER_PALETTE[i];
        let (r, g, b, _) = RgbaImage::unpack(c);
        let (ar, ag, ab, _) = RgbaImage::unpack(a);
        surf.fill_rounded_rect(sw, 4, Color::rgb(r, g, b));
        surf.fill_rect(Rect::from_xywh(sw.left + sw.width() / 2, sw.top + 2, sw.width() / 2 - 2, sw.height() - 4), Color::rgb(ar, ag, ab));
        let sel = active.color == c || hovered == Some(Hit::LayerColor(i));
        surf.draw_rounded_outline(sw, 4, if sel { Color::rgb(255, 255, 255) } else { pal.line });
    }
}

fn draw_vfx_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    l: &Layout,
    hovered: Option<Hit>,
    pal: &Palette,
) {
    draw_button(surf, font, l.btn_vfx_reset, "VFX Reset", false, hovered == Some(Hit::VfxReset), false, true, pal);
    draw_button(surf, font, l.btn_vfx_preset, "Cyber CRT", false, hovered == Some(Hit::VfxPreset), true, true, pal);

    for &(kind, card, tog_r, dec_r, inc_r) in &l.vfx_rows {
        let slot = state.comp.vfx.slot(kind);
        surf.fill_rounded_rect(card, 4, pal.inset);
        surf.draw_rounded_outline(card, 4, if slot.enabled { pal.accent } else { Color::rgb(42, 54, 76) });

        draw_button(
            surf,
            font,
            tog_r,
            kind.short_label(),
            slot.enabled,
            hovered == Some(Hit::VfxToggle(kind)),
            false,
            true,
            pal,
        );

        let pct = format!("{}%", slot.intensity);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            11,
            tog_r.right + 12,
            card.top + 6,
            &pct,
            if slot.enabled { pal.emerald } else { pal.muted },
            card,
        );
        // Mini intensity bar
        let bar_bg = Rect::from_xywh(tog_r.right + 6, card.bottom - 13, 58, 6);
        surf.fill_rounded_rect(bar_bg, 2, Color::rgb(26, 36, 54));
        let fill_w = ((bar_bg.width() * slot.intensity as i32) / 100).clamp(0, bar_bg.width());
        if fill_w > 0 {
            surf.fill_rounded_rect(
                Rect::from_xywh(bar_bg.left, bar_bg.top, fill_w, bar_bg.height()),
                2,
                if slot.enabled { pal.accent } else { pal.muted },
            );
        }

        draw_button(surf, font, dec_r, "-", false, hovered == Some(Hit::VfxDec(kind)), false, slot.intensity > 0, pal);
        draw_button(surf, font, inc_r, "+", false, hovered == Some(Hit::VfxInc(kind)), false, slot.intensity < 100, pal);
    }
}

fn draw_project_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    l: &Layout,
    hovered: Option<Hit>,
    pal: &Palette,
) {
    draw_button(surf, font, l.btn_proj_save, "Save .ecomp", false, hovered == Some(Hit::SaveEcomp), false, true, pal);
    draw_button(surf, font, l.btn_proj_load, "Load .ecomp", false, hovered == Some(Hit::LoadEcomp), false, true, pal);
    draw_button(surf, font, l.btn_proj_gif, "Render Animated GIF89a", false, hovered == Some(Hit::ExportGif), true, true, pal);
    draw_button(surf, font, l.btn_proj_png, "Frame PNG", false, hovered == Some(Hit::ExportPng), false, true, pal);
    draw_button(surf, font, l.btn_proj_strip, "Sprite Strip", false, hovered == Some(Hit::ExportStrip), false, true, pal);

    fonts::draw_text(surf, font, Weight::Bold, 11, 636, 248, "FILES (/home)", pal.accent, l.sidebar);
    draw_button(surf, font, l.btn_refresh_files, "Scan", false, hovered == Some(Hit::RefreshFiles), false, true, pal);

    surf.fill_rounded_rect(l.file_list_rect, 5, pal.inset);
    surf.draw_rounded_outline(l.file_list_rect, 5, pal.line);

    if state.home_files.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            11,
            l.file_list_rect.left + 10,
            l.file_list_rect.top + 14,
            "No .ecomp/.gif/.png in /home",
            pal.muted,
            l.file_list_rect,
        );
    } else {
        for slot in 0..FILES_VISIBLE {
            let idx = state.file_scroll + slot;
            let Some(entry) = state.home_files.get(idx) else {
                break;
            };
            let row = l.file_rows[slot];
            let is_hov = hovered == Some(Hit::FileRow(slot));
            surf.fill_rounded_rect(row, 4, if is_hov { pal.selection } else { Color::rgb(18, 24, 38) });
            surf.draw_rounded_outline(row, 4, if is_hov { pal.accent } else { Color::rgb(38, 50, 72) });
            let bcol = match entry.badge {
                "ECOMP" => pal.accent,
                "GIF" => pal.violet,
                "PNG" => pal.emerald,
                _ => pal.muted,
            };
            fonts::draw_text(surf, font, Weight::Bold, 10, row.left + 6, row.top + 4, entry.badge, bcol, row);
            let name = truncate_chars(&entry.name, 19);
            fonts::draw_text(surf, font, Weight::Regular, 11, row.left + 52, row.top + 3, &name, pal.text, row);
            let sz = format!("{} B", entry.size);
            fonts::draw_text(surf, font, Weight::Regular, 10, row.left + 52, row.top + 19, &sz, pal.muted, row);
        }
    }
}
