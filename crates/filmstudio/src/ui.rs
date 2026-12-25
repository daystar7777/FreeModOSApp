//! Zero-float dark-glass `uitk` studio renderer for FilmStudio Pro.
//!
//! Renders the studio toolbar, live 16:9 composite preview monitor with SMPTE timecode & VU meter,
//! transport & razor/trim bar, Color Grading / Transition / Add Clip inspector,
//! and 3-track nonlinear timeline (`V2`, `V1`, `A1` with live procedural audio waveform bars
//! and interactive playhead scrubber needle).

#![cfg(target_os = "none")]

use alloc::format;
use alloc::string::String;

use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::RgbaImage;
use uitk::{fonts, fonts::Weight, theme, widgets, GuiClient, ShmWindow};

use crate::engine::{AppState, FocusArea, Hit, Layout};
use crate::render::compute_clip_waveform;
use crate::timeline::{unpack_argb, GradeField, TrackId, TransitionKind, FRAME_H, FRAME_W};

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
        danger: Color::rgb(239, 68, 68),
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
            if hovered {
                Color::rgb(38, 104, 178)
            } else {
                pal.accent_bg
            },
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

fn blit_preview(surf: &mut SurfaceMut<'_>, img: &RgbaImage, dst: Rect) {
    let area = dst.intersect(surf.bounds());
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
            let (r, g, b, _) = unpack_argb(img.pixels[srow + sx]);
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
    let tl = &state.timeline;
    let total = tl.total_frames();
    let sel = tl.selected();

    let mut surf = client.surface_mut(win);
    widgets::draw_window_frame(&mut surf, font, "FilmStudio Pro", win.active, true);

    // ------------------------------------------------------------------------
    // Row 1: Studio Toolbar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.toolbar, 6, pal.panel);
    surf.draw_rounded_outline(l.toolbar, 6, pal.line);

    draw_button(&mut surf, font, l.btn_new, "New", false, hovered == Some(Hit::NewProject), false, true, &pal);
    draw_button(&mut surf, font, l.btn_save, "Save", false, hovered == Some(Hit::SaveProject), false, true, &pal);
    draw_button(&mut surf, font, l.btn_load, "Load", false, hovered == Some(Hit::LoadProject), false, true, &pal);

    draw_button(&mut surf, font, l.btn_exp_gif, "Exp GIF", false, hovered == Some(Hit::ExportGif), true, true, &pal);
    draw_button(&mut surf, font, l.btn_exp_wav, "Exp WAV", false, hovered == Some(Hit::ExportWav), false, true, &pal);
    draw_button(&mut surf, font, l.btn_exp_png, "Exp PNG", false, hovered == Some(Hit::ExportPng), false, true, &pal);
    draw_button(&mut surf, font, l.btn_exp_pdf, "Exp PDF", false, hovered == Some(Hit::ExportPdf), false, true, &pal);

    draw_button(&mut surf, font, l.btn_undo, "Undo", false, hovered == Some(Hit::Undo), false, tl.undo_len() > 0, &pal);
    draw_button(&mut surf, font, l.btn_redo, "Redo", false, hovered == Some(Hit::Redo), false, tl.redo_len() > 0, &pal);
    draw_button(&mut surf, font, l.btn_demo, "Demo", false, hovered == Some(Hit::ResetDemo), false, true, &pal);

    // Filename box
    surf.fill_rounded_rect(l.filename_box, 4, pal.inset);
    surf.draw_rounded_outline(
        l.filename_box,
        4,
        if state.focus == FocusArea::Filename { pal.accent } else { pal.line },
    );
    let fn_disp = if state.focus == FocusArea::Filename {
        format!("{}.fproj|", truncate_chars(&state.filename, 14))
    } else {
        format!("{}.fproj", truncate_chars(&state.filename, 15))
    };
    fonts::draw_text(
        &mut surf,
        font,
        Weight::Regular,
        11,
        l.filename_box.left + 6,
        l.filename_box.top + 4,
        &fn_disp,
        pal.text,
        l.filename_box,
    );

    // Info pill
    surf.fill_rounded_rect(l.info_pill, 4, pal.inset);
    surf.draw_rounded_outline(l.info_pill, 4, pal.line);
    let info = format!("{}x{} | {}FPS", FRAME_W, FRAME_H, tl.fps);
    let iw = fonts::text_width(Weight::Bold, 11, &info);
    fonts::draw_text(
        &mut surf,
        font,
        Weight::Bold,
        11,
        l.info_pill.left + ((l.info_pill.width() - iw) / 2).max(4),
        l.info_pill.top + 4,
        &info,
        pal.accent,
        l.info_pill,
    );

    // ------------------------------------------------------------------------
    // Middle Left: Live Composite Preview Monitor + Transport Bar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.monitor_panel, 6, pal.panel);
    surf.draw_rounded_outline(l.monitor_panel, 6, pal.line);

    let badge = if let Some(c) = sel {
        format!(
            "CLIP: {} [{}] ({}f)",
            truncate_chars(&c.name, 16),
            c.track.code(),
            c.duration
        )
    } else {
        String::from("PROGRAM MONITOR")
    };
    fonts::draw_text(
        &mut surf,
        font,
        Weight::Bold,
        11,
        16,
        79,
        &badge,
        pal.text,
        Rect::new(14, 74, 312, 98),
    );

    // Timecode readout pill + mini VU bar
    surf.fill_rounded_rect(l.timecode_pill, 4, pal.inset);
    surf.draw_rounded_outline(
        l.timecode_pill,
        4,
        if state.playing { pal.emerald } else { pal.line },
    );
    let tc_str = tl.format_timecode_fps(tl.playhead);
    fonts::draw_text(
        &mut surf,
        font,
        Weight::Bold,
        11,
        l.timecode_pill.left + 8,
        l.timecode_pill.top + 3,
        &tc_str,
        if state.playing { pal.emerald } else { pal.accent },
        l.timecode_pill,
    );
    // Live audio VU meter bar inside right side of timecode pill
    let vu_bg = Rect::new(l.timecode_pill.right - 56, l.timecode_pill.top + 6, l.timecode_pill.right - 6, l.timecode_pill.bottom - 6);
    surf.fill_rounded_rect(vu_bg, 2, Color::rgb(18, 24, 36));
    let vu_w = ((state.audio_level as i32) * vu_bg.width()) / 100;
    if vu_w > 0 {
        let vu_col = if state.audio_level > 82 {
            pal.amber
        } else {
            pal.emerald
        };
        surf.fill_rect(Rect::new(vu_bg.left, vu_bg.top, vu_bg.left + vu_w, vu_bg.bottom), vu_col);
    }

    // Cinema monitor backdrop & 16:9 preview viewport
    let monitor_well = Rect::new(14, 98, 546, 334);
    surf.fill_rounded_rect(monitor_well, 5, Color::rgb(8, 11, 18));
    blit_preview(&mut surf, &state.preview, l.preview_viewport);
    surf.draw_rect_outline(l.preview_viewport, Color::rgb(70, 92, 128), 1);

    // Subtle grade badge in top-right of monitor well
    if !tl.grade.is_identity() {
        let gp = format!("LUT: {}", tl.grade.preset.short_label());
        let gpill = Rect::new(452, 102, 540, 120);
        surf.fill_rounded_rect_alpha(gpill, 3, Color::rgb(10, 14, 24), 210);
        surf.draw_rounded_outline(gpill, 3, pal.amber);
        fonts::draw_text(&mut surf, font, Weight::Bold, 10, gpill.left + 6, gpill.top + 2, &gp, pal.amber, gpill);
    }

    // Transport & Edit Bar
    draw_button(&mut surf, font, l.btn_start, "|<", false, hovered == Some(Hit::JumpStart), false, tl.playhead > 0, &pal);
    draw_button(&mut surf, font, l.btn_prev, "<", false, hovered == Some(Hit::StepPrev), false, tl.playhead > 0, &pal);
    draw_button(
        &mut surf,
        font,
        l.btn_play,
        if state.playing { "Pause" } else { "Play" },
        state.playing,
        hovered == Some(Hit::PlayPause),
        true,
        true,
        &pal,
    );
    draw_button(&mut surf, font, l.btn_next, ">", false, hovered == Some(Hit::StepNext), false, tl.playhead + 1 < total, &pal);
    draw_button(&mut surf, font, l.btn_end, ">|", false, hovered == Some(Hit::JumpEnd), false, tl.playhead + 1 < total, &pal);

    draw_button(&mut surf, font, l.btn_split, "Split", false, hovered == Some(Hit::SplitClip), false, true, &pal);
    draw_button(&mut surf, font, l.btn_trim_in_dec, "In-", false, hovered == Some(Hit::TrimInDec), false, sel.is_some(), &pal);
    draw_button(&mut surf, font, l.btn_trim_in_inc, "In+", false, hovered == Some(Hit::TrimInInc), false, sel.is_some(), &pal);
    draw_button(&mut surf, font, l.btn_trim_out_dec, "Out-", false, hovered == Some(Hit::TrimOutDec), false, sel.is_some(), &pal);
    draw_button(&mut surf, font, l.btn_trim_out_inc, "Out+", false, hovered == Some(Hit::TrimOutInc), false, sel.is_some(), &pal);
    draw_button(&mut surf, font, l.btn_del_clip, "Delete", false, hovered == Some(Hit::DeleteClip), false, tl.clips.len() > 1, &pal);
    draw_button(&mut surf, font, l.btn_loop, "Loop", tl.loop_playback, hovered == Some(Hit::LoopToggle), false, true, &pal);

    // ------------------------------------------------------------------------
    // Middle Right: Color Grading + Transition + Add Clip Inspector
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.inspector_panel, 6, pal.panel);
    surf.draw_rounded_outline(l.inspector_panel, 6, pal.line);

    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 566, 79, "COLOR GRADING", pal.accent, l.inspector_panel);
    draw_button(
        &mut surf,
        font,
        l.btn_grade_reset,
        "Reset",
        false,
        hovered == Some(Hit::GradeReset),
        false,
        !tl.grade.is_identity(),
        &pal,
    );

    for &(preset, rect) in &l.grade_preset_btns {
        draw_button(
            &mut surf,
            font,
            rect,
            preset.short_label(),
            tl.grade.preset == preset,
            hovered == Some(Hit::GradePreset(preset)),
            false,
            true,
            &pal,
        );
    }

    for &(field, row, minus_r, plus_r) in &l.grade_rows {
        surf.fill_rounded_rect(row, 4, pal.inset);
        surf.draw_rounded_outline(row, 4, Color::rgb(42, 54, 76));
        fonts::draw_text(&mut surf, font, Weight::Bold, 11, row.left + 6, row.top + 2, field.short_label(), pal.muted, row);

        // Visual horizontal slider meter inside the row
        let bar = Rect::new(row.left + 84, row.top + 6, row.right - 50, row.bottom - 6);
        surf.fill_rect(bar, Color::rgb(26, 36, 54));
        let (norm_pct, centered) = match field {
            GradeField::Exposure => ((tl.grade.exposure as i32 + 100) / 2, true),
            GradeField::Contrast => ((tl.grade.contrast as i32 + 100) / 2, true),
            GradeField::Saturation => ((tl.grade.saturation as i32 + 100) / 2, true),
            GradeField::Temperature => ((tl.grade.temperature as i32 + 100) / 2, true),
            GradeField::Vignette => (tl.grade.vignette as i32, false),
        };
        let fill_x = bar.left + (norm_pct.clamp(0, 100) * bar.width()) / 100;
        if centered {
            let mid = bar.left + bar.width() / 2;
            let (x0, x1) = if fill_x >= mid { (mid, fill_x) } else { (fill_x, mid) };
            if x1 > x0 {
                surf.fill_rect(Rect::new(x0, bar.top, x1, bar.bottom), pal.accent);
            }
            surf.fill_rect(Rect::new(mid, bar.top - 1, mid + 1, bar.bottom + 1), pal.muted);
        } else if fill_x > bar.left {
            surf.fill_rect(Rect::new(bar.left, bar.top, fill_x, bar.bottom), pal.violet);
        }

        let val_s = tl.grade.field_value_string(field);
        fonts::draw_text(&mut surf, font, Weight::Bold, 11, row.right - 44, row.top + 2, &val_s, pal.text, row);

        draw_button(&mut surf, font, minus_r, "-", false, hovered == Some(Hit::GradeDec(field)), false, true, &pal);
        draw_button(&mut surf, font, plus_r, "+", false, hovered == Some(Hit::GradeInc(field)), false, true, &pal);
    }

    // Clip Transition Selector
    let tr_hdr = if let Some(c) = sel {
        format!("TRANSITION ({})", truncate_chars(&c.name, 14))
    } else {
        String::from("TRANSITION")
    };
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 566, 231, &tr_hdr, pal.accent, l.inspector_panel);
    let sel_tr = sel.map(|c| c.transition_in);
    for &(tr, rect) in &l.transition_btns {
        draw_button(
            &mut surf,
            font,
            rect,
            tr.short_label(),
            sel_tr == Some(tr),
            hovered == Some(Hit::Transition(tr)),
            false,
            sel.is_some(),
            &pal,
        );
    }

    // Add Clip Palette
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 566, 282, "ADD CLIP TO TIMELINE", pal.accent, l.inspector_panel);
    for &(preset, rect) in &l.add_clip_btns {
        draw_button(
            &mut surf,
            font,
            rect,
            preset.short_label(),
            false,
            hovered == Some(Hit::AddClip(preset)),
            false,
            true,
            &pal,
        );
    }

    // ------------------------------------------------------------------------
    // Bottom: Multi-Track Nonlinear Timeline (V2, V1, A1)
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.timeline_panel, 6, pal.panel);
    surf.draw_rounded_outline(l.timeline_panel, 6, pal.line);

    // Header cell above track labels
    surf.fill_rounded_rect(l.timeline_header, 4, pal.inset);
    surf.draw_rounded_outline(l.timeline_header, 4, pal.line);
    let f_lbl = format!("F:{}/{}", tl.playhead, total);
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, l.timeline_header.left + 8, l.timeline_header.top + 5, &f_lbl, pal.accent, l.timeline_header);

    // Timeline Ruler
    surf.fill_rounded_rect(l.timeline_ruler, 4, pal.inset);
    surf.draw_rounded_outline(l.timeline_ruler, 4, pal.line);
    let fps = (tl.fps as u32).max(1);
    let tick_step = (fps / 2).max(1);
    let mut f = 0u32;
    while f <= total {
        let tx = l.frame_to_x(f, total);
        let major = f % fps == 0;
        let tick_top = if major { l.timeline_ruler.bottom - 10 } else { l.timeline_ruler.bottom - 5 };
        surf.fill_rect(
            Rect::new(tx, tick_top, (tx + 1).min(l.timeline_ruler.right), l.timeline_ruler.bottom - 1),
            if major { pal.muted } else { Color::rgb(52, 66, 90) },
        );
        if major && tx + 34 < l.timeline_ruler.right {
            let secs = f / fps;
            let lbl = format!("00:{:02}", secs);
            let lbl_x = if f == 0 { tx + 7 } else { tx + 3 };
            fonts::draw_text(&mut surf, font, Weight::Regular, 10, lbl_x, l.timeline_ruler.top + 3, &lbl, pal.muted, l.timeline_ruler);
        }
        f += tick_step;
    }

    // Track Headers & Lanes
    let track_specs = [
        (TrackId::V2, "V2", "Overlay", l.track_v2_hdr, l.btn_toggle_v2, l.track_v2_lane, tl.v2_hidden, pal.violet),
        (TrackId::V1, "V1", "Video", l.track_v1_hdr, l.btn_toggle_v1, l.track_v1_lane, tl.v1_hidden, pal.accent),
        (TrackId::A1, "A1", "Audio", l.track_a1_hdr, l.btn_toggle_a1, l.track_a1_lane, tl.a1_muted, pal.emerald),
    ];

    for (tid, code, sub, hdr, tbtn, lane, is_off, accent_col) in track_specs {
        surf.fill_rounded_rect(hdr, 4, Color::rgb(18, 24, 38));
        surf.draw_rounded_outline(hdr, 4, pal.line);
        surf.fill_rect(Rect::new(hdr.left + 1, hdr.top + 4, hdr.left + 4, hdr.bottom - 4), accent_col);
        fonts::draw_text(&mut surf, font, Weight::Bold, 12, hdr.left + 10, hdr.top + 5, code, pal.text, hdr);
        fonts::draw_text(&mut surf, font, Weight::Regular, 10, hdr.left + 10, hdr.top + 23, sub, pal.muted, hdr);

        let toggle_lbl = match (tid, is_off) {
            (TrackId::A1, true) => "M",
            (TrackId::A1, false) => "ON",
            (_, true) => "H",
            (_, false) => "V",
        };
        draw_button(
            &mut surf,
            font,
            tbtn,
            toggle_lbl,
            !is_off,
            hovered == Some(Hit::ToggleTrack(tid)),
            false,
            true,
            &pal,
        );

        surf.fill_rounded_rect(lane, 4, Color::rgb(14, 18, 28));
        surf.draw_rounded_outline(lane, 4, Color::rgb(38, 48, 68));
    }

    // Draw Clips on all 3 lanes
    for clip in &tl.clips {
        let cr = l.clip_rect(clip, total);
        let is_sel = tl.selected_clip == Some(clip.id);
        let is_hov = hovered == Some(Hit::Clip(clip.id));
        let (cr_r, cr_g, cr_b, _) = unpack_argb(clip.color_b);
        let is_track_off = match clip.track {
            TrackId::V1 => tl.v1_hidden,
            TrackId::V2 => tl.v2_hidden,
            TrackId::A1 => tl.a1_muted,
        };

        let fill = match clip.track {
            TrackId::V1 => Color::rgb(
                (cr_r / 3 + 14).min(255),
                (cr_g / 3 + 22).min(255),
                (cr_b / 3 + 38).min(255),
            ),
            TrackId::V2 => Color::rgb(46, 26, 74),
            TrackId::A1 => Color::rgb(14, 48, 42),
        };
        let fill = if is_track_off {
            Color::rgb(24, 28, 38)
        } else {
            fill
        };
        let border = if is_sel {
            Color::rgb(255, 255, 255)
        } else if is_hov {
            pal.accent
        } else {
            Color::rgb(cr_r, cr_g, cr_b)
        };

        surf.fill_rounded_rect(cr, 4, fill);

        // Top color stripe
        let stripe_col = if is_track_off {
            pal.muted
        } else {
            Color::rgb(cr_r, cr_g, cr_b)
        };
        surf.fill_rect(Rect::new(cr.left + 2, cr.top + 1, (cr.right - 2).max(cr.left + 2), cr.top + 4), stripe_col);

        // Transition wedge indicator on clip left edge
        if clip.transition_in != TransitionKind::Cut && cr.width() >= 18 {
            let tw = ((clip.effective_transition_frames() as i32) * cr.width() / clip.duration.max(1) as i32)
                .clamp(6, (cr.width() / 3).max(6));
            surf.fill_rect_alpha(
                Rect::new(cr.left + 2, cr.top + 4, (cr.left + 2 + tw).min(cr.right - 2), cr.bottom - 2),
                pal.amber,
                70,
            );
        }

        // Audio waveform preview bars inside lower half of A1 clips (clear of clip title text)
        if clip.track == TrackId::A1 && cr.width() >= 14 {
            let inner_w = (cr.width() - 8).max(1) as usize;
            let bar_step = 4usize;
            let num_bars = (inner_w / bar_step).clamp(2, 96);
            let bars = compute_clip_waveform(clip, num_bars, tl.fps);
            let mid_y = cr.top + 29;
            let wf_col = if is_track_off {
                Color::rgb(70, 82, 98)
            } else {
                pal.emerald
            };
            for (bi, &amp) in bars.iter().enumerate() {
                let bx = cr.left + 4 + (bi * bar_step) as i32;
                if bx + 2 >= cr.right - 2 {
                    break;
                }
                let half_h = ((amp as i32) * 7 / 100).clamp(1, 7);
                surf.fill_rect(Rect::new(bx, mid_y - half_h, bx + 2, mid_y + half_h), wf_col);
            }
        }

        surf.draw_rounded_outline(cr, 4, border);

        if cr.width() >= 28 {
            let max_ch = ((cr.width() - 10) / 7).max(3) as usize;
            let lbl = truncate_chars(&clip.name, max_ch);
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Bold,
                10,
                cr.left + 5,
                cr.top + 5,
                &lbl,
                if is_track_off { pal.muted } else { pal.text },
                cr,
            );
            if clip.track != TrackId::A1 && cr.width() >= 68 {
                let sub = format!("{}f {}", clip.duration, clip.transition_in.short_label());
                fonts::draw_text(&mut surf, font, Weight::Regular, 10, cr.left + 5, cr.top + 20, &sub, Color::rgb(186, 206, 232), cr);
            }
        }
    }

    // Playhead Scrubber Cap (along lower ruler edge so timecode labels stay unobstructed) & Vertical Line
    let ph_x = l.frame_to_x(tl.playhead, total);
    let cap = Rect::new(
        (ph_x - 5).max(l.timeline_ruler.left),
        l.timeline_ruler.bottom - 9,
        (ph_x + 6).min(l.timeline_ruler.right),
        l.timeline_ruler.bottom,
    );
    surf.fill_rounded_rect(cap, 2, pal.danger);
    surf.fill_rect(
        Rect::new(ph_x, l.timeline_ruler.bottom - 9, (ph_x + 2).min(l.timeline_ruler.right), l.track_a1_lane.bottom),
        pal.danger,
    );

    // ------------------------------------------------------------------------
    // Bottom Status Bar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.status_bar, 5, pal.inset);
    surf.draw_rounded_outline(l.status_bar, 5, pal.line);
    let hints = "Space:Play  ,/.:Step  S:Split  Del:Del  ^Z/^Y  ^S:Save  ^G:GIF";
    let hw = fonts::text_width(Weight::Regular, 11, hints);
    let left_clip = Rect::new(
        l.status_bar.left + 8,
        l.status_bar.top,
        (l.status_bar.right - hw - 14).max(l.status_bar.left + 40),
        l.status_bar.bottom,
    );
    let st_line = format!("{}  (Undo:{})", state.status, tl.undo_len());
    fonts::draw_text(&mut surf, font, Weight::Regular, 11, l.status_bar.left + 8, l.status_bar.top + 4, &st_line, pal.text, left_clip);
    fonts::draw_text(&mut surf, font, Weight::Regular, 11, l.status_bar.right - hw - 8, l.status_bar.top + 4, hints, pal.muted, l.status_bar);

    drop(surf);
    let _ = client.commit_full(win);
}
