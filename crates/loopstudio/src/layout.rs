//! Deterministic pixel layout and pointer hit-testing for LoopStudio Pro (`1040 x 660`).

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use gui_core::Rect;

use crate::model::{
    BeatPreset, Project, SynthWave, ViewMode, NUM_PATTERNS, NUM_PIANO_NOTES, NUM_STEPS, NUM_TRACKS,
    TRACK_BASS, TRACK_LEAD, TRACK_PAD,
};

pub const WIN_X: i32 = 8;
pub const WIN_Y: i32 = 36;
pub const WIN_W: i32 = 1008;
pub const WIN_H: i32 = 660;
pub const FILES_VISIBLE: usize = 3;

/// Reserved root `NID_APP_CTL` (`id=1`) rect in window titlebar band.
#[inline]
pub fn app_control_rect() -> Rect {
    Rect::from_xywh(8, 4, WIN_W - 88, 24)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    PlayStop,
    PlayMode,
    BpmDec,
    BpmInc,
    SwingDec,
    SwingInc,
    Undo,
    Redo,
    ClearPattern,
    RandomizePattern,
    SampleRate,
    ExportWav,
    ExportMidi,
    ImportMidi,
    SaveProject,
    LoadProject,

    Pattern(usize),
    ArrangementSlot(usize),
    ViewTab(ViewMode),
    Preset(BeatPreset),
    FilenameBox,

    TrackSelect(usize),
    TrackMute(usize),
    TrackSolo(usize),
    TrackVolDec(usize),
    TrackVolInc(usize),
    TrackPanCycle(usize),

    StepPad(usize, usize),        // (track, step)
    PianoMelodicTrack(usize),     // TRACK_BASS | TRACK_LEAD | TRACK_PAD
    PianoWave(SynthWave),
    PianoCell(usize, usize),      // (step, semitone 0..24)

    SelWaveCycle,
    SelVolDec,
    SelVolInc,
    SelPanDec,
    SelPanInc,

    LpfToggle,
    LpfCutDec,
    LpfCutInc,
    LpfResDec,
    LpfResInc,
    DelayToggle,
    DelayMixDec,
    DelayMixInc,
    DelayFbDec,
    DelayFbInc,

    RefreshFiles,
    FileRow(usize),
}

pub struct Layout {
    pub toolbar1: Rect,
    pub btn_play: Rect,
    pub btn_mode: Rect,
    pub btn_bpm_dec: Rect,
    pub bpm_pill: Rect,
    pub btn_bpm_inc: Rect,
    pub btn_swg_dec: Rect,
    pub swg_pill: Rect,
    pub btn_swg_inc: Rect,
    pub btn_undo: Rect,
    pub btn_redo: Rect,
    pub btn_clear: Rect,
    pub btn_rand: Rect,
    pub btn_rate: Rect,
    pub btn_exp_wav: Rect,
    pub btn_exp_mid: Rect,
    pub btn_imp_mid: Rect,
    pub btn_save: Rect,
    pub btn_load: Rect,

    pub toolbar2: Rect,
    pub btn_pat: [Rect; NUM_PATTERNS],
    pub btn_arr: [Rect; 4],
    pub tab_seq: Rect,
    pub tab_piano: Rect,
    pub btn_preset: [Rect; 4],
    pub filename_box: Rect,

    pub mixer_panel: Rect,
    pub track_sel: [Rect; NUM_TRACKS],
    pub track_mute: [Rect; NUM_TRACKS],
    pub track_solo: [Rect; NUM_TRACKS],
    pub track_vol_dec: [Rect; NUM_TRACKS],
    pub track_vol_bar: [Rect; NUM_TRACKS],
    pub track_vol_inc: [Rect; NUM_TRACKS],
    pub track_pan: [Rect; NUM_TRACKS],
    pub track_vu: [Rect; NUM_TRACKS],

    pub grid_panel: Rect,
    pub grid_inner: Rect,
    pub piano_track_btns: [(usize, Rect); 3],
    pub piano_wave_btns: [(SynthWave, Rect); 4],
    pub piano_grid_rect: Rect,

    pub scope_card: Rect,
    pub scope_plot: Rect,

