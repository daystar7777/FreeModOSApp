//! High-contrast dark-studio `uitk` renderer for SpritePad.

use alloc::format;
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::{fonts, fonts::Weight, widgets};

use crate::engine::{Frame, SpriteEngine, Tool};
use crate::layout::{self, HitTarget, MAX_FRAMES};
use crate::presets::{PaletteKind, PresetKind};
use crate::semantic::{FocusZone, UiState};

// Cohesive SpritePad studio dark theme (harmonized with brand magenta #F472B6 & cyan #22D3EE)
const BG_WINDOW: Color = Color::rgb(17, 23, 35);
const PANEL_BG: Color = Color::rgb(24, 33, 49);
const PANEL_BORDER: Color = Color::rgb(52, 68, 96);
const WELL_BG: Color = Color::rgb(13, 18, 29);
const WELL_BORDER: Color = Color::rgb(42, 56, 80);

const BTN_BG: Color = Color::rgb(33, 45, 67);
const BTN_HOVER: Color = Color::rgb(45, 62, 92);
const BTN_BORDER: Color = Color::rgb(66, 86, 120);

const ACCENT_PINK: Color = Color::rgb(244, 114, 182);
const ACCENT_PINK_FILL: Color = Color::rgb(131, 24, 67);
const ACCENT_PINK_HOVER: Color = Color::rgb(157, 23, 77);

const ACCENT_CYAN: Color = Color::rgb(34, 211, 238);
const ACCENT_CYAN_FILL: Color = Color::rgb(14, 74, 102);
const ACCENT_CYAN_HOVER: Color = Color::rgb(20, 96, 130);

const ACCENT_GREEN: Color = Color::rgb(52, 211, 153);
const ACCENT_GREEN_FILL: Color = Color::rgb(17, 94, 69);
const ACCENT_GREEN_HOVER: Color = Color::rgb(22, 118, 86);

const ACCENT_DANGER: Color = Color::rgb(251, 113, 133);
const ACCENT_DANGER_FILL: Color = Color::rgb(127, 29, 58);
const ACCENT_DANGER_HOVER: Color = Color::rgb(154, 36, 70);

const TEXT_PRIMARY: Color = Color::rgb(241, 246, 252);
const TEXT_MUTED: Color = Color::rgb(148, 168, 196);
const TEXT_DIM: Color = Color::rgb(106, 126, 156);
const SEP_COLOR: Color = Color::rgb(45, 60, 86);

const CHECKER_A: Color = Color::rgb(26, 34, 50);
const CHECKER_B: Color = Color::rgb(35, 46, 66);
const GRID_COLOR: Color = Color::rgb(58, 74, 102);

#[inline]
fn argb_to_color(px: u32) -> Color {
    Color::rgb(
        ((px >> 16) & 0xFF) as u8,
        ((px >> 8) & 0xFF) as u8,
        (px & 0xFF) as u8,
    )
}

#[derive(Clone, Copy)]
enum BtnStyle {
    Normal,
    ActivePink,
    ActiveCyan,
    PlayGreen,
    StopRed,
    Disabled,
}

fn draw_panel(surf: &mut SurfaceMut<'_>, rect: Rect) {
    surf.fill_rounded_rect(rect, 6, PANEL_BG);
    surf.draw_rounded_outline(rect, 6, PANEL_BORDER);
}

fn draw_panel_focused(surf: &mut SurfaceMut<'_>, rect: Rect, focused: bool) {
    surf.fill_rounded_rect(rect, 6, PANEL_BG);
    surf.draw_rounded_outline(rect, 6, if focused { ACCENT_CYAN } else { PANEL_BORDER });
}

fn draw_centered_text(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    weight: Weight,
    px: u16,
    text: &str,
    ink: Color,
) {
    let w = fonts::text_width(weight, px, text);
    let x = rect.left + ((rect.width() - w) / 2).max(2);
    let y = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, weight, px, x, y, text, ink, rect);
}

fn draw_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    style: BtnStyle,
    hovered: bool,
    px: u16,
) {
    let (bg, border, ink, weight) = match style {
        BtnStyle::Normal => (
            if hovered { BTN_HOVER } else { BTN_BG },
            if hovered { ACCENT_CYAN } else { BTN_BORDER },
            TEXT_PRIMARY,
            Weight::Regular,
        ),
        BtnStyle::ActivePink => (
            if hovered { ACCENT_PINK_HOVER } else { ACCENT_PINK_FILL },
            ACCENT_PINK,
            Color::rgb(255, 241, 248),
            Weight::Bold,
        ),
        BtnStyle::ActiveCyan => (
            if hovered { ACCENT_CYAN_HOVER } else { ACCENT_CYAN_FILL },
            ACCENT_CYAN,
            Color::rgb(236, 254, 255),
            Weight::Bold,
        ),
        BtnStyle::PlayGreen => (
            if hovered { ACCENT_GREEN_HOVER } else { ACCENT_GREEN_FILL },
            ACCENT_GREEN,
            Color::rgb(236, 253, 245),
            Weight::Bold,
        ),
        BtnStyle::StopRed => (
            if hovered { ACCENT_DANGER_HOVER } else { ACCENT_DANGER_FILL },
            ACCENT_DANGER,
            Color::rgb(255, 241, 242),
            Weight::Bold,
        ),
        BtnStyle::Disabled => (
            Color::rgb(22, 30, 44),
            Color::rgb(42, 54, 74),
            TEXT_DIM,
            Weight::Regular,
        ),
    };
    surf.fill_rounded_rect(rect, 5, bg);
    surf.draw_rounded_outline(rect, 5, border);
    draw_centered_text(surf, font, rect, weight, px, label, ink);
}

