//! RogueCrypt — Tactical Turn-Based Roguelike RPG Engine (`GameDoc`).
//! 100% pure integer (`#![deny(clippy::float_arithmetic)]`), deterministic,
//! built for both human desktop play and autonomous LLM semantic gameplay.

use alloc::{format, string::String, vec, vec::Vec};
use app_semantic::SemanticLogger;

use crate::dungeon::{bfs_distances, generate_level};
use crate::fov::{compute_fov, has_los, FOV_RADIUS};
use crate::model::{
    chebyshev, in_bounds, manhattan, map_idx, Chest, Enemy, EnemyKind, FocusField, FxKind,
    GroundItem, HallEntry, Hero, Item, ItemKind, LogEntry, LogKind, RunOutcome, SideTab, Tile,
    TileFx, Xorshift32, INV_CAP, MAP_H, MAP_LEN, MAP_W, MAX_DEPTH, MAX_HALL, MAX_LOG,
    SHOWCASE_SEED,
};

#[derive(Debug, Clone)]
pub struct NearbyEntry {
    pub label: String,
    pub detail: String,
    pub x: i32,
    pub y: i32,
    pub enemy_id: Option<u32>,
}

pub struct GameDoc {
    pub seed: u32,
    pub seed_input: String,
    pub depth: u8,
    pub turn: u32,
    pub score: i32,
    pub kills: u32,
    pub outcome: RunOutcome,
    pub rng: Xorshift32,
    pub next_enemy_id: u32,

    pub tiles: Vec<Tile>,
    pub visible: Vec<bool>,
    pub explored: Vec<bool>,
    pub light: Vec<u8>,

    pub hero: Hero,
    pub stairs_pos: (i32, i32),
    pub enemies: Vec<Enemy>,
    pub items: Vec<GroundItem>,
    pub chests: Vec<Chest>,

    pub selected_enemy_id: Option<u32>,
    pub fx: Vec<TileFx>,
    pub logs: Vec<LogEntry>,
    pub log_scroll: usize,
    pub hall: Vec<HallEntry>,
    pub hall_recorded: bool,

    pub torch_glow: bool,
    pub show_grid: bool,
    pub side_tab: SideTab,
    pub focus: FocusField,
    pub status: String,
    pub sem_log: SemanticLogger,
}

impl GameDoc {
    pub fn new() -> Self {
        let mut doc = Self {
            seed: SHOWCASE_SEED,
            seed_input: format!("{}", SHOWCASE_SEED),
            depth: 1,
            turn: 0,
            score: 0,
            kills: 0,
            outcome: RunOutcome::Active,
            rng: Xorshift32::new(SHOWCASE_SEED),
            next_enemy_id: 1,
            tiles: vec![Tile::Void; MAP_LEN],
            visible: vec![false; MAP_LEN],
            explored: vec![false; MAP_LEN],
            light: vec![0; MAP_LEN],
            hero: Hero::new(7, 10),
            stairs_pos: (26, 15),
            enemies: Vec::new(),
            items: Vec::new(),
            chests: Vec::new(),
            selected_enemy_id: None,
            fx: Vec::new(),
            logs: Vec::new(),
            log_scroll: 0,
            hall: Vec::new(),
            hall_recorded: false,
            torch_glow: true,
            show_grid: false,
            side_tab: SideTab::Nearby,
            focus: FocusField::None,
            status: String::new(),
            sem_log: SemanticLogger::new("roguecrypt"),
        };
        doc.start_new_run(SHOWCASE_SEED);
        doc
    }

    pub fn start_new_run(&mut self, seed: u32) {
        let seed = if seed == 0 { 1 } else { seed };
        self.seed = seed;
        self.seed_input = format!("{}", seed);
        self.depth = 1;
        self.turn = 0;
        self.score = 0;
        self.kills = 0;
        self.outcome = RunOutcome::Active;
        self.rng = Xorshift32::new(seed ^ 0x51F3_A21B);
        self.next_enemy_id = 1;
        self.logs.clear();
        self.log_scroll = 0;
        self.fx.clear();
        self.hall_recorded = false;
        self.focus = FocusField::None;

        let level = generate_level(self.seed, 1, &mut self.next_enemy_id);
        self.hero = Hero::new(level.hero_start.0, level.hero_start.1);
        self.apply_level(level);

        if seed == SHOWCASE_SEED {
            self.push_log(
                LogKind::Info,
                "Welcome to RogueCrypt! Torchlight reveals the Depth 1 Crypt Chamber.",
            );
            self.push_log(
                LogKind::Loot,
                "Gleaming Gold Chest (E-NE), Health Potion (SW) & Healing Fountain (W) nearby.",
            );
            self.push_log(
                LogKind::Combat,
                "Goblin Scout and Crypt Skeleton prowl nearby — bump to attack or cast [1] Fireball!",
            );
            self.status = String::from("Depth 1 Crypt Showcase ready — WASD/Arrows to move, 1-3 Skills");
        } else {
            self.push_log(
                LogKind::Info,
                &format!("Descended into Crypt Seed {} — Depth 1/{}.", self.seed, MAX_DEPTH),
            );
            self.status = format!("New run started (Seed {})", self.seed);
        }
    }

    fn apply_level(&mut self, level: crate::dungeon::GeneratedLevel) {
        self.tiles = level.tiles;
        self.stairs_pos = level.stairs_pos;
        self.enemies = level.enemies;
        self.items = level.items;
        self.chests = level.chests;
        self.hero.x = level.hero_start.0;
        self.hero.y = level.hero_start.1;
        for i in 0..MAP_LEN {
            self.visible[i] = false;
            self.explored[i] = false;
            self.light[i] = 0;
        }
        self.recompute_fov();
        self.refresh_selected_target();
    }

    pub fn recompute_fov(&mut self) {
        compute_fov(
            &self.tiles,
            self.hero.x,
            self.hero.y,
            self.turn,
            &mut self.visible,
            &mut self.explored,
            &mut self.light,
        );
    }

    pub fn push_log(&mut self, kind: LogKind, msg: &str) {
        self.logs.push(LogEntry {
            turn: self.turn,
            kind,
            text: String::from(msg),
        });
        if self.logs.len() > MAX_LOG {
            let overflow = self.logs.len() - MAX_LOG;
            self.logs.drain(0..overflow);
        }
        self.log_scroll = 0;
    }

    pub fn max_log_scroll(&self, visible_rows: usize) -> usize {
        self.logs.len().saturating_sub(visible_rows)
    }

    /// Scroll combat log history (`delta > 0` = scroll up toward older lines, `delta < 0` = down toward latest).
    pub fn scroll_log(&mut self, delta: i32, visible_rows: usize) -> bool {
        let max_s = self.max_log_scroll(visible_rows);
        let prev = self.log_scroll.min(max_s);
        let next = if delta >= 0 {
            prev.saturating_add(delta as usize).min(max_s)
        } else {
            prev.saturating_sub((-delta) as usize)
        };
        self.log_scroll = next;
        self.status = format!("Combat log scroll {}/{}", self.log_scroll, max_s);
        true
    }

