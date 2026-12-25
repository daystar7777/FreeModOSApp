//! Zero-float dark-glass hardware groovebox `uitk` renderer for LoopStudio Pro.

#![cfg(target_os = "none")]

use alloc::{format, string::String};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::{fonts, fonts::Weight, widgets, GuiClient, ShmWindow};

use crate::layout::{
    piano_cell_rect, piano_key_rect, step_header_rect, step_pad_rect, Hit, Layout, FILES_VISIBLE,
};
use crate::model::{
    format_pan, is_black_key, is_melodic_track, note_label, BeatPreset, PlayMode, Project,
    StepLevel, ViewMode, NUM_PATTERNS, NUM_PIANO_NOTES, NUM_STEPS, NUM_TRACKS, PATTERN_NAMES,
    TRACK_BASS, TRACK_LEAD,
};

// Modern dark-glass studio groovebox palette
const BG_PANEL: Color = Color::rgb(17, 24, 38);
const BG_CARD: Color = Color::rgb(22, 31, 49);
const BG_INSET: Color = Color::rgb(10, 15, 26);
const BG_BTN: Color = Color::rgb(30, 42, 64);
const BG_BTN_HOVER: Color = Color::rgb(42, 58, 88);
const BG_BTN_DIS: Color = Color::rgb(18, 25, 38);

const BORDER: Color = Color::rgb(46, 62, 92);
const BORDER_HI: Color = Color::rgb(96, 130, 180);

const TEXT_MAIN: Color = Color::rgb(241, 246, 252);
const TEXT_MUTED: Color = Color::rgb(142, 164, 196);
const TEXT_DIM: Color = Color::rgb(88, 108, 138);

const CYAN: Color = Color::rgb(34, 211, 238);
const CYAN_DARK: Color = Color::rgb(14, 72, 96);
const EMERALD: Color = Color::rgb(52, 211, 153);
const EMERALD_DARK: Color = Color::rgb(14, 78, 56);
const AMBER: Color = Color::rgb(251, 191, 36);
const ROSE: Color = Color::rgb(251, 113, 133);
const VIOLET: Color = Color::rgb(167, 139, 250);

const TRACK_COLORS: [Color; NUM_TRACKS] = [
    Color::rgb(244, 63, 94),  // Kick: Neon Coral
    Color::rgb(245, 158, 11), // Snare: Amber
    Color::rgb(234, 179, 8),  // Hi-Hat: Gold
    Color::rgb(236, 72, 153), // Clap: Hot Pink
    Color::rgb(16, 185, 129), // Sub Bass: Emerald
    Color::rgb(34, 211, 238), // Synth Lead: Electric Cyan
    Color::rgb(167, 139, 250),// Chord Pad: Neon Violet
    Color::rgb(132, 204, 22), // Perc: Lime
];

fn truncate_str(s: &str, max_chars: usize) -> String {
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

fn dim_color(c: Color, pct: u32) -> Color {
    Color::rgb(
        ((c.r as u32 * pct) / 100) as u8,
        ((c.g as u32 * pct) / 100) as u8,
        ((c.b as u32 * pct) / 100) as u8,
    )
}

fn draw_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    active: bool,
    hovered: bool,
    accent_col: Option<Color>,
    enabled: bool,
) {
    let (bg, border, fg) = if !enabled {
        (BG_BTN_DIS, Color::rgb(32, 42, 60), TEXT_DIM)
    } else if active {
        let ac = accent_col.unwrap_or(CYAN);
        (dim_color(ac, 36), ac, Color::rgb(250, 252, 255))
    } else if let Some(ac) = accent_col {
        (
            if hovered { dim_color(ac, 48) } else { dim_color(ac, 30) },
            ac,
            TEXT_MAIN,
        )
    } else if hovered {
        (BG_BTN_HOVER, CYAN, TEXT_MAIN)
    } else {
        (BG_BTN, BORDER, TEXT_MAIN)
    };
    surf.fill_rounded_rect(rect, 4, bg);
    surf.draw_rounded_outline(rect, 4, border);
    let tw = fonts::text_width(Weight::Bold, 11, label);
    let tx = rect.left + ((rect.width() - tw) / 2).max(2);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, Weight::Bold, 11, tx, ty, label, fg, rect);
}

