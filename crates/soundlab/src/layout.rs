//! Deterministic UI layout geometry and hit-testing for SoundLab.
//! Shared between host unit tests and bare-metal FreeModOS rendering.

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use gui_core::Rect;

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIN_W: u32 = 820;
pub const WIN_H: u32 = 560;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_Y: i32 = TITLEBAR_H;
pub const TOOLBAR_H: i32 = 44;
pub const SUBBAR_Y: i32 = TOOLBAR_Y + TOOLBAR_H; // 76
pub const SUBBAR_H: i32 = 38;
pub const WORKSPACE_Y: i32 = SUBBAR_Y + SUBBAR_H; // 114
pub const STATUS_H: i32 = 28;
pub const STATUS_Y: i32 = WIN_H as i32 - STATUS_H - 1; // 531
pub const WORKSPACE_BOTTOM: i32 = STATUS_Y; // 531

pub const SIDEBAR_X: i32 = 1;
pub const SIDEBAR_W: i32 = 228;
pub const MAIN_X: i32 = SIDEBAR_X + SIDEBAR_W; // 229
pub const MAIN_RIGHT: i32 = WIN_W as i32 - 1; // 819

pub const FILE_VISIBLE_ROWS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTab {
    Synth,
    FxInfo,
    Files,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowseDir {
    Home,
    AppData,
}

impl BrowseDir {
    pub fn path(self) -> &'static str {
        match self {
            Self::Home => "/home",
            Self::AppData => "/home/.appdata/soundlab",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaveShape {
    Sine,
    Square,
    Saw,
    Triangle,
    Chord,
    Chirp,
}

impl WaveShape {
    pub const ALL: [Self; 6] = [
        Self::Sine,
        Self::Square,
        Self::Saw,
        Self::Triangle,
        Self::Chord,
        Self::Chirp,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Sine => "Sine",
            Self::Square => "Square",
            Self::Saw => "Saw",
            Self::Triangle => "Tri",
            Self::Chord => "Chord",
            Self::Chirp => "Chirp",
        }
    }

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or(Self::Sine)
    }

    pub fn index(self) -> usize {
        match self {
            Self::Sine => 0,
            Self::Square => 1,
            Self::Saw => 2,
            Self::Triangle => 3,
            Self::Chord => 4,
            Self::Chirp => 5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditAction {
    Trim,
    Cut,
    Silence,
    FadeIn,
    FadeOut,
    Normalize,
    GainDown,
    GainUp,
    Reverse,
    SelectAll,
    ClearSel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DspEffect {
    DcRemove,
    LowPass,
    HighPass,
    Echo,
    SoftClip,
    InvertPhase,
    MonoMix,
    StereoWiden,
}

impl DspEffect {
    pub const ALL: [Self; 8] = [
        Self::DcRemove,
        Self::LowPass,
        Self::HighPass,
        Self::Echo,
        Self::SoftClip,
        Self::InvertPhase,
        Self::MonoMix,
        Self::StereoWiden,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::DcRemove => "DC Remove",
            Self::LowPass => "Low-Pass",
            Self::HighPass => "High-Pass",
            Self::Echo => "Echo 180ms",
            Self::SoftClip => "Soft Clip",
            Self::InvertPhase => "Invert",
            Self::MonoMix => "Mono Mix",
            Self::StereoWiden => "Stereo Wide",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    // Top transport bar
    PlayPause,
    Stop,
    LoopToggle,
    ZoomOut,
    ZoomFit,
    ZoomIn,
    Undo,
    Redo,

    // Edit ribbon
    Edit(EditAction),

    // Sidebar tabs
    Tab(SidebarTab),

    // Synth tab controls
    SynthWave(WaveShape),
    FreqDown,
    FreqInput,
    FreqUp,
    DurDown,
    DurInput,
    DurUp,
    AmpDown,
    AmpInput,
    AmpUp,
    RateOption(usize), // 0 = 22050, 1 = 44100, 2 = 48000
    SynthGenerate,
    SynthMixOver,
    Preset(usize), // 0..4

    // FX / Info tab controls
    Dsp(DspEffect),
    QuickExport,

    // Files tab controls
    Browse(BrowseDir),
    FilesRefresh,
    FileRow(usize),
    FileScrollUp,
    FileScrollDown,
    FileLoad,
    FileDelete,
    FilenameInput,
    SaveWav,

    // Main waveform canvas controls
    ToggleChannelView,
    Ruler,
    Waveform,
    Minimap,
}

// --- Structural Regions ---

pub fn app_control_rect() -> Rect {
    Rect::from_xywh(0, 0, WIN_W as i32, TITLEBAR_H)
}

pub fn toolbar_rect() -> Rect {
    Rect::new(1, TOOLBAR_Y, MAIN_RIGHT, SUBBAR_Y)
}

pub fn subbar_rect() -> Rect {
    Rect::new(1, SUBBAR_Y, MAIN_RIGHT, WORKSPACE_Y)
}

pub fn sidebar_rect() -> Rect {
    Rect::new(SIDEBAR_X, WORKSPACE_Y, MAIN_X, WORKSPACE_BOTTOM)
}

pub fn main_stage_rect() -> Rect {
    Rect::new(MAIN_X, WORKSPACE_Y, MAIN_RIGHT, WORKSPACE_BOTTOM)
}

pub fn status_rect() -> Rect {
    Rect::new(1, STATUS_Y, MAIN_RIGHT, WIN_H as i32 - 1)
}

// --- Top Toolbar Widgets ---

pub fn play_btn_rect() -> Rect {
    Rect::from_xywh(12, TOOLBAR_Y + 8, 68, 28)
}

pub fn stop_btn_rect() -> Rect {
    Rect::from_xywh(86, TOOLBAR_Y + 8, 50, 28)
}

pub fn loop_btn_rect() -> Rect {
    Rect::from_xywh(142, TOOLBAR_Y + 8, 52, 28)
}

pub fn timecode_rect() -> Rect {
    Rect::from_xywh(202, TOOLBAR_Y + 7, 158, 30)
}

pub fn zoom_out_rect() -> Rect {
    Rect::from_xywh(368, TOOLBAR_Y + 8, 30, 28)
}

pub fn zoom_fit_rect() -> Rect {
    Rect::from_xywh(401, TOOLBAR_Y + 8, 48, 28)
}

pub fn zoom_in_rect() -> Rect {
    Rect::from_xywh(452, TOOLBAR_Y + 8, 30, 28)
}

pub fn undo_btn_rect() -> Rect {
    Rect::from_xywh(492, TOOLBAR_Y + 8, 54, 28)
}

pub fn redo_btn_rect() -> Rect {
    Rect::from_xywh(550, TOOLBAR_Y + 8, 54, 28)
}

pub fn vu_meter_rect() -> Rect {
    Rect::from_xywh(614, TOOLBAR_Y + 7, 196, 30)
}

// --- Edit Ribbon Widgets ---

pub const EDIT_BUTTONS: [(EditAction, &str, i32, i32); 11] = [
    (EditAction::Trim, "Trim", 48, 50),
    (EditAction::Cut, "Cut", 103, 44),
    (EditAction::Silence, "Silence", 152, 60),
    (EditAction::FadeIn, "Fade In", 220, 64),
    (EditAction::FadeOut, "Fade Out", 289, 70),
    (EditAction::Normalize, "Normalize", 367, 78),
    (EditAction::GainDown, "-3 dB", 453, 56),
    (EditAction::GainUp, "+3 dB", 514, 56),
    (EditAction::Reverse, "Reverse", 578, 66),
    (EditAction::SelectAll, "Sel All", 652, 60),
    (EditAction::ClearSel, "Clear Sel", 717, 72),
];

pub fn edit_btn_rect(x: i32, w: i32) -> Rect {
    Rect::from_xywh(x, SUBBAR_Y + 6, w, 26)
}

// --- Sidebar Tabs ---

pub fn sidebar_tab_rect(tab: SidebarTab) -> Rect {
    let y = WORKSPACE_Y + 8; // 122
    match tab {
        SidebarTab::Synth => Rect::from_xywh(9, y, 68, 26),
        SidebarTab::FxInfo => Rect::from_xywh(80, y, 72, 26),
        SidebarTab::Files => Rect::from_xywh(155, y, 66, 26),
    }
}

// --- Synth Tab Widgets ---

pub fn synth_wave_rect(shape: WaveShape) -> Rect {
    let idx = shape.index() as i32;
    let col = idx % 3;
    let row = idx / 3;
    Rect::from_xywh(9 + col * 72, 174 + row * 28, 68, 24)
}

pub fn freq_minus_rect() -> Rect {
    Rect::from_xywh(62, 250, 26, 24)
}
pub fn freq_value_rect() -> Rect {
    Rect::from_xywh(91, 250, 100, 24)
}
pub fn freq_plus_rect() -> Rect {
    Rect::from_xywh(194, 250, 26, 24)
}

pub fn dur_minus_rect() -> Rect {
    Rect::from_xywh(62, 280, 26, 24)
}
pub fn dur_value_rect() -> Rect {
    Rect::from_xywh(91, 280, 100, 24)
}
pub fn dur_plus_rect() -> Rect {
    Rect::from_xywh(194, 280, 26, 24)
}

pub fn amp_minus_rect() -> Rect {
    Rect::from_xywh(62, 310, 26, 24)
}
pub fn amp_value_rect() -> Rect {
    Rect::from_xywh(91, 310, 100, 24)
}
pub fn amp_plus_rect() -> Rect {
    Rect::from_xywh(194, 310, 26, 24)
}

pub fn rate_option_rect(idx: usize) -> Rect {
    let x = 62 + (idx as i32) * 53;
    Rect::from_xywh(x, 342, 50, 22)
}

pub fn synth_generate_rect() -> Rect {
    Rect::from_xywh(9, 374, 103, 28)
}

pub fn synth_mix_rect() -> Rect {
    Rect::from_xywh(117, 374, 103, 28)
}

pub fn preset_btn_rect(idx: usize) -> Rect {
    Rect::from_xywh(9, 424 + (idx as i32) * 25, 211, 22)
}

// --- FX / Info Tab Widgets ---

pub fn telemetry_card_rect() -> Rect {
    Rect::from_xywh(9, 158, 211, 162)
}

pub fn dsp_btn_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(9 + col * 108, 344 + row * 31, 103, 26)
}

pub fn quick_export_rect() -> Rect {
    Rect::from_xywh(9, 480, 211, 32)
}

// --- Files Tab Widgets ---

pub fn browse_home_rect() -> Rect {
    Rect::from_xywh(9, 158, 66, 24)
}

pub fn browse_appdata_rect() -> Rect {
    Rect::from_xywh(79, 158, 76, 24)
}

pub fn files_refresh_rect() -> Rect {
    Rect::from_xywh(159, 158, 61, 24)
}

pub fn file_list_box_rect() -> Rect {
    Rect::from_xywh(9, 188, 211, 200)
}

pub fn file_row_rect(vis_row: usize) -> Rect {
    Rect::from_xywh(11, 190 + (vis_row as i32) * 24, 190, 22)
}

pub fn file_scroll_up_rect() -> Rect {
    Rect::from_xywh(202, 190, 16, 24)
}

pub fn file_scroll_down_rect() -> Rect {
    Rect::from_xywh(202, 362, 16, 24)
}

pub fn file_load_rect() -> Rect {
    Rect::from_xywh(9, 394, 103, 26)
}

pub fn file_delete_rect() -> Rect {
    Rect::from_xywh(117, 394, 103, 26)
}

pub fn filename_input_rect() -> Rect {
    Rect::from_xywh(9, 444, 211, 26)
}

pub fn save_wav_rect() -> Rect {
    Rect::from_xywh(9, 478, 211, 32)
}

// --- Main Stage Widgets ---

pub fn track_header_rect() -> Rect {
    Rect::from_xywh(238, 122, 573, 28)
}

pub fn track_info_rect() -> Rect {
    Rect::new(238, 122, 722, 150)
}

pub fn channel_view_btn_rect() -> Rect {
    Rect::from_xywh(725, 124, 84, 24)
}

pub fn ruler_rect() -> Rect {
    Rect::from_xywh(272, 156, 539, 20)
}

pub fn scale_gutter_rect() -> Rect {
    Rect::from_xywh(238, 176, 34, 220)
}

pub fn waveform_rect() -> Rect {
    Rect::from_xywh(272, 176, 539, 220)
}

pub fn minimap_rect() -> Rect {
    Rect::from_xywh(238, 402, 573, 22)
}

pub fn spectrum_card_rect() -> Rect {
    Rect::from_xywh(238, 430, 348, 93)
}

pub fn stats_card_rect() -> Rect {
    Rect::from_xywh(594, 430, 217, 93)
}

pub fn stats_top_rect() -> Rect {
    Rect::from_xywh(594, 430, 217, 46)
}

pub fn stats_bottom_rect() -> Rect {
    Rect::from_xywh(594, 476, 217, 47)
}

/// Deterministic hit-tester for all interactive widgets in SoundLab.
pub fn hit_test(x: i32, y: i32, tab: SidebarTab, visible_files: usize) -> Option<HitTarget> {
    // Top toolbar
    if play_btn_rect().contains_point(x, y) {
        return Some(HitTarget::PlayPause);
    }
    if stop_btn_rect().contains_point(x, y) {
        return Some(HitTarget::Stop);
    }
    if loop_btn_rect().contains_point(x, y) {
        return Some(HitTarget::LoopToggle);
    }
    if zoom_out_rect().contains_point(x, y) {
        return Some(HitTarget::ZoomOut);
    }
    if zoom_fit_rect().contains_point(x, y) {
        return Some(HitTarget::ZoomFit);
    }
    if zoom_in_rect().contains_point(x, y) {
        return Some(HitTarget::ZoomIn);
    }
    if undo_btn_rect().contains_point(x, y) {
        return Some(HitTarget::Undo);
    }
    if redo_btn_rect().contains_point(x, y) {
        return Some(HitTarget::Redo);
    }

    // Edit ribbon
    for &(action, _, bx, bw) in &EDIT_BUTTONS {
        if edit_btn_rect(bx, bw).contains_point(x, y) {
            return Some(HitTarget::Edit(action));
        }
    }

    // Sidebar tabs
    for candidate in [SidebarTab::Synth, SidebarTab::FxInfo, SidebarTab::Files] {
        if sidebar_tab_rect(candidate).contains_point(x, y) {
            return Some(HitTarget::Tab(candidate));
        }
    }

    // Tab-specific sidebar controls
    match tab {
        SidebarTab::Synth => {
            for shape in WaveShape::ALL {
                if synth_wave_rect(shape).contains_point(x, y) {
                    return Some(HitTarget::SynthWave(shape));
                }
            }
            if freq_minus_rect().contains_point(x, y) {
                return Some(HitTarget::FreqDown);
            }
            if freq_value_rect().contains_point(x, y) {
                return Some(HitTarget::FreqInput);
            }
            if freq_plus_rect().contains_point(x, y) {
                return Some(HitTarget::FreqUp);
            }
            if dur_minus_rect().contains_point(x, y) {
                return Some(HitTarget::DurDown);
            }
            if dur_value_rect().contains_point(x, y) {
                return Some(HitTarget::DurInput);
            }
            if dur_plus_rect().contains_point(x, y) {
                return Some(HitTarget::DurUp);
            }
            if amp_minus_rect().contains_point(x, y) {
                return Some(HitTarget::AmpDown);
            }
            if amp_value_rect().contains_point(x, y) {
                return Some(HitTarget::AmpInput);
            }
            if amp_plus_rect().contains_point(x, y) {
                return Some(HitTarget::AmpUp);
            }
            for i in 0..3 {
                if rate_option_rect(i).contains_point(x, y) {
                    return Some(HitTarget::RateOption(i));
                }
            }
            if synth_generate_rect().contains_point(x, y) {
                return Some(HitTarget::SynthGenerate);
            }
            if synth_mix_rect().contains_point(x, y) {
                return Some(HitTarget::SynthMixOver);
            }
            for i in 0..4 {
                if preset_btn_rect(i).contains_point(x, y) {
                    return Some(HitTarget::Preset(i));
                }
            }
        }
        SidebarTab::FxInfo => {
            for (i, &fx) in DspEffect::ALL.iter().enumerate() {
                if dsp_btn_rect(i).contains_point(x, y) {
                    return Some(HitTarget::Dsp(fx));
                }
            }
            if quick_export_rect().contains_point(x, y) {
                return Some(HitTarget::QuickExport);
            }
        }
        SidebarTab::Files => {
            if browse_home_rect().contains_point(x, y) {
                return Some(HitTarget::Browse(BrowseDir::Home));
            }
            if browse_appdata_rect().contains_point(x, y) {
                return Some(HitTarget::Browse(BrowseDir::AppData));
            }
            if files_refresh_rect().contains_point(x, y) {
                return Some(HitTarget::FilesRefresh);
            }
            if file_scroll_up_rect().contains_point(x, y) {
                return Some(HitTarget::FileScrollUp);
            }
            if file_scroll_down_rect().contains_point(x, y) {
                return Some(HitTarget::FileScrollDown);
            }
            let rows = visible_files.min(FILE_VISIBLE_ROWS);
            for r in 0..rows {
                if file_row_rect(r).contains_point(x, y) {
                    return Some(HitTarget::FileRow(r));
                }
            }
            if file_load_rect().contains_point(x, y) {
                return Some(HitTarget::FileLoad);
            }
            if file_delete_rect().contains_point(x, y) {
                return Some(HitTarget::FileDelete);
            }
            if filename_input_rect().contains_point(x, y) {
                return Some(HitTarget::FilenameInput);
            }
            if save_wav_rect().contains_point(x, y) {
                return Some(HitTarget::SaveWav);
            }
        }
    }

    // Main stage controls
    if channel_view_btn_rect().contains_point(x, y) {
        return Some(HitTarget::ToggleChannelView);
    }
    if ruler_rect().contains_point(x, y) {
        return Some(HitTarget::Ruler);
    }
    if waveform_rect().contains_point(x, y) {
        return Some(HitTarget::Waveform);
    }
    if minimap_rect().contains_point(x, y) {
        return Some(HitTarget::Minimap);
    }

    None
}
