//! Dark-glass `uitk` studio UI renderer for SolidStudio Pro (`#[cfg(target_os = "none")]`).
//!
//! Renders the 2-row CAD toolbar + primitive/camera/shading strip, left Feature Tree &
//! live Mass Properties card, center software-rasterized 3D viewport with floating HUD pills,
//! right Parametric / Files inspector sidebar, and bottom status bar.

#![cfg(target_os = "none")]

use alloc::format;
use alloc::string::String;

use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::RgbaImage;
use uitk::{fonts, fonts::Weight, theme, widgets, GuiClient, ShmWindow};

use crate::engine::{
    fmt_1dp, AppState, FocusArea, Hit, InspectorTab, Layout, FILES_VISIBLE, PARTS_VISIBLE,
};
use crate::model::{ParamField, PrimitiveKind, MATERIALS, MAX_PARTS};
use crate::render3d::CameraPreset;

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
        danger: Color::rgb(176, 62, 74),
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
            if hovered { Color::rgb(38, 104, 178) } else { pal.accent_bg },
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

fn blit_viewport(surf: &mut SurfaceMut<'_>, img: &RgbaImage, dst: Rect) {
    let area = dst.intersect(surf.bounds());
    if area.is_empty() || img.width == 0 || img.height == 0 {
        return;
    }
    let sw = img.width as usize;
    let sh = img.height as usize;
    for y in area.top..area.bottom {
        let sy = ((y - dst.top) as usize).min(sh - 1);
        let srow = sy * sw;
        for x in area.left..area.right {
            let sx = ((x - dst.left) as usize).min(sw - 1);
            let (r, g, b, _) = RgbaImage::unpack(img.pixels[srow + sx]);
            surf.put_rgb(x, y, Color::rgb(r, g, b));
        }
    }
}

