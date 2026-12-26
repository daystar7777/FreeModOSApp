//! ScreenCraft — Rich 10-frame preloaded showcase ("FreeModOS Demo Capture")
//! plus synthetic screen snapshot generator for "+Capture".
//! 100% pure integer (`#![deny(clippy::float_arithmetic)]`).

use alloc::{format, string::String, vec::Vec};
use studio_io::RgbaImage;

use crate::compositor::{blend_over, draw_bitmap_text};
use crate::model::{DemoFrame, FrameSource, CAPTURE_H, CAPTURE_W};

fn fill_rect(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, r: u8, g: u8, b: u8) {
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(img.width as i32);
    let y1 = (y + h).min(img.height as i32);
    let px = RgbaImage::pack(r, g, b, 255);
    for py in y0..y1 {
        for px_x in x0..x1 {
            img.set(px_x as u32, py as u32, px);
        }
    }
}

fn fill_rect_alpha(
    img: &mut RgbaImage,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    r: u8,
    g: u8,
    b: u8,
    a: u8,
) {
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(img.width as i32);
    let y1 = (y + h).min(img.height as i32);
    for py in y0..y1 {
        for px_x in x0..x1 {
            let cur = img.get(px_x as u32, py as u32);
            img.set(px_x as u32, py as u32, blend_over(cur, r, g, b, a));
        }
    }
}

fn stroke_rect(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, r: u8, g: u8, b: u8) {
    fill_rect(img, x, y, w, 1, r, g, b);
    fill_rect(img, x, y + h - 1, w, 1, r, g, b);
    fill_rect(img, x, y, 1, h, r, g, b);
    fill_rect(img, x + w - 1, y, 1, h, r, g, b);
}

