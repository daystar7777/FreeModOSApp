//! RogueCrypt — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! stack safety, dark-glass dungeon aesthetic, 16×16 custom pixel-art tiles & sprites,
//! live tactical minimap, and zero text overflow via `uitk::fonts::text_width`.

use alloc::{boxed::Box, format, string::String};
use app_semantic::{LogActor, LogKind as SemLogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::NativeFs;
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use userlib::syscall;
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_CROSS, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN,
    MK_LBUTTON, MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
    POINTER_KIND_WHEEL, VK_BACK, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE,
    VK_TAB, VK_UP, WS_VISIBLE,
};

use crate::game::GameDoc;
use crate::layout::{
    self, UiTarget, CARD_ACTIONS_RECT, CARD_GEAR_RECT, CARD_INFO_RECT, CARD_VITALS_RECT,
    LOG_RECT, MAP_ORIGIN_X, MAP_ORIGIN_Y, STATUS_RECT, TILE_PX, TOOLBAR_RECT, VIEWPORT_RECT,
    WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{
    map_idx, FocusField, LogKind, RunOutcome, SideTab, Tile, HALL_PATH, INV_CAP, MAP_H, MAP_W,
    MAX_DEPTH, MAX_HALL, SAVE_PATH,
};
use crate::persist;
use crate::semantic::{
    self, NID_AUTO_EXPLORE, NID_BAG_BASE, NID_BTN_HALL, NID_BTN_HELP, NID_CYCLE_TARGET,
    NID_DESCEND, NID_DUNGEON_MAP, NID_EQUIP_ARMOR, NID_EQUIP_WEAPON, NID_INFO_ROW_BASE,
    NID_INTERACT, NID_LOAD, NID_LOG_SCROLL, NID_MOVE_E, NID_MOVE_N, NID_MOVE_NE, NID_MOVE_NW,
    NID_MOVE_S, NID_MOVE_SE, NID_MOVE_SW, NID_MOVE_W, NID_NEW_RUN, NID_NEW_SEED, NID_SAVE,
    NID_SEED_INPUT, NID_SKILL_DASH, NID_SKILL_FIREBALL, NID_SKILL_SHIELD, NID_TAB_NEARBY,
    NID_TOGGLE_GRID, NID_TOGGLE_TORCH, NID_USE_POTION, NID_USE_SCROLL, NID_WAIT,
};
use crate::sprites;

#[inline]
fn now_ms() -> u64 {
    syscall::clock_ns() / 1_000_000
}

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

/// Measure with `uitk::fonts::text_width` and cleanly truncate with `"..."` so text NEVER overflows.
fn fit_text(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 4 {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let ell_w = fonts::text_width(weight, px, "...");
    if ell_w >= max_w {
        return String::new();
    }
    let budget = max_w - ell_w;
    let mut out = String::new();
    for ch in text.chars() {
        let mut cand = out.clone();
        cand.push(ch);
        if fonts::text_width(weight, px, &cand) > budget {
            break;
        }
        out.push(ch);
    }
    out.push_str("...");
    out
}

pub struct App {
    doc: GameDoc,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    hover_tile: Option<(i32, i32)>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        let mut doc = GameDoc::new();
        let fs = NativeFs::new();
        let ts = now_ms();
        persist::load_hall(&mut doc, &fs);
        if !doc.hall.is_empty() {
            doc.sem_log.log_file(
                ts,
                LogActor::App,
                "hall.load",
                HALL_PATH,
                &format!("{} runs", doc.hall.len()),
            );
        }
        doc.sem_log.record(
            ts,
            NID_APP_CTL,
            0,
            SemLogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "roguecrypt",
            &format!("seed={} D{}/{}", doc.seed, doc.depth, MAX_DEPTH),
        );
        Self {
            doc,
            fs,
            font: Font8x16::embedded(),
            hover: None,
            hover_tile: None,
            win_drag: None,
            semantic_hash: 0,
        }
    }

    fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
        self.doc.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            SemLogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "roguecrypt",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn sync_hall(&mut self) {
        if self.doc.hall_recorded {
            let ts = now_ms();
            if let Err(e) = persist::save_hall(&self.doc.hall, &mut self.fs) {
                self.doc.sem_log.log_error(ts, 0, "hall.save", HALL_PATH, &e);
            } else {
                self.doc.sem_log.log_file(
                    ts,
                    LogActor::App,
                    "hall.save",
                    HALL_PATH,
                    &format!("{} runs", self.doc.hall.len()),
                );
            }
        }
    }

    fn handle_ui_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        if target != UiTarget::SeedInput {
            self.doc.focus = FocusField::None;
        }
        match target {
            UiTarget::NewRun => {
                self.doc.start_new_run(self.doc.seed);
                self.doc.sem_log.log_human(
                    ts,
                    NID_NEW_RUN,
                    "new_run",
                    "Dungeon",
                    &format!("seed={}", self.doc.seed),
                );
            }
            UiTarget::SeedInput => {
                self.doc.focus = FocusField::SeedInput;
                self.doc.status = String::from("Editing Seed — press Enter or New Seed to launch");
                self.doc
                    .sem_log
                    .log_human(ts, NID_SEED_INPUT, "focus", "Dungeon Seed", "editing");
            }
            UiTarget::NewSeed => {
                self.doc.apply_or_roll_seed();
                self.doc.sem_log.log_human(
                    ts,
                    NID_NEW_SEED,
                    "new_seed",
                    "Dungeon",
                    &format!("seed={}", self.doc.seed),
                );
            }
            UiTarget::Save => match persist::save_game(&mut self.doc, &mut self.fs) {
                Ok(()) => {
                    self.doc.sem_log.log_file(
                        ts,
                        LogActor::Human,
                        "save",
                        SAVE_PATH,
                        &format!("seed={} D{} T{}", self.doc.seed, self.doc.depth, self.doc.turn),
                    );
                }
                Err(e) => {
                    self.doc.status = format!("Save failed: {e}");
                    self.doc.sem_log.log_error(ts, NID_SAVE, "save", SAVE_PATH, &e);
                }
            },
            UiTarget::Load => match persist::load_game(&mut self.doc, &self.fs) {
                Ok(()) => {
                    self.doc.sem_log.log_file(
                        ts,
                        LogActor::Human,
                        "load",
                        SAVE_PATH,
                        &format!("seed={} D{} T{}", self.doc.seed, self.doc.depth, self.doc.turn),
                    );
                }
                Err(e) => {
                    self.doc.status = format!("Load failed: {e}");
                    self.doc.sem_log.log_error(ts, NID_LOAD, "load", SAVE_PATH, &e);
                }
            },
            UiTarget::AutoExplore => {
                self.doc.auto_explore_step();
                self.sync_hall();
                self.doc
                    .sem_log
                    .log_human(ts, NID_AUTO_EXPLORE, "auto_explore", "Dungeon Map", &self.doc.status);
            }
            UiTarget::Descend => {
                self.doc.descend_stairs();
                self.sync_hall();
                self.doc
                    .sem_log
                    .log_human(ts, NID_DESCEND, "descend", "Stairs", &self.doc.status);
            }
            UiTarget::CycleTarget => {
                self.doc.cycle_target();
                self.doc
                    .sem_log
                    .log_human(ts, NID_CYCLE_TARGET, "target", "Enemy", &self.doc.status);
            }
            UiTarget::ToggleTorch => {
                self.doc.torch_glow = !self.doc.torch_glow;
                self.doc.status = format!(
                    "Torchlight Glow: {}",
                    if self.doc.torch_glow { "ON" } else { "OFF" }
                );
                self.doc.sem_log.log_human(
                    ts,
                    NID_TOGGLE_TORCH,
                    "toggle",
                    "Torchlight Glow",
                    if self.doc.torch_glow { "on" } else { "off" },
                );
            }
            UiTarget::ToggleGrid => {
                self.doc.show_grid = !self.doc.show_grid;
                self.doc.status = format!(
                    "Tile Grid: {}",
                    if self.doc.show_grid { "ON" } else { "OFF" }
                );
                self.doc.sem_log.log_human(
                    ts,
                    NID_TOGGLE_GRID,
                    "toggle",
                    "Tile Grid Overlay",
                    if self.doc.show_grid { "on" } else { "off" },
                );
            }
            UiTarget::BtnHall | UiTarget::TabHall => {
                self.doc.side_tab = SideTab::Hall;
                self.doc.status = format!("Hall of Fame ({} runs)", self.doc.hall.len());
                self.doc
                    .sem_log
                    .log_human(ts, NID_BTN_HALL, "tab", "Hall of Fame", "select");
            }
            UiTarget::BtnHelp | UiTarget::TabLegend => {
                self.doc.side_tab = SideTab::Legend;
                self.doc.status = String::from("Legend & Controls");
                self.doc
                    .sem_log
                    .log_human(ts, NID_BTN_HELP, "tab", "Legend", "select");
            }
            UiTarget::TabNearby => {
                self.doc.side_tab = SideTab::Nearby;
                self.doc.status = String::from("Nearby threats & loot");
                self.doc
                    .sem_log
                    .log_human(ts, NID_TAB_NEARBY, "tab", "Nearby", "select");
            }
            UiTarget::MoveDir(dx, dy) => {
                self.doc.step_dir(dx, dy);
                self.sync_hall();
                let nid = match (dx, dy) {
                    (-1, -1) => NID_MOVE_NW,
                    (0, -1) => NID_MOVE_N,
                    (1, -1) => NID_MOVE_NE,
                    (-1, 0) => NID_MOVE_W,
                    (1, 0) => NID_MOVE_E,
                    (-1, 1) => NID_MOVE_SW,
                    (0, 1) => NID_MOVE_S,
                    _ => NID_MOVE_SE,
                };
                self.doc.sem_log.log_human(
                    ts,
                    nid,
                    "move",
                    "Hero",
                    &format!("({},{})->({},{})", dx, dy, self.doc.hero.x, self.doc.hero.y),
                );
            }
            UiTarget::Wait => {
                self.doc.wait_turn();
                self.sync_hall();
                self.doc
                    .sem_log
                    .log_human(ts, NID_WAIT, "wait", "Hero", &self.doc.status);
            }
            UiTarget::SkillFireball => {
                self.doc.cast_fireball();
                self.sync_hall();
                self.doc
                    .sem_log
                    .log_human(ts, NID_SKILL_FIREBALL, "skill.fireball", "Fireball", &self.doc.status);
            }
            UiTarget::SkillShield => {
                self.doc.cast_iron_shield();
                self.sync_hall();
                self.doc
                    .sem_log
                    .log_human(ts, NID_SKILL_SHIELD, "skill.shield", "Iron Shield", &self.doc.status);
            }
            UiTarget::SkillDash => {
                self.doc.cast_blink_step();
                self.sync_hall();
                self.doc
                    .sem_log
                    .log_human(ts, NID_SKILL_DASH, "skill.dash", "Blink Step", &self.doc.status);
            }
            UiTarget::EquipWeapon => {
                self.doc.status = format!(
                    "Weapon: {} (+{} ATK, Total ATK {})",
                    self.doc.hero.weapon.name,
                    self.doc.hero.weapon.power,
                    self.doc.hero.total_atk()
                );
                self.doc
                    .sem_log
                    .log_human(ts, NID_EQUIP_WEAPON, "inspect", "Weapon", &self.doc.hero.weapon.name);
            }
            UiTarget::EquipArmor => {
                self.doc.status = format!(
                    "Armor: {} (+{} DEF, Total DEF {})",
                    self.doc.hero.armor.name,
                    self.doc.hero.armor.power,
                    self.doc.hero.total_def()
                );
                self.doc
                    .sem_log
                    .log_human(ts, NID_EQUIP_ARMOR, "inspect", "Armor", &self.doc.hero.armor.name);
            }
            UiTarget::UsePotion => {
                self.doc.use_potion();
                self.sync_hall();
                self.doc
                    .sem_log
                    .log_human(ts, NID_USE_POTION, "use.potion", "Health Potion", &self.doc.status);
            }
            UiTarget::UseScroll => {
                self.doc.use_mana_scroll();
                self.sync_hall();
                self.doc
                    .sem_log
                    .log_human(ts, NID_USE_SCROLL, "use.scroll", "Mana Scroll", &self.doc.status);
            }
            UiTarget::Interact => {
                self.doc.interact();
                self.sync_hall();
                self.doc
                    .sem_log
                    .log_human(ts, NID_INTERACT, "interact", "Dungeon", &self.doc.status);
            }
            UiTarget::BagSlot(idx) => {
                self.doc.use_bag_slot(idx);
                self.sync_hall();
                self.doc.sem_log.log_human(
                    ts,
                    NID_BAG_BASE + idx as u32,
                    "bag.use",
                    &format!("Bag {}", idx + 1),
                    &self.doc.status,
                );
            }
            UiTarget::InfoRow(row) => match self.doc.side_tab {
                SideTab::Nearby => {
                    let entries = self.doc.nearby_entries();
                    if let Some(ent) = entries.get(row) {
                        if let Some(eid) = ent.enemy_id {
                            self.doc.select_enemy(eid);
                        } else {
                            self.doc.click_map_tile(ent.x, ent.y);
                            self.sync_hall();
                        }
                        self.doc.sem_log.log_human(
                            ts,
                            NID_INFO_ROW_BASE + row as u32,
                            "nearby.select",
                            &ent.label,
                            &self.doc.status,
                        );
                    }
                }
                SideTab::Hall => {
                    if let Some(ent) = self.doc.hall.get(row) {
                        let s = ent.seed;
                        self.doc.start_new_run(s);
                        self.doc.sem_log.log_human(
                            ts,
                            NID_INFO_ROW_BASE + row as u32,
                            "hall.replay",
                            &format!("Seed {s}"),
                            "started",
                        );
                    }
                }
                SideTab::Legend => {}
            },
            UiTarget::Viewport => {}
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ts = now_ms();
        let ctrl = (mods & MOD_CTRL) != 0;

        if self.doc.focus == FocusField::SeedInput {
            match vk {
                VK_RETURN => {
                    self.doc.focus = FocusField::None;
                    self.doc.apply_or_roll_seed();
                    self.doc.sem_log.log_human(
                        ts,
                        NID_SEED_INPUT,
                        "seed.commit",
                        "Dungeon Seed",
                        &format!("seed={}", self.doc.seed),
                    );
                    return true;
                }
                VK_ESCAPE => {
                    self.doc.focus = FocusField::None;
                    self.doc.seed_input = format!("{}", self.doc.seed);
                    return true;
                }
                VK_BACK => {
                    self.doc.seed_input.pop();
                    return true;
                }
                _ => {
                    let ch = uitk::key_char(vk, mods, input).or_else(|| {
                        vk_to_ascii(vk, mods).and_then(|b| {
                            if (0x20..=0x7E).contains(&b) {
                                Some(b as char)
                            } else {
                                None
                            }
                        })
                    });
                    if let Some(ch) = ch {
                        if (ch.is_ascii_alphanumeric() || ch == 'x' || ch == 'X')
                            && self.doc.seed_input.len() < 12
                        {
                            self.doc.seed_input.push(ch);
                        }
                        return true;
                    }
                    return false;
                }
            }
        }

        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b's' => {
                        match persist::save_game(&mut self.doc, &mut self.fs) {
                            Ok(()) => {
                                self.doc.sem_log.log_file(
                                    ts,
                                    LogActor::Human,
                                    "save",
                                    SAVE_PATH,
                                    &format!("seed={} D{} T{}", self.doc.seed, self.doc.depth, self.doc.turn),
                                );
                            }
                            Err(e) => {
                                self.doc.status = format!("Save failed: {e}");
                                self.doc.sem_log.log_error(ts, NID_SAVE, "save", SAVE_PATH, &e);
                            }
                        }
                        return true;
                    }
                    b'l' => {
                        match persist::load_game(&mut self.doc, &self.fs) {
                            Ok(()) => {
                                self.doc.sem_log.log_file(
                                    ts,
                                    LogActor::Human,
                                    "load",
                                    SAVE_PATH,
                                    &format!("seed={} D{} T{}", self.doc.seed, self.doc.depth, self.doc.turn),
                                );
                            }
                            Err(e) => {
                                self.doc.status = format!("Load failed: {e}");
                                self.doc.sem_log.log_error(ts, NID_LOAD, "load", SAVE_PATH, &e);
                            }
                        }
                        return true;
                    }
                    b'n' => {
                        self.doc.start_new_run(self.doc.seed);
                        self.doc.sem_log.log_human(
                            ts,
                            NID_NEW_RUN,
                            "key.new_run",
                            "Dungeon",
                            &format!("seed={}", self.doc.seed),
                        );
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        let acted = match vk {
            VK_UP => self.doc.step_dir(0, -1),
            VK_DOWN => self.doc.step_dir(0, 1),
            VK_LEFT => self.doc.step_dir(-1, 0),
            VK_RIGHT => self.doc.step_dir(1, 0),
            VK_SPACE => self.doc.wait_turn(),
            VK_RETURN => self.doc.descend_stairs(),
            VK_TAB => self.doc.cycle_target(),
            VK_ESCAPE => {
                self.doc.focus = FocusField::None;
                true
            }
            _ => {
                if let Some(b) = vk_to_ascii(vk, mods) {
                    match b {
                        b'w' | b'W' | b'k' | b'K' => self.doc.step_dir(0, -1),
                        b's' | b'S' | b'j' | b'J' => self.doc.step_dir(0, 1),
                        b'a' | b'A' => self.doc.step_dir(-1, 0),
                        b'd' | b'D' | b'l' | b'L' => self.doc.step_dir(1, 0),
                        b'q' | b'Q' => self.doc.step_dir(-1, -1),
                        b'e' | b'E' => self.doc.step_dir(1, -1),
                        b'z' | b'Z' => self.doc.step_dir(-1, 1),
                        b'c' | b'C' => self.doc.step_dir(1, 1),
                        b'.' => self.doc.wait_turn(),
                        b'1' => self.doc.cast_fireball(),
                        b'2' => self.doc.cast_iron_shield(),
                        b'3' => self.doc.cast_blink_step(),
                        b'h' | b'H' => self.doc.use_potion(),
                        b'm' | b'M' => self.doc.use_mana_scroll(),
                        b'f' | b'F' => self.doc.interact(),
                        b'x' | b'X' => self.doc.auto_explore_step(),
                        b'>' => self.doc.descend_stairs(),
                        b't' | b'T' => {
                            self.doc.torch_glow = !self.doc.torch_glow;
                            self.doc.status = format!(
                                "Torchlight Glow: {}",
                                if self.doc.torch_glow { "ON" } else { "OFF" }
                            );
                            true
                        }
                        b'g' | b'G' => {
                            self.doc.show_grid = !self.doc.show_grid;
                            self.doc.status = format!(
                                "Tile Grid: {}",
                                if self.doc.show_grid { "ON" } else { "OFF" }
                            );
                            true
                        }
                        _ => false,
                    }
                } else {
                    false
                }
            }
        };

        if acted {
            self.doc.sem_log.log_human(
                ts,
                NID_DUNGEON_MAP,
                "key.act",
                "Dungeon Map",
                &format!("T{} @({},{}) {}", self.doc.turn, self.doc.hero.x, self.doc.hero.y, self.doc.status),
            );
            self.sync_hall();
        }
        acted
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y, self.doc.side_tab) {
            Some(UiTarget::SeedInput) => CURSOR_IBEAM,
            Some(UiTarget::Viewport) => CURSOR_CROSS,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Rendering (Pure Integer, Zero Text Overflow)
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = format!(
            "RogueCrypt - Depth {}/{} Procedural Roguelike RPG (Seed {})",
            self.doc.depth, MAX_DEPTH, self.doc.seed
        );
        widgets::draw_window_frame_themed(
            &mut surf,
            &self.font,
            &title,
            win.active,
            true,
            appearance,
        );

        // Dark-glass crypt canvas backdrop inside window client area
        let client_rect = Rect::new(0, layout::TITLEBAR_H, WIN_W, WIN_H);
        let bg_glass = Color::rgb(
            (c(p.inset).r / 2).saturating_add(7),
            (c(p.inset).g / 2).saturating_add(9),
            (c(p.inset).b / 2).saturating_add(14),
        );
        surf.fill_rect(client_rect, bg_glass);

        self.draw_toolbar(&mut surf, p);
        self.draw_viewport(&mut surf, p);
        self.draw_combat_log(&mut surf, p);
        self.draw_vitals_and_minimap(&mut surf, p);
        self.draw_dpad_and_skills(&mut surf, p);
        self.draw_gear_and_bag(&mut surf, p);
        self.draw_info_card(&mut surf, p);
        self.draw_status_bar(&mut surf, p);

        drop(surf);
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pill(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        active: bool,
        enabled: bool,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if active {
            c(p.selection)
        } else if hovered && enabled {
            c(p.raised)
        } else {
            c(p.surface)
        };
        let border = if active || (hovered && enabled) {
            c(p.accent)
        } else {
            c(p.line)
        };
        let ink = if !enabled {
            c(p.muted)
        } else if active {
            c(p.on_selection)
        } else {
            c(p.text)
        };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, border);
        let fitted = fit_text(Weight::Regular, 12, label, rect.width() - 6);
        let tw = fonts::text_width(Weight::Regular, 12, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(3);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, tx, ty, &fitted, ink, rect);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_accent_pill(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        bg_col: Color,
        border_col: Color,
        enabled: bool,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if !enabled {
            c(p.inset)
        } else if hovered {
            sprites::blend_rgb(bg_col, Color::rgb(255, 255, 255), 36)
        } else {
            bg_col
        };
        let border = if !enabled { c(p.line) } else { border_col };
        let ink = if !enabled {
            c(p.muted)
        } else {
            Color::rgb(248, 250, 255)
        };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, border);
        let fitted = fit_text(Weight::Bold, 12, label, rect.width() - 6);
        let tw = fonts::text_width(Weight::Bold, 12, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(3);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, tx, ty, &fitted, ink, rect);
    }

    fn draw_card_frame(&self, surf: &mut SurfaceMut<'_>, rect: Rect, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(rect, 6, c(p.bar));
        surf.draw_rounded_outline(rect, 6, c(p.line));
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, TOOLBAR_RECT.bottom - 1, WIN_W, TOOLBAR_RECT.bottom),
            c(p.line),
        );

        self.draw_pill(
            surf,
            layout::new_run_rect(),
            "New Run",
            false,
            true,
            self.hover == Some(UiTarget::NewRun),
            p,
        );

        // Seed Textbox
        let sr = layout::seed_input_rect();
        let focused = self.doc.focus == FocusField::SeedInput;
        surf.fill_rounded_rect(sr, 4, c(p.inset));
        surf.draw_rounded_outline(sr, 4, if focused { Color::rgb(248, 204, 72) } else { c(p.line) });
        let seed_disp = if focused {
            format!("{}|", self.doc.seed_input)
        } else {
            format!("#{}", self.doc.seed_input)
        };
        let fitted_seed = fit_text(Weight::Regular, 12, &seed_disp, sr.width() - 8);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            sr.left + 5,
            sr.top + (sr.height() - FONT_H) / 2,
            &fitted_seed,
            Color::rgb(248, 214, 118),
            sr,
        );

        self.draw_pill(
            surf,
            layout::new_seed_rect(),
            "New Seed",
            false,
            true,
            self.hover == Some(UiTarget::NewSeed),
            p,
        );

        surf.fill_rect(Rect::from_xywh(238, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::save_rect(), "Save", false, true, self.hover == Some(UiTarget::Save), p);
        self.draw_pill(surf, layout::load_rect(), "Load", false, true, self.hover == Some(UiTarget::Load), p);

        surf.fill_rect(Rect::from_xywh(342, 39, 1, 22), c(p.line));
        self.draw_accent_pill(
            surf,
            layout::auto_explore_rect(),
            "Auto [X]",
            Color::rgb(30, 108, 122),
            Color::rgb(78, 214, 226),
            self.doc.outcome == RunOutcome::Active,
            self.hover == Some(UiTarget::AutoExplore),
            p,
        );
        let on_stairs = (self.doc.hero.x, self.doc.hero.y) == self.doc.stairs_pos;
        self.draw_accent_pill(
            surf,
            layout::descend_rect(),
            if on_stairs { "GO >" } else { "Stairs >" },
            if on_stairs { Color::rgb(122, 62, 198) } else { Color::rgb(72, 54, 124) },
            Color::rgb(190, 148, 255),
            self.doc.outcome == RunOutcome::Active,
            self.hover == Some(UiTarget::Descend),
            p,
        );
        self.draw_pill(
            surf,
            layout::cycle_target_rect(),
            "Target",
            self.doc.selected_enemy_id.is_some(),
            true,
            self.hover == Some(UiTarget::CycleTarget),
            p,
        );

        surf.fill_rect(Rect::from_xywh(556, 39, 1, 22), c(p.line));
        self.draw_pill(
            surf,
            layout::toggle_torch_rect(),
            "Torch",
            self.doc.torch_glow,
            true,
            self.hover == Some(UiTarget::ToggleTorch),
            p,
        );
        self.draw_pill(
            surf,
            layout::toggle_grid_rect(),
            "Grid",
            self.doc.show_grid,
            true,
            self.hover == Some(UiTarget::ToggleGrid),
            p,
        );
        self.draw_pill(
            surf,
            layout::btn_hall_rect(),
            "Hall",
            self.doc.side_tab == SideTab::Hall,
            true,
            self.hover == Some(UiTarget::BtnHall),
            p,
        );
        self.draw_pill(
            surf,
            layout::btn_help_rect(),
            "Help",
            self.doc.side_tab == SideTab::Legend,
            true,
            self.hover == Some(UiTarget::BtnHelp),
            p,
        );

        // Depth Badge
        let dr = layout::depth_badge_rect();
        surf.fill_rounded_rect(dr, 4, Color::rgb(36, 26, 48));
        surf.draw_rounded_outline(dr, 4, Color::rgb(176, 134, 242));
        let badge = format!("D{}/{} T{}", self.doc.depth, MAX_DEPTH, self.doc.turn);
        let fitted = fit_text(Weight::Bold, 12, &badge, dr.width() - 6);
        let tw = fonts::text_width(Weight::Bold, 12, &fitted);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            dr.left + ((dr.width() - tw) / 2).max(2),
            dr.top + (dr.height() - FONT_H) / 2,
            &fitted,
            Color::rgb(242, 212, 122),
            dr,
        );
    }

    fn draw_viewport(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(VIEWPORT_RECT, 6, Color::rgb(9, 12, 19));
        surf.draw_rounded_outline(VIEWPORT_RECT, 6, c(p.line));

        // 1. Render 32x22 procedural 16x16 pixel-art dungeon tiles with torchlight/fog
        for ty in 0..(MAP_H as i32) {
            for tx in 0..(MAP_W as i32) {
                let idx = map_idx(tx, ty);
                let vis = self.doc.visible[idx];
                let exp = self.doc.explored[idx];
                let l = self.doc.light[idx];
                let tile = self.doc.tiles[idx];
                let sx = MAP_ORIGIN_X + tx * TILE_PX;
                let sy = MAP_ORIGIN_Y + ty * TILE_PX;

                if !exp && !vis {
                    surf.fill_rect(Rect::from_xywh(sx, sy, TILE_PX, TILE_PX), Color::rgb(9, 12, 19));
                    continue;
                }

                // Check chest/item/enemy/hero/fx overlays for this tile
                let chest_opt = self.doc.chests.iter().find(|ch| ch.x == tx && ch.y == ty);
                let item_opt = if vis {
                    self.doc.items.iter().find(|gi| gi.x == tx && gi.y == ty)
                } else {
                    None
                };
                let enemy_opt = if vis {
                    self.doc.enemies.iter().find(|e| e.alive() && e.x == tx && e.y == ty)
                } else {
                    None
                };
                let is_hero = tx == self.doc.hero.x && ty == self.doc.hero.y;
                let fx_opt = self.doc.fx.iter().find(|f| f.x == tx && f.y == ty).map(|f| f.kind);

                for py in 0..16usize {
                    for px in 0..16usize {
                        let base = sprites::sample_tile_pixel(tile, tx, ty, px, py);
                        let mut col = sprites::shade_pixel(base, vis, exp, l, self.doc.torch_glow);

                        // Chest overlay (stays visible in fog if explored)
                        if let Some(ch) = chest_opt {
                            let spr = if ch.opened {
                                &sprites::SPRITE_CHEST_OPEN
                            } else {
                                &sprites::SPRITE_CHEST_CLOSED
                            };
                            if let Some(sc) = sprites::sample_sprite_pixel(spr, px, py, true) {
                                col = sprites::shade_pixel(sc, vis, exp, l.max(210), self.doc.torch_glow);
                            }
                        }

                        // Ground item overlay (visible only)
                        if let Some(gi) = item_opt {
                            let spr = sprites::item_sprite(gi.item.kind);
                            if let Some(sc) = sprites::sample_sprite_pixel(spr, px, py, false) {
                                col = sprites::shade_pixel(sc, true, true, l.max(225), false);
                            }
                        }

                        // Enemy sprite overlay (visible only)
                        if let Some(en) = enemy_opt {
                            let spr = sprites::enemy_sprite(en.kind);
                            if let Some(sc) = sprites::sample_sprite_pixel(spr, px, py, false) {
                                col = sprites::shade_pixel(sc, true, true, l.max(230), false);
                            }
                        }

                        // Hero sprite overlay
                        if is_hero {
                            if let Some(sc) =
                                sprites::sample_sprite_pixel(&sprites::SPRITE_HERO, px, py, false)
                            {
                                col = sc;
                            }
                            if self.doc.hero.shield_turns > 0
                                && (px == 0 || px == 15 || py == 0 || py == 15)
                            {
                                col = Color::rgb(78, 228, 255);
                            }
                        }

                        // Active combat/spell FX overlay
                        if let Some(fx_kind) = fx_opt {
                            col = sprites::apply_fx_pixel(col, fx_kind, px, py);
                        }

                        if self.doc.show_grid && (px == 0 || py == 0) {
                            col = sprites::blend_rgb(col, Color::rgb(120, 140, 175), 34);
                        }

                        surf.put_rgb(sx + px as i32, sy + py as i32, col);
                    }
                }

                // Enemy mini HP bar & target lock bracket
                if let Some(en) = enemy_opt {
                    if en.hp < en.max_hp || self.doc.selected_enemy_id == Some(en.id) {
                        let bar_bg = Rect::from_xywh(sx + 1, sy + 13, 14, 3);
                        surf.fill_rect(bar_bg, Color::rgb(24, 16, 20));
                        let fill_w = ((en.hp * 14) / en.max_hp.max(1)).clamp(1, 14);
                        surf.fill_rect(
                            Rect::from_xywh(sx + 1, sy + 13, fill_w, 2),
                            Color::rgb(238, 66, 74),
                        );
                    }
                    if self.doc.selected_enemy_id == Some(en.id) {
                        surf.draw_rect_outline(
                            Rect::from_xywh(sx, sy, TILE_PX, TILE_PX),
                            Color::rgb(250, 206, 76),
                            1,
                        );
                    }
                }
            }
        }

        // Hover tile reticle
        if let Some((hx, hy)) = self.hover_tile {
            let hr = Rect::from_xywh(
                MAP_ORIGIN_X + hx * TILE_PX,
                MAP_ORIGIN_Y + hy * TILE_PX,
                TILE_PX,
                TILE_PX,
            );
            surf.draw_rect_outline(hr, Color::rgb(138, 208, 255), 1);
        }

        // Victory / Defeat banner overlay
        if self.doc.outcome != RunOutcome::Active {
            let banner = Rect::from_xywh(VIEWPORT_RECT.left + 84, VIEWPORT_RECT.top + 12, 360, 40);
            let (bg, border, title) = match self.doc.outcome {
                RunOutcome::Victory => (
                    Color::rgb(22, 76, 56),
                    Color::rgb(78, 242, 166),
                    format!("VICTORY! Crypt Cleared - Score {}", self.doc.score),
                ),
                RunOutcome::Defeat => (
                    Color::rgb(88, 24, 32),
                    Color::rgb(248, 96, 108),
                    format!("SLAIN on Depth {} - Score {}", self.doc.depth, self.doc.score),
                ),
                RunOutcome::Active => (Color::rgb(0, 0, 0), Color::rgb(0, 0, 0), String::new()),
            };
            surf.fill_rounded_rect(banner, 6, bg);
            surf.draw_rounded_outline(banner, 6, border);
            let fitted = fit_text(Weight::Bold, 14, &title, banner.width() - 14);
            let tw = fonts::text_width(Weight::Bold, 14, &fitted);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                14,
                banner.left + ((banner.width() - tw) / 2).max(6),
                banner.top + 11,
                &fitted,
                Color::rgb(252, 252, 255),
                banner,
            );
        }
    }

    fn draw_combat_log(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        self.draw_card_frame(surf, LOG_RECT, p);

        // Header bar
        let hdr = Rect::from_xywh(LOG_RECT.left + 8, LOG_RECT.top + 4, 240, 16);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            hdr.left,
            hdr.top,
            "COMBAT & EXPLORATION LOG",
            Color::rgb(248, 204, 88),
            hdr,
        );

        let vis_foes = self.doc.visible_enemies().len();
        let meta = format!(
            "Foes Visible: {}  |  Kills: {}  |  Explored: {}%",
            vis_foes,
            self.doc.kills,
            self.doc.explored_percent()
        );
        let fitted_meta = fit_text(Weight::Regular, 12, &meta, 260);
        let mw = fonts::text_width(Weight::Regular, 12, &fitted_meta);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            LOG_RECT.right - mw - 10,
            LOG_RECT.top + 4,
            &fitted_meta,
            c(p.muted),
            LOG_RECT,
        );

        // Visible 4 log rows neatly inside LOG_RECT (honoring log_scroll)
        for (i, entry) in self.doc.visible_log_slice(4).iter().enumerate() {
            let ry = LOG_RECT.top + 24 + (i as i32) * 19;
            let row_rect = Rect::from_xywh(LOG_RECT.left + 8, ry, LOG_RECT.width() - 16, 18);
            let col = match entry.kind {
                LogKind::Combat => Color::rgb(248, 198, 108),
                LogKind::Damage => Color::rgb(252, 114, 122),
                LogKind::Loot => Color::rgb(250, 220, 88),
                LogKind::Magic => Color::rgb(112, 224, 250),
                LogKind::LevelUp => Color::rgb(104, 244, 162),
                LogKind::Boss => Color::rgb(244, 122, 252),
                LogKind::Info => c(p.text),
            };
            let line = format!("[T{}] {}", entry.turn, entry.text);
            let fitted = fit_text(Weight::Regular, 12, &line, row_rect.width() - 4);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                row_rect.left + 2,
                row_rect.top + 1,
                &fitted,
                col,
                row_rect,
            );
        }
    }

    fn draw_meter_bar(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        cur: i32,
        max: i32,
        fill_col: Color,
        label: &str,
        p: &gui_core::appearance::Palette,
    ) {
        surf.fill_rounded_rect(rect, 3, c(p.inset));
        let fill_w = if max > 0 {
            ((cur.max(0) * rect.width()) / max).clamp(0, rect.width())
        } else {
            0
        };
        if fill_w > 0 {
            surf.fill_rounded_rect(Rect::from_xywh(rect.left, rect.top, fill_w, rect.height()), 3, fill_col);
        }
        surf.draw_rounded_outline(rect, 3, c(p.line));
        let fitted = fit_text(Weight::Bold, 12, label, rect.width() - 8);
        let tw = fonts::text_width(Weight::Bold, 12, &fitted);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            rect.left + ((rect.width() - tw) / 2).max(4),
            rect.top + (rect.height() - FONT_H) / 2,
            &fitted,
            Color::rgb(252, 254, 255),
            rect,
        );
    }

    fn draw_vitals_and_minimap(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        self.draw_card_frame(surf, CARD_VITALS_RECT, p);

        // Left: Hero stats & HP/MP/XP bars
        let vr = layout::vitals_box_rect();
        let hero_hdr = format!("LV{} KNIGHT", self.doc.hero.level);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            vr.left,
            vr.top,
            &hero_hdr,
            Color::rgb(248, 210, 96),
            vr,
        );
        let gold_txt = format!("{}g", self.doc.hero.gold);
        let gw = fonts::text_width(Weight::Bold, 12, &gold_txt);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            vr.right - gw - 2,
            vr.top,
            &gold_txt,
            Color::rgb(252, 214, 72),
            vr,
        );

        let hp_lbl = format!("HP {}/{}", self.doc.hero.hp, self.doc.hero.max_hp);
        self.draw_meter_bar(
            surf,
            Rect::from_xywh(vr.left, vr.top + 18, vr.width(), 18),
            self.doc.hero.hp,
            self.doc.hero.max_hp,
            Color::rgb(198, 44, 58),
            &hp_lbl,
            p,
        );

        let mp_lbl = format!("MP {}/{}", self.doc.hero.mp, self.doc.hero.max_mp);
        self.draw_meter_bar(
            surf,
            Rect::from_xywh(vr.left, vr.top + 40, vr.width(), 18),
            self.doc.hero.mp,
            self.doc.hero.max_mp,
            Color::rgb(48, 96, 208),
            &mp_lbl,
            p,
        );

        let xp_lbl = format!("XP {}/{}", self.doc.hero.xp, self.doc.hero.xp_next);
        self.draw_meter_bar(
            surf,
            Rect::from_xywh(vr.left, vr.top + 62, vr.width(), 16),
            self.doc.hero.xp,
            self.doc.hero.xp_next,
            Color::rgb(32, 152, 108),
            &xp_lbl,
            p,
        );

        // ATK / DEF / SHD stat badges
        let badges = [
            (format!("ATK {}", self.doc.hero.total_atk()), Color::rgb(248, 178, 94)),
            (format!("DEF {}", self.doc.hero.total_def()), Color::rgb(122, 196, 252)),
            (
                if self.doc.hero.shield_turns > 0 {
                    format!("SHD {}t", self.doc.hero.shield_turns)
                } else {
                    format!("SC {}", self.doc.score)
                },
                Color::rgb(142, 240, 186),
            ),
        ];
        for (i, (txt, col)) in badges.iter().enumerate() {
            let br = Rect::from_xywh(vr.left + (i as i32) * 59, vr.top + 84, 56, 26);
            surf.fill_rounded_rect(br, 4, c(p.inset));
            surf.draw_rounded_outline(br, 4, c(p.line));
            let fitted = fit_text(Weight::Bold, 12, txt, br.width() - 4);
            let tw = fonts::text_width(Weight::Bold, 12, &fitted);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                br.left + ((br.width() - tw) / 2).max(2),
                br.top + (br.height() - FONT_H) / 2,
                &fitted,
                *col,
                br,
            );
        }

        // Right: Live Tactical Minimap (32x22 @ 4x4 px = 128x88)
        let mr = layout::minimap_box_rect();
        let mhdr = format!("MINIMAP D{}", self.doc.depth);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            mr.left + 2,
            mr.top,
            &mhdr,
            Color::rgb(164, 194, 248),
            mr,
        );

        let mc = layout::minimap_canvas_rect();
        surf.fill_rect(mc, Color::rgb(8, 11, 18));
        surf.draw_rect_outline(
            Rect::new(mc.left - 1, mc.top - 1, mc.right + 1, mc.bottom + 1),
            c(p.line),
            1,
        );

        for ty in 0..(MAP_H as i32) {
            for tx in 0..(MAP_W as i32) {
                let idx = map_idx(tx, ty);
                let px = mc.left + tx * 4;
                let py = mc.top + ty * 4;
                let vis = self.doc.visible[idx];
                let exp = self.doc.explored[idx];
                let tile = self.doc.tiles[idx];

                let col = if tx == self.doc.hero.x && ty == self.doc.hero.y {
                    Color::rgb(78, 244, 255)
                } else if (tx, ty) == self.doc.stairs_pos {
                    // Crypt Compass: stairs icon always gleams cleanly on minimap!
                    Color::rgb(208, 122, 255)
                } else if vis && self.doc.enemy_at(tx, ty).is_some() {
                    Color::rgb(248, 72, 82)
                } else if exp && self.doc.chest_at(tx, ty).is_some() {
                    Color::rgb(248, 206, 66)
                } else if vis && self.doc.items.iter().any(|i| i.x == tx && i.y == ty) {
                    Color::rgb(248, 116, 134)
                } else if !exp {
                    continue;
                } else {
                    match tile {
                        Tile::Wall | Tile::Pillar => {
                            if vis {
                                Color::rgb(106, 118, 140)
                            } else {
                                Color::rgb(46, 56, 74)
                            }
                        }
                        Tile::Fountain => Color::rgb(64, 214, 242),
                        Tile::DoorClosed | Tile::DoorOpen => Color::rgb(180, 124, 62),
                        t if t.is_walkable() => {
                            if vis {
                                Color::rgb(74, 70, 68)
                            } else {
                                Color::rgb(24, 32, 46)
                            }
                        }
                        _ => continue,
                    }
                };
                surf.fill_rect(Rect::from_xywh(px, py, 4, 4), col);
            }
        }
    }

    fn draw_dpad_and_skills(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        self.draw_card_frame(surf, CARD_ACTIONS_RECT, p);

        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            554,
            208,
            "MOVE / ATTACK",
            c(p.muted),
            CARD_ACTIONS_RECT,
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            712,
            208,
            "ARCANE SKILLS",
            c(p.muted),
            CARD_ACTIONS_RECT,
        );

        let dpad = [
            (0, 0, "NW", UiTarget::MoveDir(-1, -1)),
            (1, 0, "North", UiTarget::MoveDir(0, -1)),
            (2, 0, "NE", UiTarget::MoveDir(1, -1)),
            (0, 1, "West", UiTarget::MoveDir(-1, 0)),
            (1, 1, "Wait", UiTarget::Wait),
            (2, 1, "East", UiTarget::MoveDir(1, 0)),
            (0, 2, "SW", UiTarget::MoveDir(-1, 1)),
            (1, 2, "South", UiTarget::MoveDir(0, 1)),
            (2, 2, "SE", UiTarget::MoveDir(1, 1)),
        ];
        for (col, row, lbl, tgt) in dpad {
            let cardinal = col == 1 || row == 1;
            self.draw_pill(
                surf,
                layout::dpad_rect(col, row),
                lbl,
                false,
                self.doc.outcome == RunOutcome::Active,
                self.hover == Some(tgt),
                p,
            );
            if cardinal && !matches!(tgt, UiTarget::Wait) {
                // Subtle warm directional border accent
                let r = layout::dpad_rect(col, row);
                if self.hover == Some(tgt) {
                    surf.draw_rounded_outline(r, 4, Color::rgb(248, 204, 72));
                }
            }
        }

        // 3 Tactical Skills
        self.draw_accent_pill(
            surf,
            layout::skill_fireball_rect(),
            "[1] Fireball (5 MP)",
            Color::rgb(178, 66, 26),
            Color::rgb(252, 146, 62),
            self.doc.outcome == RunOutcome::Active && self.doc.hero.mp >= 5,
            self.hover == Some(UiTarget::SkillFireball),
            p,
        );
        let shd_lbl = if self.doc.hero.shield_turns > 0 {
            format!("[2] Shield ({}t ON)", self.doc.hero.shield_turns)
        } else {
            String::from("[2] Iron Shield (4 MP)")
        };
        self.draw_accent_pill(
            surf,
            layout::skill_shield_rect(),
            &shd_lbl,
            Color::rgb(34, 102, 178),
            Color::rgb(94, 206, 255),
            self.doc.outcome == RunOutcome::Active && self.doc.hero.mp >= 4,
            self.hover == Some(UiTarget::SkillShield),
            p,
        );
        self.draw_accent_pill(
            surf,
            layout::skill_dash_rect(),
            "[3] Blink Dash (4 MP)",
            Color::rgb(108, 56, 176),
            Color::rgb(186, 134, 255),
            self.doc.outcome == RunOutcome::Active && self.doc.hero.mp >= 4,
            self.hover == Some(UiTarget::SkillDash),
            p,
        );
    }

    fn draw_gear_and_bag(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        self.draw_card_frame(surf, CARD_GEAR_RECT, p);

        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            554,
            336,
            "EQUIPMENT & PACK",
            c(p.muted),
            CARD_GEAR_RECT,
        );

        let wpn_lbl = format!("W: {} +{}", self.doc.hero.weapon.name, self.doc.hero.weapon.power);
        let arm_lbl = format!("A: {} +{}", self.doc.hero.armor.name, self.doc.hero.armor.power);
        self.draw_pill(
            surf,
            layout::equip_weapon_rect(),
            &wpn_lbl,
            false,
            true,
            self.hover == Some(UiTarget::EquipWeapon),
            p,
        );
        self.draw_pill(
            surf,
            layout::equip_armor_rect(),
            &arm_lbl,
            false,
            true,
            self.hover == Some(UiTarget::EquipArmor),
            p,
        );

        let pot_lbl = format!("Potion ({}) [H]", self.doc.hero.potions);
        let scr_lbl = format!("Scroll ({}) [M]", self.doc.hero.scrolls);
        self.draw_accent_pill(
            surf,
            layout::use_potion_rect(),
            &pot_lbl,
            Color::rgb(164, 42, 62),
            Color::rgb(246, 110, 128),
            self.doc.outcome == RunOutcome::Active && self.doc.hero.potions > 0,
            self.hover == Some(UiTarget::UsePotion),
            p,
        );
        self.draw_accent_pill(
            surf,
            layout::use_scroll_rect(),
            &scr_lbl,
            Color::rgb(42, 86, 168),
            Color::rgb(112, 174, 252),
            self.doc.outcome == RunOutcome::Active && self.doc.hero.scrolls > 0,
            self.hover == Some(UiTarget::UseScroll),
            p,
        );
        self.draw_pill(
            surf,
            layout::interact_rect(),
            "Interact [F]",
            false,
            self.doc.outcome == RunOutcome::Active,
            self.hover == Some(UiTarget::Interact),
            p,
        );

        for i in 0..INV_CAP {
            let lbl = if let Some(item) = self.doc.hero.bag.get(i) {
                item.short_label()
            } else {
                format!("Slot {}", i + 1)
            };
            self.draw_pill(
                surf,
                layout::bag_slot_rect(i),
                &lbl,
                false,
                i < self.doc.hero.bag.len(),
                self.hover == Some(UiTarget::BagSlot(i)),
                p,
            );
        }
    }

    fn draw_info_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        self.draw_card_frame(surf, CARD_INFO_RECT, p);

        self.draw_pill(
            surf,
            layout::tab_nearby_rect(),
            "Nearby",
            self.doc.side_tab == SideTab::Nearby,
            true,
            self.hover == Some(UiTarget::TabNearby),
            p,
        );
        self.draw_pill(
            surf,
            layout::tab_hall_rect(),
            "Hall of Fame",
            self.doc.side_tab == SideTab::Hall,
            true,
            self.hover == Some(UiTarget::TabHall),
            p,
        );
        self.draw_pill(
            surf,
            layout::tab_legend_rect(),
            "Legend",
            self.doc.side_tab == SideTab::Legend,
            true,
            self.hover == Some(UiTarget::TabLegend),
            p,
        );

        match self.doc.side_tab {
            SideTab::Nearby => {
                let entries = self.doc.nearby_entries();
                for row in 0..3 {
                    let rr = layout::info_row_rect(row);
                    if let Some(ent) = entries.get(row) {
                        let selected =
                            ent.enemy_id.is_some() && ent.enemy_id == self.doc.selected_enemy_id;
                        let hovered = self.hover == Some(UiTarget::InfoRow(row));
                        let bg = if selected {
                            Color::rgb(64, 48, 28)
                        } else if hovered {
                            c(p.raised)
                        } else {
                            c(p.inset)
                        };
                        let border = if selected {
                            Color::rgb(248, 204, 72)
                        } else {
                            c(p.line)
                        };
                        surf.fill_rounded_rect(rr, 3, bg);
                        surf.draw_rounded_outline(rr, 3, border);

                        let right_fit = fit_text(Weight::Regular, 12, &ent.detail, 120);
                        let rw = fonts::text_width(Weight::Regular, 12, &right_fit);
                        let left_fit = fit_text(Weight::Bold, 12, &ent.label, rr.width() - rw - 16);
                        fonts::draw_text(
                            surf,
                            &self.font,
                            Weight::Bold,
                            12,
                            rr.left + 6,
                            rr.top + 3,
                            &left_fit,
                            if ent.enemy_id.is_some() {
                                Color::rgb(252, 168, 134)
                            } else {
                                Color::rgb(246, 224, 126)
                            },
                            rr,
                        );
                        fonts::draw_text(
                            surf,
                            &self.font,
                            Weight::Regular,
                            12,
                            rr.right - rw - 6,
                            rr.top + 3,
                            &right_fit,
                            c(p.muted),
                            rr,
                        );
                    }
                }
            }
            SideTab::Hall => {
                if self.doc.hall.is_empty() {
                    let rr = layout::info_row_rect(0);
                    let txt = fit_text(
                        Weight::Regular,
                        12,
                        "No recorded runs yet — finish a run for Top 5!",
                        rr.width() - 8,
                    );
                    fonts::draw_text(
                        surf,
                        &self.font,
                        Weight::Regular,
                        12,
                        rr.left + 4,
                        rr.top + 4,
                        &txt,
                        c(p.muted),
                        rr,
                    );
                } else {
                    for (row, ent) in self.doc.hall.iter().take(MAX_HALL).enumerate() {
                        let rr = layout::hall_row_rect(row);
                        let hovered = self.hover == Some(UiTarget::InfoRow(row));
                        if hovered {
                            surf.fill_rect(rr, c(p.raised));
                        }
                        let line = format!(
                            "#{} {} Sc:{} D{} LV{} {}g (#{})",
                            row + 1,
                            if ent.victory { "WIN" } else { "RIP" },
                            ent.score,
                            ent.depth,
                            ent.level,
                            ent.gold,
                            ent.seed
                        );
                        let fitted = fit_text(Weight::Regular, 12, &line, rr.width() - 6);
                        fonts::draw_text(
                            surf,
                            &self.font,
                            Weight::Regular,
                            12,
                            rr.left + 3,
                            rr.top - 1,
                            &fitted,
                            if ent.victory {
                                Color::rgb(112, 242, 174)
                            } else {
                                c(p.text)
                            },
                            rr,
                        );
                    }
                }
            }
            SideTab::Legend => {
                let lines = [
                    "Move: WASD / Arrows / QEZC | Wait: Space / .",
                    "Skills: [1] Fireball  [2] Shield  [3] Blink Dash",
                    "Items: [H] Potion  [M] Scroll  [F] Open  [X] Auto",
                ];
                for (row, txt) in lines.iter().enumerate() {
                    let rr = layout::info_row_rect(row);
                    let fitted = fit_text(Weight::Regular, 12, txt, rr.width() - 8);
                    fonts::draw_text(
                        surf,
                        &self.font,
                        Weight::Regular,
                        12,
                        rr.left + 4,
                        rr.top + 3,
                        &fitted,
                        c(p.text),
                        rr,
                    );
                }
            }
        }
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(Rect::new(0, STATUS_RECT.top, WIN_W, STATUS_RECT.top + 1), c(p.line));
        let line = format!(
            "Seed {} | Depth {}/{} | Turn {} | Pos ({},{}) | Score {} | {}",
            self.doc.seed,
            self.doc.depth,
            MAX_DEPTH,
            self.doc.turn,
            self.doc.hero.x,
            self.doc.hero.y,
            self.doc.score,
            self.doc.status
        );
        let fitted = fit_text(Weight::Regular, 12, &line, WIN_W - 16);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            8,
            STATUS_RECT.top + 5,
            &fitted,
            c(p.text),
            STATUS_RECT,
        );
    }
}