    pub fn visible_log_slice(&self, visible_rows: usize) -> &[LogEntry] {
        let len = self.logs.len();
        let max_s = len.saturating_sub(visible_rows);
        let offset = self.log_scroll.min(max_s);
        let end = len.saturating_sub(offset);
        let start = end.saturating_sub(visible_rows);
        &self.logs[start..end]
    }

    pub fn is_visible(&self, x: i32, y: i32) -> bool {
        in_bounds(x, y) && self.visible[map_idx(x, y)]
    }

    pub fn is_explored(&self, x: i32, y: i32) -> bool {
        in_bounds(x, y) && self.explored[map_idx(x, y)]
    }

    pub fn enemy_at(&self, x: i32, y: i32) -> Option<usize> {
        self.enemies.iter().position(|e| e.alive() && e.x == x && e.y == y)
    }

    pub fn chest_at(&self, x: i32, y: i32) -> Option<usize> {
        self.chests.iter().position(|c| !c.opened && c.x == x && c.y == y)
    }

    pub fn visible_enemies(&self) -> Vec<&Enemy> {
        let mut out: Vec<&Enemy> = self
            .enemies
            .iter()
            .filter(|e| e.alive() && self.is_visible(e.x, e.y))
            .collect();
        out.sort_by_key(|e| (manhattan(self.hero.x, self.hero.y, e.x, e.y), e.id));
        out
    }

    pub fn refresh_selected_target(&mut self) {
        if let Some(tid) = self.selected_enemy_id {
            if self
                .enemies
                .iter()
                .any(|e| e.id == tid && e.alive() && self.is_visible(e.x, e.y))
            {
                return;
            }
        }
        self.selected_enemy_id = self.visible_enemies().first().map(|e| e.id);
    }

    pub fn cycle_target(&mut self) -> bool {
        self.cycle_target_dir(false)
    }

    pub fn cycle_target_dir(&mut self, reverse: bool) -> bool {
        let vis: Vec<u32> = self.visible_enemies().into_iter().map(|e| e.id).collect();
        if vis.is_empty() {
            self.selected_enemy_id = None;
            self.status = String::from("No visible enemies to target");
            return true;
        }
        let next_id = match self.selected_enemy_id.and_then(|id| vis.iter().position(|&v| v == id)) {
            Some(pos) => {
                if reverse {
                    vis[(pos + vis.len() - 1) % vis.len()]
                } else {
                    vis[(pos + 1) % vis.len()]
                }
            }
            None => vis[0],
        };
        self.selected_enemy_id = Some(next_id);
        if let Some(e) = self.enemies.iter().find(|e| e.id == next_id) {
            self.status = format!("Targeted {} ({}/{}) at ({},{})", e.kind.name(), e.hp, e.max_hp, e.x, e.y);
        }
        true
    }

    /// Attack an adjacent enemy (in optional direction, or auto-pick closest adjacent enemy).
    pub fn attack_adjacent_or_dir(&mut self, dir: Option<(i32, i32)>) -> bool {
        if self.outcome != RunOutcome::Active {
            self.status = String::from("Run finished — click New Run to play again!");
            return false;
        }
        if let Some((dx, dy)) = dir {
            return self.step_dir(dx, dy);
        }
        let hx = self.hero.x;
        let hy = self.hero.y;
        let adj = self
            .enemies
            .iter()
            .filter(|e| e.alive() && chebyshev(hx, hy, e.x, e.y) == 1)
            .min_by_key(|e| (if self.selected_enemy_id == Some(e.id) { 0 } else { 1 }, e.hp, e.id))
            .map(|e| (e.x - hx, e.y - hy));
        if let Some((dx, dy)) = adj {
            self.step_dir(dx, dy)
        } else {
            self.status = String::from("No adjacent enemy to attack (move closer or cast Fireball)");
            false
        }
    }

    pub fn select_enemy(&mut self, eid: u32) -> bool {
        if let Some(e) = self
            .enemies
            .iter()
            .find(|e| e.id == eid && e.alive() && self.is_visible(e.x, e.y))
        {
            self.selected_enemy_id = Some(eid);
            self.status = format!("Locked target: {} ({}/{})", e.kind.name(), e.hp, e.max_hp);
            return true;
        }
        false
    }

    /// Generate a fresh deterministic next seed or apply edited seed text.
    pub fn apply_or_roll_seed(&mut self) -> bool {
        let parsed = parse_seed_str(&self.seed_input);
        let new_seed = match parsed {
            Some(s) if s != self.seed => s,
            _ => {
                // Roll a fresh clean 5-digit seed from current seed
                let mut r = Xorshift32::new(self.seed.wrapping_add(self.turn).wrapping_add(17));
                10_000 + (r.next_u32() % 89_999)
            }
        };
        self.start_new_run(new_seed);
        true
    }