    pub fx_card: Rect,
    pub btn_sel_wave: Rect,
    pub btn_sel_vol_dec: Rect,
    pub btn_sel_vol_inc: Rect,
    pub btn_sel_pan_dec: Rect,
    pub btn_sel_pan_inc: Rect,
    pub adsr_pill: Rect,

    pub btn_lpf_toggle: Rect,
    pub btn_cut_dec: Rect,
    pub cut_pill: Rect,
    pub btn_cut_inc: Rect,
    pub btn_res_dec: Rect,
    pub res_pill: Rect,
    pub btn_res_inc: Rect,

    pub btn_dly_toggle: Rect,
    pub btn_mix_dec: Rect,
    pub mix_pill: Rect,
    pub btn_mix_inc: Rect,
    pub btn_fb_dec: Rect,
    pub fb_pill: Rect,
    pub btn_fb_inc: Rect,

    pub files_card: Rect,
    pub btn_refresh_files: Rect,
    pub file_rows: [Rect; FILES_VISIBLE],

    pub status_bar: Rect,
}

pub fn build_layout() -> Layout {
    let mut btn_pat = [Rect::from_xywh(0, 0, 1, 1); NUM_PATTERNS];
    for i in 0..NUM_PATTERNS {
        btn_pat[i] = Rect::from_xywh(42 + (i as i32) * 28, 79, 25, 24);
    }
    let mut btn_arr = [Rect::from_xywh(0, 0, 1, 1); 4];
    for i in 0..4 {
        btn_arr[i] = Rect::from_xywh(186 + (i as i32) * 26, 79, 23, 24);
    }
    let btn_preset = [
        Rect::from_xywh(514, 79, 82, 24),
        Rect::from_xywh(599, 79, 62, 24),
        Rect::from_xywh(664, 79, 66, 24),
        Rect::from_xywh(733, 79, 74, 24),
    ];

    let mut track_sel = [Rect::from_xywh(0, 0, 1, 1); NUM_TRACKS];
    let mut track_mute = [Rect::from_xywh(0, 0, 1, 1); NUM_TRACKS];
    let mut track_solo = [Rect::from_xywh(0, 0, 1, 1); NUM_TRACKS];
    let mut track_vol_dec = [Rect::from_xywh(0, 0, 1, 1); NUM_TRACKS];
    let mut track_vol_bar = [Rect::from_xywh(0, 0, 1, 1); NUM_TRACKS];
    let mut track_vol_inc = [Rect::from_xywh(0, 0, 1, 1); NUM_TRACKS];
    let mut track_pan = [Rect::from_xywh(0, 0, 1, 1); NUM_TRACKS];
    let mut track_vu = [Rect::from_xywh(0, 0, 1, 1); NUM_TRACKS];

    for r in 0..NUM_TRACKS {
        let y0 = 140 + (r as i32) * 46;
        track_sel[r] = Rect::from_xywh(14, y0 + 4, 88, 38);
        track_mute[r] = Rect::from_xywh(105, y0 + 10, 22, 26);
        track_solo[r] = Rect::from_xywh(130, y0 + 10, 22, 26);
        track_vol_dec[r] = Rect::from_xywh(156, y0 + 11, 18, 24);
        track_vol_bar[r] = Rect::from_xywh(176, y0 + 11, 30, 24);
        track_vol_inc[r] = Rect::from_xywh(208, y0 + 11, 18, 24);
        track_pan[r] = Rect::from_xywh(229, y0 + 11, 26, 24);
        track_vu[r] = Rect::from_xywh(258, y0 + 6, 16, 34);
    }

    let piano_track_btns = [
        (TRACK_BASS, Rect::from_xywh(294, 120, 78, 22)),
        (TRACK_LEAD, Rect::from_xywh(376, 120, 82, 22)),
        (TRACK_PAD, Rect::from_xywh(462, 120, 80, 22)),
    ];
    let piano_wave_btns = [
        (SynthWave::Saw, Rect::from_xywh(556, 120, 40, 22)),
        (SynthWave::Square, Rect::from_xywh(599, 120, 40, 22)),
        (SynthWave::Triangle, Rect::from_xywh(642, 120, 40, 22)),
        (SynthWave::Sine, Rect::from_xywh(685, 120, 40, 22)),
    ];

    let file_rows = [
        Rect::from_xywh(808, 546, 186, 22),
        Rect::from_xywh(808, 571, 186, 22),
        Rect::from_xywh(808, 596, 186, 22),
    ];

    Layout {
        toolbar1: Rect::from_xywh(8, 36, 992, 34),
        btn_play: Rect::from_xywh(14, 41, 60, 24),
        btn_mode: Rect::from_xywh(78, 41, 48, 24),
        btn_bpm_dec: Rect::from_xywh(132, 41, 22, 24),
        bpm_pill: Rect::from_xywh(156, 41, 60, 24),
        btn_bpm_inc: Rect::from_xywh(218, 41, 22, 24),
        btn_swg_dec: Rect::from_xywh(246, 41, 22, 24),
        swg_pill: Rect::from_xywh(270, 41, 60, 24),
        btn_swg_inc: Rect::from_xywh(332, 41, 22, 24),
        btn_undo: Rect::from_xywh(360, 41, 42, 24),
        btn_redo: Rect::from_xywh(405, 41, 42, 24),
        btn_clear: Rect::from_xywh(453, 41, 44, 24),
        btn_rand: Rect::from_xywh(500, 41, 44, 24),
        btn_rate: Rect::from_xywh(550, 41, 44, 24),
        btn_exp_wav: Rect::from_xywh(600, 41, 76, 24),
        btn_exp_mid: Rect::from_xywh(680, 41, 72, 24),
        btn_imp_mid: Rect::from_xywh(756, 41, 72, 24),
        btn_save: Rect::from_xywh(834, 41, 76, 24),
        btn_load: Rect::from_xywh(914, 41, 78, 24),

        toolbar2: Rect::from_xywh(8, 74, 992, 34),
        btn_pat,
        btn_arr,
        tab_seq: Rect::from_xywh(296, 79, 88, 24),
        tab_piano: Rect::from_xywh(388, 79, 88, 24),
        btn_preset,
        filename_box: Rect::from_xywh(812, 79, 180, 24),

        mixer_panel: Rect::from_xywh(8, 114, 272, 398),
        track_sel,
        track_mute,
        track_solo,
        track_vol_dec,
        track_vol_bar,
        track_vol_inc,
        track_pan,
        track_vu,

        grid_panel: Rect::from_xywh(286, 114, 714, 398),
        grid_inner: Rect::from_xywh(292, 140, 704, 368),
        piano_track_btns,
        piano_wave_btns,
        piano_grid_rect: Rect::from_xywh(342, 148, 654, 360),

        scope_card: Rect::from_xywh(8, 518, 412, 108),
        scope_plot: Rect::from_xywh(14, 540, 400, 80),

        fx_card: Rect::from_xywh(426, 518, 370, 108),
        btn_sel_wave: Rect::from_xywh(434, 524, 96, 24),
        btn_sel_vol_dec: Rect::from_xywh(536, 524, 24, 24),
        btn_sel_vol_inc: Rect::from_xywh(562, 524, 24, 24),
        btn_sel_pan_dec: Rect::from_xywh(592, 524, 24, 24),
        btn_sel_pan_inc: Rect::from_xywh(618, 524, 24, 24),
        adsr_pill: Rect::from_xywh(648, 524, 140, 24),

        btn_lpf_toggle: Rect::from_xywh(434, 556, 74, 26),
        btn_cut_dec: Rect::from_xywh(514, 556, 24, 26),
        cut_pill: Rect::from_xywh(540, 556, 86, 26),
        btn_cut_inc: Rect::from_xywh(628, 556, 24, 26),
        btn_res_dec: Rect::from_xywh(658, 556, 24, 26),
        res_pill: Rect::from_xywh(684, 556, 78, 26),
        btn_res_inc: Rect::from_xywh(764, 556, 24, 26),

        btn_dly_toggle: Rect::from_xywh(434, 590, 74, 26),
        btn_mix_dec: Rect::from_xywh(514, 590, 24, 26),
        mix_pill: Rect::from_xywh(540, 590, 86, 26),
        btn_mix_inc: Rect::from_xywh(628, 590, 24, 26),
        btn_fb_dec: Rect::from_xywh(658, 590, 24, 26),
        fb_pill: Rect::from_xywh(684, 590, 78, 26),
        btn_fb_inc: Rect::from_xywh(764, 590, 24, 26),

        files_card: Rect::from_xywh(802, 518, 198, 108),
        btn_refresh_files: Rect::from_xywh(940, 522, 54, 20),
        file_rows,

        status_bar: Rect::from_xywh(8, 632, 992, 22),
    }
}

