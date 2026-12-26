//! StoryBoard Pro — Hand-crafted 6-board sci-fi / game trailer showcase:
//! **"Ep01 — Dawn Signal"** (`384x216` vector/sketch artwork across all 6 boards).
//!
//! Opens PAUSED on Board #2 (index 1) featuring Commander Mira's cockpit visor close-up,
//! cool marker shadows, amber rim light, cyan waveform reflection, and a bold crimson
//! directional camera-move arrow!

use alloc::{string::String, vec, vec::Vec};

use crate::model::{
    Board, CameraMove, Point, ShotType, Stroke, StrokeKind, SWATCH_ACTION_RED, SWATCH_AMBER,
    SWATCH_BLUEPRINT, SWATCH_CHARCOAL, SWATCH_COOL_WASH, SWATCH_CYAN, SWATCH_PAPER,
    SWATCH_WARM_GRAY,
};

pub const SHOWCASE_TITLE: &str = "Ep01 - Dawn Signal";

fn pts(pairs: &[(i16, i16)]) -> Vec<Point> {
    pairs.iter().map(|&(x, y)| Point::new(x, y)).collect()
}

fn pencil(color: u8, thickness: u8, pairs: &[(i16, i16)]) -> Stroke {
    Stroke::new(StrokeKind::Pencil, color, thickness, pts(pairs))
}

fn marker(color: u8, thickness: u8, pairs: &[(i16, i16)]) -> Stroke {
    Stroke::new(StrokeKind::Marker, color, thickness, pts(pairs))
}

fn line(color: u8, thickness: u8, x0: i16, y0: i16, x1: i16, y1: i16) -> Stroke {
    Stroke::new(StrokeKind::Line, color, thickness, vec![Point::new(x0, y0), Point::new(x1, y1)])
}

fn rect(color: u8, thickness: u8, x0: i16, y0: i16, x1: i16, y1: i16) -> Stroke {
    Stroke::new(StrokeKind::Rect, color, thickness, vec![Point::new(x0, y0), Point::new(x1, y1)])
}

fn ellipse(color: u8, thickness: u8, x0: i16, y0: i16, x1: i16, y1: i16) -> Stroke {
    Stroke::new(
        StrokeKind::Ellipse,
        color,
        thickness,
        vec![Point::new(x0, y0), Point::new(x1, y1)],
    )
}

fn cam_arrow(color: u8, thickness: u8, x0: i16, y0: i16, x1: i16, y1: i16) -> Stroke {
    Stroke::new(
        StrokeKind::CameraArrow,
        color,
        thickness,
        vec![Point::new(x0, y0), Point::new(x1, y1)],
    )
}

/// Build the 6-board sci-fi / game trailer storyboard showcase ("Ep01 - Dawn Signal").
pub fn build_dawn_signal_showcase() -> Vec<Board> {
    vec![
        board_1_orbital_horizon(),
        board_2_mira_visor_closeup(),
        board_3_tactical_holo_ots(),
        board_4_canyon_dawn_spire(),
        board_5_valkyrie_dropship(),
        board_6_awakening_gate(),
    ]
}

