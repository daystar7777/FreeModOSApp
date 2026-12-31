//! RogueCrypt — Pure-integer `880 x 580` at `(68, 46)` deterministic layout geometry
//! shared across `ui.rs` (rendering + pointer hit-testing) and `semantic.rs`.

use gui_core::Rect;

use crate::model::{SideTab, INV_CAP, MAP_H, MAP_W};

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const TILE_PX: i32 = 16;

// Main structural panels (strictly in-bounds, zero overlap)
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const VIEWPORT_RECT: Rect = Rect::from_xywh(8, 74, 528, 364);
pub const MAP_ORIGIN_X: i32 = VIEWPORT_RECT.left + 8; // 16..528 (512 px = 32 * 16)
pub const MAP_ORIGIN_Y: i32 = VIEWPORT_RECT.top + 6;  // 80..432 (352 px = 22 * 16)

pub const LOG_RECT: Rect = Rect::from_xywh(8, 444, 528, 106);

pub const CARD_VITALS_RECT: Rect = Rect::from_xywh(544, 74, 328, 124);
pub const CARD_ACTIONS_RECT: Rect = Rect::from_xywh(544, 204, 328, 122);
pub const CARD_GEAR_RECT: Rect = Rect::from_xywh(544, 332, 328, 110);
pub const CARD_INFO_RECT: Rect = Rect::from_xywh(544, 448, 328, 102);

pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar
    NewRun,
    SeedInput,
    NewSeed,
    Save,
    Load,
    AutoExplore,
    Descend,
    CycleTarget,
    ToggleTorch,
    ToggleGrid,
    BtnHall,
    BtnHelp,

    // Dungeon Map
    Viewport,

    // Tactical D-Pad (8-way + Wait)
    MoveDir(i32, i32),
    Wait,

    // Skills
    SkillFireball,
    SkillShield,
    SkillDash,

    // Gear & Pack
    EquipWeapon,
    EquipArmor,
    UsePotion,
    UseScroll,
    Interact,
    BagSlot(usize),

    // Bottom-Right Info Tabs & Rows
    TabNearby,
    TabHall,
    TabLegend,
    InfoRow(usize),
}

// ============================================================================
// Root Command Controller & Top Toolbar (strictly inside `0..880`, zero overlap)
// ============================================================================

pub fn app_control_rect() -> Rect { Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H) }
pub fn log_header_rect() -> Rect { Rect::from_xywh(16, 446, 512, 18) }

pub fn new_run_rect() -> Rect { Rect::from_xywh(8, 37, 62, 26) }
pub fn seed_input_rect() -> Rect { Rect::from_xywh(74, 37, 88, 26) }
pub fn new_seed_rect() -> Rect { Rect::from_xywh(166, 37, 68, 26) }

pub fn save_rect() -> Rect { Rect::from_xywh(242, 37, 46, 26) }
pub fn load_rect() -> Rect { Rect::from_xywh(292, 37, 46, 26) }

pub fn auto_explore_rect() -> Rect { Rect::from_xywh(346, 37, 68, 26) }
pub fn descend_rect() -> Rect { Rect::from_xywh(418, 37, 68, 26) }
pub fn cycle_target_rect() -> Rect { Rect::from_xywh(490, 37, 62, 26) }

pub fn toggle_torch_rect() -> Rect { Rect::from_xywh(560, 37, 56, 26) }
pub fn toggle_grid_rect() -> Rect { Rect::from_xywh(620, 37, 46, 26) }
pub fn btn_hall_rect() -> Rect { Rect::from_xywh(672, 37, 52, 26) }
pub fn btn_help_rect() -> Rect { Rect::from_xywh(728, 37, 50, 26) }
pub fn depth_badge_rect() -> Rect { Rect::from_xywh(784, 37, 88, 26) }

// ============================================================================
// Card 1: Hero Vitals & Live Minimap (`x = 544..872`, `y = 74..198`)
// ============================================================================

pub fn vitals_box_rect() -> Rect { Rect::from_xywh(552, 80, 174, 112) }
pub fn minimap_box_rect() -> Rect { Rect::from_xywh(732, 80, 134, 112) }
pub fn minimap_canvas_rect() -> Rect { Rect::from_xywh(735, 96, 128, 88) } // 32*4 x 22*4

// ============================================================================
// Card 2: Tactical D-Pad & 3 Skills (`x = 544..872`, `y = 204..326`)
// ============================================================================

pub fn dpad_rect(col: i32, row: i32) -> Rect {
    // 3x3 grid inside x=552..702, y=226..318 (w=48, h=28, gap=3)
    Rect::from_xywh(552 + col * 51, 226 + row * 31, 48, 28)
}

pub fn skill_fireball_rect() -> Rect { Rect::from_xywh(710, 226, 154, 28) }
pub fn skill_shield_rect() -> Rect { Rect::from_xywh(710, 257, 154, 28) }
pub fn skill_dash_rect() -> Rect { Rect::from_xywh(710, 288, 154, 28) }

// ============================================================================
// Card 3: Gear, Quick Consumables & Bag (`x = 544..872`, `y = 332..442`)
// ============================================================================

pub fn equip_weapon_rect() -> Rect { Rect::from_xywh(552, 352, 154, 24) }
pub fn equip_armor_rect() -> Rect { Rect::from_xywh(710, 352, 154, 24) }

pub fn use_potion_rect() -> Rect { Rect::from_xywh(552, 380, 102, 26) }
pub fn use_scroll_rect() -> Rect { Rect::from_xywh(658, 380, 102, 26) }
pub fn interact_rect() -> Rect { Rect::from_xywh(764, 380, 100, 26) }