pub fn run_main(_args: &[u8]) -> i32 {
    let Ok(mut client) =
        GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
    else {
        return 1;
    };
    let Ok(mut win) = client.create_window(
        WIN_X,
        WIN_Y,
        WIN_W as u32,
        WIN_H as u32,
        WS_VISIBLE,
        0,
        "RogueCrypt",
    ) else {
        return 2;
    };

    // Heap-boxed state guarantees 64 KiB bare-metal user stack safety
    let mut app = Box::new(App::new());
    app.draw(&mut client, &mut win, true);
    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
    let mut last_win_pos = (win.x, win.y);

    loop {
        let mut redraw = false;
        let mut publish = false;

        for ev in client.drain_events() {
            client.apply_event_to_window(&mut win, &ev);
            if client.handle_caption_minimize(&win, &ev, false) {
                continue;
            }
            match ev {
                UiEvent::Disconnected => return 0,
                UiEvent::CloseRequest(_) => {
                    app.log_exit(&mut client, win.wid, "close_request");
                    let _ = client.destroy_window(win.wid);
                    return 0;
                }
                UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                    if !win.focused {
                        app.win_drag = None;
                    }
                    redraw = true;
                    publish = true;
                }
                UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                    if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                        app.log_exit(&mut client, win.wid, "alt_f4");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    if app.handle_key(k.vk, k.modifiers, k.input) {
                        redraw = true;
                        publish = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    let ts = now_ms();
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut log = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("roguecrypt"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log,
                        ts,
                        Some(&pre_tree),
                        |nid, action| {
                            let app_ref = &mut *app;
                            semantic::handle_semantic_act(
                                &mut app_ref.doc,
                                &mut app_ref.fs,
                                nid,
                                action,
                            )
                        },
                    );
                    let domain_log = core::mem::replace(&mut app.doc.sem_log, log);
                    semantic::merge_semantic_log(&mut app.doc.sem_log, &domain_log);
                    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
                    if mutated {
                        redraw = true;
                        publish = true;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN => {
                        if (p.buttons & MK_LBUTTON) != 0 {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            match layout::hit_ui(p.x, p.y, app.doc.side_tab) {
                                Some(UiTarget::Viewport) => {
                                    app.doc.focus = FocusField::None;
                                    if let Some((tx, ty)) = layout::screen_to_tile(p.x, p.y) {
                                        app.doc.click_map_tile(tx, ty);
                                        app.doc.sem_log.log_human(
                                            now_ms(),
                                            NID_DUNGEON_MAP,
                                            "tile.click",
                                            &format!("({tx},{ty})"),
                                            &app.doc.status,
                                        );
                                        app.sync_hall();
                                        redraw = true;
                                        publish = true;
                                    }
                                }
                                Some(target) => {
                                    app.handle_ui_click(target);
                                    redraw = true;
                                    publish = true;
                                }
                                None => {
                                    app.doc.focus = FocusField::None;
                                    redraw = true;
                                }
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_MOVE => {
                        if let Some((dx, dy)) = app.win_drag {
                            let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                            if (nx, ny) != (win.x, win.y) {
                                let _ = client.move_window(&mut win, nx, ny);
                            }
                        } else {
                            let nt = layout::screen_to_tile(p.x, p.y);
                            if nt != app.hover_tile {
                                app.hover_tile = nt;
                                redraw = true;
                            }
                            let nh = layout::hit_ui(p.x, p.y, app.doc.side_tab);
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        if LOG_RECT.contains_point(p.x, p.y) && p.wheel != 0 {
                            let delta = if p.wheel > 0 { 1 } else { -1 };
                            app.doc.scroll_log(delta, 4);
                            app.doc.sem_log.log_human(
                                now_ms(),
                                NID_LOG_SCROLL,
                                "wheel.scroll",
                                "Combat Log",
                                &format!("scroll={}", app.doc.log_scroll),
                            );
                            redraw = true;
                            publish = true;
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if redraw {
            app.draw(&mut client, &mut win, publish);
            last_win_pos = (win.x, win.y);
        } else if (win.x, win.y) != last_win_pos {
            app.publish_semantic(&mut client, &win);
            last_win_pos = (win.x, win.y);
        }
        let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);

        client.maybe_send_idle_ack(win.pending_commit);
        if client.is_disconnected() || client.wait_forever().is_err() {
            return 0;
        }
    }
}