/// Render a crisp dark-glass FreeModOS Studio application capture (`320x192`) for frame `step` (`0..10`).
pub fn render_showcase_capture(step: u8) -> RgbaImage {
    let mut img = RgbaImage::new(CAPTURE_W, CAPTURE_H, RgbaImage::pack(11, 16, 30, 255))
        .unwrap_or_else(|| RgbaImage::new(1, 1, 0xFF0B_101E).unwrap());

    // Subtle app background gradient
    for y in 0..CAPTURE_H as i32 {
        let r = (12 + (y * 6) / CAPTURE_H as i32) as u8;
        let g = (17 + (y * 8) / CAPTURE_H as i32) as u8;
        let b = (30 + (y * 14) / CAPTURE_H as i32) as u8;
        fill_rect(&mut img, 0, y, CAPTURE_W as i32, 1, r, g, b);
    }

    // Left sidebar: workspace explorer (x = 0..76)
    fill_rect(&mut img, 0, 0, 76, CAPTURE_H as i32, 15, 22, 38);
    fill_rect(&mut img, 75, 0, 1, CAPTURE_H as i32, 36, 48, 74);
    draw_bitmap_text(&mut img, 8, 8, "FILES", 1, 100, 116, 139, 255);

    let files = ["MAIN.RS", "RENDER", "THEME", "DEPLOY"];
    let active_file = if step >= 5 { 3 } else { 0 };
    for (idx, fname) in files.iter().enumerate() {
        let fy = 22 + (idx as i32) * 18;
        if idx == active_file {
            fill_rect(&mut img, 5, fy - 2, 66, 14, 30, 58, 110);
            fill_rect(&mut img, 5, fy - 2, 2, 14, 56, 189, 248);
            draw_bitmap_text(&mut img, 11, fy + 1, fname, 1, 240, 249, 255, 255);
        } else {
            draw_bitmap_text(&mut img, 11, fy + 1, fname, 1, 148, 163, 184, 255);
        }
    }

    // Mini status card at bottom of sidebar
    fill_rect(&mut img, 7, 134, 62, 50, 20, 30, 52);
    stroke_rect(&mut img, 7, 134, 62, 50, 44, 62, 94);
    draw_bitmap_text(&mut img, 12, 140, "TARGET", 1, 129, 140, 248, 255);
    draw_bitmap_text(&mut img, 12, 152, "X86_64", 1, 226, 232, 240, 255);
    let badge_ok = step >= 6;
    fill_rect(
        &mut img,
        12,
        166,
        52,
        12,
        if badge_ok { 16 } else { 37 },
        if badge_ok { 128 } else { 78 },
        if badge_ok { 88 } else { 152 },
    );
    draw_bitmap_text(
        &mut img,
        17,
        169,
        if badge_ok { "READY" } else { "BUILD" },
        1,
        248,
        250,
        252,
        255,
    );

    // Top app bar inside main workspace (x = 76..320, y = 0..28)
    fill_rect(&mut img, 76, 0, 244, 28, 18, 26, 46);
    fill_rect(&mut img, 76, 27, 244, 1, 36, 48, 74);

    // Search/command pill
    fill_rect(&mut img, 84, 6, 112, 16, 26, 36, 62);
    stroke_rect(
        &mut img,
        84,
        6,
        112,
        16,
        if step == 2 { 56 } else { 52 },
        if step == 2 { 189 } else { 68 },
        if step == 2 { 248 } else { 98 },
    );
    draw_bitmap_text(&mut img, 90, 10, "CTRL+K CMD", 1, 148, 163, 184, 255);

    // Save button (bright indigo/cyan when clicked on Frame 4, step == 3!)
    let save_active = step == 3 || step == 4;
    fill_rect(
        &mut img,
        204,
        6,
        52,
        16,
        if save_active { 79 } else { 38 },
        if save_active { 70 } else { 56 },
        if save_active { 229 } else { 96 },
    );
    stroke_rect(
        &mut img,
        204,
        6,
        52,
        16,
        if save_active { 129 } else { 72 },
        if save_active { 140 } else { 94 },
        if save_active { 248 } else { 134 },
    );
    draw_bitmap_text(&mut img, 217, 10, "SAVE", 1, 255, 255, 255, 255);

    // Deploy button (glows emerald from step 5..9)
    let deploy_hot = step >= 7;
    fill_rect(
        &mut img,
        262,
        6,
        50,
        16,
        if deploy_hot { 16 } else { 13 },
        if deploy_hot { 185 } else { 130 },
        if deploy_hot { 129 } else { 100 },
    );
    draw_bitmap_text(&mut img, 270, 10, "SHIP", 1, 255, 255, 255, 255);

    // Code Editor Panel (x = 84..312, y = 36..118)
    fill_rect(&mut img, 84, 36, 228, 82, 13, 19, 34);
    stroke_rect(&mut img, 84, 36, 228, 82, 38, 52, 82);

    // Active line highlight inside editor
    let hi_line = match step {
        0..=1 => 1,
        2..=3 => 2,
        4..=5 => 3,
        _ => 4,
    };
    fill_rect_alpha(&mut img, 85, 42 + hi_line * 13, 226, 12, 56, 189, 248, 38);

    // Syntax-colored abstract code tokens + crisp labels
    let code_lines: [(u8, u8, u8, &str, u8, u8, u8, &str); 5] = [
        (167, 139, 250, "FN ", 56, 189, 248, "ZOOM_EASE(T)"),
        (148, 163, 184, "  LET ", 251, 191, 36, "S = 3*T*T"),
        (52, 211, 153, "  // ", 148, 163, 184, "SMOOTH 1.6X"),
        (167, 139, 250, "  CROP", 56, 189, 248, "(CURSOR, S)"),
        (52, 211, 153, "  OK(", 248, 250, 252, "FRAME_OUT)"),
    ];
    for (li, &(r1, g1, b1, t1, r2, g2, b2, t2)) in code_lines.iter().enumerate() {
        let ly = 44 + (li as i32) * 13;
        let ln = format!("{}", li + 1);
        draw_bitmap_text(&mut img, 90, ly, &ln, 1, 71, 85, 105, 255);
        draw_bitmap_text(&mut img, 104, ly, t1, 1, r1, g1, b1, 255);
        let x2 = 104 + (t1.len() as i32) * 6;
        draw_bitmap_text(&mut img, x2, ly, t2, 1, r2, g2, b2, 255);
    }

    // Bottom Live Build & Metrics Card (x = 84..312, y = 124..184)
    fill_rect(&mut img, 84, 124, 228, 60, 16, 24, 42);
    stroke_rect(&mut img, 84, 124, 228, 60, 44, 60, 92);

    // Sparkline bars on left half of bottom card
    draw_bitmap_text(&mut img, 92, 130, "PERF FPS", 1, 148, 163, 184, 255);
    let heights = [10, 14, 18, 15, 22, 26, 24, 30, 32, 34];
    for (bi, &bh) in heights.iter().enumerate() {
        let boosted = if bi <= step as usize { bh } else { (bh / 2).max(6) };
        let bx = 92 + (bi as i32) * 10;
        let by = 176 - boosted;
        let (br, bg, bb) = if bi == step as usize {
            (56, 189, 248)
        } else if bi < step as usize {
            (16, 185, 129)
        } else {
            (51, 65, 85)
        };
        fill_rect(&mut img, bx, by, 7, boosted, br, bg, bb);
    }

    // Right half of bottom card: build progress & status
    let pct = match step {
        0 => 15,
        1 => 25,
        2 => 35,
        3 => 55,
        4 => 68,
        5 => 82,
        6 => 94,
        _ => 100,
    };
    let status_lbl = match step {
        0..=1 => "IDLE",
        2 => "SEARCHING",
        3 => "SAVED!",
        4 => "BUILDING",
        5 => "TESTING",
        6 => "32 PASS",
        7 => "SHIPPING",
        _ => "DEPLOYED!",
    };
    draw_bitmap_text(
        &mut img,
        204,
        130,
        status_lbl,
        1,
        if step >= 6 { 52 } else { 129 },
        if step >= 6 { 211 } else { 140 },
        if step >= 6 { 153 } else { 248 },
        255,
    );
    // Progress track
    fill_rect(&mut img, 204, 146, 98, 10, 26, 36, 58);
    let bar_w = (98 * pct) / 100;
    fill_rect(
        &mut img,
        204,
        146,
        bar_w,
        10,
        if pct == 100 { 16 } else { 99 },
        if pct == 100 { 185 } else { 102 },
        if pct == 100 { 129 } else { 241 },
    );
    let pct_str = format!("{}% DONE", pct);
    draw_bitmap_text(&mut img, 204, 164, &pct_str, 1, 203, 213, 225, 255);

    // Command Palette Overlay on Frame 3 (step == 2)
    if step == 2 {
        fill_rect_alpha(&mut img, 102, 34, 152, 54, 15, 23, 42, 240);
        stroke_rect(&mut img, 102, 34, 152, 54, 56, 189, 248);
        draw_bitmap_text(&mut img, 110, 41, "> SAVE BUILD", 1, 248, 250, 252, 255);
        fill_rect(&mut img, 106, 54, 144, 14, 49, 46, 129);
        draw_bitmap_text(&mut img, 110, 58, "RUN RELEASE", 1, 186, 230, 253, 255);
        draw_bitmap_text(&mut img, 110, 74, "EXPORT GIF", 1, 148, 163, 184, 255);
    }

    // Save toast pill on Frame 4 & 5 (step == 3 || step == 4)
    if step == 3 || step == 4 {
        fill_rect_alpha(&mut img, 198, 38, 110, 20, 30, 41, 78, 242);
        stroke_rect(&mut img, 198, 38, 110, 20, 99, 102, 241);
        draw_bitmap_text(&mut img, 206, 45, "SAVED MAIN.RS", 1, 224, 231, 255, 255);
    }

    // Deployed emerald ribbon on Frame 9 & 10 (step >= 8)
    if step >= 8 {
        fill_rect_alpha(&mut img, 96, 86, 204, 24, 6, 78, 59, 240);
        stroke_rect(&mut img, 96, 86, 204, 24, 52, 211, 153);
        draw_bitmap_text(&mut img, 116, 95, "DEPLOYED V1.0 LIVE!", 1, 236, 253, 245, 255);
    }

    img
}