pub fn bag_slot_rect(idx: usize) -> Rect {
    let i = idx as i32;
    Rect::from_xywh(552 + i * 79, 410, 75, 26)
}

// ============================================================================
// Card 4: Nearby / Hall of Fame / Legend (`x = 544..872`, `y = 448..550`)
// ============================================================================

pub fn tab_nearby_rect() -> Rect { Rect::from_xywh(552, 452, 102, 20) }
pub fn tab_hall_rect() -> Rect { Rect::from_xywh(658, 452, 102, 20) }
pub fn tab_legend_rect() -> Rect { Rect::from_xywh(764, 452, 100, 20) }

pub fn info_row_rect(row: usize) -> Rect {
    // 3 non-overlapping interactive rows: y = 476..498, 500..522, 524..546
    Rect::from_xywh(552, 476 + (row as i32) * 24, 312, 22)
}

pub fn hall_row_rect(row: usize) -> Rect {
    // 5 compact non-overlapping Top-5 Hall of Fame rows: y = 476..545 (h=13, stride=14)
    Rect::from_xywh(552, 476 + (row as i32) * 14, 312, 13)
}

// ============================================================================
// Combat Log Lines (`x = 8..536`, `y = 444..550`)
// ============================================================================

pub fn log_line_rect(idx: usize) -> Rect {
    // 3 semantic/display rows inside LOG_RECT below 20px header (y = 466..546)
    Rect::from_xywh(16, 466 + (idx as i32) * 26, 512, 24)
}

// ============================================================================
// Viewport Coordinate Conversion & Hit Testing
// ============================================================================

pub fn screen_to_tile(px: i32, py: i32) -> Option<(i32, i32)> {
    let rx = px - MAP_ORIGIN_X;
    let ry = py - MAP_ORIGIN_Y;
    if rx < 0 || ry < 0 {
        return None;
    }
    let tx = rx / TILE_PX;
    let ty = ry / TILE_PX;
    if tx >= 0 && ty >= 0 && (tx as usize) < MAP_W && (ty as usize) < MAP_H {
        Some((tx, ty))
    } else {
        None
    }
}

pub fn hit_ui(x: i32, y: i32, side_tab: SideTab) -> Option<UiTarget> {
    if new_run_rect().contains_point(x, y) { return Some(UiTarget::NewRun); }
    if seed_input_rect().contains_point(x, y) { return Some(UiTarget::SeedInput); }
    if new_seed_rect().contains_point(x, y) { return Some(UiTarget::NewSeed); }
    if save_rect().contains_point(x, y) { return Some(UiTarget::Save); }
    if load_rect().contains_point(x, y) { return Some(UiTarget::Load); }
    if auto_explore_rect().contains_point(x, y) { return Some(UiTarget::AutoExplore); }
    if descend_rect().contains_point(x, y) { return Some(UiTarget::Descend); }
    if cycle_target_rect().contains_point(x, y) { return Some(UiTarget::CycleTarget); }
    if toggle_torch_rect().contains_point(x, y) { return Some(UiTarget::ToggleTorch); }
    if toggle_grid_rect().contains_point(x, y) { return Some(UiTarget::ToggleGrid); }
    if btn_hall_rect().contains_point(x, y) { return Some(UiTarget::BtnHall); }
    if btn_help_rect().contains_point(x, y) { return Some(UiTarget::BtnHelp); }

    if VIEWPORT_RECT.contains_point(x, y) {
        return Some(UiTarget::Viewport);
    }

    for row in 0..3 {
        for col in 0..3 {
            if dpad_rect(col, row).contains_point(x, y) {
                let dx = col - 1;
                let dy = row - 1;
                if dx == 0 && dy == 0 {
                    return Some(UiTarget::Wait);
                }
                return Some(UiTarget::MoveDir(dx, dy));
            }
        }
    }

    if skill_fireball_rect().contains_point(x, y) { return Some(UiTarget::SkillFireball); }
    if skill_shield_rect().contains_point(x, y) { return Some(UiTarget::SkillShield); }
    if skill_dash_rect().contains_point(x, y) { return Some(UiTarget::SkillDash); }

    if equip_weapon_rect().contains_point(x, y) { return Some(UiTarget::EquipWeapon); }
    if equip_armor_rect().contains_point(x, y) { return Some(UiTarget::EquipArmor); }
    if use_potion_rect().contains_point(x, y) { return Some(UiTarget::UsePotion); }
    if use_scroll_rect().contains_point(x, y) { return Some(UiTarget::UseScroll); }
    if interact_rect().contains_point(x, y) { return Some(UiTarget::Interact); }

    for i in 0..INV_CAP {
        if bag_slot_rect(i).contains_point(x, y) {
            return Some(UiTarget::BagSlot(i));
        }
    }

    if tab_nearby_rect().contains_point(x, y) { return Some(UiTarget::TabNearby); }
    if tab_hall_rect().contains_point(x, y) { return Some(UiTarget::TabHall); }
    if tab_legend_rect().contains_point(x, y) { return Some(UiTarget::TabLegend); }

    if side_tab == SideTab::Hall {
        for r in 0..5 {
            if hall_row_rect(r).contains_point(x, y) {
                return Some(UiTarget::InfoRow(r));
            }
        }
    } else {
        for r in 0..3 {
            if info_row_rect(r).contains_point(x, y) {
                return Some(UiTarget::InfoRow(r));
            }
        }
    }

    None
}