fn draw_pill(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    text: &str,
    fg: Color,
    border: Color,
) {
    surf.fill_rounded_rect(rect, 4, BG_INSET);
    surf.draw_rounded_outline(rect, 4, border);
    let tw = fonts::text_width(Weight::Bold, 11, text);
    let tx = rect.left + ((rect.width() - tw) / 2).max(3);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, Weight::Bold, 11, tx, ty, text, fg, rect);
}

pub fn draw_app(
    client: &mut GuiClient,
    win: &mut ShmWindow,
    font: &Font8x16<'_>,
    proj: &Project,
    l: &Layout,
    hovered: Option<Hit>,
) {
    let mut surf = client.surface_mut(win);
    widgets::draw_window_frame(&mut surf, font, "LoopStudio Pro", win.active, true);

    draw_toolbar_row1(&mut surf, font, proj, l, hovered);
    draw_toolbar_row2(&mut surf, font, proj, l, hovered);
    draw_mixer_strip(&mut surf, font, proj, l, hovered);

    match proj.view_mode {
        ViewMode::Sequencer => draw_sequencer_grid(&mut surf, font, proj, l, hovered),
        ViewMode::PianoRoll => draw_piano_roll(&mut surf, font, proj, l, hovered),
    }

    draw_oscilloscope_card(&mut surf, font, proj, l);
    draw_fx_card(&mut surf, font, proj, l, hovered);
    draw_files_card(&mut surf, font, proj, l, hovered);
    draw_status_bar(&mut surf, font, proj, l);

    drop(surf);
    let _ = client.commit_full(win);
}

fn draw_toolbar_row1(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    proj: &Project,
    l: &Layout,
    hovered: Option<Hit>,
) {
    surf.fill_rounded_rect(l.toolbar1, 6, BG_PANEL);
    surf.draw_rounded_outline(l.toolbar1, 6, BORDER);

    draw_btn(
        surf,
        font,
        l.btn_play,
        if proj.playing { "Stop" } else { "Play" },
        proj.playing,
        hovered == Some(Hit::PlayStop),
        Some(if proj.playing { ROSE } else { EMERALD }),
        true,
    );
    draw_btn(
        surf,
        font,
        l.btn_mode,
        if proj.play_mode == PlayMode::Song { "Song" } else { "Pat" },
        proj.play_mode == PlayMode::Song,
        hovered == Some(Hit::PlayMode),
        Some(VIOLET),
        true,
    );

    draw_btn(surf, font, l.btn_bpm_dec, "-", false, hovered == Some(Hit::BpmDec), None, proj.bpm > 60);
    let bpm_txt = format!("{} BPM", proj.bpm);
    draw_pill(surf, font, l.bpm_pill, &bpm_txt, CYAN, BORDER);
    draw_btn(surf, font, l.btn_bpm_inc, "+", false, hovered == Some(Hit::BpmInc), None, proj.bpm < 200);

    draw_btn(surf, font, l.btn_swg_dec, "-", false, hovered == Some(Hit::SwingDec), None, proj.swing > 0);
    let swg_txt = format!("Swg {}%", proj.swing);
    draw_pill(surf, font, l.swg_pill, &swg_txt, AMBER, BORDER);
    draw_btn(surf, font, l.btn_swg_inc, "+", false, hovered == Some(Hit::SwingInc), None, proj.swing < 50);

    draw_btn(surf, font, l.btn_undo, "Undo", false, hovered == Some(Hit::Undo), None, proj.undo_len() > 0);
    draw_btn(surf, font, l.btn_redo, "Redo", false, hovered == Some(Hit::Redo), None, proj.redo_len() > 0);
    draw_btn(surf, font, l.btn_clear, "Clear", false, hovered == Some(Hit::ClearPattern), None, true);
    draw_btn(surf, font, l.btn_rand, "Rand", false, hovered == Some(Hit::RandomizePattern), Some(AMBER), true);

    let sr_lbl = if proj.sample_rate >= 40_000 { "44.1k" } else { "22k" };
    draw_btn(surf, font, l.btn_rate, sr_lbl, proj.sample_rate >= 40_000, hovered == Some(Hit::SampleRate), None, true);

    draw_btn(surf, font, l.btn_exp_wav, "Exp WAV", false, hovered == Some(Hit::ExportWav), Some(CYAN), true);
    draw_btn(surf, font, l.btn_exp_mid, "Exp MID", false, hovered == Some(Hit::ExportMidi), Some(VIOLET), true);
    draw_btn(surf, font, l.btn_imp_mid, "Imp MID", false, hovered == Some(Hit::ImportMidi), None, true);
    draw_btn(surf, font, l.btn_save, "Save", false, hovered == Some(Hit::SaveProject), Some(EMERALD), true);
    draw_btn(surf, font, l.btn_load, "Load", false, hovered == Some(Hit::LoadProject), None, true);
}

