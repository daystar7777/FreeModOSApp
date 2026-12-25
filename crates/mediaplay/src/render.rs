//! Dark-glass mpv-inspired renderer for MediaPlay Studio (`target_os = "none"`, zero float).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use gui_core::{appearance::Palette, Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::{
    coast::Icon,
    desktop_theme,
    fonts::{self, Weight},
    widgets,
};

use crate::engine::{
    format_clock_ms, format_short_clock_ms, format_srt_ts, AbLoop, DecodedImage, EditFocus,
    MediaItem, MediaKind, PlayerState, ScenePreset,
};
use crate::layout::{
    HitTarget, InspectorTab, Layout, CHAPTER_VISIBLE_ROWS, PLAYLIST_VISIBLE_ROWS,
    SUBTITLE_VISIBLE_ROWS,
};

const COL_CYAN: Color = Color::rgb(56, 189, 248);
const COL_BLUE: Color = Color::rgb(59, 130, 246);
const COL_EMERALD: Color = Color::rgb(52, 211, 153);
const COL_AMBER: Color = Color::rgb(251, 191, 36);
const COL_CORAL: Color = Color::rgb(251, 113, 133);
const COL_VIOLET: Color = Color::rgb(167, 139, 250);
const COL_CINEMA_BG: Color = Color::rgb(9, 13, 22);

#[derive(Debug, Clone, Copy, Default)]
pub struct UiInteract {
    pub hover: Option<HitTarget>,
    pub pressed: Option<HitTarget>,
}

pub fn paint(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active: bool,
    lo: &Layout,
    st: &PlayerState,
    ui: UiInteract,
) {
    let theme = desktop_theme();
    let p = theme.palette();
    let ink = Color::from_xrgb_u32;

    widgets::draw_window_frame_with_icon(surf, font, "MediaPlay Studio", active, true, Icon::Video);

    draw_toolbar(surf, font, p, lo, st, ui);
    draw_viewport(surf, font, p, lo, st);
    draw_timeline(surf, font, p, lo, st);
    draw_transport(surf, font, p, lo, st, ui);
    draw_ticker(surf, font, p, lo, st);
    draw_inspector(surf, font, p, lo, st, ui);
    draw_footer(surf, font, p, lo, st);

    // Subtle crisp outer border consistent with active state
    surf.draw_rect_outline(
        surf.bounds(),
        ink(if active { p.accent } else { p.line }),
        1,
    );
}

fn draw_toolbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    p: &Palette,
    lo: &Layout,
    st: &PlayerState,
    ui: UiInteract,
) {
    let ink = Color::from_xrgb_u32;
    surf.fill_rect(lo.toolbar, ink(p.bar));
    surf.fill_rect(
        Rect::from_xywh(
            lo.toolbar.left,
            lo.toolbar.bottom - 1,
            lo.toolbar.width(),
            1,
        ),
        ink(p.line),
    );

    if let Some(cur) = st.current() {
        let badge_col = kind_color(cur.kind);
        let badge_r = Rect::from_xywh(12, lo.toolbar.top + 8, 34, 20);
        surf.fill_rounded_rect(badge_r, 4, badge_col);
        let bw = fonts::text_width(Weight::Bold, 12, cur.kind.badge());
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            badge_r.left + (badge_r.width() - bw) / 2,
            badge_r.top + 2,
            cur.kind.badge(),
            Color::rgb(10, 16, 26),
            badge_r,
        );

        let title_clip = Rect::new(54, lo.toolbar.top + 4, lo.btn_scan.left - 174, lo.toolbar.bottom - 4);
        let title_txt = fit_text(&cur.title, title_clip.width(), Weight::Bold, 14);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            14,
            title_clip.left,
            lo.toolbar.top + 10,
            &title_txt,
            ink(p.text),
            title_clip,
        );

        let meta_txt = format!("{} · {}", cur.codec, cur.resolution);
        let meta_r = Rect::new(lo.btn_scan.left - 168, lo.toolbar.top + 8, lo.btn_scan.left - 8, lo.toolbar.top + 28);
        surf.fill_rounded_rect(meta_r, 4, ink(p.inset));
        surf.draw_rounded_outline(meta_r, 4, ink(p.line));
        let m_fit = fit_text(&meta_txt, meta_r.width() - 8, Weight::Regular, 12);
        let mw = fonts::text_width(Weight::Regular, 12, &m_fit);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            meta_r.left + ((meta_r.width() - mw) / 2).max(4),
            meta_r.top + 2,
            &m_fit,
            ink(p.muted),
            meta_r,
        );
    }

    draw_pill_btn(
        surf,
        font,
        p,
        lo.btn_scan,
        "Scan /home",
        false,
        ui.hover == Some(HitTarget::BtnScanHome),
        ui.pressed == Some(HitTarget::BtnScanHome),
    );
    let osd_lbl = match st.osd_level {
        0 => "OSD:Off",
        1 => "OSD:On",
        _ => "OSD:Stat",
    };
    draw_pill_btn(
        surf,
        font,
        p,
        lo.btn_osd,
        osd_lbl,
        st.osd_level > 0,
        ui.hover == Some(HitTarget::BtnOsd),
        ui.pressed == Some(HitTarget::BtnOsd),
    );
    draw_pill_btn(
        surf,
        font,
        p,
        lo.btn_sub_top,
        if st.subtitles_enabled { "CC On" } else { "CC Off" },
        st.subtitles_enabled,
        ui.hover == Some(HitTarget::BtnSubToggle),
        ui.pressed == Some(HitTarget::BtnSubToggle),
    );
    draw_pill_btn(
        surf,
        font,
        p,
        lo.btn_save,
        if st.dirty { "Save*" } else { "Save" },
        st.dirty,
        ui.hover == Some(HitTarget::BtnSave),
        ui.pressed == Some(HitTarget::BtnSave),
    );
}

fn draw_viewport(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    p: &Palette,
    lo: &Layout,
    st: &PlayerState,
) {
    let vp = lo.viewport;
    surf.fill_rect(vp, COL_CINEMA_BG);

    if let Some(cur) = st.current() {
        let ch_idx = cur.active_chapter_index(st.position_ms).unwrap_or(0);
        match cur.scene {
            ScenePreset::ExternalImage => {
                if let Some(img) = cur.preview_image.as_ref() {
                    draw_decoded_image(surf, vp, img);
                } else {
                    draw_scene_alpine(surf, vp, st.position_ms, cur.duration_ms);
                }
            }
            ScenePreset::NeonSkyline => {
                draw_scene_neon_skyline(surf, vp, st.position_ms, cur.duration_ms, ch_idx);
            }
            ScenePreset::AlpineHorizon => {
                draw_scene_alpine(surf, vp, st.position_ms, cur.duration_ms);
            }
            ScenePreset::LoFiStudio => {
                draw_scene_lofi_studio(
                    surf,
                    font,
                    vp,
                    st.position_ms,
                    if st.muted { 0 } else { st.volume },
                    st.playing,
                );
            }
            ScenePreset::KeynoteDeck => {
                draw_scene_keynote(surf, font, vp, ch_idx, st.position_ms);
            }
            ScenePreset::SynthwaveGrid => {
                draw_scene_synthwave(
                    surf,
                    vp,
                    st.position_ms,
                    if st.muted { 0 } else { st.volume },
                );
            }
        }

        // Top-right Live Play/Pause Status Badge
        let state_badge = Rect::from_xywh(vp.right - 84, vp.top + 10, 74, 22);
        surf.fill_rounded_rect_alpha(state_badge, 4, Color::rgb(8, 12, 22), 190);
        surf.draw_rounded_outline(state_badge, 4, Color::rgb(52, 72, 102));
        let dot_col = if st.playing { COL_EMERALD } else { COL_AMBER };
        surf.fill_circle(state_badge.left + 11, state_badge.top + 11, 4, dot_col, state_badge);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            state_badge.left + 20,
            state_badge.top + 3,
            if st.playing { "PLAY" } else { "PAUSE" },
            Color::rgb(235, 244, 255),
            state_badge,
        );

        // mpv-style On-Screen Display (OSD)
        if st.osd_level > 0 {
            draw_osd_overlay(surf, font, vp, st, cur, ch_idx);
        }

        // Synced SRT Subtitle Burn-In Overlay
        if st.subtitles_enabled {
            if let Some(cue_idx) = cur.active_cue_index(st.position_ms, st.sub_delay_ms) {
                if let Some(cue) = cur.subtitles.get(cue_idx) {
                    draw_subtitle_burnin(surf, font, vp, &cue.text);
                }
            }
        }
    }

    surf.draw_rect_outline(vp, Color::from_xrgb_u32(p.line), 1);
}