fn draw_tool_icon(surf: &mut SurfaceMut<'_>, tool: Tool, x: i32, y: i32, ink: Color, accent: Color) {
    // 12x12 crisp pixel-art icon anchored at (x, y)
    match tool {
        Tool::Pencil => {
            // Diagonal nib
            for i in 0..7 {
                surf.fill_rect(Rect::from_xywh(x + 2 + i, y + 8 - i, 2, 2), ink);
            }
            surf.fill_rect(Rect::from_xywh(x + 8, y + 1, 3, 3), accent);
            surf.fill_rect(Rect::from_xywh(x + 1, y + 10, 2, 1), accent);
        }
        Tool::Eraser => {
            surf.fill_rounded_rect(Rect::from_xywh(x + 2, y + 3, 8, 6), 1, accent);
            surf.fill_rect(Rect::from_xywh(x + 2, y + 7, 8, 2), ink);
            surf.fill_rect(Rect::from_xywh(x + 1, y + 10, 10, 1), TEXT_MUTED);
        }
        Tool::Bucket => {
            surf.fill_rect(Rect::from_xywh(x + 2, y + 3, 6, 6), ink);
            surf.fill_rect(Rect::from_xywh(x + 3, y + 2, 4, 1), TEXT_MUTED);
            surf.fill_rect(Rect::from_xywh(x + 8, y + 6, 2, 4), accent);
            surf.fill_rect(Rect::from_xywh(x + 9, y + 9, 2, 2), accent);
        }
        Tool::Eyedropper => {
            surf.fill_rect(Rect::from_xywh(x + 7, y + 1, 4, 4), accent);
            for i in 0..5 {
                surf.fill_rect(Rect::from_xywh(x + 2 + i, y + 8 - i, 2, 2), ink);
            }
            surf.fill_rect(Rect::from_xywh(x + 1, y + 10, 2, 1), accent);
        }
        Tool::Line => {
            for i in 0..9 {
                surf.put_rgb(x + 1 + i, y + 10 - i, ink);
                surf.put_rgb(x + 2 + i, y + 10 - i, ink);
            }
            surf.fill_rect(Rect::from_xywh(x + 1, y + 9, 2, 2), accent);
            surf.fill_rect(Rect::from_xywh(x + 9, y + 1, 2, 2), accent);
        }
        Tool::Rect => {
            surf.draw_rect_outline(Rect::from_xywh(x + 1, y + 2, 10, 8), ink, 2);
            surf.fill_rect(Rect::from_xywh(x + 1, y + 2, 2, 2), accent);
            surf.fill_rect(Rect::from_xywh(x + 9, y + 8, 2, 2), accent);
        }
    }
}

fn draw_sprite_scaled(
    surf: &mut SurfaceMut<'_>,
    frame: &Frame,
    origin_x: i32,
    origin_y: i32,
    scale: i32,
) {
    for y in 0..frame.height {
        for x in 0..frame.width {
            let px = frame.get(x, y);
            if (px >> 24) != 0 {
                let r = Rect::from_xywh(
                    origin_x + (x as i32) * scale,
                    origin_y + (y as i32) * scale,
                    scale,
                    scale,
                );
                surf.fill_rect(r, argb_to_color(px));
            }
        }
    }
}

fn draw_checkerboard(surf: &mut SurfaceMut<'_>, rect: Rect, tile: i32) {
    let t = tile.max(4);
    let mut y = rect.top;
    let mut row = 0;
    while y < rect.bottom {
        let h = (rect.bottom - y).min(t);
        let mut x = rect.left;
        let mut col = row & 1;
        while x < rect.right {
            let w = (rect.right - x).min(t);
            let c = if (col & 1) == 0 { CHECKER_A } else { CHECKER_B };
            surf.fill_rect(Rect::from_xywh(x, y, w, h), c);
            x += t;
            col += 1;
        }
        y += t;
        row += 1;
    }
}

pub fn paint(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active: bool,
    engine: &SpriteEngine,
    ui: &UiState,
    hover: Option<HitTarget>,
) {
    let mod_mark = if engine.modified { " *" } else { "" };
    let title = format!(
        "SpritePad - {} ({}x{}){}",
        engine.project_name, engine.width, engine.height, mod_mark
    );
    widgets::draw_window_frame(surf, font, &title, active, true);

    // Paint studio client area background cleanly below titlebar
    let client = Rect::new(1, layout::TITLEBAR_H, (layout::WIN_W as i32) - 1, (layout::WIN_H as i32) - 1);
    surf.fill_rect(client, BG_WINDOW);

    draw_toolbar(surf, font, engine, hover);
    draw_left_panel(surf, font, active, engine, ui, hover);
    draw_canvas_panel(surf, font, active, engine, ui, hover);
    draw_preview_panel(surf, font, engine, hover);
    draw_palette_panel(surf, font, active, engine, ui, hover);
    draw_timeline_panel(surf, font, active, engine, ui, hover);
    draw_status_bar(surf, font, engine, ui);
}