fn draw_toolbar_row2(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    proj: &Project,
    l: &Layout,
    hovered: Option<Hit>,
) {
    surf.fill_rounded_rect(l.toolbar2, 6, BG_PANEL);
    surf.draw_rounded_outline(l.toolbar2, 6, BORDER);

    fonts::draw_text(surf, font, Weight::Bold, 11, 14, 83, "PAT", TEXT_DIM, l.toolbar2);
    for i in 0..NUM_PATTERNS {
        draw_btn(
            surf,
            font,
            l.btn_pat[i],
            PATTERN_NAMES[i],
            proj.active_pattern == i,
            hovered == Some(Hit::Pattern(i)),
            Some(CYAN),
            true,
        );
    }

    fonts::draw_text(surf, font, Weight::Bold, 11, 158, 83, "ARR", TEXT_DIM, l.toolbar2);
    for i in 0..4 {
        let active_bar = proj.playing && proj.play_mode == PlayMode::Song && proj.current_bar == i;
        let p_lbl = PATTERN_NAMES[(proj.arrangement[i] as usize) % NUM_PATTERNS];
        draw_btn(
            surf,
            font,
            l.btn_arr[i],
            p_lbl,
            active_bar,
            hovered == Some(Hit::ArrangementSlot(i)),
            if active_bar { Some(EMERALD) } else { None },
            true,
        );
    }

    draw_btn(
        surf,
        font,
        l.tab_seq,
        "Sequencer",
        proj.view_mode == ViewMode::Sequencer,
        hovered == Some(Hit::ViewTab(ViewMode::Sequencer)),
        Some(CYAN),
        true,
    );
    draw_btn(
        surf,
        font,
        l.tab_piano,
        "Piano Roll",
        proj.view_mode == ViewMode::PianoRoll,
        hovered == Some(Hit::ViewTab(ViewMode::PianoRoll)),
        Some(VIOLET),
        true,
    );

    fonts::draw_text(surf, font, Weight::Bold, 11, 486, 83, "KIT", TEXT_DIM, l.toolbar2);
    for (i, &preset) in BeatPreset::ALL.iter().enumerate() {
        draw_btn(
            surf,
            font,
            l.btn_preset[i],
            preset.short_label(),
            proj.active_preset == Some(preset),
            hovered == Some(Hit::Preset(preset)),
            Some(AMBER),
            true,
        );
    }

    // Filename input box
    let fb = l.filename_box;
    surf.fill_rounded_rect(fb, 4, BG_INSET);
    surf.draw_rounded_outline(fb, 4, if proj.filename_focused { CYAN } else { BORDER });
    let shown = if proj.filename_focused {
        format!("{}|", truncate_str(&proj.filename, 20))
    } else {
        format!("{}.wav/.mid", truncate_str(&proj.filename, 14))
    };
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        11,
        fb.left + 6,
        fb.top + (fb.height() - FONT_H) / 2,
        &shown,
        if proj.filename_focused { TEXT_MAIN } else { TEXT_MUTED },
        fb,
    );
}