fn draw_osd_overlay(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    vp: Rect,
    st: &PlayerState,
    cur: &MediaItem,
    ch_idx: usize,
) {
    let ch_name = cur
        .chapters
        .get(ch_idx)
        .map(|c| c.title.as_str())
        .unwrap_or("Main");
    let total_ch = cur.chapters.len().max(1);

    if st.osd_level == 1 {
        let osd_r = Rect::from_xywh(vp.left + 10, vp.top + 10, vp.width() - 104, 24);
        surf.fill_rounded_rect_alpha(osd_r, 5, Color::rgb(8, 12, 22), 192);
        surf.fill_rect(
            Rect::from_xywh(osd_r.left + 2, osd_r.top + 4, 3, osd_r.height() - 8),
            COL_CYAN,
        );
        let line = format!(
            "{} / {}  [{}]  Ch {}/{}: {}",
            format_clock_ms(st.position_ms),
            format_clock_ms(cur.duration_ms),
            st.speed_label(),
            ch_idx + 1,
            total_ch,
            ch_name
        );
        let clip = Rect::new(osd_r.left + 10, osd_r.top, osd_r.right - 6, osd_r.bottom);
        let fit = fit_text(&line, clip.width(), Weight::Regular, 12);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            clip.left,
            osd_r.top + 4,
            &fit,
            Color::rgb(232, 242, 255),
            clip,
        );
    } else {
        // Level 2: Full mpv technical stats panel
        let osd_r = Rect::from_xywh(vp.left + 10, vp.top + 10, vp.width() - 104, 86);
        surf.fill_rounded_rect_alpha(osd_r, 6, Color::rgb(7, 11, 20), 215);
        surf.draw_rounded_outline(osd_r, 6, Color::rgb(56, 130, 185));
        let frame_no = (st.position_ms * cur.fps.max(1) as u64) / 1000;
        let ab_str = match st.ab_loop {
            AbLoop::Off => String::from("Off"),
            AbLoop::StartOnly(a) => format!("A={}", format_short_clock_ms(a)),
            AbLoop::Range { a_ms, b_ms } => format!(
                "{}..{}",
                format_short_clock_ms(a_ms),
                format_short_clock_ms(b_ms)
            ),
        };
        let rows = [
            format!(
                "VO: uitk-shm  {}  @{}fps  Frame #{}",
                cur.resolution, cur.fps, frame_no
            ),
            format!(
                "Codec: {}  PTS: {} / {}  Speed: {}",
                cur.codec,
                format_clock_ms(st.position_ms),
                format_clock_ms(cur.duration_ms),
                st.speed_label()
            ),
            format!(
                "Chapter {}/{}: {}   A-B: {}",
                ch_idx + 1,
                total_ch,
                ch_name,
                ab_str
            ),
            format!(
                "SRT: {} ({} cues, {:+}ms)  {}  Vol: {}%",
                if st.subtitles_enabled { "ON" } else { "OFF" },
                cur.subtitles.len(),
                st.sub_delay_ms,
                st.loop_mode.label(),
                if st.muted { 0 } else { st.volume }
            ),
        ];
        let clip = Rect::new(osd_r.left + 8, osd_r.top + 4, osd_r.right - 8, osd_r.bottom - 4);
        for (i, txt) in rows.iter().enumerate() {
            let col = if i == 0 {
                COL_CYAN
            } else {
                Color::rgb(220, 232, 246)
            };
            let fit = fit_text(txt, clip.width(), Weight::Regular, 12);
            fonts::draw_text(
                surf,
                font,
                if i == 0 { Weight::Bold } else { Weight::Regular },
                12,
                clip.left,
                osd_r.top + 7 + (i as i32) * 19,
                &fit,
                col,
                clip,
            );
        }
    }
}

fn draw_subtitle_burnin(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    vp: Rect,
    text: &str,
) {
    let lines = wrap_subtitle_lines(text, vp.width() - 44);
    if lines.is_empty() {
        return;
    }
    let max_w = lines
        .iter()
        .map(|l| fonts::text_width(Weight::Bold, 14, l))
        .max()
        .unwrap_or(80)
        .clamp(80, vp.width() - 28);
    let box_w = (max_w + 24).min(vp.width() - 16);
    let line_h = 20;
    let box_h = (lines.len() as i32) * line_h + 10;
    let bx = vp.left + (vp.width() - box_w) / 2;
    let by = vp.bottom - box_h - 10;
    let r = Rect::from_xywh(bx, by, box_w, box_h);

    surf.fill_rounded_rect_alpha(r, 6, Color::rgb(6, 9, 15), 215);
    surf.draw_rounded_outline(r, 6, Color::rgb(62, 78, 104));

    for (i, ln) in lines.iter().enumerate() {
        let lw = fonts::text_width(Weight::Bold, 14, ln);
        let tx = r.left + ((r.width() - lw) / 2).max(6);
        let ty = r.top + 5 + (i as i32) * line_h;
        // Subtle 1px dark drop-shadow for cinema readability
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            14,
            tx + 1,
            ty + 1,
            ln,
            Color::rgb(4, 6, 10),
            r,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            14,
            tx,
            ty,
            ln,
            Color::rgb(252, 249, 232),
            r,
        );
    }
}

fn wrap_subtitle_lines(text: &str, max_px: i32) -> Vec<String> {
    let mut out = Vec::new();
    for raw in text.split('\n') {
        let mut cur = String::new();
        for word in raw.split_whitespace() {
            let candidate = if cur.is_empty() {
                String::from(word)
            } else {
                format!("{cur} {word}")
            };
            if fonts::text_width(Weight::Bold, 14, &candidate) <= max_px || cur.is_empty() {
                cur = candidate;
            } else {
                out.push(cur);
                cur = String::from(word);
                if out.len() >= 2 {
                    break;
                }
            }
        }
        if !cur.is_empty() && out.len() < 2 {
            out.push(cur);
        }
        if out.len() >= 2 {
            break;
        }
    }
    out
}

fn draw_decoded_image(surf: &mut SurfaceMut<'_>, vp: Rect, img: &DecodedImage) {
    let iw = (img.width as usize).max(1);
    let ih = (img.height as usize).max(1);
    let vw = (vp.width() as usize).max(1);
    let vh = (vp.height() as usize).max(1);
    let (dw, dh) = if iw * vh >= ih * vw {
        (vw, ((ih * vw) / iw).max(1).min(vh))
    } else {
        (((iw * vh) / ih).max(1).min(vw), vh)
    };
    let ox = vp.left + ((vw - dw) / 2) as i32;
    let oy = vp.top + ((vh - dh) / 2) as i32;
    for y in 0..dh {
        let sy = (y * ih) / dh;
        for x in 0..dw {
            let sx = (x * iw) / dw;
            let o = (sy * iw + sx) * 3;
            if o + 2 < img.rgb.len() {
                surf.put_rgb(
                    ox + x as i32,
                    oy + y as i32,
                    Color::rgb(img.rgb[o], img.rgb[o + 1], img.rgb[o + 2]),
                );
            }
        }
    }
}

/// Procedural cyberpunk skyline frame (zero float, shifts with timeline & chapter).
fn draw_scene_neon_skyline(
    surf: &mut SurfaceMut<'_>,
    vp: Rect,
    pos_ms: u64,
    dur_ms: u64,
    chapter_idx: usize,
) {
    let w = vp.width();
    let h = vp.height();
    let horizon = vp.top + (h * 66) / 100;
    let phase = ((pos_ms / 120) % 240) as i32;
    let prog = ((pos_ms.min(dur_ms) * 100) / dur_ms.max(1)) as i32;

    // Sky palette subtly shifts per chapter
    let (sky_top, sky_bot) = match chapter_idx % 5 {
        0 => (Color::rgb(8, 12, 30), Color::rgb(34, 24, 68)),
        1 => (Color::rgb(7, 15, 34), Color::rgb(26, 42, 78)),
        2 => (Color::rgb(22, 10, 38), Color::rgb(72, 22, 74)),
        3 => (Color::rgb(6, 20, 30), Color::rgb(18, 54, 72)),
        _ => (Color::rgb(14, 16, 40), Color::rgb(96, 46, 72)),
    };
    surf.fill_vgrad_rect(Rect::new(vp.left, vp.top, vp.right, horizon), sky_top, sky_bot);

    // Reflective bay water below horizon
    surf.fill_vgrad_rect(
        Rect::new(vp.left, horizon, vp.right, vp.bottom),
        Color::rgb(14, 20, 42),
        Color::rgb(6, 9, 18),
    );

    // Stars
    for i in 0..34i32 {
        let sx = vp.left + ((i * 97 + 23) % (w - 16)) + 8;
        let sy = vp.top + ((i * 53 + 17) % (horizon - vp.top - 50).max(16)) + 12;
        let bright = if ((i + phase / 6) % 5) == 0 { 245 } else { 150 };
        surf.put_rgb(sx, sy, Color::rgb(bright, bright, 255));
    }

    // Moon / orbital beacon moving gently across sky
    let moon_x = vp.left + (w * 72) / 100 - (prog * w) / 400;
    let moon_y = vp.top + 68 + (prog / 6);
    surf.fill_circle(moon_x, moon_y, 26, Color::rgb(52, 86, 134), vp);
    surf.fill_circle(moon_x, moon_y, 19, Color::rgb(138, 212, 255), vp);
    surf.fill_circle(moon_x - 5, moon_y - 3, 15, Color::rgb(218, 244, 255), vp);

    // Horizon neon glow strip
    surf.fill_rect_alpha(
        Rect::new(vp.left, horizon - 6, vp.right, horizon + 2),
        Color::rgb(56, 189, 248),
        55,
    );

    // Procedural city skyscrapers + lit windows + reflections
    let buildings: [(i32, i32, i32, Color); 13] = [
        (8, 34, 92, COL_CYAN),
        (46, 28, 124, COL_VIOLET),
        (78, 42, 78, COL_AMBER),
        (124, 30, 146, COL_CYAN),
        (158, 38, 108, COL_CORAL),
        (200, 26, 132, COL_CYAN),
        (230, 46, 156, COL_BLUE),
        (280, 32, 96, COL_AMBER),
        (316, 40, 138, COL_VIOLET),
        (360, 28, 112, COL_CYAN),
        (392, 44, 144, COL_CORAL),
        (440, 26, 86, COL_AMBER),
        (468, 24, 102, COL_CYAN),
    ];

    for (bi, &(bx_off, bw, bh, neon)) in buildings.iter().enumerate() {
        let bx = vp.left + bx_off;
        let by = horizon - bh;
        let br = Rect::from_xywh(bx, by, bw, bh).intersect(vp);
        surf.fill_rect(br, Color::rgb(12, 16, 30));
        surf.draw_rect_outline(br, Color::rgb(26, 36, 58), 1);

        // Rooftop neon trim
        surf.fill_rect(Rect::from_xywh(bx + 1, by, bw - 2, 2), neon);
        if bi % 3 == 0 {
            // Antenna spire with blinking beacon
            let ax = bx + bw / 2;
            surf.fill_rect(Rect::from_xywh(ax, by - 14, 2, 14), Color::rgb(56, 74, 106));
            let blink = ((phase / 4 + bi as i32) % 3) != 0;
            if blink {
                surf.fill_rect(Rect::from_xywh(ax - 1, by - 16, 4, 3), COL_CORAL);
            }
        }

        // Lit window grid
        let mut wy = by + 8;
        let mut row_i = 0i32;
        while wy + 4 < horizon - 4 {
            let mut wx = bx + 5;
            let mut col_i = 0i32;
            while wx + 4 < bx + bw - 4 {
                let hash = (bi as i32 * 31 + row_i * 17 + col_i * 13 + (phase / 20)) & 7;
                if hash > 2 {
                    let wcol = if hash == 7 {
                        neon
                    } else if hash == 6 {
                        Color::rgb(245, 224, 162)
                    } else {
                        Color::rgb(110, 178, 228)
                    };
                    surf.fill_rect(Rect::from_xywh(wx, wy, 4, 3), wcol);
                }
                wx += 7;
                col_i += 1;
            }
            wy += 8;
            row_i += 1;
        }

        // Shimmering water reflection below horizon
        let ref_h = (bh / 2).min(vp.bottom - horizon - 6);
        let mut ry = 3;
        while ry < ref_h {
            let sway = (((ry + phase) % 7) - 3) / 2;
            let alpha = (95 - (ry * 75) / ref_h.max(1)).clamp(12, 95) as u8;
            surf.fill_rect_alpha(
                Rect::from_xywh(bx + 2 + sway, horizon + ry, (bw - 4).max(4), 2),
                neon,
                alpha,
            );
            ry += 4;
        }
    }

    // Animated diagonal neon rain streaks (especially vivid in Chapter 2!)
    let drops = if chapter_idx == 1 { 42 } else { 18 };
    for d in 0..drops {
        let rx = vp.left + ((d * 67 + phase * 3) % (w - 8)) + 4;
        let ry = vp.top + ((d * 43 + phase * 7) % (h - 24)) + 8;
        for step in 0..7 {
            surf.blend_pixel(rx - step / 2, ry + step, Color::rgb(148, 220, 255), 95);
        }
    }
}

