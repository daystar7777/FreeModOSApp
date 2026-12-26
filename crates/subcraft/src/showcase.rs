//! SubCraft — Preloaded 10-cue Korean+English YouTube Shorts / Tech Trailer showcase
//! spanning `00:00:00,000`..`00:00:32,000`, opening paused on Cue #3 (index 2).

use alloc::{string::String, vec::Vec};

use crate::model::Cue;

pub const SHOWCASE_TITLE: &str = "FreeModOS Shorts Trailer";
pub const SHOWCASE_INITIAL_CUE: usize = 2; // Cue #3 (1-based)
pub const SHOWCASE_INITIAL_PLAYHEAD_MS: u32 = 7_600; // Right inside Cue #3 for active karaoke word

pub fn build_showcase_cues() -> Vec<Cue> {
    let mut cues = Vec::with_capacity(10);
    cues.push(Cue::new(
        1,
        200,
        2_800,
        "Host",
        "세상을 바꾸는 네이티브 OS\nMeet FreeModOS built from scratch",
    ));
    cues.push(Cue::new(
        2,
        3_000,
        5_800,
        "Host",
        "부팅 1초, 딜레이 제로!\nOne-second boot, zero latency",
    ));
    cues.push(Cue::new(
        3,
        6_000,
        9_400,
        "Narrator",
        "SubCraft로 쇼츠 자막 완성\nPro kinetic captions in seconds",
    ));
    cues.push(Cue::new(
        4,
        9_600,
        12_600,
        "Editor",
        "16:9 와이드부터 9:16 쇼츠까지\nSwitch 16:9 and 9:16 live",
    ));
    cues.push(Cue::new(
        5,
        12_800,
        15_800,
        "Editor",
        "파형 타임라인에 딱 맞는 싱크\nSnap every cue to the waveform",
    ));
    cues.push(Cue::new(
        6,
        16_000,
        19_000,
        "Host",
        "키네틱 카라오케 단어 강조 효과\nWord-by-word kinetic pop style",
    ));
    cues.push(Cue::new(
        7,
        19_200,
        21_400,
        "SFX",
        "SRT · ASS · WebVTT 원클릭 내보내기!\nInstant SRT, ASS and VTT export!",
    ));
    cues.push(Cue::new(
        8,
        21_800,
        25_000,
        "Narrator",
        "CPS 가독성 체크로 완벽한 호흡\nReal-time CPS readability meter",
    ));
    cues.push(Cue::new(
        9,
        25_400,
        28_600,
        "Host",
        "FFmpeg 번인 스크립트까지 자동 생성\nOne-click FFmpeg burn-in script",
    ));
    cues.push(Cue::new(
        10,
        29_000,
        32_000,
        "Outro",
        "지금 바로 SubCraft를 시작하세요!\nStart crafting with SubCraft today",
    ));
    cues
}

pub fn default_project_path() -> String {
    String::from("/home/subcraft_project.sub.json")
}