/// Board #1 (WS · Dolly · 3.0s): Orbital Relay-7 silhouetted above an amber planetary dawn.
fn board_1_orbital_horizon() -> Board {
    let mut strokes = Vec::new();
    // Deep upper space wash + amber atmospheric horizon glow
    strokes.push(marker(SWATCH_COOL_WASH, 8, &[(10, 24), (190, 22), (374, 24), (374, 62), (10, 62)]));
    strokes.push(marker(SWATCH_COOL_WASH, 8, &[(10, 92), (190, 88), (374, 92)]));
    strokes.push(marker(SWATCH_AMBER, 8, &[(12, 146), (120, 128), (240, 126), (372, 148)]));
    strokes.push(marker(SWATCH_WARM_GRAY, 8, &[(10, 184), (192, 166), (374, 188), (374, 208), (10, 208)]));
    // Planet limb curve
    strokes.push(pencil(
        SWATCH_CHARCOAL,
        4,
        &[(0, 168), (58, 148), (128, 136), (196, 132), (266, 136), (332, 149), (383, 168)],
    ));
    strokes.push(pencil(
        SWATCH_AMBER,
        2,
        &[(8, 160), (74, 140), (144, 129), (210, 126), (278, 131), (344, 144), (378, 160)],
    ));
    // Orbital Relay-7 truss + dish on right rule-of-thirds intersection
    strokes.push(line(SWATCH_CHARCOAL, 4, 212, 74, 304, 60));
    strokes.push(rect(SWATCH_CHARCOAL, 2, 246, 54, 274, 82));
    strokes.push(rect(SWATCH_CHARCOAL, 2, 198, 52, 232, 68));
    strokes.push(rect(SWATCH_CHARCOAL, 2, 286, 46, 326, 62));
    strokes.push(line(SWATCH_BLUEPRINT, 2, 215, 52, 215, 68));
    strokes.push(line(SWATCH_BLUEPRINT, 2, 306, 46, 306, 62));
    // Parabolic relay dish + incoming cyan signal rings
    strokes.push(ellipse(SWATCH_CHARCOAL, 4, 248, 82, 286, 114));
    strokes.push(line(SWATCH_CHARCOAL, 2, 267, 98, 250, 112));
    strokes.push(ellipse(SWATCH_CYAN, 2, 224, 102, 260, 128));
    strokes.push(ellipse(SWATCH_CYAN, 2, 206, 108, 268, 144));
    // Distant stars + horizon perspective guide
    strokes.push(line(SWATCH_PAPER, 2, 46, 34, 48, 34));
    strokes.push(line(SWATCH_PAPER, 2, 92, 22, 94, 22));
    strokes.push(line(SWATCH_PAPER, 2, 146, 44, 148, 44));
    strokes.push(line(SWATCH_PAPER, 2, 338, 26, 340, 26));
    strokes.push(line(SWATCH_BLUEPRINT, 1, 20, 132, 364, 132));
    // Bold red dolly-in arrow pointing toward Orbital Relay-7
    strokes.push(cam_arrow(SWATCH_ACTION_RED, 4, 54, 108, 178, 84));

    Board {
        shot_type: ShotType::Ws,
        camera_move: CameraMove::Dolly,
        duration_ds: 30,
        action: String::from("Orbital Relay-7 drifts over the amber terminator. Dish locks onto an unknown pulse."),
        dialogue: String::from("(VO) Three centuries of silence... broken in four seconds."),
        strokes,
    }
}