/// Procedural Alpine Horizon time-lapse scene (sky & sun evolve with timeline).
fn draw_scene_alpine(surf: &mut SurfaceMut<'_>, vp: Rect, pos_ms: u64, dur_ms: u64) {
    let w = vp.width();
    let h = vp.height();
    let prog = ((pos_ms.min(dur_ms) * 100) / dur_ms.max(1)) as i32; // 0..100
    let (top_c, bot_c, sun_c) = if prog < 30 {
        (
            Color::rgb(14, 24, 58),
            Color::rgb(68, 92, 148),
            Color::rgb(255, 224, 152),
        )
    } else if prog < 68 {
        (
            Color::rgb(24, 68, 134),
            Color::rgb(148, 198, 232),
            Color::rgb(255, 246, 198),
        )
    } else {
        (
            Color::rgb(34, 20, 62),
            Color::rgb(198, 94, 78),
            Color::rgb(255, 172, 96),
        )
    };
    surf.fill_vgrad_rect(vp, top_c, bot_c);

    // Sun moving in an arc across the sky
    let sx = vp.left + 50 + ((w - 100) * prog) / 100;
    let arc = (prog - 50).abs();
    let sy = vp.top + 56 + (arc * arc) / 32;
    surf.fill_circle(sx, sy, 34, Color::rgb(255, 210, 140), vp);
    surf.fill_circle(sx, sy, 22, sun_c, vp);

    // Drifting translucent cloud bands
    let drift = ((pos_ms / 180) as i32) % w;
    for i in 0..4i32 {
        let cx = vp.left + ((i * 140 + drift) % (w + 90)) - 70;
        let cy = vp.top + 48 + i * 24;
        surf.fill_rounded_rect_alpha(
            Rect::from_xywh(cx, cy, 96, 14),
            7,
            Color::rgb(245, 248, 255),
            65,
        );
    }

    // 3 parallax mountain ridge layers (integer triangular ridge profile)
    let layers: [(i32, i32, i32, Color, Color); 3] = [
        (135, 62, 110, Color::rgb(64, 84, 118), Color::rgb(218, 232, 248)),
        (178, 52, 84, Color::rgb(36, 54, 82), Color::rgb(148, 174, 206)),
        (222, 34, 64, Color::rgb(18, 28, 42), Color::rgb(42, 62, 78)),
    ];
    for (li, &(base_y, amp, period, body_col, snow_col)) in layers.iter().enumerate() {
        let shift = (prog * (li as i32 + 1)) / 3;
        for dx in 0..w {
            let t = (dx + shift + (li as i32) * 37) % period;
            let half = period / 2;
            let tri = if t < half {
                (t * amp) / half
            } else {
                ((period - t) * amp) / half
            };
            let ridge_y = (vp.top + base_y - tri).clamp(vp.top + 40, vp.bottom - 1);
            let x = vp.left + dx;
            surf.fill_rect(Rect::new(x, ridge_y, x + 1, vp.bottom), body_col);
            if li < 2 && tri > (amp * 65) / 100 {
                let cap_h = ((tri - (amp * 65) / 100) / 2).max(3);
                surf.fill_rect(
                    Rect::new(x, ridge_y, x + 1, (ridge_y + cap_h).min(vp.bottom)),
                    snow_col,
                );
            }
        }
    }
    let _ = h;
}

/// Procedural Lo-Fi Studio audio spectrum analyzer + waveform + VU deck.
fn draw_scene_lofi_studio(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    vp: Rect,
    pos_ms: u64,
    volume: u8,
    playing: bool,
) {
    surf.fill_vgrad_rect(vp, Color::rgb(11, 16, 28), Color::rgb(17, 22, 36));
    let grid = Color::rgb(28, 38, 58);
    for gy in (vp.top + 44..vp.bottom - 48).step_by(24) {
        surf.fill_rect(Rect::new(vp.left + 14, gy, vp.right - 14, gy + 1), grid);
    }

    let t = (pos_ms / 55) as i32;
    let gain = volume as i32;

    // Upper waveform oscilloscope strip
    let wave_mid = vp.top + 86;
    surf.fill_rect(
        Rect::new(vp.left + 16, wave_mid, vp.right - 96, wave_mid + 1),
        Color::rgb(40, 56, 82),
    );
    let mut prev_y = wave_mid;
    for dx in 0..(vp.width() - 116) {
        let a = tri_wave((dx * 5 + t * 9) % 120, 120);
        let b = tri_wave((dx * 11 + t * 15) % 90, 90);
        let amp = ((a * 16 + b * 10) * gain) / 2600;
        let wy = (wave_mid + amp).clamp(vp.top + 48, vp.top + 124);
        let x = vp.left + 16 + dx;
        let lo_y = prev_y.min(wy);
        let hi_y = prev_y.max(wy) + 1;
        surf.fill_rect(Rect::new(x, lo_y, x + 1, hi_y), COL_CYAN);
        prev_y = wy;
    }

    // Rotating vinyl / tape reel badge on top-right of scope
    let cx = vp.right - 48;
    let cy = vp.top + 86;
    surf.fill_circle(cx, cy, 28, Color::rgb(24, 32, 48), vp);
    surf.fill_circle(cx, cy, 24, Color::rgb(14, 18, 28), vp);
    surf.fill_circle(cx, cy, 10, COL_AMBER, vp);
    surf.fill_circle(cx, cy, 3, Color::rgb(14, 18, 28), vp);
    // Spoke indicator rotating with pos_ms
    let spoke_idx = ((pos_ms / 140) % 8) as usize;
    const SPOKES: [(i32, i32); 8] = [
        (16, 0),
        (11, 11),
        (0, 16),
        (-11, 11),
        (-16, 0),
        (-11, -11),
        (0, -16),
        (11, -11),
    ];
    let (dx, dy) = SPOKES[spoke_idx];
    surf.fill_circle(cx + dx, cy + dy, 3, COL_CYAN, vp);
    surf.fill_circle(cx - dx, cy - dy, 3, COL_CYAN, vp);

    // 26-band animated spectrum bars
    let bars = 26i32;
    let area_w = vp.width() - 32;
    let step = area_w / bars;
    let bar_w = (step - 4).max(6);
    let base_y = vp.bottom - 52;
    let max_h = 98i32;

    for i in 0..bars {
        let wave1 = tri_wave((i * 19 + t * 7) % 100, 100).abs();
        let wave2 = tri_wave((i * 31 + t * 13 + 27) % 80, 80).abs();
        let center_bias = 100 - ((i - bars / 2).abs() * 55) / (bars / 2).max(1);
        let raw = ((wave1 * 55 + wave2 * 45) * center_bias) / 10_000;
        let bh = ((raw * max_h * gain) / 10_000).clamp(if gain > 0 { 6 } else { 2 }, max_h);
        let bx = vp.left + 16 + i * step;
        let bar_r = Rect::from_xywh(bx, base_y - bh, bar_w, bh);
        let top_c = if bh > 72 {
            COL_CORAL
        } else if bh > 46 {
            COL_AMBER
        } else {
            COL_EMERALD
        };
        surf.fill_vgrad_rect(bar_r, top_c, COL_CYAN);
        // Floating peak cap
        let peak_y = (base_y - bh - 5).max(base_y - max_h - 4);
        surf.fill_rect(Rect::from_xywh(bx, peak_y, bar_w, 2), Color::rgb(240, 248, 255));
    }

    let lbl = if playing {
        "FLAC 48kHz 24-bit • Live Stereo Spectrum"
    } else {
        "FLAC 48kHz 24-bit • Spectrum Hold (Paused)"
    };
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        vp.left + 16,
        vp.bottom - 44,
        lbl,
        Color::rgb(152, 178, 210),
        vp,
    );
}