fn draw_toolbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    engine: &SpriteEngine,
    hover: Option<HitTarget>,
) {
    draw_panel(surf, layout::TOOLBAR_RECT);

    let preset_btns = [
        (PresetKind::Knight, layout::BTN_PRESET_KNIGHT, HitTarget::Preset(0)),
        (PresetKind::Slime, layout::BTN_PRESET_SLIME, HitTarget::Preset(1)),
        (PresetKind::Ship, layout::BTN_PRESET_SHIP, HitTarget::Preset(2)),
    ];
    for (kind, rect, tgt) in preset_btns {
        let style = if engine.active_preset == Some(kind) {
            BtnStyle::ActivePink
        } else {
            BtnStyle::Normal
        };
        draw_btn(surf, font, rect, kind.label(), style, hover == Some(tgt), 12);
    }

    // Separators
    for sx in [193, 319, 541] {
        surf.fill_rect(Rect::from_xywh(sx, 42, 1, 20), SEP_COLOR);
    }

    draw_btn(
        surf,
        font,
        layout::BTN_SIZE_16,
        "16x16",
        if engine.width == 16 { BtnStyle::ActiveCyan } else { BtnStyle::Normal },
        hover == Some(HitTarget::Size16),
        12,
    );
    draw_btn(
        surf,
        font,
        layout::BTN_SIZE_24,
        "24x24",
        if engine.width == 24 { BtnStyle::ActiveCyan } else { BtnStyle::Normal },
        hover == Some(HitTarget::Size24),
        12,
    );

    draw_btn(
        surf,
        font,
        layout::BTN_UNDO,
        "Undo",
        if engine.can_undo() { BtnStyle::Normal } else { BtnStyle::Disabled },
        hover == Some(HitTarget::Undo) && engine.can_undo(),
        12,
    );
    draw_btn(
        surf,
        font,
        layout::BTN_REDO,
        "Redo",
        if engine.can_redo() { BtnStyle::Normal } else { BtnStyle::Disabled },
        hover == Some(HitTarget::Redo) && engine.can_redo(),
        12,
    );
    draw_btn(surf, font, layout::BTN_FLIP, "Flip", BtnStyle::Normal, hover == Some(HitTarget::Flip), 12);
    draw_btn(surf, font, layout::BTN_CLEAR, "Clear", BtnStyle::Normal, hover == Some(HitTarget::Clear), 12);

    draw_btn(surf, font, layout::BTN_SAVE, "Save", BtnStyle::Normal, hover == Some(HitTarget::Save), 12);
    draw_btn(surf, font, layout::BTN_LOAD, "Load", BtnStyle::Normal, hover == Some(HitTarget::Load), 12);
    draw_btn(surf, font, layout::BTN_EXP_BMP, "Exp BMP", BtnStyle::ActiveCyan, hover == Some(HitTarget::ExportBmp), 12);
    draw_btn(surf, font, layout::BTN_EXP_PPM, "Exp PPM", BtnStyle::Normal, hover == Some(HitTarget::ExportPpm), 12);
}