/// Board #2 (CU · Dolly · 2.5s) — OPENING SHOWCASE BOARD!
/// Commander Mira close-up inside cockpit: helmet silhouette, glowing cyan visor pulse,
/// amber rim light, rough storyboard sketch lines, and bold crimson directional camera-move arrow!
fn board_2_mira_visor_closeup() -> Board {
    let mut strokes = Vec::new();
    // Cockpit background shadow washes (cool gray-blue ribs & warm rim light from right)
    strokes.push(marker(SWATCH_COOL_WASH, 8, &[(14, 20), (88, 22), (82, 112), (24, 128), (18, 198)]));
    strokes.push(marker(SWATCH_COOL_WASH, 8, &[(296, 18), (370, 20), (368, 104), (318, 118)]));
    strokes.push(marker(SWATCH_WARM_GRAY, 8, &[(112, 162), (186, 154), (266, 168), (282, 204), (96, 204)]));
    // Glowing cyan visor reflection wash + amber cockpit light rim
    strokes.push(marker(SWATCH_CYAN, 4, &[(148, 92), (186, 86), (228, 90), (222, 112), (154, 112)]));
    strokes.push(marker(SWATCH_AMBER, 4, &[(238, 56), (254, 88), (252, 136), (236, 162)]));

    // Cockpit structural perspective struts (Blueprint construction lines)
    strokes.push(line(SWATCH_BLUEPRINT, 2, 0, 42, 92, 76));
    strokes.push(line(SWATCH_BLUEPRINT, 2, 0, 144, 78, 130));
    strokes.push(line(SWATCH_BLUEPRINT, 2, 383, 36, 294, 72));
    strokes.push(rect(SWATCH_WARM_GRAY, 2, 24, 146, 76, 182));
    strokes.push(line(SWATCH_CYAN, 2, 32, 164, 68, 164));

    // Commander Mira helmet dome & jaw guard (expressive rough charcoal storyboard sketch!)
    strokes.push(ellipse(SWATCH_CHARCOAL, 4, 124, 34, 254, 168));
    strokes.push(pencil(
        SWATCH_CHARCOAL,
        4,
        &[(128, 118), (138, 152), (168, 174), (208, 174), (240, 152), (250, 116)],
    ));
    // Helmet crest & ear comms pods
    strokes.push(pencil(SWATCH_CHARCOAL, 2, &[(172, 36), (188, 28), (206, 36)]));
    strokes.push(rect(SWATCH_CHARCOAL, 2, 114, 92, 128, 126));
    strokes.push(rect(SWATCH_CHARCOAL, 2, 250, 92, 264, 126));
    strokes.push(line(SWATCH_CHARCOAL, 2, 260, 92, 274, 48)); // comms antenna

    // Visor glass frame + expressive eyes & reflected dawn signal waveform
    strokes.push(pencil(
        SWATCH_CHARCOAL,
        4,
        &[
            (142, 82),
            (168, 72),
            (212, 72),
            (238, 82),
            (234, 122),
            (204, 132),
            (172, 132),
            (144, 120),
            (142, 82),
        ],
    ));
    // Subtle eyes & brow silhouette behind tinted visor
    strokes.push(pencil(SWATCH_CHARCOAL, 2, &[(160, 96), (174, 94), (182, 97)]));
    strokes.push(pencil(SWATCH_CHARCOAL, 2, &[(198, 97), (208, 94), (222, 96)]));
    strokes.push(pencil(SWATCH_CHARCOAL, 2, &[(168, 102), (174, 102)]));
    strokes.push(pencil(SWATCH_CHARCOAL, 2, &[(208, 102), (214, 102)]));
    // Reflected signal waveform pulsing across the visor glass
    strokes.push(pencil(
        SWATCH_CYAN,
        2,
        &[
            (148, 112),
            (164, 112),
            (172, 100),
            (180, 120),
            (190, 92),
            (200, 122),
            (208, 106),
            (216, 112),
            (230, 112),
        ],
    ));
    // Amber visor specular highlight streak
    strokes.push(line(SWATCH_AMBER, 2, 224, 78, 232, 96));

    // Armored collar & shoulders framing lower third
    strokes.push(pencil(
        SWATCH_CHARCOAL,
        4,
        &[(72, 214), (104, 174), (144, 162), (168, 182), (212, 182), (236, 162), (278, 174), (312, 214)],
    ));
    strokes.push(pencil(SWATCH_WARM_GRAY, 2, &[(128, 186), (156, 206)]));
    strokes.push(pencil(SWATCH_WARM_GRAY, 2, &[(252, 186), (224, 206)]));

    // BOLD Crimson Directional Camera Move Arrows (Dolly push-in toward Mira's visor!)
    strokes.push(cam_arrow(SWATCH_ACTION_RED, 4, 28, 62, 108, 92));
    strokes.push(cam_arrow(SWATCH_ACTION_RED, 4, 356, 148, 274, 120));

    Board {
        shot_type: ShotType::Cu,
        camera_move: CameraMove::Dolly,
        duration_ds: 25,
        action: String::from("Push in tight on Mira's visor as the dawn waveform illuminates her eyes."),
        dialogue: String::from("MIRA: That's not beacon drift. That's a live handshake."),
        strokes,
    }
}

/// Board #3 (OTS · Pan R · 2.5s): Over-the-shoulder holo-table triangulation lock.
fn board_3_tactical_holo_ots() -> Board {
    let mut strokes = Vec::new();
    // Foreground left OTS shoulder/head silhouette wash
    strokes.push(marker(SWATCH_CHARCOAL, 8, &[(22, 74), (56, 72), (68, 134), (92, 194), (20, 202)]));
    strokes.push(marker(SWATCH_COOL_WASH, 8, &[(130, 172), (250, 168), (364, 176), (364, 206), (126, 206)]));
    strokes.push(marker(SWATCH_CYAN, 4, &[(168, 104), (242, 84), (304, 108), (240, 136)]));

    // Foreground OTS silhouette outline
    strokes.push(ellipse(SWATCH_CHARCOAL, 4, 16, 48, 86, 122));
    strokes.push(pencil(SWATCH_CHARCOAL, 4, &[(8, 136), (62, 122), (108, 152), (122, 214)]));

    // Tactical holo-console table in perspective
    strokes.push(pencil(SWATCH_CHARCOAL, 4, &[(118, 172), (168, 148), (336, 148), (376, 174)]));
    strokes.push(line(SWATCH_CHARCOAL, 2, 132, 172, 132, 214));
    strokes.push(line(SWATCH_CHARCOAL, 2, 356, 172, 356, 214));

    // Projected holographic planet grid & triangulation lock
    strokes.push(ellipse(SWATCH_CYAN, 2, 176, 62, 294, 138));
    strokes.push(ellipse(SWATCH_BLUEPRINT, 2, 198, 72, 272, 128));
    strokes.push(line(SWATCH_CYAN, 2, 176, 100, 294, 100));
    strokes.push(line(SWATCH_CYAN, 2, 235, 62, 235, 138));
    // Red triangulation target triangle on Sector 9
    strokes.push(pencil(SWATCH_ACTION_RED, 2, &[(248, 82), (274, 114), (226, 112), (248, 82)]));
    strokes.push(line(SWATCH_AMBER, 2, 248, 98, 326, 70));
    strokes.push(rect(SWATCH_AMBER, 2, 326, 54, 370, 86));

    // Cockpit canopy frame behind console
    strokes.push(line(SWATCH_WARM_GRAY, 2, 92, 0, 138, 62));
    strokes.push(line(SWATCH_WARM_GRAY, 2, 372, 0, 332, 48));

    // Sweeping Pan R blocking arrow
    strokes.push(cam_arrow(SWATCH_ACTION_RED, 4, 152, 40, 316, 40));

    Board {
        shot_type: ShotType::Ots,
        camera_move: CameraMove::PanR,
        duration_ds: 25,
        action: String::from("Pan right across the holo-table as coordinates lock onto Canyon Sector 9."),
        dialogue: String::from("AI: Origin confirmed. Surface depth four hundred meters."),
        strokes,
    }
}