/// Procedural FreeModOS Architecture Keynote slide preview that changes per chapter.
fn draw_scene_keynote(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    vp: Rect,
    ch_idx: usize,
    pos_ms: u64,
) {
    surf.fill_vgrad_rect(vp, Color::rgb(13, 21, 38), Color::rgb(19, 30, 52));
    let card = Rect::new(vp.left + 22, vp.top + 42, vp.right - 22, vp.bottom - 48);
    surf.fill_rounded_rect(card, 8, Color::rgb(22, 34, 56));
    surf.draw_rounded_outline(card, 8, Color::rgb(64, 108, 156));

    let slide = ch_idx % 4;
    let (heading, sub, boxes): (&str, &str, [(&str, Color); 3]) = match slide {
        0 => (
            "01 / Capability Microkernel",
            "Least-privilege handles • Zero ambient authority",
            [
                ("Ring 3 Services", COL_CYAN),
                ("IPC Channels", COL_EMERALD),
                ("Cap Table", COL_AMBER),
            ],
        ),
        1 => (
            "02 / Shared-Memory Compositor",
            "Explicit-stride SHM pools • Credit-paced damage commits",
            [
                ("uitk Client", COL_CYAN),
                ("SHM Section", COL_VIOLET),
                ("compsrv Blit", COL_EMERALD),
            ],
        ),
        2 => (
            "03 / Hybrid PQC App Store",
            "Ed25519 + ML-DSA-65 dual signatures on every .fmp",
            [
                ("Dev Sign", COL_AMBER),
                ("PQC Verify", COL_EMERALD),
                ("Sandbox App", COL_CYAN),
            ],
        ),
        _ => (
            "04 / Native uitk Desktop Apps",
            "Zero-float no_std Rust • Instant startup & crisp widgets",
            [
                ("engine.rs", COL_CYAN),
                ("gui-core 2D", COL_BLUE),
                ("Home Storage", COL_EMERALD),
            ],
        ),
    };

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        16,
        card.left + 16,
        card.top + 14,
        heading,
        Color::rgb(240, 248, 255),
        card,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        card.left + 16,
        card.top + 38,
        sub,
        Color::rgb(164, 190, 220),
        card,
    );

    // 3 connected architecture diagram nodes
    let bw = 120;
    let bh = 68;
    let gap = 22;
    let start_x = card.left + (card.width() - (bw * 3 + gap * 2)) / 2;
    let by = card.top + 74;
    let pulse = ((pos_ms / 500) % 3) as usize;

    for (i, &(label, col)) in boxes.iter().enumerate() {
        let x = start_x + (i as i32) * (bw + gap);
        let r = Rect::from_xywh(x, by, bw, bh);
        surf.fill_rounded_rect(r, 6, Color::rgb(13, 21, 36));
        surf.draw_rounded_outline(r, 6, if i == pulse { Color::rgb(250, 250, 255) } else { col });
        surf.fill_rect(Rect::from_xywh(r.left + 6, r.top + 6, r.width() - 12, 3), col);
        let tw = fonts::text_width(Weight::Bold, 12, label);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            r.left + (r.width() - tw) / 2,
            r.top + 28,
            label,
            Color::rgb(236, 245, 255),
            r,
        );
        if i < 2 {
            // Arrow connector
            let ax0 = r.right + 2;
            let ay = by + bh / 2;
            surf.fill_rect(Rect::from_xywh(ax0, ay - 1, gap - 6, 2), COL_CYAN);
            surf.fill_rect(Rect::from_xywh(ax0 + gap - 8, ay - 4, 3, 8), COL_CYAN);
        }
    }
}

/// Procedural Retro Synthwave horizon grid + striped outrun sun.
fn draw_scene_synthwave(surf: &mut SurfaceMut<'_>, vp: Rect, pos_ms: u64, volume: u8) {
    let horizon = vp.top + (vp.height() * 56) / 100;
    surf.fill_vgrad_rect(
        Rect::new(vp.left, vp.top, vp.right, horizon),
        Color::rgb(14, 7, 34),
        Color::rgb(78, 22, 92),
    );
    surf.fill_vgrad_rect(
        Rect::new(vp.left, horizon, vp.right, vp.bottom),
        Color::rgb(28, 10, 48),
        Color::rgb(9, 6, 20),
    );

    // Striped outrun sun
    let cx = vp.left + vp.width() / 2;
    let cy = horizon - 18;
    let rad = 54i32;
    let r2 = i64::from(rad) * i64::from(rad);
    for y in (cy - rad).max(vp.top)..horizon {
        let dy = i64::from(y - cy);
        if dy * dy >= r2 {
            continue;
        }
        // Horizontal retro scanline cutouts in lower half of sun
        if y > cy + 4 && ((y - cy) % 8) < 3 {
            continue;
        }
        let dx = (r2 - dy * dy).isqrt() as i32;
        let t = ((y - (cy - rad)) * 255) / (rad * 2).max(1);
        let g = (224 - (t * 150) / 255).clamp(40, 230) as u8;
        let b = (92 + (t * 80) / 255).clamp(70, 200) as u8;
        surf.fill_rect(
            Rect::new((cx - dx).max(vp.left), y, (cx + dx).min(vp.right), y + 1),
            Color::rgb(255, g, b),
        );
    }

    // Horizon laser line
    surf.fill_rect(Rect::new(vp.left, horizon, vp.right, horizon + 2), COL_CYAN);

    // Scrolling horizontal perspective lines
    let scroll = ((pos_ms / 45) % 24) as i32;
    for k in 0..8i32 {
        let d = k * 24 + scroll;
        let y = horizon + 4 + (d * d) / 220;
        if y < vp.bottom {
            surf.fill_rect(
                Rect::new(vp.left, y, vp.right, y + 1),
                Color::rgb(186, 56, 212),
            );
        }
    }

    // Perspective vanishing rays from center horizon
    let floor_h = (vp.bottom - horizon).max(1);
    for ray in -7..=7i32 {
        let top_x = cx + ray * 18;
        let bot_x = cx + ray * 84;
        for dy in 0..floor_h {
            let x = top_x + ((bot_x - top_x) * dy) / floor_h;
            surf.put_rgb(x, horizon + dy, Color::rgb(78, 192, 248));
        }
    }

    // Reactive side bass meters
    let bass = ((tri_wave(((pos_ms / 40) % 100) as i32, 100).abs() * volume as i32) / 100).clamp(8, 72);
    for side in [vp.left + 14, vp.right - 26] {
        surf.fill_rect_alpha(
            Rect::from_xywh(side, horizon - bass, 12, bass),
            COL_CYAN,
            175,
        );
    }
}

/// Pure integer triangle wave returning values in `-100..=100`.
fn tri_wave(pos: i32, period: i32) -> i32 {
    let p = period.max(4);
    let m = ((pos % p) + p) % p;
    let q = p / 4;
    if m < q {
        (m * 100) / q.max(1)
    } else if m < 3 * q {
        100 - ((m - q) * 200) / (2 * q).max(1)
    } else {
        -100 + ((m - 3 * q) * 100) / (p - 3 * q).max(1)
    }
}