/// Generate a fresh synthetic desktop snapshot frame when the user clicks "+Capture".
pub fn render_snapshot_capture(seq: u16) -> RgbaImage {
    let mut img = RgbaImage::new(CAPTURE_W, CAPTURE_H, RgbaImage::pack(12, 18, 32, 255))
        .unwrap_or_else(|| RgbaImage::new(1, 1, 0xFF0C_1220).unwrap());

    let variant = seq % 4;
    let (ar, ag, ab, title, sub) = match variant {
        0 => (56, 189, 248, "TERMINAL BENCH", "BUILD 142MS OK"),
        1 => (16, 185, 129, "SYSTEM MONITOR", "CPU 14% MEM 28%"),
        2 => (168, 85, 247, "PACKAGE STORE", "INSTALL READY"),
        _ => (251, 146, 60, "DIFF INSPECTOR", "+48 -12 LINES"),
    };

    // Header band
    fill_rect(&mut img, 0, 0, CAPTURE_W as i32, 28, 18, 27, 48);
    fill_rect(&mut img, 0, 27, CAPTURE_W as i32, 1, ar, ag, ab);
    draw_bitmap_text(&mut img, 12, 10, title, 1, 248, 250, 252, 255);
    let badge = format!("SNAP #{}", seq + 1);
    draw_bitmap_text(&mut img, 246, 10, &badge, 1, ar, ag, ab, 255);

    // Feature cards
    fill_rect(&mut img, 14, 40, 140, 74, 18, 26, 46);
    stroke_rect(&mut img, 14, 40, 140, 74, 48, 66, 98);
    draw_bitmap_text(&mut img, 22, 48, sub, 1, ar, ag, ab, 255);

    for i in 0..5 {
        let bw = 40 + (((seq as i32 * 17 + i * 29) % 72) as i32);
        fill_rect(&mut img, 22, 62 + i * 9, bw, 5, ar, ag, ab);
    }

    // Right chart card
    fill_rect(&mut img, 166, 40, 140, 74, 18, 26, 46);
    stroke_rect(&mut img, 166, 40, 140, 74, 48, 66, 98);
    for i in 0..8 {
        let bh = 16 + (((seq as i32 * 11 + i * 19) % 44) as i32);
        fill_rect(&mut img, 176 + i * 15, 106 - bh, 10, bh, ar, ag, ab);
    }

    // Bottom status panel
    fill_rect(&mut img, 14, 124, 292, 54, 15, 23, 40);
    stroke_rect(&mut img, 14, 124, 292, 54, 40, 56, 86);
    draw_bitmap_text(&mut img, 24, 136, "CAPTURE READY FOR ZOOM KEYFRAME", 1, 226, 232, 240, 255);
    draw_bitmap_text(&mut img, 24, 154, "CLICK STAGE TO SET CURSOR TARGET", 1, 148, 163, 184, 255);

    img
}

