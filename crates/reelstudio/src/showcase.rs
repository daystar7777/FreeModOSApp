//! ReelStudio — Preloaded "FreeModOS 60s Launch Reel" 4-scene vertical showcase
//! plus clean blank-project & clip-creation helpers.

use alloc::{format, string::String, vec};

use crate::model::{
    beat_ms, ColorLook, ReelClip, ReelProject, ReframePreset, SafeZone, SceneKind, TitlePosition,
    TitleTemplate,
};

pub const SHOWCASE_TITLE: &str = "FreeModOS 60s Launch Reel";

/// Build the rich preloaded 4-scene vertical showcase.
/// Opens paused at 600 ms into Scene 1 with YouTube Shorts safe-zone ON,
/// 128 BPM beat-sync markers, and bold hook headlines across all 4 scenes.
pub fn build_launch_showcase() -> ReelProject {
    let bpm: u16 = 128;
    let five_beats = beat_ms(bpm) * 5; // 2345 ms (exact 5-beat cut at 128 BPM)

    let clips = vec![
        ReelClip {
            id: 1,
            name: String::from("01 Boot 0.4s"),
            scene: SceneKind::BootHorizon,
            duration_ms: five_beats,
            pan_x: 0,
            pan_y: 0,
            zoom_pct: 120,
            reframe: ReframePreset::PanTrack,
            look: ColorLook::Vivid,
            hook_text: String::from("0.4s RUST BOOT!"),
            caption_text: String::from("Bare-metal microkernel. Zero bloat."),
            template: TitleTemplate::ImpactYellow,
            position: TitlePosition::Top,
        },
        ReelClip {
            id: 2,
            name: String::from("02 Studio Suite"),
            scene: SceneKind::StudioSuite,
            duration_ms: five_beats,
            pan_x: 0,
            pan_y: -5,
            zoom_pct: 115,
            reframe: ReframePreset::AutoCenter,
            look: ColorLook::Cyber,
            hook_text: String::from("NATIVE RUST APPS"),
            caption_text: String::from("60fps software UI with zero floats."),
            template: TitleTemplate::NeonPill,
            position: TitlePosition::Center,
        },
        ReelClip {
            id: 3,
            name: String::from("03 AI Semantic"),
            scene: SceneKind::SemanticPulse,
            duration_ms: five_beats,
            pan_x: 10,
            pan_y: 0,
            zoom_pct: 125,
            reframe: ReframePreset::PanTrack,
            look: ColorLook::WarmFilm,
            hook_text: String::from("AI SEMANTIC BUS"),
            caption_text: String::from("Zero-coord control for every widget."),
            template: TitleTemplate::MinimalGlass,
            position: TitlePosition::Top,
        },
        ReelClip {
            id: 4,
            name: String::from("04 Launch Live"),
            scene: SceneKind::LaunchEmblem,
            duration_ms: five_beats,
            pan_x: 0,
            pan_y: 0,
            zoom_pct: 110,
            reframe: ReframePreset::AutoCenter,
            look: ColorLook::Vivid,
            hook_text: String::from("SHIP FREEMODOS"),
            caption_text: String::from("Build & export 9:16 reels natively."),
            template: TitleTemplate::GameBadge,
            position: TitlePosition::Center,
        },
    ];

    ReelProject {
        title: String::from(SHOWCASE_TITLE),
        bpm,
        beat_snap: true,
        safe_zone: SafeZone::YouTubeShorts,
        loop_playback: true,
        clips,
        next_clip_id: 5,
    }
}

/// Build a clean 1-clip blank vertical reel template.
pub fn build_blank_project() -> ReelProject {
    let bpm: u16 = 128;
    let four_beats = beat_ms(bpm) * 4;
    ReelProject {
        title: String::from("Untitled Vertical Reel"),
        bpm,
        beat_snap: true,
        safe_zone: SafeZone::YouTubeShorts,
        loop_playback: true,
        clips: vec![ReelClip {
            id: 1,
            name: String::from("01 Intro Scene"),
            scene: SceneKind::NeonCity,
            duration_ms: four_beats,
            pan_x: 0,
            pan_y: 0,
            zoom_pct: 110,
            reframe: ReframePreset::AutoCenter,
            look: ColorLook::Natural,
            hook_text: String::from("YOUR HOOK HERE"),
            caption_text: String::from("Tap to edit subtitle caption."),
            template: TitleTemplate::ImpactYellow,
            position: TitlePosition::Top,
        }],
        next_clip_id: 2,
    }
}

/// Construct a fresh scene clip aligned to 4 beats at `bpm`.
pub fn make_new_clip(id: u32, index: usize, bpm: u16) -> ReelClip {
    let scene = SceneKind::from_index(index);
    let (title_suffix, hook, caption, template, look) = match scene {
        SceneKind::BootHorizon => (
            "Boot Warp",
            "INSTANT LAUNCH",
            "Sub-second native startup.",
            TitleTemplate::ImpactYellow,
            ColorLook::Vivid,
        ),
        SceneKind::StudioSuite => (
            "Creator Deck",
            "ZERO LATENCY UI",
            "Pure integer rendering pipeline.",
            TitleTemplate::NeonPill,
            ColorLook::Cyber,
        ),
        SceneKind::SemanticPulse => (
            "Neural Pulse",
            "BEAT-SYNCED CUT",
            "Locked to your BPM grid.",
            TitleTemplate::MinimalGlass,
            ColorLook::WarmFilm,
        ),
        SceneKind::LaunchEmblem => (
            "Logo Sting",
            "FOLLOW FOR MORE",
            "Drop a comment below!",
            TitleTemplate::GameBadge,
            ColorLook::Vivid,
        ),
        SceneKind::NeonCity => (
            "Neon Drive",
            "NIGHT MODE VIBES",
            "Smart 16:9 to 9:16 reframe.",
            TitleTemplate::NeonPill,
            ColorLook::Cyber,
        ),
    };
    ReelClip {
        id,
        name: format!("{:02} {}", index + 1, title_suffix),
        scene,
        duration_ms: beat_ms(bpm) * 4,
        pan_x: 0,
        pan_y: 0,
        zoom_pct: 115,
        reframe: ReframePreset::AutoCenter,
        look,
        hook_text: String::from(hook),
        caption_text: String::from(caption),
        template,
        position: TitlePosition::Top,
    }
}