fn draw_left_panel(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active: bool,
    engine: &SpriteEngine,
    ui: &UiState,
    hover: Option<HitTarget>,
) {
    let tools_focused = active && ui.focus == FocusZone::Tools;
    draw_panel_focused(surf, layout::LEFT_PANEL_RECT, tools_focused);
    let clip = layout::LEFT_PANEL_RECT;
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        16,
        78,
        "TOOLS",
        if tools_focused { ACCENT_CYAN } else { TEXT_MUTED },
        clip,
    );

    for (i, &tool) in Tool::ALL.iter().enumerate() {
        let rect = layout::tool_btn_rect(i);
        let active_tool = engine.tool == tool;
        let hov = hover == Some(HitTarget::Tool(i));
        let bg = if active_tool {
            if hov { ACCENT_PINK_HOVER } else { ACCENT_PINK_FILL }
        } else if hov {
            BTN_HOVER
        } else {
            BTN_BG
        };
        let border = if active_tool && tools_focused {
            ACCENT_CYAN
        } else if active_tool {
            ACCENT_PINK
        } else if hov {
            ACCENT_CYAN
        } else {
            BTN_BORDER
        };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);

        let icon_ink = if active_tool { TEXT_PRIMARY } else { Color::rgb(206, 220, 238) };
        let icon_acc = if active_tool { ACCENT_CYAN } else { ACCENT_PINK };
        draw_tool_icon(surf, tool, rect.left + 8, rect.top + 7, icon_ink, icon_acc);

        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(
            surf,
            font,
            if active_tool { Weight::Bold } else { Weight::Regular },
            12,
            rect.left + 28,
            ty,
            tool.name(),
            if active_tool { Color::rgb(255, 241, 248) } else { TEXT_PRIMARY },
            rect,
        );

        // Shortcut badge on right
        let badge = Rect::from_xywh(rect.right - 24, rect.top + 4, 18, 18);
        surf.fill_rounded_rect(badge, 3, Color::rgb(17, 24, 38));
        draw_centered_text(
            surf,
            font,
            badge,
            Weight::Bold,
            12,
            tool.shortcut(),
            if active_tool { ACCENT_PINK } else { TEXT_MUTED },
        );
    }

    // Divider
    surf.fill_rect(Rect::from_xywh(16, 281, 140, 1), SEP_COLOR);
    fonts::draw_text(surf, font, Weight::Bold, 12, 16, 286, "OPTIONS", TEXT_MUTED, clip);

    draw_option_toggle(
        surf,
        font,
        layout::BTN_OPT_MIRROR,
        "Mirror X",
        "M",
        engine.mirror_x,
        ACCENT_CYAN,
        ACCENT_CYAN_FILL,
        hover == Some(HitTarget::Mirror),
    );
    draw_option_toggle(
        surf,
        font,
        layout::BTN_OPT_ONION,
        "Onion Skin",
        "O",
        engine.onion_skin,
        ACCENT_PINK,
        ACCENT_PINK_FILL,
        hover == Some(HitTarget::Onion),
    );
    draw_option_toggle(
        surf,
        font,
        layout::BTN_OPT_GRID,
        "Pixel Grid",
        "H",
        engine.show_grid,
        ACCENT_GREEN,
        ACCENT_GREEN_FILL,
        hover == Some(HitTarget::Grid),
    );

    // Zoom stepper
    let can_out = engine.can_zoom_out();
    let can_in = engine.can_zoom_in();
    draw_btn(
        surf,
        font,
        layout::BTN_ZOOM_OUT,
        "-",
        if can_out { BtnStyle::Normal } else { BtnStyle::Disabled },
        hover == Some(HitTarget::ZoomOut) && can_out,
        14,
    );
    let zoom_label = format!("{}px", engine.cell_px);
    surf.fill_rounded_rect(layout::ZOOM_READOUT_RECT, 5, WELL_BG);
    surf.draw_rounded_outline(layout::ZOOM_READOUT_RECT, 5, WELL_BORDER);
    draw_centered_text(surf, font, layout::ZOOM_READOUT_RECT, Weight::Bold, 12, &zoom_label, TEXT_PRIMARY);
    draw_btn(
        surf,
        font,
        layout::BTN_ZOOM_IN,
        "+",
        if can_in { BtnStyle::Normal } else { BtnStyle::Disabled },
        hover == Some(HitTarget::ZoomIn) && can_in,
        14,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_option_toggle(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    key: &str,
    on: bool,
    accent: Color,
    fill: Color,
    hovered: bool,
) {
    let bg = if on {
        fill
    } else if hovered {
        BTN_HOVER
    } else {
        BTN_BG
    };
    let border = if on {
        accent
    } else if hovered {
        ACCENT_CYAN
    } else {
        BTN_BORDER
    };
    surf.fill_rounded_rect(rect, 5, bg);
    surf.draw_rounded_outline(rect, 5, border);

    // Indicator dot
    let dot_color = if on { accent } else { TEXT_DIM };
    surf.fill_circle(rect.left + 12, rect.top + rect.height() / 2, 4, dot_color, rect);

    let ty = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(
        surf,
        font,
        if on { Weight::Bold } else { Weight::Regular },
        12,
        rect.left + 23,
        ty,
        label,
        if on { TEXT_PRIMARY } else { TEXT_MUTED },
        rect,
    );

    let state_txt = if on { "ON" } else { key };
    let badge = Rect::from_xywh(rect.right - 28, rect.top + 4, 22, 18);
    surf.fill_rounded_rect(badge, 3, Color::rgb(16, 22, 34));
    draw_centered_text(surf, font, badge, Weight::Bold, 12, state_txt, if on { accent } else { TEXT_DIM });
}

fn draw_canvas_panel(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active: bool,
    engine: &SpriteEngine,
    ui: &UiState,
    hover: Option<HitTarget>,
) {
    let canvas_focused = active && ui.focus == FocusZone::Canvas;
    draw_panel_focused(surf, layout::CANVAS_PANEL_RECT, canvas_focused);

    // Active mode pills on right of canvas header
    let mut rx = 602;
    if engine.mirror_x {
        rx -= 58;
        let pill = Rect::from_xywh(rx, 77, 56, 17);
        surf.fill_rounded_rect(pill, 4, ACCENT_CYAN_FILL);
        surf.draw_rounded_outline(pill, 4, ACCENT_CYAN);
        draw_centered_text(surf, font, pill, Weight::Bold, 12, "MIRROR", ACCENT_CYAN);
        rx -= 4;
    }
    if engine.onion_skin {
        rx -= 54;
        let pill = Rect::from_xywh(rx, 77, 52, 17);
        surf.fill_rounded_rect(pill, 4, ACCENT_PINK_FILL);
        surf.draw_rounded_outline(pill, 4, ACCENT_PINK);
        draw_centered_text(surf, font, pill, Weight::Bold, 12, "ONION", ACCENT_PINK);
        rx -= 4;
    }

    // Top info strip inside canvas panel (clipped cleanly before pills)
    let header_clip = Rect::new(182, 76, rx - 2, 96);
    let cursor_str = match engine.hover_cell {
        Some((cx, cy)) => format!("({},{})", cx, cy),
        None => format!("--"),
    };
    let info = format!(
        "{}x{}  |  Frame {}/{}  |  XY: {}",
        engine.width,
        engine.height,
        engine.active_frame + 1,
        engine.frames.len(),
        cursor_str
    );
    fonts::draw_text(surf, font, Weight::Bold, 12, 184, 78, &info, TEXT_MUTED, header_clip);

    // Dark inset backdrop well
    surf.fill_rounded_rect(layout::CANVAS_VIEWPORT, 5, WELL_BG);
    surf.draw_rounded_outline(layout::CANVAS_VIEWPORT, 5, WELL_BORDER);

    let cell = engine.cell_px;
    let canvas = layout::canvas_rect(engine.width, engine.height, cell);

    // 1. Checkerboard transparency backdrop aligned to sprite cells
    for y in 0..engine.height {
        for x in 0..engine.width {
            let r = Rect::from_xywh(
                canvas.left + (x as i32) * cell,
                canvas.top + (y as i32) * cell,
                cell,
                cell,
            );
            let bg = if ((x + y) & 1) == 0 { CHECKER_A } else { CHECKER_B };
            surf.fill_rect(r, bg);
        }
    }

    // 2. Onion skin ghosts (previous = rose tint, next = cyan tint)
    if engine.onion_skin {
        if let Some(prev) = engine.prev_frame_ref() {
            for y in 0..engine.height {
                for x in 0..engine.width {
                    if (prev.get(x, y) >> 24) != 0 {
                        let r = Rect::from_xywh(
                            canvas.left + (x as i32) * cell,
                            canvas.top + (y as i32) * cell,
                            cell,
                            cell,
                        );
                        surf.fill_rect_alpha(r, ACCENT_PINK, 84);
                    }
                }
            }
        }
        if let Some(next) = engine.next_frame_ref() {
            for y in 0..engine.height {
                for x in 0..engine.width {
                    if (next.get(x, y) >> 24) != 0 {
                        let r = Rect::from_xywh(
                            canvas.left + (x as i32) * cell,
                            canvas.top + (y as i32) * cell,
                            cell,
                            cell,
                        );
                        surf.fill_rect_alpha(r, ACCENT_CYAN, 68);
                    }
                }
            }
        }
    }

    // 3. Current frame opaque pixels
    let frame = engine.current_frame();
    draw_sprite_scaled(surf, frame, canvas.left, canvas.top, cell);

    // 4. Live shape tool preview (Line / Rect)
    if let Some((pts, color)) = engine.active_preview_points() {
        let c = argb_to_color(color);
        for (px, py) in pts {
            if px < engine.width && py < engine.height {
                let r = Rect::from_xywh(
                    canvas.left + (px as i32) * cell,
                    canvas.top + (py as i32) * cell,
                    cell,
                    cell,
                );
                surf.fill_rect_alpha(r, c, 210);
                surf.draw_rect_outline(r, Color::rgb(255, 255, 255), 1);
            }
        }
    }

    // 5. Pixel grid lines
    if engine.show_grid && cell >= 8 {
        for x in 1..engine.width {
            let gx = canvas.left + (x as i32) * cell;
            surf.fill_rect_alpha(Rect::from_xywh(gx, canvas.top, 1, canvas.height()), GRID_COLOR, 110);
        }
        for y in 1..engine.height {
            let gy = canvas.top + (y as i32) * cell;
            surf.fill_rect_alpha(Rect::from_xywh(canvas.left, gy, canvas.width(), 1), GRID_COLOR, 110);
        }
    }

    // 6. Mirror X dashed symmetry axis guide
    if engine.mirror_x {
        let mx = canvas.left + canvas.width() / 2;
        let mut y = canvas.top;
        while y < canvas.bottom {
            let seg = (canvas.bottom - y).min(6);
            surf.fill_rect(Rect::from_xywh(mx, y, 2, seg), ACCENT_CYAN);
            y += 10;
        }
    }

    // 7. Outer canvas crisp border
    let hovering_canvas = matches!(hover, Some(HitTarget::Canvas(_, _)));
    let outer = Rect::new(canvas.left - 1, canvas.top - 1, canvas.right + 1, canvas.bottom + 1);
    surf.draw_rect_outline(outer, if hovering_canvas { ACCENT_CYAN } else { Color::rgb(82, 106, 144) }, 1);

    // 8. Hover pixel cursor reticle (+ mirrored reticle when Mirror X is active)
    if let Some((hx, hy)) = engine.hover_cell {
        if hx < engine.width && hy < engine.height {
            let r = Rect::from_xywh(
                canvas.left + (hx as i32) * cell,
                canvas.top + (hy as i32) * cell,
                cell,
                cell,
            );
            surf.draw_rect_outline(r, Color::rgb(255, 255, 255), 1);
            if cell >= 6 {
                let inner = Rect::new(r.left + 1, r.top + 1, r.right - 1, r.bottom - 1);
                surf.draw_rect_outline(inner, Color::rgb(14, 19, 30), 1);
            }
            if engine.mirror_x {
                let mx = engine.width - 1 - hx;
                if mx != hx {
                    let mr = Rect::from_xywh(
                        canvas.left + (mx as i32) * cell,
                        canvas.top + (hy as i32) * cell,
                        cell,
                        cell,
                    );
                    surf.draw_rect_outline(mr, ACCENT_CYAN, 1);
                }
            }
        }
    }
}

fn draw_preview_panel(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    engine: &SpriteEngine,
    hover: Option<HitTarget>,
) {
    draw_panel(surf, layout::PREVIEW_PANEL_RECT);
    let clip = layout::PREVIEW_PANEL_RECT;
    fonts::draw_text(surf, font, Weight::Bold, 12, 630, 79, "LIVE PREVIEW", TEXT_MUTED, clip);

    // Preview well with checkerboard and integer-scaled sprite
    draw_checkerboard(surf, layout::PREVIEW_BOX, 8);
    let scale = if engine.width <= 16 { 4 } else { 3 };
    let sw = (engine.width as i32) * scale;
    let sh = (engine.height as i32) * scale;
    let ox = layout::PREVIEW_BOX.left + (layout::PREVIEW_BOX.width() - sw) / 2;
    let oy = layout::PREVIEW_BOX.top + (layout::PREVIEW_BOX.height() - sh) / 2;
    draw_sprite_scaled(surf, engine.current_frame(), ox, oy, scale);
    surf.draw_rect_outline(
        layout::PREVIEW_BOX,
        if engine.playing { ACCENT_GREEN } else { WELL_BORDER },
        1,
    );

    // Play / Stop toggle
    if engine.playing {
        draw_btn(surf, font, layout::BTN_PLAY, "Stop", BtnStyle::StopRed, hover == Some(HitTarget::PlayToggle), 12);
        // Stop square icon
        surf.fill_rect(Rect::from_xywh(layout::BTN_PLAY.left + 14, layout::BTN_PLAY.top + 9, 8, 8), ACCENT_DANGER);
    } else {
        draw_btn(surf, font, layout::BTN_PLAY, "Play", BtnStyle::PlayGreen, hover == Some(HitTarget::PlayToggle), 12);
        // Play triangle icon
        for row in 0..9 {
            let span = if row <= 4 { row + 1 } else { 9 - row };
            surf.fill_rect(
                Rect::from_xywh(layout::BTN_PLAY.left + 16, layout::BTN_PLAY.top + 8 + row, span + 1, 1),
                ACCENT_GREEN,
            );
        }
    }

    // FPS stepper
    let can_down = engine.can_fps_down();
    let can_up = engine.can_fps_up();
    draw_btn(
        surf,
        font,
        layout::BTN_FPS_DOWN,
        "-",
        if can_down { BtnStyle::Normal } else { BtnStyle::Disabled },
        hover == Some(HitTarget::FpsDown) && can_down,
        14,
    );
    surf.fill_rounded_rect(layout::FPS_READOUT_RECT, 4, WELL_BG);
    surf.draw_rounded_outline(layout::FPS_READOUT_RECT, 4, WELL_BORDER);
    let fps_txt = format!("{} FPS", engine.fps);
    draw_centered_text(surf, font, layout::FPS_READOUT_RECT, Weight::Bold, 12, &fps_txt, TEXT_PRIMARY);
    draw_btn(
        surf,
        font,
        layout::BTN_FPS_UP,
        "+",
        if can_up { BtnStyle::Normal } else { BtnStyle::Disabled },
        hover == Some(HitTarget::FpsUp) && can_up,
        14,
    );

    // Prev / Next frame buttons
    let multi = engine.frames.len() > 1;
    draw_btn(
        surf,
        font,
        layout::BTN_PREV_FRAME,
        "< Prev",
        if multi { BtnStyle::Normal } else { BtnStyle::Disabled },
        hover == Some(HitTarget::PrevFrame) && multi,
        12,
    );
    draw_btn(
        surf,
        font,
        layout::BTN_NEXT_FRAME,
        "Next >",
        if multi { BtnStyle::Normal } else { BtnStyle::Disabled },
        hover == Some(HitTarget::NextFrame) && multi,
        12,
    );

    // Bottom playback status line
    let dot_col = if engine.playing { ACCENT_GREEN } else { TEXT_DIM };
    surf.fill_circle(636, 193, 3, dot_col, clip);
    let status_txt = if engine.playing {
        format!("Playing frame {}/{}", engine.active_frame + 1, engine.frames.len())
    } else {
        format!("Paused  ({}/{})", engine.active_frame + 1, engine.frames.len())
    };
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        645,
        185,
        &status_txt,
        if engine.playing { ACCENT_GREEN } else { TEXT_MUTED },
        clip,
    );
}