/// Build the rich 10-frame preloaded showcase ("FreeModOS Demo Capture").
/// Frame 4 (index 3) sits halfway between Frame 3 (`140%`) and Frame 5 (`180%`),
/// producing an exact smooth-eased **160% (1.6x)** zoom with active click-ripple halo
/// and **`Ctrl+S`** Keystroke HUD pill!
pub fn build_showcase_frames() -> Vec<DemoFrame> {
    struct Spec {
        label: &'static str,
        cx: i32,
        cy: i32,
        ripple: bool,
        zoom_kf: Option<u16>,
        hud: &'static str,
    }

    const SPECS: [Spec; 10] = [
        Spec { label: "Intro",    cx: 86,  cy: 96,  ripple: false, zoom_kf: Some(100), hud: "" },
        Spec { label: "Browse",   cx: 156, cy: 76,  ripple: false, zoom_kf: None,      hud: "" },
        Spec { label: "Command",  cx: 186, cy: 72,  ripple: true,  zoom_kf: Some(140), hud: "Ctrl+K" },
        // Frame 4 (index 3) — opening default frame: smooth 1.6x ease zoom + click ripple + Ctrl+S HUD
        Spec { label: "Save Key", cx: 256, cy: 62,  ripple: true,  zoom_kf: None,      hud: "Ctrl+S" },
        Spec { label: "Saved",    cx: 266, cy: 84,  ripple: false, zoom_kf: Some(180), hud: "Ctrl+S" },
        Spec { label: "Run Test", cx: 274, cy: 132, ripple: true,  zoom_kf: None,      hud: "Enter" },
        Spec { label: "32 Pass",  cx: 252, cy: 158, ripple: false, zoom_kf: Some(220), hud: "" },
        Spec { label: "Ship App", cx: 304, cy: 62,  ripple: true,  zoom_kf: None,      hud: "Enter" },
        Spec { label: "Live v1",  cx: 214, cy: 126, ripple: false, zoom_kf: Some(140), hud: "" },
        Spec { label: "Overview", cx: 192, cy: 118, ripple: false, zoom_kf: Some(100), hud: "" },
    ];

    let mut out = Vec::with_capacity(SPECS.len());
    for (idx, sp) in SPECS.iter().enumerate() {
        out.push(DemoFrame {
            label: String::from(sp.label),
            source: FrameSource::Showcase(idx as u8),
            capture: render_showcase_capture(idx as u8),
            cursor_x: sp.cx,
            cursor_y: sp.cy,
            click_ripple: sp.ripple,
            zoom_kf: sp.zoom_kf,
            key_hud: String::from(sp.hud),
        });
    }
    out
}