fn prim_btn_label(kind: PrimitiveKind) -> &'static str {
    match kind {
        PrimitiveKind::Box => "+Box",
        PrimitiveKind::Cylinder => "+Cyl",
        PrimitiveKind::Sphere => "+Sph",
        PrimitiveKind::Cone => "+Cone",
        PrimitiveKind::Torus => "+Torus",
        PrimitiveKind::HexPrism => "+Hex",
        PrimitiveKind::Tube => "+Tube",
        PrimitiveKind::Imported => "+Imp",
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
    let has_sel = state.scene.selected().is_some();
    let can_add = state.scene.parts.len() < MAX_PARTS;

    let mut surf = client.surface_mut(win);
    widgets::draw_window_frame(&mut surf, font, "SolidStudio Pro", win.active, true);

    // ------------------------------------------------------------------------
    // Row 1: Action & Industry Format I/O Toolbar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.toolbar, 6, pal.panel);
    surf.draw_rounded_outline(l.toolbar, 6, pal.line);

    draw_button(&mut surf, font, l.btn_new, "New", false, hovered == Some(Hit::NewScene), false, true, &pal);
    draw_button(&mut surf, font, l.btn_demo, "Demo", false, hovered == Some(Hit::ResetDemo), false, true, &pal);
    draw_button(&mut surf, font, l.btn_undo, "Undo", false, hovered == Some(Hit::Undo), false, state.scene.undo_len() > 0, &pal);
    draw_button(&mut surf, font, l.btn_redo, "Redo", false, hovered == Some(Hit::Redo), false, state.scene.redo_len() > 0, &pal);

    draw_button(&mut surf, font, l.btn_exp_bin_stl, "Bin STL", false, hovered == Some(Hit::ExportBinStl), true, !state.meshes.is_empty(), &pal);
    draw_button(&mut surf, font, l.btn_exp_asc_stl, "Asc STL", false, hovered == Some(Hit::ExportAsciiStl), false, !state.meshes.is_empty(), &pal);
    draw_button(&mut surf, font, l.btn_exp_obj, "Exp OBJ", false, hovered == Some(Hit::ExportObj), false, !state.meshes.is_empty(), &pal);
    draw_button(&mut surf, font, l.btn_exp_png, "Exp PNG", false, hovered == Some(Hit::ExportPng), false, true, &pal);
    draw_button(&mut surf, font, l.btn_imp_stl, "Imp STL", false, hovered == Some(Hit::ImportStl), false, can_add, &pal);
    draw_button(&mut surf, font, l.btn_imp_obj, "Imp OBJ", false, hovered == Some(Hit::ImportObj), false, can_add, &pal);

    surf.fill_rounded_rect(l.info_pill, 4, pal.inset);
    surf.draw_rounded_outline(l.info_pill, 4, pal.line);
    let info = format!(
        "{} | {} parts | {} tris | {} mm3",
        state.shading.short_label(),
        state.mass.visible_parts,
        state.mass.triangle_count,
        state.mass.volume_mm3 as u64
    );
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
    // Row 2: Primitives, Camera Views & Shading Strip
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.mode_bar, 6, pal.panel);
    surf.draw_rounded_outline(l.mode_bar, 6, pal.line);

    for &(kind, rect) in &l.prim_btns {
        draw_button(
            &mut surf,
            font,
            rect,
            prim_btn_label(kind),
            false,
            hovered == Some(Hit::AddPrimitive(kind)),
            false,
            can_add,
            &pal,
        );
    }

    draw_button(&mut surf, font, l.btn_cam_iso, "Iso", false, hovered == Some(Hit::CamPreset(CameraPreset::Iso)), false, true, &pal);
    draw_button(&mut surf, font, l.btn_cam_front, "Front", false, hovered == Some(Hit::CamPreset(CameraPreset::Front)), false, true, &pal);
    draw_button(&mut surf, font, l.btn_cam_top, "Top", false, hovered == Some(Hit::CamPreset(CameraPreset::Top)), false, true, &pal);
    draw_button(&mut surf, font, l.btn_cam_right, "Right", false, hovered == Some(Hit::CamPreset(CameraPreset::Right)), false, true, &pal);
    draw_button(&mut surf, font, l.btn_cam_reset, "Reset", false, hovered == Some(Hit::CamPreset(CameraPreset::Reset)), false, true, &pal);
    draw_button(&mut surf, font, l.btn_zoom_out, "Z-", false, hovered == Some(Hit::ZoomOut), false, state.camera.distance < 420.0, &pal);
    draw_button(&mut surf, font, l.btn_zoom_in, "Z+", false, hovered == Some(Hit::ZoomIn), false, state.camera.distance > 38.0, &pal);
    draw_button(&mut surf, font, l.btn_orbit_left, "Orb<", false, hovered == Some(Hit::OrbitLeft), false, true, &pal);
    draw_button(&mut surf, font, l.btn_orbit_right, "Orb>", false, hovered == Some(Hit::OrbitRight), false, true, &pal);
    draw_button(&mut surf, font, l.btn_orbit_up, "Orb^", false, hovered == Some(Hit::OrbitUp), false, true, &pal);

    for &(mode, rect) in &l.shade_btns {
        draw_button(
            &mut surf,
            font,
            rect,
            mode.short_label(),
            state.shading == mode,
            hovered == Some(Hit::ShadeMode(mode)),
            false,
            true,
            &pal,
        );
    }

    // ------------------------------------------------------------------------
    // Left Panel: Feature Tree + Operations + Mass Properties Card
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.tree_panel, 6, pal.panel);
    surf.draw_rounded_outline(l.tree_panel, 6, pal.line);
    let tree_hdr = format!("FEATURE TREE ({})", state.scene.parts.len());
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 14, 108, &tree_hdr, pal.accent, l.tree_panel);

    surf.fill_rounded_rect(l.part_list_rect, 5, pal.inset);
    surf.draw_rounded_outline(l.part_list_rect, 5, pal.line);

    for slot in 0..PARTS_VISIBLE {
        let Some(idx) = state.part_index_for_slot(slot) else {
            break;
        };
        let p = &state.scene.parts[idx];
        let row = l.part_rows[slot];
        let eye = l.part_eyes[slot];
        let is_sel = state.scene.selected_idx == Some(idx);
        let is_hov = hovered == Some(Hit::PartRow(slot));
        let bg = if is_sel {
            pal.selection
        } else if is_hov {
            Color::rgb(32, 44, 66)
        } else {
            Color::rgb(18, 24, 38)
        };
        surf.fill_rounded_rect(row, 4, bg);
        surf.draw_rounded_outline(row, 4, if is_sel { pal.accent } else { Color::rgb(42, 54, 76) });

        // Visibility eye button
        let eye_bg = if p.visible { Color::rgb(26, 74, 62) } else { Color::rgb(34, 38, 52) };
        let eye_bd = if p.visible { pal.emerald } else { pal.line };
        surf.fill_rounded_rect(eye, 3, eye_bg);
        surf.draw_rounded_outline(eye, 3, eye_bd);
        fonts::draw_text(
            &mut surf,
            font,
            Weight::Bold,
            10,
            eye.left + 6,
            eye.top + 3,
            if p.visible { "V" } else { "-" },
            if p.visible { pal.emerald } else { pal.muted },
            eye,
        );

        // Color dot + single-line centered Part name + right-aligned compact Type badge pill
        let rgb = p.material().rgb;
        let dot = Rect::from_xywh(eye.right + 4, row.top + 9, 8, 12);
        surf.fill_rounded_rect(dot, 2, Color::rgb(rgb[0], rgb[1], rgb[2]));

        let badge_txt = p.kind.badge();
        let badge_r = Rect::from_xywh(row.right - 34, row.top + 6, 30, 18);
        let badge_bg = if is_sel {
            Color::rgb(24, 52, 92)
        } else {
            Color::rgb(28, 38, 56)
        };
        let badge_bd = if is_sel { pal.accent } else { Color::rgb(54, 70, 96) };
        surf.fill_rounded_rect(badge_r, 3, badge_bg);
        surf.draw_rounded_outline(badge_r, 3, badge_bd);
        let btw = fonts::text_width(Weight::Bold, 10, badge_txt);
        fonts::draw_text(
            &mut surf,
            font,
            Weight::Bold,
            10,
            badge_r.left + ((badge_r.width() - btw) / 2).max(1),
            badge_r.top + (badge_r.height() - FONT_H) / 2,
            badge_txt,
            if is_sel { pal.accent } else { pal.muted },
            badge_r,
        );

        let name_x = dot.right + 4;
        let name_w = (badge_r.left - 3 - name_x).max(20);
        let name_weight = if is_sel { Weight::Bold } else { Weight::Regular };
        let nm = truncate_to_width(&p.name, name_weight, 11, name_w);
        let name_clip = Rect::new(name_x, row.top, badge_r.left - 2, row.bottom);
        fonts::draw_text(
            &mut surf,
            font,
            name_weight,
            11,
            name_x,
            row.top + (row.height() - FONT_H) / 2,
            &nm,
            if p.visible { pal.text } else { pal.muted },
            name_clip,
        );
    }

    draw_button(&mut surf, font, l.btn_dup, "Dup", false, hovered == Some(Hit::PartDup), false, has_sel && can_add, &pal);
    draw_button(&mut surf, font, l.btn_mirror_x, "Mirr X", false, hovered == Some(Hit::PartMirrorX), false, has_sel && can_add, &pal);
    draw_button(&mut surf, font, l.btn_array, "Array", false, hovered == Some(Hit::PartArray), false, has_sel && can_add, &pal);
    draw_button(&mut surf, font, l.btn_vis, "Show", false, hovered == Some(Hit::PartVisToggle), false, has_sel, &pal);
    draw_button(&mut surf, font, l.btn_mat_cycle, "Mat+", false, hovered == Some(Hit::PartMatCycle), false, has_sel, &pal);
    draw_button(&mut surf, font, l.btn_delete, "Del", false, hovered == Some(Hit::PartDelete), false, has_sel, &pal);

    // Live Mass Properties Inspector Card
    surf.fill_rounded_rect(l.mass_card, 5, pal.inset);
    surf.draw_rounded_outline(l.mass_card, 5, pal.line);
    fonts::draw_text(&mut surf, font, Weight::Bold, 10, l.mass_card.left + 6, l.mass_card.top + 5, "MASS PROPERTIES", pal.amber, l.mass_card);
    let vol_s = format!("Vol:  {} mm3", state.mass.volume_mm3 as u64);
    let area_s = format!("Area: {} mm2", state.mass.surface_area_mm2 as u64);
    let tri_s = format!("Tris: {}", state.mass.triangle_count);
    let sz = state.mass.bbox.size();
    let box_s = format!("BBox: {}x{}x{}", fmt_1dp(sz.x), fmt_1dp(sz.y), fmt_1dp(sz.z));
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, l.mass_card.left + 6, l.mass_card.top + 24, &vol_s, pal.text, l.mass_card);
    fonts::draw_text(&mut surf, font, Weight::Regular, 11, l.mass_card.left + 6, l.mass_card.top + 44, &area_s, pal.text, l.mass_card);
    fonts::draw_text(&mut surf, font, Weight::Regular, 11, l.mass_card.left + 6, l.mass_card.top + 64, &tri_s, pal.emerald, l.mass_card);
    fonts::draw_text(&mut surf, font, Weight::Regular, 10, l.mass_card.left + 6, l.mass_card.top + 84, &box_s, pal.muted, l.mass_card);

    // ------------------------------------------------------------------------
    // Center 3D Viewport
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.viewport, 6, Color::rgb(12, 16, 26));
    blit_viewport(&mut surf, &state.renderer.image, l.viewport_inner);

    // Top-left floating CAD HUD badge
    {
        let sel_nm = state
            .scene
            .selected()
            .map(|p| truncate_chars(&p.name, 16))
            .unwrap_or_else(|| String::from("None"));
        let hud = format!(
            "{} | Yaw {} Pitch {} D {}mm | Sel: {}",
            state.shading.label(),
            state.camera.yaw_deg as i32,
            state.camera.pitch_deg as i32,
            state.camera.distance as i32,
            sel_nm
        );
        let hw = fonts::text_width(Weight::Bold, 11, &hud);
        let pill = Rect::from_xywh(l.viewport.left + 8, l.viewport.top + 8, (hw + 14).min(454), 22);
        surf.fill_rounded_rect_alpha(pill, 4, Color::rgb(10, 14, 24), 205);
        surf.draw_rounded_outline(pill, 4, Color::rgb(62, 84, 118));
        fonts::draw_text(&mut surf, font, Weight::Bold, 11, pill.left + 7, pill.top + 3, &hud, pal.text, pill);
    }

    // Bottom-right interaction hint pill
    {
        let hint = "Drag: Orbit  |  Wheel: Zoom  |  1-4: View";
        let hw = fonts::text_width(Weight::Regular, 10, hint);
        let pill = Rect::from_xywh(l.viewport.right - hw - 18, l.viewport.bottom - 26, hw + 12, 19);
        surf.fill_rounded_rect_alpha(pill, 4, Color::rgb(10, 14, 24), 190);
        surf.draw_rounded_outline(pill, 4, Color::rgb(52, 70, 98));
        fonts::draw_text(&mut surf, font, Weight::Regular, 10, pill.left + 6, pill.top + 2, hint, pal.muted, pill);
    }

    surf.draw_rounded_outline(
        l.viewport,
        6,
        if state.focus == FocusArea::Viewport { pal.accent } else { pal.line },
    );

    // ------------------------------------------------------------------------
    // Right Inspector Sidebar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.sidebar, 6, pal.panel);
    surf.draw_rounded_outline(l.sidebar, 6, pal.line);

    draw_button(
        &mut surf,
        font,
        l.tab_params,
        "Parameters",
        state.inspector_tab == InspectorTab::Parameters,
        hovered == Some(Hit::TabParams),
        false,
        true,
        &pal,
    );
    draw_button(
        &mut surf,
        font,
        l.tab_files,
        "Files (/home)",
        state.inspector_tab == InspectorTab::Files,
        hovered == Some(Hit::TabFiles),
        false,
        true,
        &pal,
    );

    match state.inspector_tab {
        InspectorTab::Parameters => draw_params_tab(&mut surf, font, state, l, hovered, &pal),
        InspectorTab::Files => draw_files_tab(&mut surf, font, state, l, hovered, &pal),
    }

    // Persistent Filename Box
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 676, 539, "File:", pal.muted, l.sidebar);
    surf.fill_rounded_rect(l.filename_box, 4, pal.inset);
    surf.draw_rounded_outline(
        l.filename_box,
        4,
        if state.focus == FocusArea::Filename { pal.accent } else { pal.line },
    );
    let disp_fn = if state.focus == FocusArea::Filename {
        format!("{}|", truncate_chars(&state.filename, 18))
    } else {
        truncate_chars(&state.filename, 20)
    };
    fonts::draw_text(
        &mut surf,
        font,
        Weight::Regular,
        12,
        l.filename_box.left + 6,
        l.filename_box.top + 5,
        &disp_fn,
        pal.text,
        l.filename_box,
    );

    // ------------------------------------------------------------------------
    // Bottom Status Bar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.status_bar, 5, pal.inset);
    surf.draw_rounded_outline(l.status_bar, 5, pal.line);
    let hints = "1-4:View R:Reset W/S/E/X:Shade ^Z/^Y ^S:STL ^O:OBJ ^E:PNG";
    let hw = fonts::text_width(Weight::Regular, 11, hints);
    let left_clip = Rect::new(
        l.status_bar.left + 8,
        l.status_bar.top,
        (l.status_bar.right - hw - 14).max(l.status_bar.left + 40),
        l.status_bar.bottom,
    );
    let st_line = format!("{}  (Undo:{})", state.status, state.scene.undo_len());
    fonts::draw_text(&mut surf, font, Weight::Regular, 11, l.status_bar.left + 8, l.status_bar.top + 4, &st_line, pal.text, left_clip);
    fonts::draw_text(&mut surf, font, Weight::Regular, 11, l.status_bar.right - hw - 8, l.status_bar.top + 4, hints, pal.muted, l.status_bar);

    let _ = pal.danger;
    drop(surf);
    let _ = client.commit_full(win);
}