fn draw_palette_panel(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active: bool,
    engine: &SpriteEngine,
    ui: &UiState,
    hover: Option<HitTarget>,
) {
    let pal_focused = active && ui.focus == FocusZone::Palette;
    let hex_focused = active && ui.focus == FocusZone::HexInput;
    draw_panel_focused(surf, layout::PALETTE_PANEL_RECT, pal_focused);
    let clip = layout::PALETTE_PANEL_RECT;
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        630,
        217,
        "PALETTE",
        if pal_focused || hex_focused { ACCENT_CYAN } else { TEXT_MUTED },
        clip,
    );
    fonts::draw_text(surf, font, Weight::Regular, 12, 738, 217, "L:FG  R:BG", TEXT_DIM, clip);

    // FG & BG active swatches
    surf.fill_rounded_rect(layout::SWATCH_FG_RECT, 4, argb_to_color(engine.fg_color));
    surf.draw_rounded_outline(
        layout::SWATCH_FG_RECT,
        4,
        if hover == Some(HitTarget::SwatchFg) { ACCENT_CYAN } else { Color::rgb(255, 255, 255) },
    );

    surf.fill_rounded_rect(layout::SWATCH_BG_RECT, 4, argb_to_color(engine.bg_color));
    surf.draw_rounded_outline(
        layout::SWATCH_BG_RECT,
        4,
        if hover == Some(HitTarget::SwatchBg) { ACCENT_CYAN } else { TEXT_MUTED },
    );

    draw_btn(
        surf,
        font,
        layout::BTN_SWAP_COLORS,
        "Swap",
        BtnStyle::Normal,
        hover == Some(HitTarget::SwapColors),
        12,
    );

    // Editable FG Hex Color Textbox
    let hex_rect = layout::HEX_INPUT_RECT;
    let hex_hov = hover == Some(HitTarget::HexInput);
    let hex_bg = if hex_focused { Color::rgb(18, 30, 48) } else { WELL_BG };
    let hex_border = if hex_focused || hex_hov { ACCENT_CYAN } else { WELL_BORDER };
    surf.fill_rounded_rect(hex_rect, 4, hex_bg);
    surf.draw_rounded_outline(hex_rect, 4, hex_border);
    if hex_focused {
        let inner = Rect::new(hex_rect.left + 1, hex_rect.top + 1, hex_rect.right - 1, hex_rect.bottom - 1);
        surf.draw_rect_outline(inner, ACCENT_CYAN, 1);
        let ty = hex_rect.top + (hex_rect.height() - FONT_H) / 2;
        let tx = hex_rect.left + 7;
        fonts::draw_text(surf, font, Weight::Bold, 12, tx, ty, &ui.hex_draft, TEXT_PRIMARY, hex_rect);
        let w = fonts::text_width(Weight::Bold, 12, &ui.hex_draft);
        let cx = (tx + w + 1).min(hex_rect.right - 5);
        surf.fill_rect(Rect::from_xywh(cx, hex_rect.top + 5, 2, hex_rect.height() - 10), ACCENT_CYAN);
    } else {
        let hex = engine.fg_hex_string();
        draw_centered_text(surf, font, hex_rect, Weight::Bold, 12, &hex, TEXT_PRIMARY);
    }

    // 24 Color Swatches (6 cols x 4 rows)
    let colors = engine.palette_colors();
    for (i, &c) in colors.iter().enumerate() {
        let r = layout::swatch_rect(i);
        let is_fg = c == engine.fg_color;
        let is_bg = c == engine.bg_color;
        let is_hov = hover == Some(HitTarget::Swatch(i));
        let is_key_focus = pal_focused && ui.palette_cursor == i;
        surf.fill_rounded_rect(r, 4, argb_to_color(c));
        if is_key_focus {
            surf.draw_rounded_outline(r, 4, ACCENT_CYAN);
            let inner = Rect::new(r.left + 1, r.top + 1, r.right - 1, r.bottom - 1);
            surf.draw_rect_outline(inner, Color::rgb(255, 255, 255), 1);
        } else if is_fg {
            surf.draw_rounded_outline(r, 4, Color::rgb(255, 255, 255));
            let inner = Rect::new(r.left + 1, r.top + 1, r.right - 1, r.bottom - 1);
            surf.draw_rect_outline(inner, Color::rgb(12, 16, 26), 1);
        } else if is_hov {
            surf.draw_rounded_outline(r, 4, ACCENT_CYAN);
        } else {
            surf.draw_rounded_outline(r, 4, Color::rgb(18, 24, 36));
        }
        if is_bg {
            surf.fill_rect(Rect::from_xywh(r.right - 7, r.bottom - 7, 5, 5), Color::rgb(255, 255, 255));
            surf.draw_rect_outline(Rect::from_xywh(r.right - 7, r.bottom - 7, 5, 5), Color::rgb(12, 16, 26), 1);
        }
    }

    // Palette preset tabs
    for (i, &kind) in PaletteKind::ALL.iter().enumerate() {
        let r = layout::palette_tab_rect(i);
        let active = engine.palette_kind == kind;
        draw_btn(
            surf,
            font,
            r,
            kind.name(),
            if active { BtnStyle::ActivePink } else { BtnStyle::Normal },
            hover == Some(HitTarget::PaletteTab(i)),
            12,
        );
    }
}