/// Board #4 (WS · Tilt Up · 3.0s): Towering ancient Dawn Spire hidden inside basalt canyon walls.
fn board_4_canyon_dawn_spire() -> Board {
    let mut strokes = Vec::new();
    // Sky mist wash & dark canyon cliff shadows
    strokes.push(marker(SWATCH_AMBER, 8, &[(116, 30), (192, 26), (268, 30)]));
    strokes.push(marker(SWATCH_COOL_WASH, 8, &[(16, 40), (76, 86), (92, 198), (18, 202)]));
    strokes.push(marker(SWATCH_COOL_WASH, 8, &[(366, 38), (306, 88), (294, 198), (366, 202)]));
    strokes.push(marker(SWATCH_WARM_GRAY, 8, &[(112, 190), (192, 180), (272, 192)]));

    // Jagged basalt canyon cliffs left & right
    strokes.push(pencil(
        SWATCH_CHARCOAL,
        4,
        &[(0, 24), (58, 38), (88, 86), (112, 134), (128, 178), (94, 214)],
    ));
    strokes.push(pencil(
        SWATCH_CHARCOAL,
        4,
        &[(383, 20), (324, 40), (294, 90), (272, 138), (258, 178), (288, 214)],
    ));
    // Canyon depth strata lines
    strokes.push(pencil(SWATCH_WARM_GRAY, 2, &[(14, 94), (72, 108), (104, 146)]));
    strokes.push(pencil(SWATCH_WARM_GRAY, 2, &[(368, 92), (312, 106), (280, 148)]));

    // Towering ancient monolith Dawn Spire in center third
    strokes.push(pencil(
        SWATCH_CHARCOAL,
        4,
        &[(166, 188), (178, 62), (192, 34), (206, 62), (218, 188)],
    ));
    strokes.push(line(SWATCH_CHARCOAL, 2, 192, 34, 192, 188));
    strokes.push(line(SWATCH_AMBER, 4, 192, 34, 192, 4)); // Skyward beacon beam
    strokes.push(ellipse(SWATCH_CYAN, 2, 166, 78, 218, 96));
    strokes.push(ellipse(SWATCH_CYAN, 2, 158, 116, 226, 136));
    // Mist floor bands
    strokes.push(pencil(SWATCH_PAPER, 4, &[(126, 170), (192, 166), (256, 172)]));

    // Bold upward Tilt Up camera arrow
    strokes.push(cam_arrow(SWATCH_ACTION_RED, 4, 134, 164, 134, 52));

    Board {
        shot_type: ShotType::Ws,
        camera_move: CameraMove::TiltUp,
        duration_ds: 30,
        action: String::from("Tilt up the basalt canyon walls to reveal the buried Dawn Spire."),
        dialogue: String::from("(SFX) Low sub-bass hum vibrates through the canyon dust."),
        strokes,
    }
}