fn draw_params_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    l: &Layout,
    hovered: Option<Hit>,
    pal: &Palette,
) {
    let sel = state.scene.selected();
    let has_sel = sel.is_some();

    surf.fill_rounded_rect(l.part_header, 4, pal.inset);
    surf.draw_rounded_outline(l.part_header, 4, pal.line);
    if let Some(p) = sel {
        let rgb = p.material().rgb;
        let sw = Rect::from_xywh(l.part_header.left + 6, l.part_header.top + 4, 14, l.part_header.height() - 8);
        surf.fill_rounded_rect(sw, 3, Color::rgb(rgb[0], rgb[1], rgb[2]));
        let title = format!("{} [{}]", truncate_chars(&p.name, 15), p.kind.badge());
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            11,
            sw.right + 6,
            l.part_header.top + (l.part_header.height() - FONT_H) / 2,
            &title,
            pal.text,
            l.part_header,
        );
    } else {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            11,
            l.part_header.left + 8,
            l.part_header.top + (l.part_header.height() - FONT_H) / 2,
            "No part selected",
            pal.muted,
            l.part_header,
        );
    }

    let dim_labels = sel
        .map(|p| p.kind.dim_labels())
        .unwrap_or(("Width", "Height", "Depth"));

    for &(field, row, minus_r, plus_r) in &l.param_rows {
        let lbl = match field {
            ParamField::DimA => dim_labels.0,
            ParamField::DimB => dim_labels.1,
            ParamField::DimC => dim_labels.2,
            _ => field.short_name(),
        };
        let val = sel
            .map(|p| {
                let v = p.param_value(field);
                match field {
                    ParamField::RotX | ParamField::RotY | ParamField::RotZ => format!("{}d", v as i32),
                    _ => fmt_1dp(v),
                }
            })
            .unwrap_or_else(|| String::from("-"));

        surf.fill_rounded_rect(row, 4, pal.inset);
        surf.draw_rounded_outline(row, 4, Color::rgb(42, 54, 76));
        let ty = row.top + (row.height() - FONT_H) / 2;
        fonts::draw_text(surf, font, Weight::Bold, 11, row.left + 6, ty, lbl, pal.muted, row);
        fonts::draw_text(surf, font, Weight::Bold, 11, row.left + 74, ty, &val, pal.text, row);
        draw_button(surf, font, minus_r, "-", false, hovered == Some(Hit::ParamDec(field)), false, has_sel, pal);
        draw_button(surf, font, plus_r, "+", false, hovered == Some(Hit::ParamInc(field)), false, has_sel, pal);
    }

    fonts::draw_text(surf, font, Weight::Bold, 11, 678, 394, "MATERIAL", pal.accent, l.sidebar);
    let cur_mat = sel.map(|p| p.material_idx);
    for (i, &rect) in l.mat_swatches.iter().enumerate() {
        let m = MATERIALS[i];
        let is_sel = cur_mat == Some(i);
        let is_hov = hovered == Some(Hit::MaterialSwatch(i));
        surf.fill_rounded_rect(rect, 4, if is_sel { pal.selection } else { pal.raised });
        surf.draw_rounded_outline(rect, 4, if is_sel || is_hov { pal.accent } else { pal.line });
        let chip = Rect::from_xywh(rect.left + 5, rect.top + 4, 12, rect.height() - 8);
        surf.fill_rounded_rect(chip, 2, Color::rgb(m.rgb[0], m.rgb[1], m.rgb[2]));
        surf.draw_rounded_outline(chip, 2, Color::rgb(14, 20, 32));
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            11,
            chip.right + 6,
            rect.top + (rect.height() - FONT_H) / 2,
            m.short,
            pal.text,
            rect,
        );
    }
}