fn draw_mixer_strip(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    proj: &Project,
    l: &Layout,
    hovered: Option<Hit>,
) {
    surf.fill_rounded_rect(l.mixer_panel, 6, BG_PANEL);
    surf.draw_rounded_outline(l.mixer_panel, 6, BORDER);

    fonts::draw_text(surf, font, Weight::Bold, 11, 16, 120, "TRACK", TEXT_DIM, l.mixer_panel);
    fonts::draw_text(surf, font, Weight::Bold, 11, 110, 120, "M", TEXT_DIM, l.mixer_panel);
    fonts::draw_text(surf, font, Weight::Bold, 11, 136, 120, "S", TEXT_DIM, l.mixer_panel);
    fonts::draw_text(surf, font, Weight::Bold, 11, 174, 120, "VOL", TEXT_DIM, l.mixer_panel);
    fonts::draw_text(surf, font, Weight::Bold, 11, 229, 120, "PAN", TEXT_DIM, l.mixer_panel);
    fonts::draw_text(surf, font, Weight::Bold, 11, 258, 120, "VU", TEXT_DIM, l.mixer_panel);

    for r in 0..NUM_TRACKS {
        let tc = &proj.tracks[r];
        let col = TRACK_COLORS[r];
        let is_sel = proj.selected_track == r;
        let audible = proj.is_track_audible(r);

        // Track select box
        let sr = l.track_sel[r];
        let bg = if is_sel {
            dim_color(col, 28)
        } else if hovered == Some(Hit::TrackSelect(r)) {
            BG_BTN_HOVER
        } else {
            BG_CARD
        };
        surf.fill_rounded_rect(sr, 4, bg);
        surf.draw_rounded_outline(sr, 4, if is_sel { col } else { BORDER });
        // Left color accent bar
        surf.fill_rect(
            Rect::from_xywh(sr.left + 2, sr.top + 3, 4, sr.height() - 6),
            if audible { col } else { TEXT_DIM },
        );
        let name_col = if !audible { TEXT_DIM } else if is_sel { TEXT_MAIN } else { Color::rgb(218, 228, 244) };
        fonts::draw_text(surf, font, Weight::Bold, 11, sr.left + 10, sr.top + 5, &tc.name, name_col, sr);
        let sub = if is_melodic_track(r) {
            format!("SYN {}", tc.wave.short_label())
        } else {
            String::from("DRUM")
        };
        fonts::draw_text(surf, font, Weight::Regular, 10, sr.left + 10, sr.top + 20, &sub, TEXT_DIM, sr);

        // Mute & Solo buttons
        draw_btn(surf, font, l.track_mute[r], "M", tc.muted, hovered == Some(Hit::TrackMute(r)), Some(ROSE), true);
        draw_btn(surf, font, l.track_solo[r], "S", tc.solo, hovered == Some(Hit::TrackSolo(r)), Some(AMBER), true);

        // Volume - / value / +
        draw_btn(surf, font, l.track_vol_dec[r], "-", false, hovered == Some(Hit::TrackVolDec(r)), None, tc.volume > 0);
        let vb = l.track_vol_bar[r];
        surf.fill_rounded_rect(vb, 3, BG_INSET);
        let fill_w = ((vb.width() - 2) * tc.volume as i32) / 100;
        if fill_w > 0 {
            surf.fill_rect(
                Rect::from_xywh(vb.left + 1, vb.bottom - 5, fill_w, 4),
                if audible { col } else { TEXT_DIM },
            );
        }
        let v_txt = format!("{}", tc.volume);
        let vtw = fonts::text_width(Weight::Bold, 10, &v_txt);
        fonts::draw_text(surf, font, Weight::Bold, 10, vb.left + ((vb.width() - vtw) / 2).max(1), vb.top + 2, &v_txt, TEXT_MAIN, vb);
        draw_btn(surf, font, l.track_vol_inc[r], "+", false, hovered == Some(Hit::TrackVolInc(r)), None, tc.volume < 100);

        // Pan cycle pill
        let p_txt = format_pan(tc.pan);
        draw_btn(
            surf,
            font,
            l.track_pan[r],
            &p_txt,
            tc.pan != 0,
            hovered == Some(Hit::TrackPanCycle(r)),
            None,
            true,
        );

        // Vertical segmented VU bar
        let vu_r = l.track_vu[r];
        surf.fill_rounded_rect(vu_r, 3, BG_INSET);
        surf.draw_rounded_outline(vu_r, 3, BORDER);
        let level = if audible { proj.track_vu[r] as i32 } else { 0 };
        let segs = 7;
        let lit = (level * segs + 50) / 100;
        for s_i in 0..segs {
            let sy = vu_r.bottom - 3 - (s_i + 1) * 4;
            let seg_rect = Rect::from_xywh(vu_r.left + 3, sy, vu_r.width() - 6, 3);
            let seg_col = if s_i < lit {
                if s_i >= 6 { ROSE } else if s_i >= 4 { AMBER } else { EMERALD }
            } else {
                Color::rgb(24, 34, 52)
            };
            surf.fill_rect(seg_rect, seg_col);
        }
    }
}