fn draw_timeline_panel(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active: bool,
    engine: &SpriteEngine,
    ui: &UiState,
    hover: Option<HitTarget>,
) {
    let timeline_focused = active && ui.focus == FocusZone::Timeline;
    draw_panel_focused(surf, layout::TIMELINE_PANEL_RECT, timeline_focused);
    let clip = layout::TIMELINE_PANEL_RECT;

    let label = format!("FRAMES ({}/{})", engine.frames.len(), MAX_FRAMES);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        16,
        445,
        &label,
        if timeline_focused { ACCENT_CYAN } else { TEXT_MUTED },
        clip,
    );

    let can_add = engine.frames.len() < MAX_FRAMES;
    let can_del = engine.frames.len() > 1;
    let can_left = engine.active_frame > 0;
    let can_right = engine.active_frame + 1 < engine.frames.len();

    draw_btn(
        surf,
        font,
        layout::BTN_FRAME_ADD,
        "+ New",
        if can_add { BtnStyle::Normal } else { BtnStyle::Disabled },
        hover == Some(HitTarget::FrameAdd) && can_add,
        12,
    );
    draw_btn(
        surf,
        font,
        layout::BTN_FRAME_DUP,
        "Dup",
        if can_add { BtnStyle::Normal } else { BtnStyle::Disabled },
        hover == Some(HitTarget::FrameDup) && can_add,
        12,
    );
    draw_btn(
        surf,
        font,
        layout::BTN_FRAME_DEL,
        "Del",
        if can_del { BtnStyle::Normal } else { BtnStyle::Disabled },
        hover == Some(HitTarget::FrameDel) && can_del,
        12,
    );
    draw_btn(
        surf,
        font,
        layout::BTN_FRAME_LEFT,
        "<",
        if can_left { BtnStyle::Normal } else { BtnStyle::Disabled },
        hover == Some(HitTarget::FrameMoveLeft) && can_left,
        12,
    );
    draw_btn(
        surf,
        font,
        layout::BTN_FRAME_RIGHT,
        ">",
        if can_right { BtnStyle::Normal } else { BtnStyle::Disabled },
        hover == Some(HitTarget::FrameMoveRight) && can_right,
        12,
    );

    // Frame thumbnail cards
    for (i, frame) in engine.frames.iter().take(MAX_FRAMES).enumerate() {
        let card = layout::frame_card_rect(i);
        let is_active = i == engine.active_frame;
        let is_hov = hover == Some(HitTarget::FrameCard(i));

        let card_bg = if is_active {
            Color::rgb(46, 26, 48)
        } else if is_hov {
            Color::rgb(35, 48, 70)
        } else {
            WELL_BG
        };
        let card_border = if is_active {
            ACCENT_PINK
        } else if is_hov {
            ACCENT_CYAN
        } else {
            WELL_BORDER
        };
        surf.fill_rounded_rect(card, 5, card_bg);
        surf.draw_rounded_outline(card, 5, card_border);

        // Header label (#1..#8)
        let hdr = Rect::from_xywh(card.left + 2, card.top + 2, card.width() - 4, 18);
        let num = if is_active { format!("* #{}", i + 1) } else { format!("#{}", i + 1) };
        draw_centered_text(
            surf,
            font,
            hdr,
            if is_active { Weight::Bold } else { Weight::Regular },
            12,
            &num,
            if is_active { ACCENT_PINK } else { TEXT_MUTED },
        );

        // 48x48 miniature sprite preview (3x for 16x16, 2x for 24x24 -> exact fit!)
        let thumb_box = Rect::from_xywh(card.left + 15, card.top + 22, 48, 48);
        draw_checkerboard(surf, thumb_box, 6);
        let scale = if frame.width <= 16 { 3 } else { 2 };
        draw_sprite_scaled(surf, frame, thumb_box.left, thumb_box.top, scale);
        surf.draw_rect_outline(thumb_box, Color::rgb(46, 62, 88), 1);
    }

    // Interactive placeholders for remaining frame slots up to 8
    for i in engine.frames.len()..MAX_FRAMES {
        let card = layout::frame_card_rect(i);
        let is_hov = hover == Some(HitTarget::EmptyFrameSlot(i));
        surf.fill_rounded_rect(
            card,
            5,
            if is_hov { Color::rgb(26, 38, 58) } else { Color::rgb(16, 22, 33) },
        );
        surf.draw_rounded_outline(
            card,
            5,
            if is_hov { ACCENT_CYAN } else { Color::rgb(32, 43, 62) },
        );
        draw_centered_text(
            surf,
            font,
            card,
            Weight::Regular,
            12,
            "+",
            if is_hov { TEXT_PRIMARY } else { TEXT_DIM },
        );
    }
}