fn draw_files_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    l: &Layout,
    hovered: Option<Hit>,
    pal: &Palette,
) {
    fonts::draw_text(surf, font, Weight::Bold, 11, 678, 144, "CAD FILES (/home)", pal.accent, l.sidebar);
    draw_button(surf, font, l.btn_scan_files, "Scan", false, hovered == Some(Hit::ScanFiles), false, true, pal);

    surf.fill_rounded_rect(l.file_list_rect, 5, pal.inset);
    surf.draw_rounded_outline(l.file_list_rect, 5, pal.line);

    if state.home_files.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            11,
            l.file_list_rect.left + 10,
            l.file_list_rect.top + 14,
            "No .stl / .obj in /home",
            pal.muted,
            l.file_list_rect,
        );
    } else {
        for slot in 0..FILES_VISIBLE {
            let idx = state.file_scroll + slot;
            let Some(entry) = state.home_files.get(idx) else {
                break;
            };
            let row = l.file_rows[slot];
            let is_hov = hovered == Some(Hit::FileRow(slot));
            surf.fill_rounded_rect(row, 4, if is_hov { pal.selection } else { Color::rgb(18, 24, 38) });
            surf.draw_rounded_outline(row, 4, if is_hov { pal.accent } else { Color::rgb(38, 50, 72) });
            let bcol = if entry.badge == "STL" { pal.emerald } else { pal.amber };
            fonts::draw_text(surf, font, Weight::Bold, 10, row.left + 6, row.top + 4, entry.badge, bcol, row);
            let short = truncate_chars(&entry.name, 18);
            fonts::draw_text(surf, font, Weight::Regular, 11, row.left + 38, row.top + 4, &short, pal.text, row);
            let sz = format!("{} B — click to import", entry.size);
            fonts::draw_text(surf, font, Weight::Regular, 10, row.left + 6, row.top + 20, &sz, pal.muted, row);
        }
    }
}
