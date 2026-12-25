//! Dark-glass `uitk` studio renderer for TextureStudio Pro.
//!
//! Renders the split 3D PBR Cook-Torrance preview viewport + 2D Seamless UV paint canvas,
//! 7 Material Brush presets with live color badges, 4 miniature PBR map channel previews,
//! Smart Generator strip, lighting/orbit controls, and export HUD.

#![cfg(target_os = "none")]

use alloc::format;
use alloc::string::String;

use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::RgbaImage;
use uitk::{fonts, fonts::Weight, theme, widgets, GuiClient, ShmWindow};

use crate::engine::{AppState, FocusArea, Hit, Layout, ALBEDO_SWATCHES};
use crate::pbr::{unpack_rgba, Channel, MaterialPreset, PbrMaps, TEX_SIZE};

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
        accent_bg: Color::rgb(24, 82, 146),
        selection: theme::SELECTION_BG,
        emerald: theme::SUCCESS,
        amber: theme::AMBER,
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

fn truncate_to_width(s: &str, weight: Weight, px: u16, max_w: i32) -> String {
    if fonts::text_width(weight, px, s) <= max_w {
        return String::from(s);
    }
    let mut out = String::new();
    for ch in s.chars() {
        let mut probe = out.clone();
        probe.push(ch);
        probe.push_str("..");
        if fonts::text_width(weight, px, &probe) > max_w {
            break;
        }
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
            if hovered { Color::rgb(38, 106, 182) } else { pal.accent_bg },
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

fn draw_material_button(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    mat: MaterialPreset,
    active: bool,
    hovered: bool,
    pal: &Palette,
) {
    let (bg, border) = if active {
        (pal.selection, pal.accent)
    } else if hovered {
        (Color::rgb(42, 58, 84), pal.accent)
    } else {
        (pal.raised, pal.line)
    };
    surf.fill_rounded_rect(rect, 4, bg);
    surf.draw_rounded_outline(rect, 4, border);

    let props = mat.props();
    let (r, g, b, _) = unpack_rgba(props.albedo);
    let dot = Rect::from_xywh(rect.left + 6, rect.top + 4, 14, 15);
    surf.fill_rounded_rect(dot, 3, Color::rgb(r, g, b));
    surf.draw_rounded_outline(
        dot,
        3,
        if props.emission > 0 { pal.accent } else if props.metallic > 180 { pal.amber } else { pal.line },
    );

    let ty = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(
        surf,
        font,
        if active { Weight::Bold } else { Weight::Regular },
        11,
        rect.left + 26,
        ty,
        mat.short_label(),
        pal.text,
        rect,
    );
}

fn blit_rgba_scaled(surf: &mut SurfaceMut<'_>, img: &RgbaImage, dst: Rect) {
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
        let row = sy * sw;
        for x in area.left..area.right {
            let sx = (((x - dst.left) as usize) * sw / dw).min(sw - 1);
            let (r, g, b, _) = unpack_rgba(img.pixels[row + sx]);
            surf.put_rgb(x, y, Color::rgb(r, g, b));
        }
    }
}

fn blit_uv_canvas(surf: &mut SurfaceMut<'_>, state: &AppState, dst: Rect) {
    let area = dst.intersect(surf.bounds());
    if area.is_empty() || dst.width() <= 0 || dst.height() <= 0 {
        return;
    }
    let dw = dst.width() as usize;
    let dh = dst.height() as usize;
    let mult = if state.tile_2x2 { 2 } else { 1 };

    for y in area.top..area.bottom {
        let ty = ((((y - dst.top) as usize) * TEX_SIZE * mult) / dh) & 255;
        for x in area.left..area.right {
            let tx = ((((x - dst.left) as usize) * TEX_SIZE * mult) / dw) & 255;
            let px = state.maps.sample_channel_preview(state.channel, tx, ty);
            let (r, g, b, _) = unpack_rgba(px);
            surf.put_rgb(x, y, Color::rgb(r, g, b));
        }
    }

    // Optional 2x2 seam crosshair or 4x4 UV grid overlay
    if state.tile_2x2 {
        let mx = dst.left + dst.width() / 2;
        let my = dst.top + dst.height() / 2;
        surf.fill_rect_alpha(Rect::new(mx, dst.top, mx + 1, dst.bottom), Color::rgb(56, 189, 248), 160);
        surf.fill_rect_alpha(Rect::new(dst.left, my, dst.right, my + 1), Color::rgb(56, 189, 248), 160);
    }
    if state.uv_grid {
        let c = Color::rgb(255, 255, 255);
        for i in 1..4 {
            let gx = dst.left + (dst.width() * i) / 4;
            let gy = dst.top + (dst.height() * i) / 4;
            surf.fill_rect_alpha(Rect::new(gx, dst.top, gx + 1, dst.bottom), c, 70);
            surf.fill_rect_alpha(Rect::new(dst.left, gy, dst.right, gy + 1), c, 70);
        }
    }
}

fn draw_mini_map(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    maps: &PbrMaps,
    ch: Channel,
    label: &str,
    rect: Rect,
    active: bool,
    hovered: bool,
    pal: &Palette,
) {
    let img_r = Rect::new(rect.left + 2, rect.top + 2, rect.right - 2, rect.bottom - 14);
    let area = img_r.intersect(surf.bounds());
    let dw = img_r.width().max(1) as usize;
    let dh = img_r.height().max(1) as usize;
    for y in area.top..area.bottom {
        let ty = (((y - img_r.top) as usize) * TEX_SIZE / dh) & 255;
        for x in area.left..area.right {
            let tx = (((x - img_r.left) as usize) * TEX_SIZE / dw) & 255;
            let (r, g, b, _) = unpack_rgba(maps.sample_channel_preview(ch, tx, ty));
            surf.put_rgb(x, y, Color::rgb(r, g, b));
        }
    }
    surf.fill_rect(Rect::new(rect.left + 1, rect.bottom - 14, rect.right - 1, rect.bottom - 1), pal.inset);
    let bd = if active {
        pal.accent
    } else if hovered {
        pal.amber
    } else {
        pal.line
    };
    surf.draw_rounded_outline(rect, 3, bd);
    let tw = fonts::text_width(Weight::Bold, 10, label);
    let tx = rect.left + ((rect.width() - tw) / 2).max(2);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        10,
        tx,
        rect.bottom - 15,
        label,
        if active { pal.accent } else { pal.muted },
        rect,
    );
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
    let mut surf = client.surface_mut(win);
    widgets::draw_window_frame(&mut surf, font, "TextureStudio Pro", win.active, true);

    // ------------------------------------------------------------------------
    // Row 1: Main Toolbar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.toolbar, 6, pal.panel);
    surf.draw_rounded_outline(l.toolbar, 6, pal.line);

    draw_button(&mut surf, font, l.btn_reset_starter, "Alloy", false, hovered == Some(Hit::ResetStarter), false, true, &pal);
    draw_button(&mut surf, font, l.btn_blank, "Clear", false, hovered == Some(Hit::NewBlank), false, true, &pal);
    draw_button(&mut surf, font, l.btn_undo, "Undo", false, hovered == Some(Hit::Undo), false, state.maps.undo_len() > 0, &pal);
    draw_button(&mut surf, font, l.btn_redo, "Redo", false, hovered == Some(Hit::Redo), false, state.maps.redo_len() > 0, &pal);

    for &(mk, rect) in &l.mesh_btns {
        draw_button(&mut surf, font, rect, mk.short_label(), state.mesh == mk, hovered == Some(Hit::Mesh(mk)), false, true, &pal);
    }

    draw_button(&mut surf, font, l.btn_orb_left, "Orb-", false, hovered == Some(Hit::OrbLeft), false, true, &pal);
    draw_button(&mut surf, font, l.btn_orb_right, "Orb+", false, hovered == Some(Hit::OrbRight), false, true, &pal);
    draw_button(&mut surf, font, l.btn_lit_left, "Lit-", false, hovered == Some(Hit::LitLeft), false, true, &pal);
    draw_button(&mut surf, font, l.btn_lit_right, "Lit+", false, hovered == Some(Hit::LitRight), false, true, &pal);
    draw_button(&mut surf, font, l.btn_cam_reset, "Cam0", false, hovered == Some(Hit::CamReset), false, true, &pal);

    draw_button(&mut surf, font, l.btn_exp_pbr, "Exp PBR", false, hovered == Some(Hit::ExportPbr), true, true, &pal);
    draw_button(&mut surf, font, l.btn_exp_obj, "Exp OBJ", false, hovered == Some(Hit::ExportObj), false, true, &pal);
    draw_button(&mut surf, font, l.btn_exp_all, "Pack", false, hovered == Some(Hit::ExportAll), true, true, &pal);

    // ------------------------------------------------------------------------
    // Row 2: PBR Channels & Procedural Smart Generators
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.strip_bar, 6, pal.panel);
    surf.draw_rounded_outline(l.strip_bar, 6, pal.line);

    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 14, 82, "Ch:", pal.muted, l.strip_bar);
    for &(ch, rect) in &l.channel_btns {
        draw_button(&mut surf, font, rect, ch.short_label(), state.channel == ch, hovered == Some(Hit::Channel(ch)), false, true, &pal);
    }
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 354, 82, "Gen:", pal.muted, l.strip_bar);
    draw_button(&mut surf, font, l.btn_gen_wear, "Edge Wear", false, hovered == Some(Hit::GenEdgeWear), false, true, &pal);
    draw_button(&mut surf, font, l.btn_gen_grime, "Grime", false, hovered == Some(Hit::GenGrime), false, true, &pal);
    draw_button(&mut surf, font, l.btn_gen_panels, "Panel Grid", false, hovered == Some(Hit::GenPanelGrid), false, true, &pal);
    draw_button(&mut surf, font, l.btn_gen_bake, "Bake Norm", false, hovered == Some(Hit::GenBakeNormal), false, true, &pal);

    let ns_lbl = format!("N-Str:{}x", state.maps.normal_strength);
    draw_button(&mut surf, font, l.btn_norm_str, &ns_lbl, false, hovered == Some(Hit::NormalStrengthCycle), false, true, &pal);
    draw_button(
        &mut surf,
        font,
        l.btn_wrap,
        if state.wrap_mode { "Wrap:ON" } else { "Wrap:OFF" },
        state.wrap_mode,
        hovered == Some(Hit::WrapToggle),
        false,
        true,
        &pal,
    );
    draw_button(&mut surf, font, l.btn_uv_grid, "Grid", state.uv_grid, hovered == Some(Hit::UvGridToggle), false, true, &pal);

    // ------------------------------------------------------------------------
    // Left Material & Brush Sidebar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.sidebar, 6, pal.panel);
    surf.draw_rounded_outline(l.sidebar, 6, pal.line);
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 16, 114, "MATERIAL BRUSHES", pal.accent, l.sidebar);

    for &(mat, rect) in &l.material_btns {
        draw_material_button(
            &mut surf,
            font,
            rect,
            mat,
            state.channel == Channel::AllPbr && state.material == mat,
            hovered == Some(Hit::Material(mat)),
            &pal,
        );
    }

    let sz_lbl = format!("Size: {}px", state.brush_size);
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 14, 321, &sz_lbl, pal.text, l.sidebar);
    draw_button(&mut surf, font, l.btn_brush_minus, "-", false, hovered == Some(Hit::BrushMinus), false, state.brush_size > 2, &pal);
    draw_button(&mut surf, font, l.btn_brush_plus, "+", false, hovered == Some(Hit::BrushPlus), false, state.brush_size < 40, &pal);

    draw_button(
        &mut surf,
        font,
        l.btn_hardness,
        if state.brush_hard { "Tip: Hard" } else { "Tip: Soft" },
        state.brush_hard,
        hovered == Some(Hit::HardnessToggle),
        false,
        true,
        &pal,
    );
    draw_button(
        &mut surf,
        font,
        l.btn_tile_2x2,
        if state.tile_2x2 { "Tile: 2x2" } else { "Tile: 1x1" },
        state.tile_2x2,
        hovered == Some(Hit::Tile2x2Toggle),
        false,
        true,
        &pal,
    );

    let val_lbl = format!("Val: {}", state.channel_value);
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 14, 375, &val_lbl, pal.text, l.sidebar);
    draw_button(&mut surf, font, l.btn_val_minus, "-", false, hovered == Some(Hit::ValMinus), false, state.channel_value > 0, &pal);
    draw_button(&mut surf, font, l.btn_val_plus, "+", false, hovered == Some(Hit::ValPlus), false, state.channel_value < 255, &pal);

    for (i, &sw_rect) in l.swatches.iter().enumerate() {
        let (r, g, b, _) = unpack_rgba(ALBEDO_SWATCHES[i]);
        surf.fill_rounded_rect(sw_rect, 3, Color::rgb(r, g, b));
        let sel = ALBEDO_SWATCHES[i] == state.custom_albedo || hovered == Some(Hit::Swatch(i));
        surf.draw_rounded_outline(sw_rect, 3, if sel { Color::rgb(255, 255, 255) } else { pal.line });
    }

    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 14, 449, "Export Prefix (/home):", pal.muted, l.sidebar);
    surf.fill_rounded_rect(l.prefix_box, 4, pal.inset);
    surf.draw_rounded_outline(
        l.prefix_box,
        4,
        if state.focus == FocusArea::PrefixBox { pal.accent } else { pal.line },
    );
    let pfx_disp = if state.focus == FocusArea::PrefixBox {
        format!("{}|", truncate_chars(&state.export_prefix, 19))
    } else {
        truncate_chars(&state.export_prefix, 20)
    };
    fonts::draw_text(&mut surf, font, Weight::Regular, 12, l.prefix_box.left + 6, l.prefix_box.top + 5, &pfx_disp, pal.text, l.prefix_box);

    fonts::draw_text(&mut surf, font, Weight::Bold, 10, 14, 497, "LIVE PBR MAPS", pal.muted, l.sidebar);
    let mini_specs = [
        (Channel::Albedo, "Alb"),
        (Channel::Roughness, "Rgh"),
        (Channel::Metallic, "Met"),
        (Channel::HeightNormal, "Nrm"),
    ];
    for (i, &(ch, lbl)) in mini_specs.iter().enumerate() {
        draw_mini_map(
            &mut surf,
            font,
            &state.maps,
            ch,
            lbl,
            l.mini_maps[i],
            state.channel == ch,
            hovered == Some(Hit::MiniMap(i)),
            &pal,
        );
    }

    // ------------------------------------------------------------------------
    // Center-Left Pane: 3D PBR Preview Viewport
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.pane_3d, 6, pal.panel);
    surf.draw_rounded_outline(
        l.pane_3d,
        6,
        if state.focus == FocusArea::Viewport3D { pal.accent } else { pal.line },
    );
    let h3d = format!("3D PBR VIEW — {} (Drag: Orbit, Shift: Light)", state.mesh.label());
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 208, 116, &h3d, pal.accent, l.pane_3d);

    blit_rgba_scaled(&mut surf, &state.preview_3d, l.viewport_3d);
    surf.draw_rect_outline(l.viewport_3d, Color::rgb(68, 92, 128), 1);

    draw_button(&mut surf, font, l.btn_yaw_minus, "Yaw-", false, hovered == Some(Hit::YawMinus), false, true, &pal);
    draw_button(&mut surf, font, l.btn_yaw_plus, "Yaw+", false, hovered == Some(Hit::YawPlus), false, true, &pal);
    draw_button(&mut surf, font, l.btn_pitch_minus, "Pitch-", false, hovered == Some(Hit::PitchMinus), false, true, &pal);
    draw_button(&mut surf, font, l.btn_pitch_plus, "Pitch+", false, hovered == Some(Hit::PitchPlus), false, true, &pal);
    let rig_lbl = format!("Rig: {}", state.cam.rig.label());
    draw_button(&mut surf, font, l.btn_light_rig, &rig_lbl, false, hovered == Some(Hit::LightRigCycle), false, true, &pal);

    draw_button(&mut surf, font, l.btn_light_az_minus, "Light-", false, hovered == Some(Hit::LightAzMinus), false, true, &pal);
    draw_button(&mut surf, font, l.btn_light_az_plus, "Light+", false, hovered == Some(Hit::LightAzPlus), false, true, &pal);
    draw_button(&mut surf, font, l.btn_turntable, "Spin+30", false, hovered == Some(Hit::TurntableStep), false, true, &pal);
    draw_button(&mut surf, font, l.btn_reset_3d, "Reset", false, hovered == Some(Hit::Reset3DView), false, true, &pal);
    draw_button(&mut surf, font, l.btn_3d_checker, "UV Chk", state.cam.uv_checker, hovered == Some(Hit::Checker3DToggle), false, true, &pal);

    surf.fill_rounded_rect(l.info_3d_pill, 4, pal.inset);
    surf.draw_rounded_outline(l.info_3d_pill, 4, pal.line);
    let tele = format!(
        "Yaw:{} Pitch:{} | Light:{} | Cook-Torrance GGX",
        state.cam.yaw_deg, state.cam.pitch_deg, state.cam.light_azim_deg
    );
    fonts::draw_text(&mut surf, font, Weight::Regular, 11, l.info_3d_pill.left + 8, l.info_3d_pill.top + 6, &tele, pal.muted, l.info_3d_pill);

    // ------------------------------------------------------------------------
    // Right Pane: 2D Seamless UV Paint Canvas
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.pane_2d, 6, pal.panel);
    surf.draw_rounded_outline(
        l.pane_2d,
        6,
        if state.focus == FocusArea::Canvas2D { pal.accent } else { pal.line },
    );
    let h2d = format!(
        "2D UV PAINT (256x256) — {} [Wrap:{}]",
        state.channel.short_label(),
        if state.wrap_mode { "ON" } else { "OFF" }
    );
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 558, 116, &h2d, pal.emerald, l.pane_2d);

    blit_uv_canvas(&mut surf, state, l.canvas_2d);
    surf.draw_rect_outline(l.canvas_2d, Color::rgb(68, 92, 128), 1);

    draw_button(&mut surf, font, l.btn_fill_ch, "FillCh", false, hovered == Some(Hit::FillChannel), false, true, &pal);
    draw_button(&mut surf, font, l.btn_inv_h, "Inv H", false, hovered == Some(Hit::InvertHeight), false, true, &pal);
    draw_button(&mut surf, font, l.btn_smooth_h, "SmoothH", false, hovered == Some(Hit::SmoothHeight), false, true, &pal);
    draw_button(&mut surf, font, l.btn_sharpen, "Sharp", false, hovered == Some(Hit::SharpenAlbedo), false, true, &pal);
    draw_button(&mut surf, font, l.btn_shift_half, "+128", false, hovered == Some(Hit::ShiftWrapHalf), false, true, &pal);

    surf.fill_rounded_rect(l.uv_readout_pill, 4, pal.inset);
    surf.draw_rounded_outline(l.uv_readout_pill, 4, pal.line);
    let readout_raw = if let Some((ux, uy)) = state.hover_uv {
        let idx = PbrMaps::idx(ux, uy);
        let (r, g, b, _) = unpack_rgba(state.maps.albedo[idx]);
        format!(
            "UV({:3},{:3}) #{:02X}{:02X}{:02X} R:{:3} M:{:3} H:{:3}",
            ux, uy, r, g, b, state.maps.roughness[idx], state.maps.metallic[idx], state.maps.height[idx]
        )
    } else {
        format!(
            "Brush: {} ({}px) | Hover UV to inspect",
            state.material.short_label(),
            state.brush_size
        )
    };
    let readout = truncate_to_width(&readout_raw, Weight::Regular, 11, l.uv_readout_pill.width() - 16);
    fonts::draw_text(&mut surf, font, Weight::Regular, 11, l.uv_readout_pill.left + 8, l.uv_readout_pill.top + 4, &readout, pal.text, l.uv_readout_pill);

    surf.fill_rounded_rect(l.export_info_pill, 4, pal.inset);
    surf.draw_rounded_outline(l.export_info_pill, 4, pal.line);
    let exp_disp = truncate_to_width(&state.last_export_summary, Weight::Regular, 11, l.export_info_pill.width() - 16);
    fonts::draw_text(&mut surf, font, Weight::Regular, 11, l.export_info_pill.left + 8, l.export_info_pill.top + 6, &exp_disp, pal.muted, l.export_info_pill);

    // ------------------------------------------------------------------------
    // Bottom Status Bar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.status_bar, 5, pal.inset);
    surf.draw_rounded_outline(l.status_bar, 5, pal.line);
    let hints = "1-5:Ch  M:Mesh  W:Wrap  [/]:Size  ^Z/^Y  ^E:Pack  Alt+F4:Quit";
    let hw = fonts::text_width(Weight::Regular, 11, hints);
    let left_clip = Rect::new(
        l.status_bar.left + 8,
        l.status_bar.top,
        (l.status_bar.right - hw - 14).max(l.status_bar.left + 40),
        l.status_bar.bottom,
    );
    let st_line = format!("{}  (Undo:{})", state.status, state.maps.undo_len());
    fonts::draw_text(&mut surf, font, Weight::Regular, 11, l.status_bar.left + 8, l.status_bar.top + 4, &st_line, pal.text, left_clip);
    fonts::draw_text(&mut surf, font, Weight::Regular, 11, l.status_bar.right - hw - 8, l.status_bar.top + 4, hints, pal.muted, l.status_bar);

    drop(surf);
    let _ = client.commit_full(win);
}