fn draw_timeline(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    p: &Palette,
    lo: &Layout,
    st: &PlayerState,
) {
    let ink = Color::from_xrgb_u32;
    let Some(cur) = st.current() else {
        return;
    };
    let dur = cur.duration_ms.max(1);

    // Row above scrubber: time + active chapter + remaining / A-B status
    let ch_idx = cur.active_chapter_index(st.position_ms).unwrap_or(0);
    let ch_title = cur
        .chapters
        .get(ch_idx)
        .map(|c| c.title.as_str())
        .unwrap_or("Main");
    let left_txt = format!(
        "{}  •  Ch {}: {}",
        format_clock_ms(st.position_ms),
        ch_idx + 1,
        ch_title
    );
    let right_txt = match st.ab_loop {
        AbLoop::Range { a_ms, b_ms } => format!(
            "A-B {}..{}  /  {}",
            format_short_clock_ms(a_ms),
            format_short_clock_ms(b_ms),
            format_short_clock_ms(dur)
        ),
        AbLoop::StartOnly(a_ms) => format!(
            "A={}..  /  {}",
            format_short_clock_ms(a_ms),
            format_short_clock_ms(dur)
        ),
        AbLoop::Off => {
            let rem = dur.saturating_sub(st.position_ms);
            format!("-{} / {}", format_short_clock_ms(rem), format_short_clock_ms(dur))
        }
    };
    let rw = fonts::text_width(Weight::Regular, 12, &right_txt);
    let right_x = (lo.timeline_info.right - rw).max(lo.timeline_info.left + 160);
    let left_clip = Rect::new(
        lo.timeline_info.left,
        lo.timeline_info.top,
        right_x - 8,
        lo.timeline_info.bottom,
    );
    let left_fit = fit_text(&left_txt, left_clip.width(), Weight::Bold, 12);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        left_clip.left,
        lo.timeline_info.top + 1,
        &left_fit,
        ink(p.text),
        left_clip,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        right_x,
        lo.timeline_info.top + 1,
        &right_txt,
        if !matches!(st.ab_loop, AbLoop::Off) {
            COL_AMBER
        } else {
            ink(p.muted)
        },
        lo.timeline_info,
    );

    // Scrubber trough
    let sc = lo.scrubber;
    let mid_y = sc.top + 10;
    let track = Rect::from_xywh(sc.left, mid_y - 4, sc.width(), 8);
    surf.fill_rounded_rect(track, 4, ink(p.inset));
    surf.draw_rounded_outline(track, 4, ink(p.line));

    let ms_to_x = |ms: u64| -> i32 {
        let px = ((ms.min(dur) as u128 * track.width() as u128) / dur as u128) as i32;
        track.left + px
    };

    // Played progress fill
    let cur_x = ms_to_x(st.position_ms);
    if cur_x > track.left + 1 {
        surf.fill_rounded_rect(
            Rect::new(track.left, track.top, cur_x, track.bottom),
            4,
            COL_CYAN,
        );
    }

    // A-B loop range highlight on bar
    match st.ab_loop {
        AbLoop::StartOnly(a_ms) => {
            let ax = ms_to_x(a_ms);
            surf.fill_rect(Rect::from_xywh(ax - 1, track.top - 3, 2, 14), COL_AMBER);
        }
        AbLoop::Range { a_ms, b_ms } => {
            let ax = ms_to_x(a_ms);
            let bx = ms_to_x(b_ms).max(ax + 2);
            surf.fill_rect_alpha(
                Rect::new(ax, track.top, bx, track.bottom),
                COL_AMBER,
                160,
            );
            surf.fill_rect(Rect::from_xywh(ax, track.top - 3, 2, 14), COL_AMBER);
            surf.fill_rect(Rect::from_xywh(bx - 1, track.top - 3, 2, 14), COL_AMBER);
        }
        AbLoop::Off => {}
    }

    // Chapter marker notches directly on timeline
    for ch in &cur.chapters {
        if ch.start_ms == 0 {
            continue;
        }
        let cx = ms_to_x(ch.start_ms);
        surf.fill_rect(
            Rect::from_xywh(cx, track.top - 2, 2, track.height() + 4),
            Color::rgb(252, 224, 128),
        );
    }

    // Subtitle cue presence ticks along bottom strip (y = track.bottom + 3)
    for cue in &cur.subtitles {
        let x0 = ms_to_x(cue.start_ms);
        let x1 = ms_to_x(cue.end_ms).max(x0 + 3).min(track.right);
        surf.fill_rect(
            Rect::new(x0, track.bottom + 3, x1, track.bottom + 6),
            if st.subtitles_enabled {
                COL_EMERALD
            } else {
                ink(p.line)
            },
        );
    }

    // Playhead thumb
    let thumb_x = cur_x.clamp(track.left + 6, track.right - 6);
    surf.fill_circle(thumb_x, mid_y, 7, Color::rgb(245, 250, 255), sc);
    surf.fill_circle(thumb_x, mid_y, 4, COL_BLUE, sc);
}

fn draw_transport(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    p: &Palette,
    lo: &Layout,
    st: &PlayerState,
    ui: UiInteract,
) {
    let ink = Color::from_xrgb_u32;

    // Row 1 buttons
    let row1: [(Rect, HitTarget, &str, bool); 10] = [
        (lo.btn_prev_track, HitTarget::BtnPrevTrack, "|<", false),
        (lo.btn_seek_back, HitTarget::BtnSeekBack, "-10s", false),
        (
            lo.btn_play_pause,
            HitTarget::BtnPlayPause,
            if st.playing { "Pause" } else { "Play" },
            true,
        ),
        (lo.btn_seek_fwd, HitTarget::BtnSeekFwd, "+10s", false),
        (lo.btn_next_track, HitTarget::BtnNextTrack, ">|", false),
        (lo.btn_prev_ch, HitTarget::BtnPrevChapter, "<Ch", false),
        (lo.btn_next_ch, HitTarget::BtnNextChapter, "Ch>", false),
        (
            lo.btn_speed,
            HitTarget::BtnSpeed,
            st.speed_label(),
            st.speed_pct() != 100,
        ),
        (
            lo.btn_loop,
            HitTarget::BtnLoopMode,
            st.loop_mode.label(),
            st.loop_mode != crate::engine::LoopMode::Off,
        ),
        (
            lo.btn_ab,
            HitTarget::BtnAbLoop,
            match st.ab_loop {
                AbLoop::Off => "A-B",
                AbLoop::StartOnly(_) => "A..",
                AbLoop::Range { .. } => "A=B",
            },
            !matches!(st.ab_loop, AbLoop::Off),
        ),
    ];

    for &(r, target, label, active_hl) in &row1 {
        draw_pill_btn(
            surf,
            font,
            p,
            r,
            label,
            active_hl,
            ui.hover == Some(target),
            ui.pressed == Some(target),
        );
    }

    // Row 2: Mute + Volume bar + Frame Step + Subtitle delay + CC
    draw_pill_btn(
        surf,
        font,
        p,
        lo.btn_mute,
        if st.muted { "Muted" } else { "Vol" },
        st.muted,
        ui.hover == Some(HitTarget::BtnMute),
        ui.pressed == Some(HitTarget::BtnMute),
    );

    // Volume slider
    let vb = lo.volume_bar;
    let vmid = vb.top + vb.height() / 2;
    let vtrough = Rect::from_xywh(vb.left, vmid - 3, vb.width(), 6);
    surf.fill_rounded_rect(vtrough, 3, ink(p.inset));
    surf.draw_rounded_outline(vtrough, 3, ink(p.line));
    let eff_vol = if st.muted { 0 } else { st.volume };
    let vfill = ((vtrough.width() as u32 * eff_vol as u32) / 100) as i32;
    if vfill > 0 {
        surf.fill_rounded_rect(
            Rect::from_xywh(vtrough.left, vtrough.top, vfill, vtrough.height()),
            3,
            if st.muted { ink(p.muted) } else { COL_EMERALD },
        );
    }
    let vthumb = (vtrough.left + vfill).clamp(vtrough.left + 4, vtrough.right - 4);
    surf.fill_circle(
        vthumb,
        vmid,
        5,
        if st.muted { ink(p.muted) } else { Color::rgb(240, 248, 255) },
        vb,
    );

    let v_txt = format!("{}%", eff_vol);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        lo.volume_label.left + 2,
        lo.volume_label.top + 6,
        &v_txt,
        ink(p.muted),
        lo.volume_label,
    );

    draw_pill_btn(
        surf,
        font,
        p,
        lo.btn_frame_back,
        "<F",
        false,
        ui.hover == Some(HitTarget::BtnFrameBack),
        ui.pressed == Some(HitTarget::BtnFrameBack),
    );
    draw_pill_btn(
        surf,
        font,
        p,
        lo.btn_frame_fwd,
        "F>",
        false,
        ui.hover == Some(HitTarget::BtnFrameFwd),
        ui.pressed == Some(HitTarget::BtnFrameFwd),
    );
    draw_pill_btn(
        surf,
        font,
        p,
        lo.btn_sub_delay_minus,
        "Sub-0.1",
        false,
        ui.hover == Some(HitTarget::BtnSubDelayMinus),
        ui.pressed == Some(HitTarget::BtnSubDelayMinus),
    );
    let delay_txt = format!("{:+}ms", st.sub_delay_ms);
    let dw = fonts::text_width(Weight::Regular, 12, &delay_txt);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        lo.sub_delay_label.left + ((lo.sub_delay_label.width() - dw) / 2).max(0),
        lo.sub_delay_label.top + 6,
        &delay_txt,
        if st.sub_delay_ms != 0 { COL_AMBER } else { ink(p.muted) },
        lo.sub_delay_label,
    );
    draw_pill_btn(
        surf,
        font,
        p,
        lo.btn_sub_delay_plus,
        "+0.1s",
        false,
        ui.hover == Some(HitTarget::BtnSubDelayPlus),
        ui.pressed == Some(HitTarget::BtnSubDelayPlus),
    );
    draw_pill_btn(
        surf,
        font,
        p,
        lo.btn_sub_small,
        if st.subtitles_enabled { "SRT" } else { "NoSub" },
        st.subtitles_enabled,
        ui.hover == Some(HitTarget::BtnSubToggleSmall),
        ui.pressed == Some(HitTarget::BtnSubToggleSmall),
    );
}