/// Board #5 (MS · Pan L · 2.0s): VTOL dropship Valkyrie banking hard through canyon mist.
fn board_5_valkyrie_dropship() -> Board {
    let mut strokes = Vec::new();
    // Canyon speed-blur washes & fiery thruster glow
    strokes.push(marker(SWATCH_WARM_GRAY, 8, &[(18, 156), (160, 146), (366, 162), (366, 204), (18, 204)]));
    strokes.push(marker(SWATCH_AMBER, 4, &[(266, 116), (318, 132), (356, 144)]));
    strokes.push(marker(SWATCH_CYAN, 4, &[(252, 108), (294, 120)]));
    strokes.push(marker(SWATCH_COOL_WASH, 4, &[(118, 92), (194, 82), (244, 100), (176, 118)]));

    // Dynamic diagonal speed lines
    strokes.push(line(SWATCH_BLUEPRINT, 2, 24, 34, 114, 52));
    strokes.push(line(SWATCH_BLUEPRINT, 2, 268, 36, 372, 58));
    strokes.push(line(SWATCH_WARM_GRAY, 2, 18, 132, 92, 144));

    // Angular VTOL dropship fuselage banking hard left
    strokes.push(pencil(
        SWATCH_CHARCOAL,
        4,
        &[
            (92, 102),
            (142, 74),
            (226, 78),
            (268, 96),
            (256, 122),
            (182, 128),
            (116, 118),
            (92, 102),
        ],
    ));
    // Cockpit canopy glass + stubby VTOL wings & nacelles
    strokes.push(pencil(SWATCH_CYAN, 2, &[(108, 98), (138, 82), (164, 86), (146, 104), (108, 98)]));
    strokes.push(pencil(SWATCH_CHARCOAL, 4, &[(166, 80), (196, 48), (222, 54), (206, 80)]));
    strokes.push(pencil(SWATCH_CHARCOAL, 4, &[(172, 126), (146, 156), (178, 158), (206, 126)]));
    strokes.push(rect(SWATCH_CHARCOAL, 2, 232, 94, 266, 118));
    // Twin thruster flare cones
    strokes.push(pencil(SWATCH_AMBER, 4, &[(268, 100), (336, 118), (266, 116)]));
    strokes.push(pencil(SWATCH_CYAN, 2, &[(268, 106), (308, 116), (268, 112)]));

    // Bold leftward Pan L tracking arrow
    strokes.push(cam_arrow(SWATCH_ACTION_RED, 4, 294, 56, 118, 56));

    Board {
        shot_type: ShotType::Ms,
        camera_move: CameraMove::PanL,
        duration_ds: 20,
        action: String::from("Dropship Valkyrie banks hard through dust plumes toward the spire pad."),
        dialogue: String::from("MIRA: Thrusters hot - holding thirty meters above the ridge!"),
        strokes,
    }
}

/// Board #6 (ECU · Zoom In · 2.5s): Awakening Dawn Gate energy ring & title climax.
fn board_6_awakening_gate() -> Board {
    let mut strokes = Vec::new();
    // Radiant golden/cyan portal energy washes
    strokes.push(marker(SWATCH_AMBER, 8, &[(138, 70), (192, 58), (246, 70), (246, 136), (138, 136)]));
    strokes.push(marker(SWATCH_CYAN, 4, &[(162, 82), (192, 74), (222, 82), (222, 122), (162, 122)]));
    strokes.push(marker(SWATCH_CHARCOAL, 8, &[(16, 184), (192, 172), (368, 186), (368, 208), (16, 208)]));

    // Concentric awakening Dawn Gate rings
    strokes.push(ellipse(SWATCH_CHARCOAL, 4, 114, 26, 270, 178));
    strokes.push(ellipse(SWATCH_AMBER, 4, 134, 44, 250, 160));
    strokes.push(ellipse(SWATCH_CYAN, 2, 156, 66, 228, 138));
    // Radial energy rays bursting from center
    strokes.push(line(SWATCH_AMBER, 2, 192, 102, 74, 34));
    strokes.push(line(SWATCH_AMBER, 2, 192, 102, 310, 34));
    strokes.push(line(SWATCH_CYAN, 2, 192, 102, 64, 138));
    strokes.push(line(SWATCH_CYAN, 2, 192, 102, 320, 138));

    // Foreground ridge & tiny heroic Mira silhouette for immense scale
    strokes.push(pencil(SWATCH_CHARCOAL, 4, &[(0, 186), (118, 172), (192, 168), (274, 174), (383, 188)]));
    strokes.push(line(SWATCH_CHARCOAL, 4, 192, 146, 192, 170)); // Hero torso
    strokes.push(ellipse(SWATCH_CHARCOAL, 2, 188, 138, 196, 146)); // Hero helmet

    // Converging Zoom In crimson blocking arrows
    strokes.push(cam_arrow(SWATCH_ACTION_RED, 4, 42, 44, 122, 78));
    strokes.push(cam_arrow(SWATCH_ACTION_RED, 4, 342, 44, 262, 78));

    Board {
        shot_type: ShotType::Ecu,
        camera_move: CameraMove::ZoomIn,
        duration_ds: 25,
        action: String::from("Snap zoom into the awakening Dawn Gate as the title card flares."),
        dialogue: String::from("TITLE: DAWN SIGNAL - FALL 2026"),
        strokes,
    }
}