fn draw_sequencer_grid(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    proj: &Project,
    l: &Layout,
    hovered: Option<Hit>,
) {
    surf.fill_rounded_rect(l.grid_panel, 6, BG_PANEL);
    surf.draw_rounded_outline(l.grid_panel, 6, BORDER);

    // Step numbers & live playhead chase bar
    for st in 0..NUM_STEPS {
        let hr = step_header_rect(st);
        let is_now = proj.playing && proj.current_step == st;
        let is_beat = (st % 4) == 0;
        let bg = if is_now {
            EMERALD_DARK
        } else if is_beat {
            Color::rgb(26, 38, 60)
        } else {
            BG_INSET
        };
        surf.fill_rounded_rect(hr, 3, bg);
        if is_now {
            surf.draw_rounded_outline(hr, 3, EMERALD);
        }
        let num = format!("{}", st + 1);
        let tw = fonts::text_width(Weight::Bold, 11, &num);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            11,
            hr.left + ((hr.width() - tw) / 2).max(2),
            hr.top + 2,
            &num,
            if is_now { EMERALD } else if is_beat { CYAN } else { TEXT_DIM },
            hr,
        );
    }

    let pat = proj.pattern();
    for tr in 0..NUM_TRACKS {
        let base_col = TRACK_COLORS[tr];
        let audible = proj.is_track_audible(tr);
        let is_sel_row = proj.selected_track == tr;

        // Subtle row selection halo
        if is_sel_row {
            let row_bg = Rect::from_xywh(290, 142 + (tr as i32) * 46, 738, 42);
            surf.fill_rounded_rect(row_bg, 4, Color::rgb(22, 32, 52));
        }

        for st in 0..NUM_STEPS {
            let r = step_pad_rect(tr, st);
            let cell = pat.steps[tr][st];
            let is_hov = hovered == Some(Hit::StepPad(tr, st));
            let is_play_col = proj.playing && proj.current_step == st;
            let beat_group = (st / 4) & 1 == 0;

            let off_bg = if beat_group {
                Color::rgb(20, 29, 46)
            } else {
                Color::rgb(15, 22, 36)
            };

            match cell.level {
                StepLevel::Off => {
                    surf.fill_rounded_rect(r, 5, if is_hov { BG_BTN_HOVER } else { off_bg });
                    surf.draw_rounded_outline(
                        r,
                        5,
                        if is_play_col {
                            EMERALD
                        } else if is_hov {
                            BORDER_HI
                        } else {
                            Color::rgb(34, 46, 70)
                        },
                    );
                }
                StepLevel::Soft => {
                    let c = if audible { dim_color(base_col, 48) } else { Color::rgb(46, 56, 72) };
                    surf.fill_rounded_rect(r, 5, off_bg);
                    surf.fill_rounded_rect(
                        Rect::from_xywh(r.left + 2, r.top + 16, r.width() - 4, r.height() - 18),
                        3,
                        c,
                    );
                    surf.draw_rounded_outline(r, 5, if is_play_col { TEXT_MAIN } else { dim_color(base_col, 70) });
                }
                StepLevel::Normal => {
                    let c = if audible { dim_color(base_col, 82) } else { Color::rgb(64, 76, 94) };
                    surf.fill_rounded_rect(r, 5, c);
                    surf.draw_rounded_outline(r, 5, if is_play_col { TEXT_MAIN } else { base_col });
                    // Bottom velocity bar
                    surf.fill_rect(
                        Rect::from_xywh(r.left + 6, r.bottom - 6, r.width() - 12, 3),
                        Color::rgb(240, 248, 255),
                    );
                }
                StepLevel::Accent => {
                    let c = if audible { base_col } else { Color::rgb(82, 94, 112) };
                    surf.fill_rounded_rect(r, 5, c);
                    surf.draw_rounded_outline(r, 5, Color::rgb(255, 255, 255));
                    // Bright top crown indicating Accent
                    surf.fill_rect(
                        Rect::from_xywh(r.left + 4, r.top + 3, r.width() - 8, 4),
                        Color::rgb(255, 255, 255),
                    );
                    surf.fill_rect(
                        Rect::from_xywh(r.left + 6, r.bottom - 6, r.width() - 12, 3),
                        Color::rgb(255, 255, 255),
                    );
                }
            }
        }
    }
}