fn draw_ticker(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    p: &Palette,
    lo: &Layout,
    st: &PlayerState,
) {
    let ink = Color::from_xrgb_u32;
    let r = lo.ticker_bar;
    surf.fill_rounded_rect(r, 6, ink(p.inset));
    surf.draw_rounded_outline(r, 6, ink(p.line));

    let badge = Rect::from_xywh(r.left + 6, r.top + 5, 48, 20);
    let (badge_txt, badge_col, msg) = if let Some(cur) = st.current() {
        if let Some(ci) = cur.active_cue_index(st.position_ms, st.sub_delay_ms) {
            let cue = &cur.subtitles[ci];
            let flat = cue.text.replace('\n', " / ");
            (
                format!("SRT#{}", ci + 1),
                COL_EMERALD,
                format!(
                    "[{} -> {}]  {}",
                    format_short_clock_ms(cue.start_ms),
                    format_short_clock_ms(cue.end_ms),
                    flat
                ),
            )
        } else {
            let next_cue = cur
                .subtitles
                .iter()
                .enumerate()
                .find(|(_, c)| c.start_ms > st.position_ms);
            if let Some((ni, nc)) = next_cue {
                (
                    format!("NEXT"),
                    COL_CYAN,
                    format!(
                        "Cue #{} at {}: {}",
                        ni + 1,
                        format_short_clock_ms(nc.start_ms),
                        nc.text.replace('\n', " / ")
                    ),
                )
            } else {
                (
                    String::from("INFO"),
                    COL_VIOLET,
                    format!("{} • {} chapters • {} cues", cur.path, cur.chapters.len(), cur.subtitles.len()),
                )
            }
        }
    } else {
        (String::from("IDLE"), ink(p.muted), String::from("No media loaded"))
    };

    surf.fill_rounded_rect(badge, 4, badge_col);
    let bw = fonts::text_width(Weight::Bold, 12, &badge_txt);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        badge.left + ((badge.width() - bw) / 2).max(2),
        badge.top + 2,
        &badge_txt,
        Color::rgb(10, 16, 26),
        badge,
    );

    let tclip = Rect::new(badge.right + 8, r.top + 4, r.right - 8, r.bottom - 4);
    let fit = fit_text(&msg, tclip.width(), Weight::Regular, 12);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        tclip.left,
        r.top + 7,
        &fit,
        ink(p.text),
        tclip,
    );
}

fn draw_inspector(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    p: &Palette,
    lo: &Layout,
    st: &PlayerState,
    ui: UiInteract,
) {
    let ink = Color::from_xrgb_u32;

    let sub_cnt = st.current().map(|c| c.subtitles.len()).unwrap_or(0);
    let ch_cnt = st.current().map(|c| c.chapters.len()).unwrap_or(0);
    let tabs = [
        (
            lo.tab_playlist,
            InspectorTab::Playlist,
            HitTarget::TabPlaylist,
            format!("List ({})", st.items.len()),
        ),
        (
            lo.tab_subtitles,
            InspectorTab::Subtitles,
            HitTarget::TabSubtitles,
            format!("SRT ({sub_cnt})"),
        ),
        (
            lo.tab_chapters,
            InspectorTab::Chapters,
            HitTarget::TabChapters,
            format!("Chap ({ch_cnt})"),
        ),
    ];

    for (r, tab, hit, label) in &tabs {
        let is_active = st.tab == *tab;
        let bg = if is_active {
            ink(p.raised)
        } else if ui.hover == Some(*hit) {
            blend_col(ink(p.bar), ink(p.raised))
        } else {
            ink(p.bar)
        };
        surf.fill_rounded_rect(*r, 5, bg);
        surf.draw_rounded_outline(*r, 5, ink(if is_active { p.accent } else { p.line }));
        if is_active {
            surf.fill_rect(Rect::from_xywh(r.left + 6, r.top + 1, r.width() - 12, 2), COL_CYAN);
        }
        let tw = fonts::text_width(
            if is_active { Weight::Bold } else { Weight::Regular },
            12,
            label,
        );
        fonts::draw_text(
            surf,
            font,
            if is_active { Weight::Bold } else { Weight::Regular },
            12,
            r.left + ((r.width() - tw) / 2).max(3),
            r.top + 7,
            label,
            ink(if is_active { p.text } else { p.muted }),
            *r,
        );
    }

    // Panel body card
    surf.fill_rounded_rect(lo.panel_body, 6, ink(p.raised));
    surf.draw_rounded_outline(lo.panel_body, 6, ink(p.line));

    match st.tab {
        InspectorTab::Playlist => draw_playlist_tab(surf, font, p, lo, st, ui),
        InspectorTab::Subtitles => draw_subtitles_tab(surf, font, p, lo, st, ui),
        InspectorTab::Chapters => draw_chapters_tab(surf, font, p, lo, st, ui),
    }
}

fn draw_playlist_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    p: &Palette,
    lo: &Layout,
    st: &PlayerState,
    ui: UiInteract,
) {
    let ink = Color::from_xrgb_u32;
    draw_pill_btn(
        surf,
        font,
        p,
        lo.btn_pl_add,
        "+ Clip",
        false,
        ui.hover == Some(HitTarget::BtnPlAddDemo),
        ui.pressed == Some(HitTarget::BtnPlAddDemo),
    );
    draw_pill_btn(
        surf,
        font,
        p,
        lo.btn_pl_up,
        "Up",
        false,
        ui.hover == Some(HitTarget::BtnPlUp),
        ui.pressed == Some(HitTarget::BtnPlUp),
    );
    draw_pill_btn(
        surf,
        font,
        p,
        lo.btn_pl_down,
        "Dn",
        false,
        ui.hover == Some(HitTarget::BtnPlDown),
        ui.pressed == Some(HitTarget::BtnPlDown),
    );
    draw_pill_btn(
        surf,
        font,
        p,
        lo.btn_pl_del,
        "Del",
        false,
        ui.hover == Some(HitTarget::BtnPlRemove),
        ui.pressed == Some(HitTarget::BtnPlRemove),
    );
    draw_pill_btn(
        surf,
        font,
        p,
        lo.btn_pl_shuffle,
        if st.shuffle { "Shuf:ON" } else { "Shuffle" },
        st.shuffle,
        ui.hover == Some(HitTarget::BtnPlShuffle),
        ui.pressed == Some(HitTarget::BtnPlShuffle),
    );

    for vis in 0..PLAYLIST_VISIBLE_ROWS {
        let idx = st.pl_scroll + vis;
        if idx >= st.items.len() {
            break;
        }
        let item = &st.items[idx];
        let r = lo.playlist_row_rect(vis);
        let is_cur = idx == st.active_idx;
        let is_hov = ui.hover == Some(HitTarget::PlaylistRow(idx));

        let bg = if is_cur {
            Color::rgb(30, 58, 94)
        } else if is_hov {
            blend_col(ink(p.inset), ink(p.raised))
        } else {
            ink(p.inset)
        };
        surf.fill_rounded_rect(r, 5, bg);
        surf.draw_rounded_outline(
            r,
            5,
            if is_cur { COL_CYAN } else { ink(p.line) },
        );
        if is_cur {
            surf.fill_rect(Rect::from_xywh(r.left + 2, r.top + 5, 3, r.height() - 10), COL_CYAN);
        }

        let badge = Rect::from_xywh(r.left + 8, r.top + 6, 30, 18);
        surf.fill_rounded_rect(badge, 3, kind_color(item.kind));
        let bw = fonts::text_width(Weight::Bold, 12, item.kind.badge());
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            badge.left + (badge.width() - bw) / 2,
            badge.top + 1,
            item.kind.badge(),
            Color::rgb(10, 16, 26),
            badge,
        );

        let dur_txt = format_short_clock_ms(item.duration_ms);
        let dw = fonts::text_width(Weight::Regular, 12, &dur_txt);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            r.right - dw - 6,
            r.top + 3,
            &dur_txt,
            if is_cur { COL_CYAN } else { ink(p.muted) },
            r,
        );

        let tclip = Rect::new(badge.right + 6, r.top + 1, r.right - dw - 10, r.top + 18);
        let tfit = fit_text(&item.title, tclip.width(), Weight::Bold, 12);
        fonts::draw_text(
            surf,
            font,
            if is_cur { Weight::Bold } else { Weight::Regular },
            12,
            tclip.left,
            r.top + 2,
            &tfit,
            Color::rgb(240, 246, 255),
            tclip,
        );

        let sub = format!(
            "{} • {} ch • {} srt",
            item.codec,
            item.chapters.len(),
            item.subtitles.len()
        );
        let sclip = Rect::new(badge.right + 6, r.top + 16, r.right - 6, r.bottom - 1);
        let sfit = fit_text(&sub, sclip.width(), Weight::Regular, 12);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            sclip.left,
            r.top + 16,
            &sfit,
            ink(p.muted),
            sclip,
        );
    }

    draw_scrollbar(surf, p, lo.pl_list, st.items.len(), PLAYLIST_VISIBLE_ROWS, st.pl_scroll);

    // Bottom active track metadata summary box
    surf.fill_rounded_rect(lo.pl_meta, 5, ink(p.inset));
    surf.draw_rounded_outline(lo.pl_meta, 5, ink(p.line));
    if let Some(cur) = st.current() {
        let p_clip = Rect::new(lo.pl_meta.left + 8, lo.pl_meta.top + 4, lo.pl_meta.right - 8, lo.pl_meta.top + 22);
        let pfit = fit_text(&cur.path, p_clip.width(), Weight::Regular, 12);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            p_clip.left,
            lo.pl_meta.top + 5,
            &pfit,
            COL_CYAN,
            p_clip,
        );
        let info = format!(
            "Track {}/{}  •  {}  •  {} fps",
            st.active_idx + 1,
            st.items.len(),
            cur.resolution,
            cur.fps
        );
        let i_clip = Rect::new(lo.pl_meta.left + 8, lo.pl_meta.top + 24, lo.pl_meta.right - 8, lo.pl_meta.bottom - 4);
        let ifit = fit_text(&info, i_clip.width(), Weight::Regular, 12);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            i_clip.left,
            lo.pl_meta.top + 24,
            &ifit,
            ink(p.muted),
            i_clip,
        );
    }
}