fn draw_status_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    engine: &SpriteEngine,
    ui: &UiState,
) {
    surf.fill_rounded_rect(layout::STATUS_BAR_RECT, 4, WELL_BG);
    surf.draw_rounded_outline(layout::STATUS_BAR_RECT, 4, WELL_BORDER);

    let left_clip = Rect::new(
        layout::STATUS_BAR_RECT.left + 8,
        layout::STATUS_BAR_RECT.top,
        515,
        layout::STATUS_BAR_RECT.bottom,
    );
    let ty = layout::STATUS_BAR_RECT.top + (layout::STATUS_BAR_RECT.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, Weight::Regular, 12, left_clip.left, ty, &engine.status, TEXT_PRIMARY, left_clip);

    let right_clip = Rect::new(
        520,
        layout::STATUS_BAR_RECT.top,
        layout::STATUS_BAR_RECT.right - 8,
        layout::STATUS_BAR_RECT.bottom,
    );
    let hints = match ui.focus {
        FocusZone::HexInput => "Type #RRGGBB | Enter Apply | Esc Cancel",
        FocusZone::Tools => "Up/Down Tool | Enter Canvas | Tab Next",
        FocusZone::Palette => "Arrows Pick Color | [/] Palette | Tab Next",
        FocusZone::Timeline => "Left/Right Frame | Up/Down Move | Space Play",
        FocusZone::Canvas => "B/E/G/I/L/R | M Mirror | O Onion | Tab | Space",
    };
    let w = fonts::text_width(Weight::Regular, 12, hints);
    let rx = (right_clip.right - w).max(right_clip.left);
    fonts::draw_text(surf, font, Weight::Regular, 12, rx, ty, hints, TEXT_MUTED, right_clip);
}