/// Sequencer pad rectangle for `(track, step)`.
#[inline]
pub fn step_pad_rect(track: usize, step: usize) -> Rect {
    let x = 294 + (step as i32) * 44;
    let y = 144 + (track as i32) * 46;
    Rect::from_xywh(x, y, 40, 38)
}

/// Step number ruler header cell for `step: 0..16`.
#[inline]
pub fn step_header_rect(step: usize) -> Rect {
    Rect::from_xywh(294 + (step as i32) * 44, 118, 40, 20)
}

/// Piano roll cell rectangle for `(step: 0..16, semitone: 0..24)`.
/// Top row (`row = 0`) is highest pitch `B4` (`semitone = 23`); bottom row is `C3` (`semitone = 0`).
#[inline]
pub fn piano_cell_rect(step: usize, semitone: usize) -> Rect {
    let row = (NUM_PIANO_NOTES - 1).saturating_sub(semitone);
    let x = 342 + (step as i32) * 41;
    let y = 148 + (row as i32) * 15;
    Rect::from_xywh(x, y, 39, 14)
}

/// Piano keyboard key rectangle for `semitone: 0..24`.
#[inline]
pub fn piano_key_rect(semitone: usize) -> Rect {
    let row = (NUM_PIANO_NOTES - 1).saturating_sub(semitone);
    Rect::from_xywh(290, 148 + (row as i32) * 15, 50, 14)
}