fn draw_piano_roll(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    proj: &Project,
    l: &Layout,
    hovered: Option<Hit>,
) {
    surf.fill_rounded_rect(l.grid_panel, 6, BG_PANEL);
    surf.draw_rounded_outline(l.grid_panel, 6, BORDER);

    let active_tr = if is_melodic_track(proj.selected_track) {
        proj.selected_track
    } else {
        TRACK_LEAD
    };
    let track_col = TRACK_COLORS[active_tr];

    // Top Piano Roll bar: melodic track selector + waveform selector
    for &(tr, rect) in &l.piano_track_btns {
        let lbl = match tr {
            TRACK_BASS => "Sub Bass",
            TRACK_LEAD => "Synth Lead",
            _ => "Chord Pad",
        };
        draw_btn(
            surf,
            font,
            rect,
            lbl,
            active_tr == tr,
            hovered == Some(Hit::PianoMelodicTrack(tr)),
            Some(TRACK_COLORS[tr]),
            true,
        );
    }
    let cur_wave = proj.tracks[active_tr].wave;
    for &(w, rect) in &l.piano_wave_btns {
        draw_btn(
            surf,
            font,
            rect,
            w.short_label(),
            cur_wave == w,
            hovered == Some(Hit::PianoWave(w)),
            Some(CYAN),
            true,
        );
    }
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        10,
        740,
        124,
        "2 Octaves: C3-B4 (Click cell to toggle)",
        TEXT_MUTED,
        l.grid_panel,
    );

    let pat = proj.pattern();

    // Piano Keyboard column (left) + 24x16 Note Grid
    for semi in 0..NUM_PIANO_NOTES {
        let kr = piano_key_rect(semi);
        let black = is_black_key(semi);
        let is_c = (semi % 12) == 0;
        let key_bg = if black {
            Color::rgb(18, 24, 36)
        } else if is_c {
            Color::rgb(206, 224, 246)
        } else {
            Color::rgb(168, 184, 206)
        };
        surf.fill_rect(kr, key_bg);
        surf.draw_rect_outline(kr, Color::rgb(34, 46, 66), 1);

        if is_c || semi == 9 || semi == 16 || semi == 21 {
            let nl = note_label(semi);
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                10,
                kr.left + 6,
                kr.top - 1,
                &nl,
                if black { TEXT_MAIN } else { Color::rgb(16, 24, 38) },
                kr,
            );
        }

        for st in 0..NUM_STEPS {
            let cr = piano_cell_rect(st, semi);
            let cell = pat.steps[active_tr][st];
            let lit = cell.level != StepLevel::Off && (cell.notes_mask & (1u32 << semi)) != 0;
            let is_hov = hovered == Some(Hit::PianoCell(st, semi));
            let is_play = proj.playing && proj.current_step == st;
            let beat_col = (st % 4) == 0;

            let bg = if lit {
                match cell.level {
                    StepLevel::Accent => track_col,
                    StepLevel::Soft => dim_color(track_col, 55),
                    _ => dim_color(track_col, 85),
                }
            } else if is_hov {
                BG_BTN_HOVER
            } else if is_play {
                Color::rgb(20, 52, 46)
            } else if black {
                Color::rgb(12, 18, 30)
            } else if is_c {
                Color::rgb(26, 36, 56)
            } else if beat_col {
                Color::rgb(22, 31, 48)
            } else {
                Color::rgb(17, 25, 40)
            };
            surf.fill_rect(cr, bg);
            if lit {
                surf.draw_rect_outline(cr, Color::rgb(245, 250, 255), 1);
            } else {
                surf.fill_rect(Rect::from_xywh(cr.left, cr.bottom - 1, cr.width(), 1), Color::rgb(26, 36, 54));
            }
        }
    }
    surf.draw_rect_outline(l.piano_grid_rect, BORDER, 1);
}