fn draw_subtitles_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    p: &Palette,
    lo: &Layout,
    st: &PlayerState,
    ui: UiInteract,
) {
    let ink = Color::from_xrgb_u32;
    draw_pill_btn(
        surf,
        font,
        p,
        lo.btn_sub_add,
        "+ Cue",
        false,
        ui.hover == Some(HitTarget::BtnSubAddCue),
        ui.pressed == Some(HitTarget::BtnSubAddCue),
    );
    draw_pill_btn(
        surf,
        font,
        p,
        lo.btn_sub_del,
        "Del",
        false,
        ui.hover == Some(HitTarget::BtnSubDelCue),
        ui.pressed == Some(HitTarget::BtnSubDelCue),
    );
    draw_pill_btn(
        surf,
        font,
        p,
        lo.btn_sub_shift_back,
        "-0.5s",
        false,
        ui.hover == Some(HitTarget::BtnSubShiftBack),
        ui.pressed == Some(HitTarget::BtnSubShiftBack),
    );
    draw_pill_btn(
        surf,
        font,
        p,
        lo.btn_sub_shift_fwd,
        "+0.5s",
        false,
        ui.hover == Some(HitTarget::BtnSubShiftFwd),
        ui.pressed == Some(HitTarget::BtnSubShiftFwd),
    );
    draw_pill_btn(
        surf,
        font,
        p,
        lo.btn_sub_export,
        "Exp SRT",
        true,
        ui.hover == Some(HitTarget::BtnSubExport),
        ui.pressed == Some(HitTarget::BtnSubExport),
    );

    if let Some(cur) = st.current() {
        let live_idx = cur.active_cue_index(st.position_ms, st.sub_delay_ms);
        if cur.subtitles.is_empty() {
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                lo.sub_list.left + 8,
                lo.sub_list.top + 16,
                "No SRT cues yet. Click + Cue to add one.",
                ink(p.muted),
                lo.sub_list,
            );
        } else {
            for vis in 0..SUBTITLE_VISIBLE_ROWS {
                let idx = st.sub_scroll + vis;
                if idx >= cur.subtitles.len() {
                    break;
                }
                let cue = &cur.subtitles[idx];
                let r = lo.subtitle_row_rect(vis);
                let is_sel = idx == st.selected_cue;
                let is_live = live_idx == Some(idx);
                let is_hov = ui.hover == Some(HitTarget::SubtitleRow(idx));

                let bg = if is_sel {
                    Color::rgb(30, 58, 94)
                } else if is_hov {
                    blend_col(ink(p.inset), ink(p.raised))
                } else {
                    ink(p.inset)
                };
                surf.fill_rounded_rect(r, 5, bg);
                surf.draw_rounded_outline(
                    r,
                    5,
                    if is_sel {
                        COL_CYAN
                    } else if is_live {
                        COL_EMERALD
                    } else {
                        ink(p.line)
                    },
                );

                if is_live {
                    surf.fill_circle(r.left + 9, r.top + 10, 4, COL_EMERALD, r);
                }
                let header = format!(
                    "#{}  {} --> {}",
                    idx + 1,
                    format_short_clock_ms(cue.start_ms),
                    format_short_clock_ms(cue.end_ms)
                );
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Bold,
                    12,
                    r.left + if is_live { 18 } else { 8 },
                    r.top + 2,
                    &header,
                    if is_live { COL_EMERALD } else { COL_CYAN },
                    r,
                );

                let flat = cue.text.replace('\n', " / ");
                let tclip = Rect::new(r.left + 8, r.top + 17, r.right - 6, r.bottom - 2);
                let tfit = fit_text(&flat, tclip.width(), Weight::Regular, 12);
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Regular,
                    12,
                    tclip.left,
                    r.top + 17,
                    &tfit,
                    Color::rgb(236, 244, 252),
                    tclip,
                );
            }
        }

        draw_scrollbar(
            surf,
            p,
            lo.sub_list,
            cur.subtitles.len(),
            SUBTITLE_VISIBLE_ROWS,
            st.sub_scroll,
        );

        // Inline SRT Cue Editor Box
        let eb = lo.sub_editor_box;
        surf.fill_rounded_rect(eb, 6, ink(p.inset));
        surf.draw_rounded_outline(
            eb,
            6,
            if st.edit_focus == EditFocus::SubtitleText {
                COL_CYAN
            } else {
                ink(p.line)
            },
        );

        let sel_cue = cur.subtitles.get(st.selected_cue);
        let head = if sel_cue.is_some() {
            format!("SRT Cue #{} Inspector & Live Editor", st.selected_cue + 1)
        } else {
            String::from("Select or add an SRT cue to edit")
        };
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            eb.left + 8,
            eb.top + 6,
            &head,
            COL_CYAN,
            eb,
        );

        draw_pill_btn(
            surf,
            font,
            p,
            lo.btn_sub_s_minus,
            "S-.5",
            false,
            ui.hover == Some(HitTarget::BtnSubStartMinus),
            ui.pressed == Some(HitTarget::BtnSubStartMinus),
        );
        draw_pill_btn(
            surf,
            font,
            p,
            lo.btn_sub_s_plus,
            "S+.5",
            false,
            ui.hover == Some(HitTarget::BtnSubStartPlus),
            ui.pressed == Some(HitTarget::BtnSubStartPlus),
        );
        draw_pill_btn(
            surf,
            font,
            p,
            lo.btn_sub_e_minus,
            "E-.5",
            false,
            ui.hover == Some(HitTarget::BtnSubEndMinus),
            ui.pressed == Some(HitTarget::BtnSubEndMinus),
        );
        draw_pill_btn(
            surf,
            font,
            p,
            lo.btn_sub_e_plus,
            "E+.5",
            false,
            ui.hover == Some(HitTarget::BtnSubEndPlus),
            ui.pressed == Some(HitTarget::BtnSubEndPlus),
        );
        draw_pill_btn(
            surf,
            font,
            p,
            lo.btn_sub_sync,
            "Sync Now",
            false,
            ui.hover == Some(HitTarget::BtnSubSyncNow),
            ui.pressed == Some(HitTarget::BtnSubSyncNow),
        );

        if let Some(cue) = sel_cue {
            let ts_line = format!(
                "{} --> {}",
                format_srt_ts(cue.start_ms),
                format_srt_ts(cue.end_ms)
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                eb.left + 8,
                lo.btn_sub_s_minus.bottom + 7,
                &ts_line,
                COL_AMBER,
                eb,
            );
        }

        let focused = st.edit_focus == EditFocus::SubtitleText;
        draw_live_input(surf, font, p, lo.sub_text_input, &st.edit_buf, focused, "Click or press Enter to edit cue...");

        let hint_txt = if focused {
            "Editing live on video • Enter:Done  Esc:Exit"
        } else {
            "Click or Enter to edit • Use ' / ' for line 2"
        };
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            eb.left + 8,
            lo.sub_text_input.bottom + 6,
            hint_txt,
            if focused { COL_CYAN } else { ink(p.muted) },
            eb,
        );
    }
}