    pub fn set_seed_text(&mut self, text: &str) -> bool {
        let cleaned: String = text
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == 'x' || *c == 'X')
            .take(12)
            .collect();
        self.seed_input = cleaned;
        if let Some(s) = parse_seed_str(&self.seed_input) {
            self.status = format!("Seed set to {} (click New Seed to start)", s);
        } else {
            self.status = String::from("Enter numeric or hex seed");
        }
        true
    }

    // ========================================================================
    // Core Player Actions
    // ========================================================================

    pub fn step_dir(&mut self, dx: i32, dy: i32) -> bool {
        if self.outcome != RunOutcome::Active {
            self.status = String::from("Run finished — click New Run to play again!");
            return false;
        }
        let dx = dx.clamp(-1, 1);
        let dy = dy.clamp(-1, 1);
        if dx == 0 && dy == 0 {
            return self.wait_turn();
        }

        self.hero.facing_dx = dx;
        self.hero.facing_dy = dy;
        self.fx.clear();

        let nx = self.hero.x + dx;
        let ny = self.hero.y + dy;
        if !in_bounds(nx, ny) {
            self.status = String::from("Blocked by crypt boundary");
            return false;
        }

        // 1. Bump-to-attack melee combat
        if let Some(ei) = self.enemy_at(nx, ny) {
            self.melee_attack(ei);
            self.end_player_turn();
            return true;
        }

        // 2. Bump to open unopened treasure chest
        if let Some(ci) = self.chest_at(nx, ny) {
            self.open_chest(ci);
            self.end_player_turn();
            return true;
        }

        // 3. Tile interactions / movement
        let tile = self.tiles[map_idx(nx, ny)];
        match tile {
            Tile::DoorClosed => {
                self.tiles[map_idx(nx, ny)] = Tile::DoorOpen;
                self.push_log(LogKind::Info, "You push open the iron-bound oak door.");
                self.status = String::from("Opened door");
                self.end_player_turn();
                true
            }
            Tile::Fountain => {
                self.drink_fountain(nx, ny);
                self.end_player_turn();
                true
            }
            t if t.is_walkable() => {
                self.hero.x = nx;
                self.hero.y = ny;
                self.pickup_items_here();
                self.check_tile_step(nx, ny);
                self.end_player_turn();
                true
            }
            Tile::Pillar => {
                self.status = String::from("A carved stone pillar blocks your path");
                false
            }
            _ => {
                self.status = String::from("Solid stone wall blocks your path");
                false
            }
        }
    }

    pub fn wait_turn(&mut self) -> bool {
        if self.outcome != RunOutcome::Active {
            self.status = String::from("Run finished — click New Run to play again!");
            return false;
        }
        self.fx.clear();
        let enemy_adj = self
            .enemies
            .iter()
            .any(|e| e.alive() && chebyshev(self.hero.x, self.hero.y, e.x, e.y) <= 1);
        if !enemy_adj {
            let hp_gain = (self.hero.max_hp - self.hero.hp).min(2);
            let mp_gain = (self.hero.max_mp - self.hero.mp).min(2);
            self.hero.hp += hp_gain;
            self.hero.mp += mp_gain;
            if hp_gain > 0 || mp_gain > 0 {
                self.status = format!("Rested (+{} HP, +{} MP)", hp_gain, mp_gain);
            } else {
                self.status = String::from("Waited 1 turn");
            }
        } else {
            let mp_gain = (self.hero.max_mp - self.hero.mp).min(1);
            self.hero.mp += mp_gain;
            self.status = String::from("Held ground (enemy adjacent!)");
        }
        self.end_player_turn();
        true
    }

    fn melee_attack(&mut self, enemy_idx: usize) {
        let roll = self.rng.range_i32(0, 2);
        let crit = self.rng.chance(15);
        let def = self.enemies[enemy_idx].def;
        let mut dmg = (self.hero.total_atk() + roll - def).max(1);
        if crit {
            dmg = (dmg * 3) / 2;
        }
        let ex = self.enemies[enemy_idx].x;
        let ey = self.enemies[enemy_idx].y;
        let eid = self.enemies[enemy_idx].id;
        let ename = self.enemies[enemy_idx].kind.name();
        self.selected_enemy_id = Some(eid);

        self.enemies[enemy_idx].hp = (self.enemies[enemy_idx].hp - dmg).max(0);
        self.enemies[enemy_idx].alerted = true;
        self.enemies[enemy_idx].last_seen_x = self.hero.x;
        self.enemies[enemy_idx].last_seen_y = self.hero.y;
        self.fx.push(TileFx {
            x: ex,
            y: ey,
            kind: FxKind::Slash,
        });

        if !self.enemies[enemy_idx].alive() {
            self.on_enemy_slain(enemy_idx, dmg, crit);
        } else {
            let rem = self.enemies[enemy_idx].hp;
            let max = self.enemies[enemy_idx].max_hp;
            let msg = if crit {
                format!("CRIT! You strike {} for {} dmg ({}/{})!", ename, dmg, rem, max)
            } else {
                format!("You strike {} for {} dmg ({}/{}).", ename, dmg, rem, max)
            };
            self.push_log(LogKind::Combat, &msg);
            self.status = msg;
        }
    }

    fn on_enemy_slain(&mut self, enemy_idx: usize, dmg: i32, crit: bool) {
        let e = self.enemies[enemy_idx].clone();
        let ename = e.kind.name();
        self.kills += 1;
        self.score += e.xp_value * 4;
        let prefix = if crit { "CRIT! " } else { "" };
        self.push_log(
            LogKind::Combat,
            &format!("{}You slay {} ({} dmg) +{} XP!", prefix, ename, dmg, e.xp_value),
        );
        self.status = format!("Slain {} (+{} XP)", ename, e.xp_value);

        // Award XP & check Level Up
        self.gain_xp(e.xp_value);

        // Boss kill milestone or loot drop
        if e.kind == EnemyKind::CryptLord {
            self.score += 300;
            self.push_log(
                LogKind::Boss,
                "THE CRYPT LORD FALLS! Step onto the Crypt Altar (>) and Descend to claim Victory!",
            );
            self.status = String::from("Crypt Lord defeated! Claim the Crypt Altar (>)!");
        } else if self.rng.chance(38) {
            let drop = if self.rng.chance(60) {
                Item::gold(8 + (self.depth as i32) * 6)
            } else if self.rng.chance(65) {
                Item::health_potion()
            } else {
                Item::mana_scroll()
            };
            self.items.push(GroundItem {
                x: e.x,
                y: e.y,
                item: drop,
            });
        }
    }

    fn gain_xp(&mut self, amount: i32) {
        self.hero.xp += amount;
        while self.hero.xp >= self.hero.xp_next {
            self.hero.xp -= self.hero.xp_next;
            self.hero.level += 1;
            self.hero.xp_next = self.hero.level * 25 + 15;
            self.hero.max_hp += 8;
            self.hero.max_mp += 4;
            self.hero.base_atk += 2;
            self.hero.base_def += 1;
            self.hero.hp = (self.hero.hp + 14).min(self.hero.max_hp);
            self.hero.mp = (self.hero.mp + 8).min(self.hero.max_mp);
            self.score += 75;
            self.fx.push(TileFx {
                x: self.hero.x,
                y: self.hero.y,
                kind: FxKind::Heal,
            });
            self.push_log(
                LogKind::LevelUp,
                &format!(
                    "LEVEL UP! Now LV{} (+8 MaxHP, +4 MaxMP, +2 ATK, +1 DEF)!",
                    self.hero.level
                ),
            );
        }
    }

    fn open_chest(&mut self, ci: usize) {
        self.chests[ci].opened = true;
        let gold = self.chests[ci].gold;
        let loot = self.chests[ci].loot.clone();
        self.hero.gold += gold;
        self.score += gold * 2;
        let loot_desc = self.acquire_item(loot);
        let msg = format!("Opened Gold Chest: +{}g and {}!", gold, loot_desc);
        self.push_log(LogKind::Loot, &msg);
        self.status = msg;
    }

    fn drink_fountain(&mut self, fx: i32, fy: i32) {
        self.tiles[map_idx(fx, fy)] = Tile::FountainDry;
        let hp_heal = (self.hero.max_hp / 2).max(12);
        self.hero.hp = (self.hero.hp + hp_heal).min(self.hero.max_hp);
        self.hero.mp = self.hero.max_mp;
        self.fx.push(TileFx {
            x: self.hero.x,
            y: self.hero.y,
            kind: FxKind::Heal,
        });
        let msg = format!("Drank from Healing Fountain! HP {}/{}, MP full.", self.hero.hp, self.hero.max_hp);
        self.push_log(LogKind::Magic, &msg);
        self.status = msg;
    }

    fn acquire_item(&mut self, item: Item) -> String {
        match item.kind {
            ItemKind::Gold => {
                self.hero.gold += item.power;
                self.score += item.power;
                format!("{}g", item.power)
            }
            ItemKind::HealthPotion => {
                self.hero.potions += 1;
                String::from("Health Potion")
            }
            ItemKind::ManaScroll => {
                self.hero.scrolls += 1;
                String::from("Mana Scroll")
            }
            ItemKind::Weapon => {
                let desc = format!("{} (+{} ATK)", item.name, item.power);
                if item.power > self.hero.weapon.power {
                    let old = core::mem::replace(&mut self.hero.weapon, item);
                    if self.hero.bag.len() < INV_CAP {
                        self.hero.bag.push(old);
                    }
                    format!("equipped {}", desc)
                } else if self.hero.bag.len() < INV_CAP {
                    self.hero.bag.push(item);
                    format!("stowed {}", desc)
                } else {
                    self.hero.gold += 15;
                    format!("{} (sold +15g)", desc)
                }
            }
            ItemKind::Armor => {
                let desc = format!("{} (+{} DEF)", item.name, item.power);
                if item.power > self.hero.armor.power {
                    let old = core::mem::replace(&mut self.hero.armor, item);
                    if self.hero.bag.len() < INV_CAP {
                        self.hero.bag.push(old);
                    }
                    format!("equipped {}", desc)
                } else if self.hero.bag.len() < INV_CAP {
                    self.hero.bag.push(item);
                    format!("stowed {}", desc)
                } else {
                    self.hero.gold += 15;
                    format!("{} (sold +15g)", desc)
                }
            }
        }
    }

    fn pickup_items_here(&mut self) {
        let hx = self.hero.x;
        let hy = self.hero.y;
        let mut collected: Vec<Item> = Vec::new();
        self.items.retain(|gi| {
            if gi.x == hx && gi.y == hy {
                collected.push(gi.item.clone());
                false
            } else {
                true
            }
        });
        for item in collected {
            let desc = self.acquire_item(item);
            let msg = format!("Picked up {}!", desc);
            self.push_log(LogKind::Loot, &msg);
            self.status = msg;
        }
    }

    fn check_tile_step(&mut self, x: i32, y: i32) {
        let idx = map_idx(x, y);
        match self.tiles[idx] {
            Tile::TrapArmed => {
                self.tiles[idx] = Tile::TrapSprung;
                let raw = 5 + (self.depth as i32) * 2;
                let dmg = (raw - self.hero.total_def() / 2).max(2);
                self.hero.hp = (self.hero.hp - dmg).max(0);
                self.fx.push(TileFx {
                    x,
                    y,
                    kind: FxKind::Slash,
                });
                let msg = format!("CLICK! Spike trap springs for {} dmg!", dmg);
                self.push_log(LogKind::Damage, &msg);
                self.status = msg;
            }
            Tile::StairsDown => {
                let msg = if self.depth < MAX_DEPTH {
                    format!("Standing on Downstairs Portal (>). Descend to Depth {}!", self.depth + 1)
                } else {
                    String::from("Standing on the Crypt Altar (>). Claim Victory!")
                };
                self.push_log(LogKind::Magic, &msg);
                self.status = msg;
            }
            _ => {}
        }
    }

    // ========================================================================
    // 3 Tactical Skills (Fireball, Iron Shield, Blink Step)
    // ========================================================================

    pub fn cast_fireball(&mut self) -> bool {
        const COST: i32 = 5;
        if self.outcome != RunOutcome::Active {
            return false;
        }
        if self.hero.mp < COST {
            self.status = format!("Not enough MP for Fireball ({}/{} MP)", self.hero.mp, COST);
            return false;
        }

        self.refresh_selected_target();
        // Pick locked visible target within range 6, else nearest visible enemy within range 6
        let target_pos = self
            .selected_enemy_id
            .and_then(|tid| {
                self.enemies.iter().find(|e| {
                    e.id == tid
                        && e.alive()
                        && self.is_visible(e.x, e.y)
                        && chebyshev(self.hero.x, self.hero.y, e.x, e.y) <= 6
                })
            })
            .or_else(|| {
                self.visible_enemies()
                    .into_iter()
                    .find(|e| chebyshev(self.hero.x, self.hero.y, e.x, e.y) <= 6)
            })
            .map(|e| (e.x, e.y));

        let (tx, ty) = match target_pos {
            Some(pos) => pos,
            None => {
                // Cast 3 tiles forward in facing direction if open
                let mut bx = self.hero.x;
                let mut by = self.hero.y;
                for _ in 0..3 {
                    let nx = bx + self.hero.facing_dx;
                    let ny = by + self.hero.facing_dy;
                    if !in_bounds(nx, ny) || self.tiles[map_idx(nx, ny)].is_opaque() {
                        break;
                    }
                    bx = nx;
                    by = ny;
                }
                if (bx, by) == (self.hero.x, self.hero.y) {
                    self.status = String::from("No enemy in Fireball range (6 tiles)");
                    return false;
                }
                (bx, by)
            }
        };

        self.hero.mp -= COST;
        self.fx.clear();

        let direct_dmg = 11 + self.hero.level * 2;
        let splash_dmg = 6 + self.hero.level;

        for dy in -1..=1 {
            for dx in -1..=1 {
                let fx = tx + dx;
                let fy = ty + dy;
                if in_bounds(fx, fy) && !self.tiles[map_idx(fx, fy)].is_opaque() {
                    self.fx.push(TileFx {
                        x: fx,
                        y: fy,
                        kind: FxKind::Fire,
                    });
                }
            }
        }

        let mut hit_count = 0usize;
        let mut slain_indices: Vec<(usize, i32)> = Vec::new();
        for i in 0..self.enemies.len() {
            if !self.enemies[i].alive() {
                continue;
            }
            let d = chebyshev(tx, ty, self.enemies[i].x, self.enemies[i].y);
            if d <= 1 {
                let dmg = if d == 0 { direct_dmg } else { splash_dmg };
                self.enemies[i].hp = (self.enemies[i].hp - dmg).max(0);
                self.enemies[i].alerted = true;
                self.enemies[i].last_seen_x = self.hero.x;
                self.enemies[i].last_seen_y = self.hero.y;
                hit_count += 1;
                if !self.enemies[i].alive() {
                    slain_indices.push((i, dmg));
                }
            }
        }

        if hit_count == 0 {
            self.push_log(LogKind::Magic, &format!("Fireball scorches ({},{})!", tx, ty));
            self.status = format!("Fireball exploded at ({},{})", tx, ty);
        } else {
            let msg = format!(
                "FIREBALL! Blasted {} foe(s) at ({},{}) for {} dmg!",
                hit_count, tx, ty, direct_dmg
            );
            self.push_log(LogKind::Magic, &msg);
            self.status = msg;
            for (ei, dmg) in slain_indices {
                self.on_enemy_slain(ei, dmg, false);
            }
        }

        self.end_player_turn();
        true
    }

    pub fn cast_iron_shield(&mut self) -> bool {
        const COST: i32 = 4;
        if self.outcome != RunOutcome::Active {
            return false;
        }
        if self.hero.mp < COST {
            self.status = format!("Not enough MP for Iron Shield ({}/{} MP)", self.hero.mp, COST);
            return false;
        }
        self.hero.mp -= COST;
        self.hero.shield_turns = 6;
        self.fx.clear();
        self.fx.push(TileFx {
            x: self.hero.x,
            y: self.hero.y,
            kind: FxKind::Shield,
        });
        let msg = String::from("IRON SHIELD raised! +4 DEF and reflects 2 dmg for 6 turns.");
        self.push_log(LogKind::Magic, &msg);
        self.status = String::from("Iron Shield active (+4 DEF, 6t)");
        self.end_player_turn();
        true
    }

    pub fn cast_blink_step(&mut self) -> bool {
        const COST: i32 = 4;
        if self.outcome != RunOutcome::Active {
            return false;
        }
        if self.hero.mp < COST {
            self.status = format!("Not enough MP for Blink Step ({}/{} MP)", self.hero.mp, COST);
            return false;
        }

        // Try dashing up to 3 tiles in facing direction (vaults cleanly over traps!)
        let mut dest = None;
        let mut trail: Vec<(i32, i32)> = Vec::new();
        for step in 1..=3 {
            let nx = self.hero.x + self.hero.facing_dx * step;
            let ny = self.hero.y + self.hero.facing_dy * step;
            if !in_bounds(nx, ny) {
                break;
            }
            let t = self.tiles[map_idx(nx, ny)];
            if !t.is_walkable() {
                break;
            }
            if self.enemy_at(nx, ny).is_none() && self.chest_at(nx, ny).is_none() {
                dest = Some((nx, ny));
                trail.push((nx, ny));
            }
        }

        // Fallback: leap to an open visible tile 2..=3 tiles away maximizing distance from enemies
        if dest.is_none() {
            let mut best: Option<((i32, i32), i32)> = None;
            for dy in -3i32..=3i32 {
                for dx in -3i32..=3i32 {
                    let dist = dx.abs().max(dy.abs());
                    if dist < 2 || dist > 3 {
                        continue;
                    }
                    let nx = self.hero.x + dx;
                    let ny = self.hero.y + dy;
                    if !in_bounds(nx, ny) || !self.is_visible(nx, ny) {
                        continue;
                    }
                    let t = self.tiles[map_idx(nx, ny)];
                    if !t.is_walkable() || t == Tile::TrapArmed {
                        continue;
                    }
                    if self.enemy_at(nx, ny).is_some() || self.chest_at(nx, ny).is_some() {
                        continue;
                    }
                    let min_enemy_d = self
                        .enemies
                        .iter()
                        .filter(|e| e.alive())
                        .map(|e| manhattan(nx, ny, e.x, e.y))
                        .min()
                        .unwrap_or(10);
                    let score = min_enemy_d * 4 + dist;
                    if best.map(|(_, bs)| score > bs).unwrap_or(true) {
                        best = Some(((nx, ny), score));
                    }
                }
            }
            if let Some((pos, _)) = best {
                dest = Some(pos);
                trail.push(pos);
            }
        }

        let Some((dx_pos, dy_pos)) = dest else {
            self.status = String::from("No open tile for Blink Step");
            return false;
        };

        self.hero.mp -= COST;
        self.fx.clear();
        self.fx.push(TileFx {
            x: self.hero.x,
            y: self.hero.y,
            kind: FxKind::Blink,
        });
        for (tx, ty) in trail {
            self.fx.push(TileFx {
                x: tx,
                y: ty,
                kind: FxKind::Blink,
            });
        }
        self.hero.x = dx_pos;
        self.hero.y = dy_pos;
        self.pickup_items_here();
        let msg = format!("BLINK STEP! Dashed cleanly to ({},{}).", dx_pos, dy_pos);
        self.push_log(LogKind::Magic, &msg);
        self.status = msg;
        self.end_player_turn();
        true
    }

    // ========================================================================
    // Consumables, Inventory, Interaction, Descend & Auto-Explore
    // ========================================================================

    pub fn use_potion(&mut self) -> bool {
        if self.outcome != RunOutcome::Active {
            return false;
        }
        if self.hero.potions <= 0 {
            self.status = String::from("No Health Potions remaining!");
            return false;
        }
        self.hero.potions -= 1;
        let heal = 20 + self.hero.level * 2;
        let before = self.hero.hp;
        self.hero.hp = (self.hero.hp + heal).min(self.hero.max_hp);
        let gained = self.hero.hp - before;
        self.fx.clear();
        self.fx.push(TileFx {
            x: self.hero.x,
            y: self.hero.y,
            kind: FxKind::Heal,
        });
        let msg = format!(
            "Quaffed Health Potion (+{} HP -> {}/{}, {} left).",
            gained, self.hero.hp, self.hero.max_hp, self.hero.potions
        );
        self.push_log(LogKind::Loot, &msg);
        self.status = msg;
        self.end_player_turn();
        true
    }

    pub fn use_mana_scroll(&mut self) -> bool {
        if self.outcome != RunOutcome::Active {
            return false;
        }
        if self.hero.scrolls <= 0 {
            self.status = String::from("No Mana Scrolls remaining!");
            return false;
        }
        self.hero.scrolls -= 1;
        let gain = 12 + self.hero.level;
        let before = self.hero.mp;
        self.hero.mp = (self.hero.mp + gain).min(self.hero.max_mp);
        let restored = self.hero.mp - before;
        self.fx.clear();
        self.fx.push(TileFx {
            x: self.hero.x,
            y: self.hero.y,
            kind: FxKind::Heal,
        });
        let msg = format!(
            "Read Mana Scroll (+{} MP -> {}/{}, {} left).",
            restored, self.hero.mp, self.hero.max_mp, self.hero.scrolls
        );
        self.push_log(LogKind::Magic, &msg);
        self.status = msg;
        self.end_player_turn();
        true
    }

    pub fn use_bag_slot(&mut self, slot: usize) -> bool {
        if self.outcome != RunOutcome::Active || slot >= self.hero.bag.len() {
            self.status = format!("Bag slot {} is empty", slot + 1);
            return false;
        }
        let item = self.hero.bag.remove(slot);
        match item.kind {
            ItemKind::Weapon => {
                let prev = core::mem::replace(&mut self.hero.weapon, item);
                self.hero.bag.insert(slot, prev);
                let msg = format!(
                    "Equipped {} (+{} ATK).",
                    self.hero.weapon.name, self.hero.weapon.power
                );
                self.push_log(LogKind::Loot, &msg);
                self.status = msg;
                true
            }
            ItemKind::Armor => {
                let prev = core::mem::replace(&mut self.hero.armor, item);
                self.hero.bag.insert(slot, prev);
                let msg = format!(
                    "Equipped {} (+{} DEF).",
                    self.hero.armor.name, self.hero.armor.power
                );
                self.push_log(LogKind::Loot, &msg);
                self.status = msg;
                true
            }
            ItemKind::HealthPotion => {
                self.hero.potions += 1;
                self.use_potion()
            }
            ItemKind::ManaScroll => {
                self.hero.scrolls += 1;
                self.use_mana_scroll()
            }
            ItemKind::Gold => {
                self.hero.gold += item.power;
                self.status = format!("Counted +{}g", item.power);
                true
            }
        }
    }

    /// Context-sensitive Interact: descend stairs if on them, else open adjacent chest/fountain/door, else pick up.
    pub fn interact(&mut self) -> bool {
        if self.outcome != RunOutcome::Active {
            return false;
        }
        let hx = self.hero.x;
        let hy = self.hero.y;
        if self.tiles[map_idx(hx, hy)] == Tile::StairsDown {
            return self.descend_stairs();
        }
        // Adjacent chest
        for ci in 0..self.chests.len() {
            if !self.chests[ci].opened && chebyshev(hx, hy, self.chests[ci].x, self.chests[ci].y) <= 1 {
                self.open_chest(ci);
                self.end_player_turn();
                return true;
            }
        }
        // Adjacent fountain
        for dy in -1..=1 {
            for dx in -1..=1 {
                let nx = hx + dx;
                let ny = hy + dy;
                if in_bounds(nx, ny) && self.tiles[map_idx(nx, ny)] == Tile::Fountain {
                    self.drink_fountain(nx, ny);
                    self.end_player_turn();
                    return true;
                }
            }
        }
        // Adjacent closed door
        for dy in -1..=1 {
            for dx in -1..=1 {
                let nx = hx + dx;
                let ny = hy + dy;
                if in_bounds(nx, ny) && self.tiles[map_idx(nx, ny)] == Tile::DoorClosed {
                    self.tiles[map_idx(nx, ny)] = Tile::DoorOpen;
                    self.push_log(LogKind::Info, "Opened adjacent door.");
                    self.status = String::from("Opened door");
                    self.end_player_turn();
                    return true;
                }
            }
        }
        self.status = String::from("Nothing adjacent to interact with (chest/fountain/door/stairs)");
        false
    }

    pub fn descend_stairs(&mut self) -> bool {
        if self.outcome != RunOutcome::Active {
            return false;
        }
        let on_stairs = (self.hero.x, self.hero.y) == self.stairs_pos
            || self.tiles[map_idx(self.hero.x, self.hero.y)] == Tile::StairsDown;

        if on_stairs {
            if self.depth >= MAX_DEPTH {
                let boss_alive = self
                    .enemies
                    .iter()
                    .any(|e| e.alive() && e.kind == EnemyKind::CryptLord);
                if boss_alive {
                    self.push_log(
                        LogKind::Boss,
                        "The Crypt Lord still lives! Defeat the boss before claiming the Crypt Altar!",
                    );
                    self.status = String::from("Defeat the Crypt Lord first!");
                    return true;
                }
                self.outcome = RunOutcome::Victory;
                self.score += 500 + self.hero.gold * 2 + self.hero.hp * 5;
                self.push_log(
                    LogKind::LevelUp,
                    &format!("VICTORY! Conquered all {} Depths of RogueCrypt! Score: {}", MAX_DEPTH, self.score),
                );
                self.status = format!("VICTORY! Final Score: {}", self.score);
                self.record_hall_entry(true);
                return true;
            }

            self.depth += 1;
            self.score += 100 * (self.depth as i32);
            self.hero.hp = (self.hero.hp + 6).min(self.hero.max_hp);
            self.hero.mp = (self.hero.mp + 4).min(self.hero.max_mp);
            let level = generate_level(self.seed, self.depth, &mut self.next_enemy_id);
            self.apply_level(level);
            self.fx.clear();
            let msg = if self.depth == MAX_DEPTH {
                String::from("Entered Depth 5: THE CRYPT LORD'S SANCTUM! Prepare for the boss!")
            } else {
                format!(
                    "Descended to Depth {}/{} (+6 HP, +4 MP breather).",
                    self.depth, MAX_DEPTH
                )
            };
            self.push_log(
                if self.depth == MAX_DEPTH {
                    LogKind::Boss
                } else {
                    LogKind::Magic
                },
                &msg,
            );
            self.status = msg;
            return true;
        }

        // Not on stairs yet: take 1 smart BFS step toward the stairs!
        if let Some((nx, ny)) = self.next_bfs_step_toward(self.stairs_pos) {
            let dx = nx - self.hero.x;
            let dy = ny - self.hero.y;
            return self.step_dir(dx, dy);
        }
        self.status = format!(
            "Walk to Stairs at ({},{}) to descend",
            self.stairs_pos.0, self.stairs_pos.1
        );
        false
    }

    /// Take 1 smart Auto-Explore step (`X`).
    /// Halts safely when a visible hostile enemy is spotted; otherwise heads to loot, unexplored frontier, or stairs.
    pub fn auto_explore_step(&mut self) -> bool {
        if self.outcome != RunOutcome::Active {
            return false;
        }
        // Check visible enemies first
        if let Some(foe) = self.visible_enemies().first().copied() {
            let eid = foe.id;
            let ename = foe.kind.name();
            let fx = foe.x;
            let fy = foe.y;
            self.selected_enemy_id = Some(eid);
            let msg = format!("Auto-Explore halted: {} spotted at ({},{})!", ename, fx, fy);
            self.push_log(LogKind::Combat, &msg);
            self.status = msg;
            return true;
        }

        let dist = bfs_distances(&self.tiles, (self.hero.x, self.hero.y));

        // Priority 1: nearest explored unopened chest, ground item, or active fountain
        let mut best_goal: Option<((i32, i32), i32)> = None;
        for c in &self.chests {
            if !c.opened && self.is_explored(c.x, c.y) {
                let d = dist[map_idx(c.x, c.y)];
                if d > 0 && best_goal.map(|(_, bd)| d < bd).unwrap_or(true) {
                    best_goal = Some(((c.x, c.y), d));
                }
            }
        }
        for gi in &self.items {
            if self.is_explored(gi.x, gi.y) {
                let d = dist[map_idx(gi.x, gi.y)];
                if d > 0 && best_goal.map(|(_, bd)| d < bd).unwrap_or(true) {
                    best_goal = Some(((gi.x, gi.y), d));
                }
            }
        }

        // Priority 2: nearest explored passable tile adjacent to an unexplored tile (frontier)
        if best_goal.is_none() {
            for y in 1..(MAP_H as i32 - 1) {
                for x in 1..(MAP_W as i32 - 1) {
                    let idx = map_idx(x, y);
                    let d = dist[idx];
                    if d <= 0 || !self.explored[idx] {
                        continue;
                    }
                    let touches_unexplored = [
                        (x - 1, y),
                        (x + 1, y),
                        (x, y - 1),
                        (x, y + 1),
                    ]
                    .iter()
                    .any(|&(nx, ny)| {
                        in_bounds(nx, ny)
                            && !self.explored[map_idx(nx, ny)]
                            && self.tiles[map_idx(nx, ny)] != Tile::Void
                    });
                    if touches_unexplored && best_goal.map(|(_, bd)| d < bd).unwrap_or(true) {
                        best_goal = Some(((x, y), d));
                    }
                }
            }
        }

        // Priority 3: head toward stairs
        let goal = best_goal.map(|(p, _)| p).unwrap_or(self.stairs_pos);
        if goal == (self.hero.x, self.hero.y) {
            return self.descend_stairs();
        }
        if let Some((nx, ny)) = self.next_bfs_step_toward(goal) {
            return self.step_dir(nx - self.hero.x, ny - self.hero.y);
        }
        self.wait_turn()
    }

    pub fn click_map_tile(&mut self, tx: i32, ty: i32) -> bool {
        if !in_bounds(tx, ty) || self.outcome != RunOutcome::Active {
            return false;
        }
        if tx == self.hero.x && ty == self.hero.y {
            if (tx, ty) == self.stairs_pos {
                return self.descend_stairs();
            }
            return self.wait_turn();
        }
        // Adjacent click: direct step / melee / open chest / open door
        if chebyshev(self.hero.x, self.hero.y, tx, ty) == 1 {
            return self.step_dir(tx - self.hero.x, ty - self.hero.y);
        }
        // Clicking a visible enemy locks target for Fireball and takes 1 step toward it
        if let Some(ei) = self.enemy_at(tx, ty) {
            if self.is_visible(tx, ty) {
                self.selected_enemy_id = Some(self.enemies[ei].id);
            }
        }
        // Otherwise take 1 smart step toward clicked tile
        if let Some((nx, ny)) = self.next_bfs_step_toward((tx, ty)) {
            return self.step_dir(nx - self.hero.x, ny - self.hero.y);
        }
        let dx = (tx - self.hero.x).signum();
        let dy = (ty - self.hero.y).signum();
        self.step_dir(dx, dy)
    }

    /// Shortest BFS first step from hero toward `goal`.
    pub fn next_bfs_step_toward(&self, goal: (i32, i32)) -> Option<(i32, i32)> {
        if goal == (self.hero.x, self.hero.y) || !in_bounds(goal.0, goal.1) {
            return None;
        }
        // Compute distances from goal back to hero so hero just picks minimum-dist neighbor!
        let dist_from_goal = bfs_distances(&self.tiles, goal);
        let cur_d = dist_from_goal[map_idx(self.hero.x, self.hero.y)];
        if cur_d <= 0 {
            return None;
        }
        const DIRS: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];
        let mut best: Option<((i32, i32), i32)> = None;
        for (dx, dy) in DIRS {
            let nx = self.hero.x + dx;
            let ny = self.hero.y + dy;
            if !in_bounds(nx, ny) {
                continue;
            }
            let d = dist_from_goal[map_idx(nx, ny)];
            if d >= 0 && d < cur_d {
                // Slight preference to avoid armed traps when another equal-length path exists
                let penalty = if self.tiles[map_idx(nx, ny)] == Tile::TrapArmed {
                    2
                } else {
                    0
                };
                let score = d * 4 + penalty;
                if best.map(|(_, bs)| score < bs).unwrap_or(true) {
                    best = Some(((nx, ny), score));
                }
            }
        }
        best.map(|(p, _)| p)
    }

    // ========================================================================
    // End of Turn & Enemy AI Loop
    // ========================================================================

    fn end_player_turn(&mut self) {
        self.turn += 1;
        if self.turn % 4 == 0 && self.hero.mp < self.hero.max_mp {
            self.hero.mp += 1;
        }
        if self.hero.hp <= 0 {
            self.handle_hero_death("a dungeon hazard");
            self.recompute_fov();
            return;
        }

        self.run_enemy_turns();

        if self.hero.shield_turns > 0 {
            self.hero.shield_turns -= 1;
        }
        self.recompute_fov();
        self.refresh_selected_target();
    }

    fn run_enemy_turns(&mut self) {
        let count = self.enemies.len();
        for i in 0..count {
            if !self.enemies[i].alive() || self.outcome != RunOutcome::Active {
                continue;
            }
            let ex = self.enemies[i].x;
            let ey = self.enemies[i].y;
            let dist = chebyshev(ex, ey, self.hero.x, self.hero.y);
            let sees_hero = dist <= FOV_RADIUS && has_los(&self.tiles, ex, ey, self.hero.x, self.hero.y);

            if sees_hero || dist <= 2 {
                self.enemies[i].alerted = true;
                self.enemies[i].last_seen_x = self.hero.x;
                self.enemies[i].last_seen_y = self.hero.y;
            }

            // Boss special attack: Dark Nova telegraph & AoE every 3 alerted turns
            if self.enemies[i].kind == EnemyKind::CryptLord && self.enemies[i].alerted {
                if self.enemies[i].boss_charge >= 2 {
                    self.enemies[i].boss_charge = 0;
                    if dist <= 2 {
                        let nova_dmg = (11 - self.hero.total_def() / 2).max(3);
                        self.hero.hp = (self.hero.hp - nova_dmg).max(0);
                        self.fx.push(TileFx {
                            x: self.hero.x,
                            y: self.hero.y,
                            kind: FxKind::Fire,
                        });
                        self.push_log(
                            LogKind::Boss,
                            &format!("CRYPT LORD casts DARK NOVA for {} dmg!", nova_dmg),
                        );
                        if self.hero.hp <= 0 {
                            self.handle_hero_death("the Crypt Lord's Dark Nova");
                            return;
                        }
                        continue;
                    } else {
                        self.push_log(
                            LogKind::Boss,
                            "Crypt Lord unleashes Dark Nova — you stay clear of the blast!",
                        );
                    }
                } else if dist <= 3 {
                    self.enemies[i].boss_charge += 1;
                    if self.enemies[i].boss_charge == 2 {
                        self.push_log(
                            LogKind::Boss,
                            "WARNING: Crypt Lord charges DARK NOVA! Raise Shield or Blink away!",
                        );
                    }
                }
            }

            // Adjacent melee attack
            if dist <= 1 {
                let roll = self.rng.range_i32(0, 1);
                let atk = self.enemies[i].atk;
                let ename = self.enemies[i].kind.name();
                let dmg = (atk + roll - self.hero.total_def()).max(1);
                self.hero.hp = (self.hero.hp - dmg).max(0);
                self.fx.push(TileFx {
                    x: self.hero.x,
                    y: self.hero.y,
                    kind: FxKind::Slash,
                });

                if self.hero.shield_turns > 0 {
                    let thorn = 2;
                    self.enemies[i].hp = (self.enemies[i].hp - thorn).max(0);
                    self.push_log(
                        LogKind::Damage,
                        &format!("{} hits for {} dmg (Iron Shield reflects {}!).", ename, dmg, thorn),
                    );
                    if !self.enemies[i].alive() {
                        self.on_enemy_slain(i, thorn, false);
                    }
                } else {
                    self.push_log(LogKind::Damage, &format!("{} strikes you for {} dmg!", ename, dmg));
                }

                if self.hero.hp <= 0 {
                    self.handle_hero_death(ename);
                    return;
                }
                continue;
            }

            // Chase last_seen if alerted
            if self.enemies[i].alerted {
                let gx = self.enemies[i].last_seen_x;
                let gy = self.enemies[i].last_seen_y;
                if ex == gx && ey == gy {
                    self.enemies[i].alerted = false;
                    continue;
                }
                if let Some((nx, ny)) = self.enemy_step_toward(i, gx, gy) {
                    self.enemies[i].x = nx;
                    self.enemies[i].y = ny;
                }
            } else if self.rng.chance(28) {
                // Calm unseen patrol within room
                let dirs = [(0, -1), (0, 1), (-1, 0), (1, 0)];
                let (dx, dy) = dirs[(self.rng.next_u32() as usize) % 4];
                let nx = ex + dx;
                let ny = ey + dy;
                if self.enemy_can_enter(nx, ny) && self.tiles[map_idx(nx, ny)] == Tile::Floor {
                    self.enemies[i].x = nx;
                    self.enemies[i].y = ny;
                }
            }
        }
    }

    fn enemy_can_enter(&self, x: i32, y: i32) -> bool {
        if !in_bounds(x, y) {
            return false;
        }
        if (x, y) == (self.hero.x, self.hero.y) {
            return false;
        }
        let t = self.tiles[map_idx(x, y)];
        if !t.is_walkable() {
            return false;
        }
        if self.enemy_at(x, y).is_some() || self.chest_at(x, y).is_some() {
            return false;
        }
        true
    }

    fn enemy_step_toward(&self, ei: usize, gx: i32, gy: i32) -> Option<(i32, i32)> {
        let ex = self.enemies[ei].x;
        let ey = self.enemies[ei].y;
        let cur_d = manhattan(ex, ey, gx, gy);
        const DIRS: [(i32, i32); 8] = [
            (0, -1),
            (0, 1),
            (-1, 0),
            (1, 0),
            (-1, -1),
            (1, -1),
            (-1, 1),
            (1, 1),
        ];
        let mut best: Option<((i32, i32), i32)> = None;
        for (dx, dy) in DIRS {
            let nx = ex + dx;
            let ny = ey + dy;
            if !self.enemy_can_enter(nx, ny) {
                continue;
            }
            let nd = manhattan(nx, ny, gx, gy);
            // Only move if making progress (or slight sidestep)
            if nd <= cur_d {
                let diag_pen = if dx != 0 && dy != 0 { 1 } else { 0 };
                let score = nd * 4 + diag_pen;
                if best.map(|(_, bs)| score < bs).unwrap_or(true) {
                    best = Some(((nx, ny), score));
                }
            }
        }
        best.map(|(p, _)| p)
    }

    fn handle_hero_death(&mut self, killer: &str) {
        self.hero.hp = 0;
        self.outcome = RunOutcome::Defeat;
        let msg = format!(
            "YOU FALL on Depth {} to {}! Score: {} (New Run to retry).",
            self.depth, killer, self.score
        );
        self.push_log(LogKind::Boss, &msg);
        self.status = format!("Slain on Depth {} — Score {}", self.depth, self.score);
        self.record_hall_entry(false);
    }

    pub fn record_hall_entry(&mut self, victory: bool) {
        if self.hall_recorded {
            return;
        }
        self.hall_recorded = true;
        self.hall.push(HallEntry {
            seed: self.seed,
            depth: self.depth,
            level: self.hero.level,
            turns: self.turn,
            gold: self.hero.gold,
            score: self.score,
            victory,
        });
        self.hall.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| b.depth.cmp(&a.depth))
                .then_with(|| a.turns.cmp(&b.turns))
        });
        if self.hall.len() > MAX_HALL {
            self.hall.truncate(MAX_HALL);
        }
    }

    // ========================================================================
    // Structured Summaries for UI & Autonomous LLM Semantic Play
    // ========================================================================

    pub fn nearby_entries(&self) -> Vec<NearbyEntry> {
        let mut out = Vec::new();
        for e in self.visible_enemies() {
            let d = chebyshev(self.hero.x, self.hero.y, e.x, e.y);
            let sel = if self.selected_enemy_id == Some(e.id) { "*" } else { "" };
            out.push(NearbyEntry {
                label: format!("{}{} ({},{})", sel, e.kind.short_name(), e.x, e.y),
                detail: format!("HP {}/{} d{}", e.hp, e.max_hp, d),
                x: e.x,
                y: e.y,
                enemy_id: Some(e.id),
            });
        }
        for c in &self.chests {
            if !c.opened && self.is_visible(c.x, c.y) {
                let d = chebyshev(self.hero.x, self.hero.y, c.x, c.y);
                out.push(NearbyEntry {
                    label: format!("Gold Chest ({},{})", c.x, c.y),
                    detail: format!("Loot +{}g d{}", c.gold, d),
                    x: c.x,
                    y: c.y,
                    enemy_id: None,
                });
            }
        }
        for gi in &self.items {
            if self.is_visible(gi.x, gi.y) {
                let d = chebyshev(self.hero.x, self.hero.y, gi.x, gi.y);
                out.push(NearbyEntry {
                    label: format!("{} ({},{})", gi.item.name, gi.x, gi.y),
                    detail: format!("Item d{}", d),
                    x: gi.x,
                    y: gi.y,
                    enemy_id: None,
                });
            }
        }
        if out.len() < 3 {
            let d = manhattan(self.hero.x, self.hero.y, self.stairs_pos.0, self.stairs_pos.1);
            out.push(NearbyEntry {
                label: format!("Stairs Down ({},{})", self.stairs_pos.0, self.stairs_pos.1),
                detail: format!("Depth {} -> {} d{}", self.depth, (self.depth + 1).min(MAX_DEPTH), d),
                x: self.stairs_pos.0,
                y: self.stairs_pos.1,
                enemy_id: None,
            });
        }
        out
    }

    pub fn explored_percent(&self) -> u32 {
        let mut total_walk = 0u32;
        let mut exp_walk = 0u32;
        for i in 0..MAP_LEN {
            if self.tiles[i].is_passable_with_doors() {
                total_walk += 1;
                if self.explored[i] {
                    exp_walk += 1;
                }
            }
        }
        if total_walk == 0 {
            return 0;
        }
        (exp_walk * 100) / total_walk
    }

    /// Compact structured tactical readout (`<= 96` bytes) for `Role::Document` Dungeon Map.
    pub fn dungeon_map_summary(&self) -> String {
        let mut exits = String::new();
        for (tag, dx, dy) in [("N", 0, -1), ("E", 1, 0), ("S", 0, 1), ("W", -1, 0)] {
            let nx = self.hero.x + dx;
            let ny = self.hero.y + dy;
            if in_bounds(nx, ny) && self.tiles[map_idx(nx, ny)].is_passable_with_doors() {
                exits.push_str(tag);
            }
        }
        if exits.is_empty() {
            exits.push('-');
        }
        let foe_str = if let Some(e) = self.visible_enemies().first() {
            format!("{}({},{})hp{}", e.kind.glyph(), e.x, e.y, e.hp)
        } else {
            String::from("none")
        };
        format!(
            "D{}/{} @({},{}) HP{}/{} MP{}/{} EX:{} FOE:{} >({},{}) {}",
            self.depth,
            MAX_DEPTH,
            self.hero.x,
            self.hero.y,
            self.hero.hp,
            self.hero.max_hp,
            self.hero.mp,
            self.hero.max_mp,
            exits,
            foe_str,
            self.stairs_pos.0,
            self.stairs_pos.1,
            self.outcome.label()
        )
    }

    /// Compact 5×5 local ASCII radar centered on `@` + exploration percentage (`<= 96` bytes).
    pub fn tactical_radar_summary(&self) -> String {
        let mut grid = String::new();
        for dy in -2..=2 {
            if dy > -2 {
                grid.push('/');
            }
            for dx in -2..=2 {
                let x = self.hero.x + dx;
                let y = self.hero.y + dy;
                let ch = if dx == 0 && dy == 0 {
                    '@'
                } else if !in_bounds(x, y) || !self.is_explored(x, y) {
                    ' '
                } else if self.is_visible(x, y) {
                    if let Some(ei) = self.enemy_at(x, y) {
                        self.enemies[ei].kind.glyph()
                    } else if self.chest_at(x, y).is_some() {
                        '$'
                    } else if let Some(gi) = self.items.iter().find(|i| i.x == x && i.y == y) {
                        gi.item.kind.glyph()
                    } else {
                        self.tiles[map_idx(x, y)].ascii_char()
                    }
                } else {
                    self.tiles[map_idx(x, y)].ascii_char()
                };
                grid.push(ch);
            }
        }
        format!("5x5[{}] Exp{}% T{}", grid, self.explored_percent(), self.turn)
    }
}

pub fn parse_seed_str(s: &str) -> Option<u32> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(hex) = trimmed.strip_prefix("0x").or_else(|| trimmed.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).ok().map(|v| v.max(1))
    } else {
        trimmed.parse::<u32>().ok().map(|v| v.max(1))
    }
}