fn draw_oscilloscope_card(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    proj: &Project,
    l: &Layout,
) {
    surf.fill_rounded_rect(l.scope_card, 6, BG_PANEL);
    surf.draw_rounded_outline(l.scope_card, 6, BORDER);

    let title = format!(
        "OSCILLOSCOPE  Pk:{}  RMS:{}  Step {}/16",
        proj.master_peak,
        proj.master_rms,
        proj.current_step + 1
    );
    fonts::draw_text(surf, font, Weight::Bold, 11, l.scope_card.left + 10, l.scope_card.top + 4, &title, CYAN, l.scope_card);

    let pr = l.scope_plot;
    surf.fill_rounded_rect(pr, 4, BG_INSET);
    surf.draw_rounded_outline(pr, 4, Color::rgb(34, 48, 72));

    let mid_y = pr.top + pr.height() / 2;
    let half_h = (pr.height() / 2 - 4).max(4);
    // Grid lines
    surf.fill_rect(Rect::from_xywh(pr.left + 2, mid_y, pr.width() - 4, 1), Color::rgb(36, 54, 80));
    for q in 1..4 {
        let gx = pr.left + (pr.width() * q) / 4;
        surf.fill_rect(Rect::from_xywh(gx, pr.top + 2, 1, pr.height() - 4), Color::rgb(20, 30, 48));
    }

    let n = proj.scope_l.len().min(proj.scope_r.len());
    if n >= 2 {
        let w = (pr.width() - 4).max(2);
        let mut prev_yl = mid_y;
        let mut prev_yr = mid_y;
        for i in 0..n {
            let x = pr.left + 2 + ((i as i32) * w) / (n as i32);
            let yl = (mid_y - ((proj.scope_l[i] as i32 * half_h) / 32_768))
                .clamp(pr.top + 2, pr.bottom - 3);
            let yr = (mid_y - ((proj.scope_r[i] as i32 * half_h) / 32_768))
                .clamp(pr.top + 2, pr.bottom - 3);

            // Vertical segment connecting previous sample for crisp continuous waveform
            let y0_r = prev_yr.min(yr);
            let y1_r = prev_yr.max(yr);
            surf.fill_rect(Rect::from_xywh(x, y0_r, 2, (y1_r - y0_r + 1).max(1)), VIOLET);

            let y0_l = prev_yl.min(yl);
            let y1_l = prev_yl.max(yl);
            surf.fill_rect(Rect::from_xywh(x, y0_l, 2, (y1_l - y0_l + 1).max(1)), CYAN);

            prev_yl = yl;
            prev_yr = yr;
        }
    }
}

fn draw_fx_card(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    proj: &Project,
    l: &Layout,
    hovered: Option<Hit>,
) {
    surf.fill_rounded_rect(l.fx_card, 6, BG_PANEL);
    surf.draw_rounded_outline(l.fx_card, 6, BORDER);

    // Row A: Selected Track Synth Wave / Vol / Pan / ADSR
    let tc = &proj.tracks[proj.selected_track];
    let w_lbl = format!("Wave: {}", tc.wave.short_label());
    draw_btn(surf, font, l.btn_sel_wave, &w_lbl, true, hovered == Some(Hit::SelWaveCycle), Some(TRACK_COLORS[proj.selected_track]), true);
    draw_btn(surf, font, l.btn_sel_vol_dec, "V-", false, hovered == Some(Hit::SelVolDec), None, tc.volume > 0);
    draw_btn(surf, font, l.btn_sel_vol_inc, "V+", false, hovered == Some(Hit::SelVolInc), None, tc.volume < 100);
    draw_btn(surf, font, l.btn_sel_pan_dec, "P-", false, hovered == Some(Hit::SelPanDec), None, tc.pan > -50);
    draw_btn(surf, font, l.btn_sel_pan_inc, "P+", false, hovered == Some(Hit::SelPanInc), None, tc.pan < 50);

    let adsr_txt = format!(
        "ADSR {}/{}/{}/{}",
        tc.adsr.attack_ms, tc.adsr.decay_ms, tc.adsr.sustain_pct, tc.adsr.release_ms
    );
    draw_pill(surf, font, l.adsr_pill, &adsr_txt, TEXT_MUTED, BORDER);

    // Row B: Resonant Lowpass Filter
    draw_btn(
        surf,
        font,
        l.btn_lpf_toggle,
        if proj.fx.filter_enabled { "LPF ON" } else { "LPF OFF" },
        proj.fx.filter_enabled,
        hovered == Some(Hit::LpfToggle),
        Some(CYAN),
        true,
    );
    draw_btn(surf, font, l.btn_cut_dec, "-", false, hovered == Some(Hit::LpfCutDec), None, proj.fx.filter_cutoff > 10);
    let cut_txt = format!("Cut {}%", proj.fx.filter_cutoff);
    draw_pill(surf, font, l.cut_pill, &cut_txt, if proj.fx.filter_enabled { CYAN } else { TEXT_DIM }, BORDER);
    draw_btn(surf, font, l.btn_cut_inc, "+", false, hovered == Some(Hit::LpfCutInc), None, proj.fx.filter_cutoff < 100);

    draw_btn(surf, font, l.btn_res_dec, "-", false, hovered == Some(Hit::LpfResDec), None, proj.fx.filter_res > 0);
    let res_txt = format!("Res {}%", proj.fx.filter_res);
    draw_pill(surf, font, l.res_pill, &res_txt, if proj.fx.filter_enabled { AMBER } else { TEXT_DIM }, BORDER);
    draw_btn(surf, font, l.btn_res_inc, "+", false, hovered == Some(Hit::LpfResInc), None, proj.fx.filter_res < 85);

    // Row C: Stereo Feedback Delay
    draw_btn(
        surf,
        font,
        l.btn_dly_toggle,
        if proj.fx.delay_enabled { "DLY ON" } else { "DLY OFF" },
        proj.fx.delay_enabled,
        hovered == Some(Hit::DelayToggle),
        Some(VIOLET),
        true,
    );
    draw_btn(surf, font, l.btn_mix_dec, "-", false, hovered == Some(Hit::DelayMixDec), None, proj.fx.delay_mix > 0);
    let mix_txt = format!("Mix {}%", proj.fx.delay_mix);
    draw_pill(surf, font, l.mix_pill, &mix_txt, if proj.fx.delay_enabled { VIOLET } else { TEXT_DIM }, BORDER);
    draw_btn(surf, font, l.btn_mix_inc, "+", false, hovered == Some(Hit::DelayMixInc), None, proj.fx.delay_mix < 70);

    draw_btn(surf, font, l.btn_fb_dec, "-", false, hovered == Some(Hit::DelayFbDec), None, proj.fx.delay_feedback > 0);
    let fb_txt = format!("FB {}%", proj.fx.delay_feedback);
    draw_pill(surf, font, l.fb_pill, &fb_txt, if proj.fx.delay_enabled { EMERALD } else { TEXT_DIM }, BORDER);
    draw_btn(surf, font, l.btn_fb_inc, "+", false, hovered == Some(Hit::DelayFbInc), None, proj.fx.delay_feedback < 75);
}