fn draw_chapters_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    p: &Palette,
    lo: &Layout,
    st: &PlayerState,
    ui: UiInteract,
) {
    let ink = Color::from_xrgb_u32;
    draw_pill_btn(
        surf,
        font,
        p,
        lo.btn_ch_add,
        "+ Mark at Playhead",
        true,
        ui.hover == Some(HitTarget::BtnChAddHere),
        ui.pressed == Some(HitTarget::BtnChAddHere),
    );
    draw_pill_btn(
        surf,
        font,
        p,
        lo.btn_ch_del,
        "Delete Marker",
        false,
        ui.hover == Some(HitTarget::BtnChDel),
        ui.pressed == Some(HitTarget::BtnChDel),
    );

    if let Some(cur) = st.current() {
        let active_ch = cur.active_chapter_index(st.position_ms);
        for vis in 0..CHAPTER_VISIBLE_ROWS {
            let idx = st.ch_scroll + vis;
            if idx >= cur.chapters.len() {
                break;
            }
            let ch = &cur.chapters[idx];
            let end_ms = cur.chapter_end_ms(idx);
            let span_ms = end_ms.saturating_sub(ch.start_ms);
            let r = lo.chapter_row_rect(vis);
            let is_active = active_ch == Some(idx);
            let is_sel = idx == st.selected_chapter;
            let is_hov = ui.hover == Some(HitTarget::ChapterRow(idx));

            let bg = if is_sel {
                Color::rgb(30, 58, 94)
            } else if is_hov {
                blend_col(ink(p.inset), ink(p.raised))
            } else {
                ink(p.inset)
            };
            surf.fill_rounded_rect(r, 5, bg);
            surf.draw_rounded_outline(
                r,
                5,
                if is_active {
                    COL_AMBER
                } else if is_sel {
                    COL_CYAN
                } else {
                    ink(p.line)
                },
            );

            let num_r = Rect::from_xywh(r.left + 6, r.top + 7, 26, 20);
            surf.fill_rounded_rect(num_r, 4, if is_active { COL_AMBER } else { ink(p.raised) });
            let n_txt = format!("{:02}", idx + 1);
            let nw = fonts::text_width(Weight::Bold, 12, &n_txt);
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                num_r.left + (num_r.width() - nw) / 2,
                num_r.top + 2,
                &n_txt,
                if is_active { Color::rgb(12, 16, 24) } else { ink(p.text) },
                num_r,
            );

            let ts = format_short_clock_ms(ch.start_ms);
            let tw = fonts::text_width(Weight::Regular, 12, &ts);
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                r.right - tw - 6,
                r.top + 3,
                &ts,
                if is_active { COL_AMBER } else { COL_CYAN },
                r,
            );

            let tclip = Rect::new(num_r.right + 8, r.top + 2, r.right - tw - 10, r.top + 19);
            let tfit = fit_text(&ch.title, tclip.width(), Weight::Bold, 12);
            fonts::draw_text(
                surf,
                font,
                if is_active { Weight::Bold } else { Weight::Regular },
                12,
                tclip.left,
                r.top + 3,
                &tfit,
                Color::rgb(240, 246, 255),
                tclip,
            );

            let meta = format!("Duration {}", format_short_clock_ms(span_ms));
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                num_r.right + 8,
                r.top + 18,
                &meta,
                ink(p.muted),
                r,
            );

            // Mini live progress bar along bottom of active chapter row
            if is_active && span_ms > 0 {
                let done = st.position_ms.saturating_sub(ch.start_ms).min(span_ms);
                let pw = ((done as u128 * (r.width() - 8) as u128) / span_ms as u128) as i32;
                surf.fill_rect(
                    Rect::from_xywh(r.left + 4, r.bottom - 3, pw.max(2), 2),
                    COL_AMBER,
                );
            }
        }

        draw_scrollbar(
            surf,
            p,
            lo.ch_list,
            cur.chapters.len(),
            CHAPTER_VISIBLE_ROWS,
            st.ch_scroll,
        );

        // Bottom chapter rename card
        let eb = lo.ch_editor_box;
        surf.fill_rounded_rect(eb, 6, ink(p.inset));
        surf.draw_rounded_outline(
            eb,
            6,
            if st.edit_focus == EditFocus::ChapterTitle {
                COL_CYAN
            } else {
                ink(p.line)
            },
        );
        let head = if let Some(ch) = cur.chapters.get(st.selected_chapter) {
            format!(
                "Rename Chapter #{} ({})",
                st.selected_chapter + 1,
                format_short_clock_ms(ch.start_ms)
            )
        } else {
            String::from("Select a chapter")
        };
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            eb.left + 8,
            eb.top + 8,
            &head,
            COL_AMBER,
            eb,
        );

        let focused = st.edit_focus == EditFocus::ChapterTitle;
        draw_live_input(surf, font, p, lo.ch_name_input, &st.edit_buf, focused, "Chapter title...");
        draw_pill_btn(
            surf,
            font,
            p,
            lo.btn_ch_apply,
            "Apply",
            focused,
            ui.hover == Some(HitTarget::BtnChApplyName),
            ui.pressed == Some(HitTarget::BtnChApplyName),
        );
    }
}

fn draw_footer(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    p: &Palette,
    lo: &Layout,
    st: &PlayerState,
) {
    let ink = Color::from_xrgb_u32;
    surf.fill_rect(lo.footer, ink(p.bar));
    surf.fill_rect(
        Rect::from_xywh(lo.footer.left, lo.footer.top, lo.footer.width(), 1),
        ink(p.line),
    );

    let keys_hint = "Space:Play  L/R:Seek  Up/Dn:List  Tab:Focus  1-3:Tabs  Ctrl+S:Save";
    let kw = fonts::text_width(Weight::Regular, 12, keys_hint);
    let kx = (lo.footer.right - kw - 10).max(lo.footer.left + 260);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        kx,
        lo.footer.top + 8,
        keys_hint,
        ink(p.muted),
        lo.footer,
    );

    let sclip = Rect::new(lo.footer.left + 10, lo.footer.top + 4, kx - 12, lo.footer.bottom - 4);
    let sfit = fit_text(&st.status_msg, sclip.width(), Weight::Regular, 12);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        sclip.left,
        lo.footer.top + 8,
        &sfit,
        ink(p.text),
        sclip,
    );
}

fn draw_pill_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    p: &Palette,
    rect: Rect,
    label: &str,
    accent: bool,
    hover: bool,
    pressed: bool,
) {
    let ink = Color::from_xrgb_u32;
    let (bg, border, fg) = if accent {
        let base = if pressed {
            Color::rgb(28, 92, 168)
        } else if hover {
            Color::rgb(52, 138, 224)
        } else {
            Color::rgb(37, 110, 194)
        };
        (base, COL_CYAN, Color::rgb(246, 250, 255))
    } else if pressed {
        (ink(p.inset), ink(p.accent), ink(p.text))
    } else if hover {
        (blend_col(ink(p.raised), COL_BLUE), ink(p.accent), ink(p.text))
    } else {
        (ink(p.raised), ink(p.line), ink(p.text))
    };

    surf.fill_rounded_rect(rect, 5, bg);
    surf.draw_rounded_outline(rect, 5, border);
    let weight = if accent { Weight::Bold } else { Weight::Regular };
    let tw = fonts::text_width(weight, 12, label);
    let x = rect.left + ((rect.width() - tw) / 2).max(2);
    let y = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, weight, 12, x, y, label, fg, rect);
}

fn draw_live_input(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    p: &Palette,
    rect: Rect,
    text: &str,
    focused: bool,
    placeholder: &str,
) {
    let ink = Color::from_xrgb_u32;
    let fill = if focused {
        Color::rgb(15, 27, 46)
    } else {
        Color::rgb(10, 15, 24)
    };
    surf.fill_rounded_rect(rect, 5, fill);
    surf.draw_rounded_outline(rect, 5, if focused { COL_CYAN } else { ink(p.line) });
    if focused {
        let inner_ring = Rect::new(rect.left + 1, rect.top + 1, rect.right - 1, rect.bottom - 1);
        surf.draw_rounded_outline(inner_ring, 4, Color::rgb(38, 130, 196));
    }
    let inner = Rect::new(rect.left + 8, rect.top + 2, rect.right - 8, rect.bottom - 2);
    let y = rect.top + (rect.height() - FONT_H) / 2;
    if text.is_empty() && !focused {
        fonts::draw_text(surf, font, Weight::Regular, 12, inner.left, y, placeholder, ink(p.muted), inner);
    } else if focused {
        let w = fonts::text_width(Weight::Regular, 12, text);
        let x = inner.left.min(inner.right - 4 - w);
        fonts::draw_text(surf, font, Weight::Regular, 12, x, y, text, Color::rgb(244, 250, 255), inner);
        let cx = (x + w + 1).clamp(inner.left, inner.right - 2);
        surf.fill_rect(Rect::from_xywh(cx, rect.top + 6, 2, rect.height() - 12), COL_CYAN);
    } else {
        let display = fit_text(text, inner.width(), Weight::Regular, 12);
        fonts::draw_text(surf, font, Weight::Regular, 12, inner.left, y, &display, ink(p.text), inner);
    }
}

fn draw_scrollbar(
    surf: &mut SurfaceMut<'_>,
    p: &Palette,
    list_rect: Rect,
    total: usize,
    visible: usize,
    scroll: usize,
) {
    if total <= visible || visible == 0 {
        return;
    }
    let ink = Color::from_xrgb_u32;
    let track = Rect::from_xywh(list_rect.right + 2, list_rect.top, 4, list_rect.height());
    surf.fill_rounded_rect(track, 2, ink(p.inset));
    let thumb_h = ((list_rect.height() as usize * visible) / total).clamp(18, list_rect.height() as usize) as i32;
    let max_scroll = total - visible;
    let travel = (list_rect.height() - thumb_h).max(1);
    let thumb_y = list_rect.top + ((scroll.min(max_scroll) as i32 * travel) / max_scroll.max(1) as i32);
    let thumb = Rect::from_xywh(track.left, thumb_y, track.width(), thumb_h);
    surf.fill_rounded_rect(thumb, 2, COL_CYAN);
}

fn kind_color(kind: MediaKind) -> Color {
    match kind {
        MediaKind::Video => COL_CYAN,
        MediaKind::Audio => COL_EMERALD,
        MediaKind::Image => COL_AMBER,
    }
}

fn blend_col(a: Color, b: Color) -> Color {
    Color::rgb(
        ((a.r as u16 * 3 + b.r as u16) / 4) as u8,
        ((a.g as u16 * 3 + b.g as u16) / 4) as u8,
        ((a.b as u16 * 3 + b.b as u16) / 4) as u8,
    )
}

fn fit_text(text: &str, max_px: i32, weight: Weight, px: u16) -> String {
    if max_px <= 8 || fonts::text_width(weight, px, text) <= max_px {
        return String::from(text);
    }
    let ell_w = fonts::text_width(weight, px, "..");
    let budget = (max_px - ell_w).max(0);
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if fonts::text_width(weight, px, &out) > budget {
            out.pop();
            break;
        }
    }
    out.push_str("..");
    out
}