pub fn hit_test(l: &Layout, proj: &Project, x: i32, y: i32) -> Option<Hit> {
    // Row 1 toolbar
    if l.btn_play.contains_point(x, y) { return Some(Hit::PlayStop); }
    if l.btn_mode.contains_point(x, y) { return Some(Hit::PlayMode); }
    if l.btn_bpm_dec.contains_point(x, y) { return Some(Hit::BpmDec); }
    if l.btn_bpm_inc.contains_point(x, y) { return Some(Hit::BpmInc); }
    if l.btn_swg_dec.contains_point(x, y) { return Some(Hit::SwingDec); }
    if l.btn_swg_inc.contains_point(x, y) { return Some(Hit::SwingInc); }
    if l.btn_undo.contains_point(x, y) { return Some(Hit::Undo); }
    if l.btn_redo.contains_point(x, y) { return Some(Hit::Redo); }
    if l.btn_clear.contains_point(x, y) { return Some(Hit::ClearPattern); }
    if l.btn_rand.contains_point(x, y) { return Some(Hit::RandomizePattern); }
    if l.btn_rate.contains_point(x, y) { return Some(Hit::SampleRate); }
    if l.btn_exp_wav.contains_point(x, y) { return Some(Hit::ExportWav); }
    if l.btn_exp_mid.contains_point(x, y) { return Some(Hit::ExportMidi); }
    if l.btn_imp_mid.contains_point(x, y) { return Some(Hit::ImportMidi); }
    if l.btn_save.contains_point(x, y) { return Some(Hit::SaveProject); }
    if l.btn_load.contains_point(x, y) { return Some(Hit::LoadProject); }

    // Row 2 toolbar
    for i in 0..NUM_PATTERNS {
        if l.btn_pat[i].contains_point(x, y) {
            return Some(Hit::Pattern(i));
        }
    }
    for i in 0..4 {
        if l.btn_arr[i].contains_point(x, y) {
            return Some(Hit::ArrangementSlot(i));
        }
    }
    if l.tab_seq.contains_point(x, y) { return Some(Hit::ViewTab(ViewMode::Sequencer)); }
    if l.tab_piano.contains_point(x, y) { return Some(Hit::ViewTab(ViewMode::PianoRoll)); }
    for (i, &preset) in BeatPreset::ALL.iter().enumerate() {
        if l.btn_preset[i].contains_point(x, y) {
            return Some(Hit::Preset(preset));
        }
    }
    if l.filename_box.contains_point(x, y) { return Some(Hit::FilenameBox); }

    // Left Track Mixer
    for r in 0..NUM_TRACKS {
        if l.track_sel[r].contains_point(x, y) { return Some(Hit::TrackSelect(r)); }
        if l.track_mute[r].contains_point(x, y) { return Some(Hit::TrackMute(r)); }
        if l.track_solo[r].contains_point(x, y) { return Some(Hit::TrackSolo(r)); }
        if l.track_vol_dec[r].contains_point(x, y) { return Some(Hit::TrackVolDec(r)); }
        if l.track_vol_inc[r].contains_point(x, y) { return Some(Hit::TrackVolInc(r)); }
        if l.track_pan[r].contains_point(x, y) { return Some(Hit::TrackPanCycle(r)); }
    }

    // Main Grid (Sequencer or Piano Roll)
    match proj.view_mode {
        ViewMode::Sequencer => {
            if l.grid_inner.contains_point(x, y) {
                for tr in 0..NUM_TRACKS {
                    for st in 0..NUM_STEPS {
                        if step_pad_rect(tr, st).contains_point(x, y) {
                            return Some(Hit::StepPad(tr, st));
                        }
                    }
                }
            }
        }
        ViewMode::PianoRoll => {
            for &(tr, rect) in &l.piano_track_btns {
                if rect.contains_point(x, y) {
                    return Some(Hit::PianoMelodicTrack(tr));
                }
            }
            for &(w, rect) in &l.piano_wave_btns {
                if rect.contains_point(x, y) {
                    return Some(Hit::PianoWave(w));
                }
            }
            if l.piano_grid_rect.contains_point(x, y) {
                let col = ((x - 342) / 41) as usize;
                let row = ((y - 148) / 15) as usize;
                if col < NUM_STEPS && row < NUM_PIANO_NOTES {
                    let semi = (NUM_PIANO_NOTES - 1) - row;
                    return Some(Hit::PianoCell(col, semi));
                }
            }
        }
    }

    // Bottom FX Card
    if l.btn_sel_wave.contains_point(x, y) { return Some(Hit::SelWaveCycle); }
    if l.btn_sel_vol_dec.contains_point(x, y) { return Some(Hit::SelVolDec); }
    if l.btn_sel_vol_inc.contains_point(x, y) { return Some(Hit::SelVolInc); }
    if l.btn_sel_pan_dec.contains_point(x, y) { return Some(Hit::SelPanDec); }
    if l.btn_sel_pan_inc.contains_point(x, y) { return Some(Hit::SelPanInc); }

    if l.btn_lpf_toggle.contains_point(x, y) { return Some(Hit::LpfToggle); }
    if l.btn_cut_dec.contains_point(x, y) { return Some(Hit::LpfCutDec); }
    if l.btn_cut_inc.contains_point(x, y) { return Some(Hit::LpfCutInc); }
    if l.btn_res_dec.contains_point(x, y) { return Some(Hit::LpfResDec); }
    if l.btn_res_inc.contains_point(x, y) { return Some(Hit::LpfResInc); }

    if l.btn_dly_toggle.contains_point(x, y) { return Some(Hit::DelayToggle); }
    if l.btn_mix_dec.contains_point(x, y) { return Some(Hit::DelayMixDec); }
    if l.btn_mix_inc.contains_point(x, y) { return Some(Hit::DelayMixInc); }
    if l.btn_fb_dec.contains_point(x, y) { return Some(Hit::DelayFbDec); }
    if l.btn_fb_inc.contains_point(x, y) { return Some(Hit::DelayFbInc); }

    // Files Quick Panel
    if l.btn_refresh_files.contains_point(x, y) { return Some(Hit::RefreshFiles); }
    for slot in 0..FILES_VISIBLE {
        if l.file_rows[slot].contains_point(x, y) {
            return Some(Hit::FileRow(slot));
        }
    }

    None
}