fn draw_files_card(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    proj: &Project,
    l: &Layout,
    hovered: Option<Hit>,
) {
    surf.fill_rounded_rect(l.files_card, 6, BG_PANEL);
    surf.draw_rounded_outline(l.files_card, 6, BORDER);

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        11,
        l.files_card.left + 8,
        l.files_card.top + 5,
        "/home FILES",
        TEXT_MUTED,
        l.files_card,
    );
    draw_btn(surf, font, l.btn_refresh_files, "Scan", false, hovered == Some(Hit::RefreshFiles), None, true);

    if proj.home_files.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            11,
            l.files_card.left + 10,
            l.files_card.top + 46,
            "No .loop.json / .mid yet",
            TEXT_DIM,
            l.files_card,
        );
        return;
    }

    for slot in 0..FILES_VISIBLE {
        let idx = proj.file_scroll + slot;
        let Some(ent) = proj.home_files.get(idx) else {
            break;
        };
        let r = l.file_rows[slot];
        let sel = proj.selected_file == Some(idx);
        let hov = hovered == Some(Hit::FileRow(slot));
        surf.fill_rounded_rect(r, 4, if sel { CYAN_DARK } else if hov { BG_BTN_HOVER } else { BG_INSET });
        surf.draw_rounded_outline(r, 4, if sel { CYAN } else { BORDER });
        let txt = truncate_str(&ent.name, 26);
        fonts::draw_text(surf, font, Weight::Regular, 11, r.left + 6, r.top + 3, &txt, TEXT_MAIN, r);
    }
}

fn draw_status_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    proj: &Project,
    l: &Layout,
) {
    surf.fill_rounded_rect(l.status_bar, 4, BG_INSET);
    surf.draw_rounded_outline(l.status_bar, 4, BORDER);

    // Status LED dot
    surf.fill_rect(
        Rect::from_xywh(l.status_bar.left + 8, l.status_bar.top + 7, 8, 8),
        if proj.status_ok { EMERALD } else { ROSE },
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        11,
        l.status_bar.left + 22,
        l.status_bar.top + 3,
        &truncate_str(&proj.status, 72),
        TEXT_MAIN,
        l.status_bar,
    );

    let right_info = format!(
        "Pat {} | {} | U:{} R:{} | Space=Play  Alt+F4=Quit",
        PATTERN_NAMES[proj.active_pattern],
        proj.arrangement_label(),
        proj.undo_len(),
        proj.redo_len()
    );
    let rw = fonts::text_width(Weight::Regular, 11, &right_info);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        11,
        (l.status_bar.right - rw - 8).max(l.status_bar.left + 440),
        l.status_bar.top + 3,
        &right_info,
        TEXT_MUTED,
        l.status_bar,
    );
}
