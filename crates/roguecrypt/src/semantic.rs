//! RogueCrypt — OS-Native Semantic Control v3 tree builder (`<= 96` nodes, ~42 labeled
//! interactive controls, zero overlap, `NID_APP_CTL` `id=1`, `Role::Canvas`, `Role::ScrollArea`,
//! `parent_id` links, declarative `COMMANDS` + `schema_json`) and `OP_SEMANTIC_ACT` router
//! for autonomous LLM gameplay via `fmos-bus ui-tree` / `ui-act`.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_ADJUST, CAP_COMMAND, CAP_INVOKE, CAP_SCROLL, CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED,
    ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use studio_io::FsBackend;

use crate::game::{parse_seed_str, GameDoc};
use crate::layout::{self, STATUS_RECT, VIEWPORT_RECT};
use crate::model::{FocusField, SideTab, HALL_PATH, INV_CAP, MAX_DEPTH, MAX_HALL, SAVE_PATH};
use crate::persist;

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 reserved by app_semantic)
pub const NID_NEW_RUN: u32 = 10;
pub const NID_SEED_INPUT: u32 = 11;
pub const NID_NEW_SEED: u32 = 12;
pub const NID_SAVE: u32 = 13;
pub const NID_LOAD: u32 = 14;
pub const NID_AUTO_EXPLORE: u32 = 15;
pub const NID_DESCEND: u32 = 16;
pub const NID_CYCLE_TARGET: u32 = 17;
pub const NID_TOGGLE_TORCH: u32 = 18;
pub const NID_TOGGLE_GRID: u32 = 19;
pub const NID_BTN_HALL: u32 = 20;
pub const NID_BTN_HELP: u32 = 21;
pub const NID_DEPTH_BADGE: u32 = 22;

pub const NID_DUNGEON_MAP: u32 = 30;
pub const NID_VITALS: u32 = 31;
pub const NID_MINIMAP_RADAR: u32 = 32;

// 8-way tactical compass + Wait (40..=48)
pub const NID_MOVE_NW: u32 = 40;
pub const NID_MOVE_N: u32 = 41;
pub const NID_MOVE_NE: u32 = 42;
pub const NID_MOVE_W: u32 = 43;
pub const NID_WAIT: u32 = 44;
pub const NID_MOVE_E: u32 = 45;
pub const NID_MOVE_SW: u32 = 46;
pub const NID_MOVE_S: u32 = 47;
pub const NID_MOVE_SE: u32 = 48;

// 3 Tactical Skills (50..=52)
pub const NID_SKILL_FIREBALL: u32 = 50;
pub const NID_SKILL_SHIELD: u32 = 51;
pub const NID_SKILL_DASH: u32 = 52;

// Gear, Consumables & Bag (60..=68)
pub const NID_EQUIP_WEAPON: u32 = 60;
pub const NID_EQUIP_ARMOR: u32 = 61;
pub const NID_USE_POTION: u32 = 62;
pub const NID_USE_SCROLL: u32 = 63;
pub const NID_INTERACT: u32 = 64;
pub const NID_BAG_BASE: u32 = 65; // 65..=68

// Info Tabs & Rows (70..=79)
pub const NID_TAB_NEARBY: u32 = 70;
pub const NID_TAB_HALL: u32 = 71;
pub const NID_TAB_LEGEND: u32 = 72;
pub const NID_INFO_ROW_BASE: u32 = 74; // 74..=78 (up to 3 Nearby/Legend or 5 Hall rows)

// Combat Log ScrollArea, Rows & Status (84..=88)
pub const NID_LOG_SCROLL: u32 = 84;
pub const NID_LOG_BASE: u32 = 85; // 85..=87 (3 visible log entries, child of NID_LOG_SCROLL)
pub const NID_STATUS: u32 = 88;

/// Complete declarative Semantic Control v3 command catalog on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "move",
        args: "<n|s|e|w|nw|ne|sw|se|x y>",
        summary: "Step, bump-attack, or walk toward tile (x y)",
    },
    CommandSpec {
        verb: "attack",
        args: "[dir]",
        summary: "Melee attack adjacent enemy or strike in direction",
    },
    CommandSpec {
        verb: "wait",
        args: "",
        summary: "Rest/hold ground for 1 turn (+HP/+MP)",
    },
    CommandSpec {
        verb: "fireball",
        args: "",
        summary: "Cast Fireball AoE on targeted visible foe (5 MP)",
    },
    CommandSpec {
        verb: "shield",
        args: "",
        summary: "Cast Iron Shield (+4 DEF, reflects 2 dmg, 4 MP)",
    },
    CommandSpec {
        verb: "dash",
        args: "[dir]",
        summary: "Cast Blink Step tactical dash (4 MP)",
    },
    CommandSpec {
        verb: "potion",
        args: "",
        summary: "Quaff Health Potion to restore HP",
    },
    CommandSpec {
        verb: "scroll",
        args: "",
        summary: "Read Mana Scroll to restore MP",
    },
    CommandSpec {
        verb: "interact",
        args: "",
        summary: "Open chest/door, drink fountain, or descend stairs",
    },
    CommandSpec {
        verb: "descend",
        args: "",
        summary: "Descend stairs (or step toward stairs)",
    },
    CommandSpec {
        verb: "auto",
        args: "",
        summary: "Take 1 smart Auto-Explore step (halts on foes)",
    },
    CommandSpec {
        verb: "target",
        args: "[next|prev|id]",
        summary: "Cycle or lock visible enemy target",
    },
    CommandSpec {
        verb: "bag",
        args: "<1..4>",
        summary: "Equip or use item from inventory bag slot",
    },
    CommandSpec {
        verb: "seed",
        args: "<num|roll>",
        summary: "Launch new run with specified or rolled seed",
    },
    CommandSpec {
        verb: "new",
        args: "[seed]",
        summary: "Start fresh dungeon run (current or new seed)",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save active run and Hall of Fame to disk",
    },
    CommandSpec {
        verb: "load",
        args: "",
        summary: "Load saved run from disk",
    },
    CommandSpec {
        verb: "torch",
        args: "[on|off|toggle]",
        summary: "Toggle warm torchlight glow shader",
    },
    CommandSpec {
        verb: "grid",
        args: "[on|off|toggle]",
        summary: "Toggle 16x16 tile grid overlay",
    },
    CommandSpec {
        verb: "tab",
        args: "<nearby|hall|legend>",
        summary: "Switch right-hand info tab",
    },
    CommandSpec {
        verb: "log.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll combat log history",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available RogueCrypt commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema metrics",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full hero, depth, and target summary",
    },
];

/// Format compact valid Semantic Control v3 JSON schema (`<= 8 KiB`) for RogueCrypt.
pub fn schema_json(doc: &GameDoc) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("roguecrypt", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge entries emitted into a temporary `SemanticLogger` back into `dst`.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
        for _ in 0..e.repeat_count.max(1) {
            dst.record(
                e.ts_ms,
                e.node_id,
                e.act_id,
                e.kind,
                e.level,
                e.actor,
                e.sensitive,
                e.no_coalesce,
                &e.verb,
                &e.target,
                &e.detail,
            );
        }
    }
}

/// Build the bounded (`<= 96` nodes, 35-80 interactive controls, zero overlap) OS-Native Semantic v3 Tree.
pub fn build_semantic_tree(doc: &GameDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`, titlebar rect — zero overlap)
    let ctl_summary = format!(
        "D{}/{} T{} @({},{}) HP{}/{} MP{}/{} Sc{} {}",
        doc.depth,
        MAX_DEPTH,
        doc.turn,
        doc.hero.x,
        doc.hero.y,
        doc.hero.hp,
        doc.hero.max_hp,
        doc.hero.mp,
        doc.hero.max_mp,
        doc.score,
        doc.outcome.label()
    );
    tree.app_control(
        layout::app_control_rect(),
        "RogueCrypt Control",
        &ctl_summary,
    );

    // 1. Top Toolbar (12 interactive + 1 readout)
    tree.button(NID_NEW_RUN, layout::new_run_rect(), "New Run", true, false);
    let mut seed_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SET_VALUE | CAP_ADJUST;
    if doc.focus == FocusField::SeedInput {
        seed_st |= ST_FOCUSED;
    }
    tree.push(
        NID_SEED_INPUT,
        Role::Textbox,
        seed_st,
        layout::seed_input_rect(),
        "Dungeon Seed",
        &doc.seed_input,
    );
    tree.button(NID_NEW_SEED, layout::new_seed_rect(), "New Seed", true, false);
    tree.button(NID_SAVE, layout::save_rect(), "Save Game", true, false);
    tree.button(NID_LOAD, layout::load_rect(), "Load Game", true, false);
    tree.button(
        NID_AUTO_EXPLORE,
        layout::auto_explore_rect(),
        "Auto-Explore Step (X)",
        true,
        false,
    );
    let on_stairs = (doc.hero.x, doc.hero.y) == doc.stairs_pos;
    tree.button(
        NID_DESCEND,
        layout::descend_rect(),
        "Descend Stairs",
        true,
        on_stairs,
    );
    let mut target_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST;
    if doc.selected_enemy_id.is_some() {
        target_st |= ST_SELECTED;
    }
    tree.push(
        NID_CYCLE_TARGET,
        Role::Button,
        target_st,
        layout::cycle_target_rect(),
        "Cycle Target (Tab)",
        "",
    );
    tree.checkbox(
        NID_TOGGLE_TORCH,
        layout::toggle_torch_rect(),
        "Torchlight Glow",
        doc.torch_glow,
        true,
    );
    tree.checkbox(
        NID_TOGGLE_GRID,
        layout::toggle_grid_rect(),
        "Tile Grid Overlay",
        doc.show_grid,
        true,
    );
    tree.button(
        NID_BTN_HALL,
        layout::btn_hall_rect(),
        "Hall of Fame",
        true,
        doc.side_tab == SideTab::Hall,
    );
    tree.button(
        NID_BTN_HELP,
        layout::btn_help_rect(),
        "Legend & Help",
        true,
        doc.side_tab == SideTab::Legend,
    );
    let depth_val = format!(
        "Depth {}/{} | Turn {} | Score {}",
        doc.depth, MAX_DEPTH, doc.turn, doc.score
    );
    tree.label_val(NID_DEPTH_BADGE, layout::depth_badge_rect(), "Depth", &depth_val);

    // 2. Interactive Dungeon Viewport Canvas (`Role::Canvas`, `CAP_COMMAND | CAP_SET_VALUE | CAP_SCROLL | CAP_INVOKE`)
    let map_summary = doc.dungeon_map_summary();
    let mut map_st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SET_VALUE
        | CAP_SCROLL
        | CAP_INVOKE;
    if doc.focus == FocusField::None {
        map_st |= ST_FOCUSED;
    }
    tree.push(
        NID_DUNGEON_MAP,
        Role::Canvas,
        map_st,
        VIEWPORT_RECT,
        "Dungeon Map",
        &map_summary,
    );

    let vitals_val = format!(
        "LV{} HP{}/{} MP{}/{} XP{}/{} ATK{} DEF{} SHD{}t G{}",
        doc.hero.level,
        doc.hero.hp,
        doc.hero.max_hp,
        doc.hero.mp,
        doc.hero.max_mp,
        doc.hero.xp,
        doc.hero.xp_next,
        doc.hero.total_atk(),
        doc.hero.total_def(),
        doc.hero.shield_turns,
        doc.hero.gold
    );
    tree.label_val(NID_VITALS, layout::vitals_box_rect(), "Hero Vitals", &vitals_val);

    let radar_val = doc.tactical_radar_summary();
    tree.label_val(
        NID_MINIMAP_RADAR,
        layout::minimap_box_rect(),
        "Tactical Radar",
        &radar_val,
    );

    // 3. Tactical 8-Way Movement & Wait D-Pad (9 interactive buttons)
    let dpad_spec = [
        (NID_MOVE_NW, 0, 0, "Move NW"),
        (NID_MOVE_N, 1, 0, "North"),
        (NID_MOVE_NE, 2, 0, "Move NE"),
        (NID_MOVE_W, 0, 1, "West"),
        (NID_WAIT, 1, 1, "Wait"),
        (NID_MOVE_E, 2, 1, "East"),
        (NID_MOVE_SW, 0, 2, "Move SW"),
        (NID_MOVE_S, 1, 2, "South"),
        (NID_MOVE_SE, 2, 2, "Move SE"),
    ];
    for (nid, col, row, lbl) in dpad_spec {
        tree.button(nid, layout::dpad_rect(col, row), lbl, true, false);
    }

    // 4. 3 Tactical Skills (Fireball, Shield, Dash)
    tree.button(
        NID_SKILL_FIREBALL,
        layout::skill_fireball_rect(),
        "Fireball (5 MP)",
        doc.hero.mp >= 5,
        false,
    );
    tree.button(
        NID_SKILL_SHIELD,
        layout::skill_shield_rect(),
        "Shield (4 MP)",
        doc.hero.mp >= 4,
        doc.hero.shield_turns > 0,
    );
    tree.button(
        NID_SKILL_DASH,
        layout::skill_dash_rect(),
        "Dash (4 MP)",
        doc.hero.mp >= 4,
        false,
    );

    // 5. Equipment, Quick Consumables & Bag (9 interactive buttons)
    let wpn_lbl = format!("Weapon: {} (+{})", doc.hero.weapon.name, doc.hero.weapon.power);
    let arm_lbl = format!("Armor: {} (+{})", doc.hero.armor.name, doc.hero.armor.power);
    tree.button(NID_EQUIP_WEAPON, layout::equip_weapon_rect(), &wpn_lbl, true, false);
    tree.button(NID_EQUIP_ARMOR, layout::equip_armor_rect(), &arm_lbl, true, false);

    let pot_lbl = format!("Use Potion ({})", doc.hero.potions);
    let scr_lbl = format!("Mana Scroll ({})", doc.hero.scrolls);
    tree.button(
        NID_USE_POTION,
        layout::use_potion_rect(),
        &pot_lbl,
        doc.hero.potions > 0,
        false,
    );
    tree.button(
        NID_USE_SCROLL,
        layout::use_scroll_rect(),
        &scr_lbl,
        doc.hero.scrolls > 0,
        false,
    );
    tree.button(NID_INTERACT, layout::interact_rect(), "Interact (F)", true, false);

    for i in 0..INV_CAP {
        let lbl = if let Some(item) = doc.hero.bag.get(i) {
            format!("Bag {}: {} (+{})", i + 1, item.name, item.power)
        } else {
            format!("Bag {}: Empty", i + 1)
        };
        tree.button(
            NID_BAG_BASE + i as u32,
            layout::bag_slot_rect(i),
            &lbl,
            i < doc.hero.bag.len(),
            false,
        );
    }

    // 6. Bottom-Right Tabs + Child Rows (3 tabs + 3..5 items linked via `parent_id`)
    tree.tab(
        NID_TAB_NEARBY,
        layout::tab_nearby_rect(),
        "Nearby",
        doc.side_tab == SideTab::Nearby,
        false,
    );
    tree.tab(
        NID_TAB_HALL,
        layout::tab_hall_rect(),
        "Hall of Fame",
        doc.side_tab == SideTab::Hall,
        false,
    );
    tree.tab(
        NID_TAB_LEGEND,
        layout::tab_legend_rect(),
        "Legend",
        doc.side_tab == SideTab::Legend,
        false,
    );

    match doc.side_tab {
        SideTab::Nearby => {
            let entries = doc.nearby_entries();
            for row in 0..3 {
                if let Some(ent) = entries.get(row) {
                    let selected = ent.enemy_id.is_some() && ent.enemy_id == doc.selected_enemy_id;
                    tree.list_item_in(
                        NID_INFO_ROW_BASE + row as u32,
                        NID_TAB_NEARBY,
                        layout::info_row_rect(row),
                        &ent.label,
                        &ent.detail,
                        selected,
                    );
                } else {
                    tree.push_child(
                        NID_INFO_ROW_BASE + row as u32,
                        NID_TAB_NEARBY,
                        Role::Label,
                        ST_VISIBLE,
                        layout::info_row_rect(row),
                        "Nearby",
                        "All clear",
                    );
                }
            }
        }
        SideTab::Hall => {
            if doc.hall.is_empty() {
                tree.push_child(
                    NID_INFO_ROW_BASE,
                    NID_TAB_HALL,
                    Role::Label,
                    ST_VISIBLE,
                    layout::info_row_rect(0),
                    "Hall of Fame",
                    "No completed runs yet — finish a run to record",
                );
            } else {
                for (row, entry) in doc.hall.iter().take(MAX_HALL).enumerate() {
                    let lbl = format!(
                        "#{} Seed {} ({})",
                        row + 1,
                        entry.seed,
                        if entry.victory { "WIN" } else { "D" }
                    );
                    let val = format!(
                        "Score {} | D{} LV{} T{} {}g",
                        entry.score, entry.depth, entry.level, entry.turns, entry.gold
                    );
                    tree.list_item_in(
                        NID_INFO_ROW_BASE + row as u32,
                        NID_TAB_HALL,
                        layout::hall_row_rect(row),
                        &lbl,
                        &val,
                        entry.seed == doc.seed,
                    );
                }
            }
        }
        SideTab::Legend => {
            let lines = [
                ("Keys", "WASD/Arrows Move | 1 Fireball | 2 Shield | 3 Dash"),
                ("Items", "H Potion | M Scroll | F Interact | X Auto | > Stairs"),
                ("Symbols", "@ Hero | g/s/j/w/B Foes | $ Chest | ! Pot | ~ Heal"),
            ];
            for (row, (lbl, val)) in lines.iter().enumerate() {
                tree.push_child(
                    NID_INFO_ROW_BASE + row as u32,
                    NID_TAB_LEGEND,
                    Role::Label,
                    ST_VISIBLE,
                    layout::info_row_rect(row),
                    lbl,
                    val,
                );
            }
        }
    }

    // 7. Combat Log ScrollArea (`Role::ScrollArea`, header rect) + 3 child log lines + Status Bar
    let log_val = format!(
        "{} entries (scroll {})",
        doc.logs.len(),
        doc.log_scroll
    );
    tree.push(
        NID_LOG_SCROLL,
        Role::ScrollArea,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST,
        layout::log_header_rect(),
        "Combat Log",
        &log_val,
    );
    let log_slice = doc.visible_log_slice(3);
    for idx in 0..3 {
        let val = log_slice
            .get(idx)
            .map(|e| format!("T{}: {}", e.turn, e.text))
            .unwrap_or_else(String::new);
        let lbl = format!("Log {}", idx + 1);
        tree.push_child(
            NID_LOG_BASE + idx as u32,
            NID_LOG_SCROLL,
            Role::Label,
            ST_VISIBLE,
            layout::log_line_rect(idx),
            &lbl,
            &val,
        );
    }

    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);
    tree
}

fn parse_direction(s: &str) -> Option<(i32, i32)> {
    match s.trim().to_ascii_lowercase().as_str() {
        "n" | "north" | "up" => Some((0, -1)),
        "s" | "south" | "down" => Some((0, 1)),
        "e" | "east" | "right" => Some((1, 0)),
        "w" | "west" | "left" => Some((-1, 0)),
        "nw" | "northwest" => Some((-1, -1)),
        "ne" | "northeast" => Some((1, -1)),
        "sw" | "southwest" => Some((-1, 1)),
        "se" | "southeast" => Some((1, 1)),
        _ => None,
    }
}

fn handle_log_scroll(doc: &mut GameDoc, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = doc.max_log_scroll(3);
    if verb_eq(s, "up") {
        doc.scroll_log(1, 3);
        SemanticOutcome::Ok
    } else if verb_eq(s, "down") {
        doc.scroll_log(-1, 3);
        SemanticOutcome::Ok
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        doc.scroll_log(3, 3);
        SemanticOutcome::Ok
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        doc.scroll_log(-3, 3);
        SemanticOutcome::Ok
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        doc.log_scroll = max_s;
        doc.status = format!("Combat log scroll {}/{}", doc.log_scroll, max_s);
        SemanticOutcome::Ok
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        doc.log_scroll = 0;
        doc.status = format!("Combat log scroll 0/{}", max_s);
        SemanticOutcome::Ok
    } else if let Some(next) = parse_adjust_delta(s, doc.log_scroll as i32, 1, 0, max_s as i32) {
        doc.log_scroll = next.max(0) as usize;
        doc.status = format!("Combat log scroll {}/{}", doc.log_scroll, max_s);
        SemanticOutcome::Ok
    } else {
        SemanticOutcome::Unsupported
    }
}

fn parse_toggle_mode(cur: bool, arg: &str) -> Option<bool> {
    let s = arg.trim();
    if s.is_empty() || verb_eq(s, "toggle") {
        Some(!cur)
    } else if verb_eq(s, "on") || verb_eq(s, "true") || s == "1" {
        Some(true)
    } else if verb_eq(s, "off") || verb_eq(s, "false") || s == "0" {
        Some(false)
    } else {
        None
    }
}

/// Execute a Semantic Control v3 command string against `GameDoc` & `FsBackend`.
pub fn execute_command(
    doc: &mut GameDoc,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    // Direct compass shorthand (`n`, `s`, `e`, `w`, `nw`, `ne`, `sw`, `se`)
    if let Some((dx, dy)) = parse_direction(verb) {
        doc.focus = FocusField::None;
        doc.step_dir(dx, dy);
        sync_hall_if_ended(doc, fs);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "move", verb, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "move") || verb_eq(verb, "click") {
        doc.focus = FocusField::None;
        let parts: Vec<&str> = args.split_whitespace().collect();
        if parts.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if let Some((dx, dy)) = parse_direction(parts[0]) {
            doc.step_dir(dx, dy);
            sync_hall_if_ended(doc, fs);
            doc.sem_log.log_cmd(0, LogActor::Agent, 0, "move", parts[0], &doc.status);
            return SemanticOutcome::Ok;
        }
        let x_val = parse_kv_arg(args, "x").or_else(|| parts.first().copied());
        let y_val = parse_kv_arg(args, "y").or_else(|| parts.get(1).copied());
        if let (Some(xs), Some(ys)) = (x_val, y_val) {
            if let (Ok(tx), Ok(ty)) = (xs.parse::<i32>(), ys.parse::<i32>()) {
                doc.click_map_tile(tx, ty);
                sync_hall_if_ended(doc, fs);
                doc.sem_log.log_cmd(0, LogActor::Agent, 0, "move", &format!("{tx},{ty}"), &doc.status);
                return SemanticOutcome::Ok;
            }
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "attack") {
        doc.focus = FocusField::None;
        let dir = if args.is_empty() {
            None
        } else {
            let Some(d) = parse_direction(args) else {
                return SemanticOutcome::Unsupported;
            };
            Some(d)
        };
        doc.attack_adjacent_or_dir(dir);
        sync_hall_if_ended(doc, fs);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "attack", args, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "wait") || verb_eq(verb, "rest") || verb == "." {
        doc.focus = FocusField::None;
        doc.wait_turn();
        sync_hall_if_ended(doc, fs);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "wait", "hero", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "fireball") || verb_eq(verb, "fire") || verb == "1" {
        doc.focus = FocusField::None;
        doc.cast_fireball();
        sync_hall_if_ended(doc, fs);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "fireball", "skill", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "shield") || verb == "2" {
        doc.focus = FocusField::None;
        doc.cast_iron_shield();
        sync_hall_if_ended(doc, fs);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "shield", "skill", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "dash") || verb_eq(verb, "blink") || verb == "3" {
        doc.focus = FocusField::None;
        if !args.is_empty() {
            let Some((dx, dy)) = parse_direction(args) else {
                return SemanticOutcome::Unsupported;
            };
            doc.hero.facing_dx = dx;
            doc.hero.facing_dy = dy;
        }
        doc.cast_blink_step();
        sync_hall_if_ended(doc, fs);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "dash", "skill", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "potion") || verb_eq(verb, "heal") || verb_eq(verb, "h") {
        doc.focus = FocusField::None;
        doc.use_potion();
        sync_hall_if_ended(doc, fs);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "potion", "item", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scroll") || verb_eq(verb, "mana") || verb_eq(verb, "m") {
        doc.focus = FocusField::None;
        doc.use_mana_scroll();
        sync_hall_if_ended(doc, fs);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "scroll", "item", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "interact") || verb_eq(verb, "open") || verb_eq(verb, "f") {
        doc.focus = FocusField::None;
        doc.interact();
        sync_hall_if_ended(doc, fs);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "interact", "tile", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "descend") || verb_eq(verb, "stairs") || verb == ">" {
        doc.focus = FocusField::None;
        doc.descend_stairs();
        sync_hall_if_ended(doc, fs);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "descend", "stairs", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "auto") || verb_eq(verb, "explore") || verb_eq(verb, "x") {
        doc.focus = FocusField::None;
        doc.auto_explore_step();
        sync_hall_if_ended(doc, fs);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "auto", "explore", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "target") {
        if args.is_empty() || verb_eq(args, "next") {
            doc.cycle_target_dir(false);
            return SemanticOutcome::Ok;
        }
        if verb_eq(args, "prev") {
            doc.cycle_target_dir(true);
            return SemanticOutcome::Ok;
        }
        let id_str = parse_kv_arg(args, "id").unwrap_or(args);
        if let Ok(eid) = id_str.parse::<u32>() {
            if doc.select_enemy(eid) {
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::NotFound;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "bag") {
        let slot_str = parse_kv_arg(args, "slot").unwrap_or(args);
        let Ok(n) = slot_str.trim().parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if !(1..=INV_CAP).contains(&n) {
            return SemanticOutcome::Unsupported;
        }
        doc.use_bag_slot(n - 1);
        sync_hall_if_ended(doc, fs);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "bag", slot_str, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "seed") {
        if args.is_empty() || verb_eq(args, "roll") {
            doc.apply_or_roll_seed();
            doc.sem_log.log_cmd(0, LogActor::Agent, 0, "seed", "roll", &format!("seed={}", doc.seed));
            return SemanticOutcome::Ok;
        }
        let seed_str = parse_kv_arg(args, "seed").unwrap_or(args);
        let Some(s) = parse_seed_str(seed_str) else {
            return SemanticOutcome::Unsupported;
        };
        doc.start_new_run(s);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "seed", seed_str, &format!("seed={}", doc.seed));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "new") || verb_eq(verb, "restart") {
        let target_seed = if args.is_empty() {
            doc.seed
        } else {
            let Some(s) = parse_seed_str(args) else {
                return SemanticOutcome::Unsupported;
            };
            s
        };
        doc.start_new_run(target_seed);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "new", "run", &format!("seed={}", doc.seed));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        match persist::save_game(doc, fs) {
            Ok(()) => {
                doc.sem_log.log_file(
                    0,
                    LogActor::Agent,
                    "save",
                    SAVE_PATH,
                    &format!("seed={} D{} T{}", doc.seed, doc.depth, doc.turn),
                );
            }
            Err(e) => {
                doc.status = format!("Save failed: {e}");
                doc.sem_log.log_error(0, NID_SAVE, "save", SAVE_PATH, &e);
            }
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "load") {
        match persist::load_game(doc, fs) {
            Ok(()) => {
                doc.sem_log.log_file(
                    0,
                    LogActor::Agent,
                    "load",
                    SAVE_PATH,
                    &format!("seed={} D{} T{}", doc.seed, doc.depth, doc.turn),
                );
            }
            Err(e) => {
                doc.status = format!("Load failed: {e}");
                doc.sem_log.log_error(0, NID_LOAD, "load", SAVE_PATH, &e);
            }
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "torch") {
        let Some(next) = parse_toggle_mode(doc.torch_glow, args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.torch_glow = next;
        doc.status = format!(
            "Torchlight Glow: {}",
            if doc.torch_glow { "ON" } else { "OFF" }
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "grid") {
        let Some(next) = parse_toggle_mode(doc.show_grid, args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.show_grid = next;
        doc.status = format!("Tile Grid: {}", if doc.show_grid { "ON" } else { "OFF" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tab") {
        let t = args.trim();
        if verb_eq(t, "nearby") {
            doc.side_tab = SideTab::Nearby;
            doc.status = String::from("Showing nearby visible threats & loot");
            return SemanticOutcome::Ok;
        }
        if verb_eq(t, "hall") {
            doc.side_tab = SideTab::Hall;
            doc.status = format!("Hall of Fame ({} recorded runs)", doc.hall.len());
            return SemanticOutcome::Ok;
        }
        if verb_eq(t, "legend") || verb_eq(t, "help") {
            doc.side_tab = SideTab::Legend;
            doc.status = String::from("Legend & Controls");
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "log.scroll") {
        return handle_log_scroll(doc, args);
    }

    if verb_eq(verb, "help") {
        doc.status = format!(
            "Commands ({}): move, attack, wait, fireball, shield, dash, potion, scroll, interact, descend, auto, bag, seed, new, save, load, status",
            COMMANDS.len()
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let json = schema_json(doc);
        let tree = build_semantic_tree(doc);
        doc.status = format!(
            "Schema v3: {} cmds, {} nodes, {}B",
            COMMANDS.len(),
            tree.len(),
            json.len()
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        doc.status = format!(
            "Seed {} | {} | Kills {} | Bag {}/{} | Pot {} Scr {}",
            doc.seed,
            doc.dungeon_map_summary(),
            doc.kills,
            doc.hero.bag.len(),
            INV_CAP,
            doc.hero.potions,
            doc.hero.scrolls
        );
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` against `GameDoc` & `FsBackend`,
/// handling all 8 Semantic Control v3 `SemanticAction` variants.
pub fn handle_semantic_act(
    doc: &mut GameDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        // Root Command/Action Controller (`NID_APP_CTL = 1`) — supports Command AND SetValue fallback!
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Invoke => execute_command(doc, fs, "status"),
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        NID_NEW_RUN if is_click => {
            doc.start_new_run(doc.seed);
            SemanticOutcome::Ok
        }
        NID_SEED_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::SeedInput;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                doc.focus = FocusField::SeedInput;
                doc.set_seed_text(val);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => {
                let cur = parse_seed_str(&doc.seed_input).unwrap_or(doc.seed).min(i32::MAX as u32) as i32;
                let Some(next) = parse_adjust_delta(arg, cur, 1, 1, i32::MAX) else {
                    return SemanticOutcome::Unsupported;
                };
                doc.focus = FocusField::SeedInput;
                doc.set_seed_text(&format!("{next}"));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_NEW_SEED if is_click => {
            doc.apply_or_roll_seed();
            SemanticOutcome::Ok
        }
        NID_SAVE if is_click => {
            match persist::save_game(doc, fs) {
                Ok(()) => {
                    doc.sem_log.log_file(
                        0,
                        LogActor::Agent,
                        "save",
                        SAVE_PATH,
                        &format!("seed={} D{} T{}", doc.seed, doc.depth, doc.turn),
                    );
                }
                Err(e) => {
                    doc.status = format!("Save failed: {e}");
                    doc.sem_log.log_error(0, NID_SAVE, "save", SAVE_PATH, &e);
                }
            }
            SemanticOutcome::Ok
        }
        NID_LOAD if is_click => {
            match persist::load_game(doc, fs) {
                Ok(()) => {
                    doc.sem_log.log_file(
                        0,
                        LogActor::Agent,
                        "load",
                        SAVE_PATH,
                        &format!("seed={} D{} T{}", doc.seed, doc.depth, doc.turn),
                    );
                }
                Err(e) => {
                    doc.status = format!("Load failed: {e}");
                    doc.sem_log.log_error(0, NID_LOAD, "load", SAVE_PATH, &e);
                }
            }
            SemanticOutcome::Ok
        }
        NID_AUTO_EXPLORE if is_click => {
            doc.auto_explore_step();
            sync_hall_if_ended(doc, fs);
            SemanticOutcome::Ok
        }
        NID_DESCEND if is_click => {
            doc.descend_stairs();
            sync_hall_if_ended(doc, fs);
            SemanticOutcome::Ok
        }
        NID_CYCLE_TARGET => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.cycle_target_dir(false);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => {
                let s = arg.trim();
                if verb_eq(s, "dec") || verb_eq(s, "prev") || s.starts_with('-') {
                    doc.cycle_target_dir(true);
                    SemanticOutcome::Ok
                } else if verb_eq(s, "inc") || verb_eq(s, "next") || s.starts_with('+') {
                    doc.cycle_target_dir(false);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TOGGLE_TORCH if is_toggle => {
            doc.torch_glow = !doc.torch_glow;
            doc.status = format!(
                "Torchlight Glow: {}",
                if doc.torch_glow { "ON" } else { "OFF" }
            );
            SemanticOutcome::Ok
        }
        NID_TOGGLE_GRID if is_toggle => {
            doc.show_grid = !doc.show_grid;
            doc.status = format!("Tile Grid: {}", if doc.show_grid { "ON" } else { "OFF" });
            SemanticOutcome::Ok
        }
        NID_BTN_HALL | NID_TAB_HALL => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                doc.side_tab = SideTab::Hall;
                doc.status = format!("Hall of Fame ({} recorded runs)", doc.hall.len());
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_BTN_HELP | NID_TAB_LEGEND => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                doc.side_tab = SideTab::Legend;
                doc.status = String::from("Legend & Controls");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TAB_NEARBY => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                doc.side_tab = SideTab::Nearby;
                doc.status = String::from("Showing nearby visible threats & loot");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Dungeon Map Canvas supports Focus, Invoke, Scroll (directional step), Command & SetValue!
        NID_DUNGEON_MAP => match action {
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::None;
                doc.auto_explore_step();
                sync_hall_if_ended(doc, fs);
                SemanticOutcome::Ok
            }
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                doc.focus = FocusField::None;
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Scroll(dir) => {
                doc.focus = FocusField::None;
                let Some((dx, dy)) = parse_direction(dir) else {
                    return SemanticOutcome::Unsupported;
                };
                doc.step_dir(dx, dy);
                sync_hall_if_ended(doc, fs);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Combat Log ScrollArea
        NID_LOG_SCROLL => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                handle_log_scroll(doc, arg)
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Tactical 8-way D-Pad + Wait
        NID_MOVE_NW if is_click => {
            doc.step_dir(-1, -1);
            sync_hall_if_ended(doc, fs);
            SemanticOutcome::Ok
        }
        NID_MOVE_N if is_click => {
            doc.step_dir(0, -1);
            sync_hall_if_ended(doc, fs);
            SemanticOutcome::Ok
        }
        NID_MOVE_NE if is_click => {
            doc.step_dir(1, -1);
            sync_hall_if_ended(doc, fs);
            SemanticOutcome::Ok
        }
        NID_MOVE_W if is_click => {
            doc.step_dir(-1, 0);
            sync_hall_if_ended(doc, fs);
            SemanticOutcome::Ok
        }
        NID_WAIT if is_click => {
            doc.wait_turn();
            sync_hall_if_ended(doc, fs);
            SemanticOutcome::Ok
        }
        NID_MOVE_E if is_click => {
            doc.step_dir(1, 0);
            sync_hall_if_ended(doc, fs);
            SemanticOutcome::Ok
        }
        NID_MOVE_SW if is_click => {
            doc.step_dir(-1, 1);
            sync_hall_if_ended(doc, fs);
            SemanticOutcome::Ok
        }
        NID_MOVE_S if is_click => {
            doc.step_dir(0, 1);
            sync_hall_if_ended(doc, fs);
            SemanticOutcome::Ok
        }
        NID_MOVE_SE if is_click => {
            doc.step_dir(1, 1);
            sync_hall_if_ended(doc, fs);
            SemanticOutcome::Ok
        }

        // 3 Tactical Skills
        NID_SKILL_FIREBALL if is_click => {
            doc.cast_fireball();
            sync_hall_if_ended(doc, fs);
            SemanticOutcome::Ok
        }
        NID_SKILL_SHIELD if is_click => {
            doc.cast_iron_shield();
            sync_hall_if_ended(doc, fs);
            SemanticOutcome::Ok
        }
        NID_SKILL_DASH if is_click => {
            doc.cast_blink_step();
            sync_hall_if_ended(doc, fs);
            SemanticOutcome::Ok
        }

        // Gear, Consumables & Bag
        NID_EQUIP_WEAPON if is_click => {
            doc.status = format!(
                "Equipped Weapon: {} (+{} ATK, total ATK {})",
                doc.hero.weapon.name,
                doc.hero.weapon.power,
                doc.hero.total_atk()
            );
            SemanticOutcome::Ok
        }
        NID_EQUIP_ARMOR if is_click => {
            doc.status = format!(
                "Equipped Armor: {} (+{} DEF, total DEF {})",
                doc.hero.armor.name,
                doc.hero.armor.power,
                doc.hero.total_def()
            );
            SemanticOutcome::Ok
        }
        NID_USE_POTION if is_click => {
            doc.use_potion();
            sync_hall_if_ended(doc, fs);
            SemanticOutcome::Ok
        }
        NID_USE_SCROLL if is_click => {
            doc.use_mana_scroll();
            sync_hall_if_ended(doc, fs);
            SemanticOutcome::Ok
        }
        NID_INTERACT if is_click => {
            doc.interact();
            sync_hall_if_ended(doc, fs);
            SemanticOutcome::Ok
        }
        n if (NID_BAG_BASE..NID_BAG_BASE + INV_CAP as u32).contains(&n) && is_click => {
            let slot = (n - NID_BAG_BASE) as usize;
            doc.use_bag_slot(slot);
            sync_hall_if_ended(doc, fs);
            SemanticOutcome::Ok
        }
        n if (NID_INFO_ROW_BASE..NID_INFO_ROW_BASE + MAX_HALL as u32).contains(&n) && is_click => {
            let row = (n - NID_INFO_ROW_BASE) as usize;
            match doc.side_tab {
                SideTab::Nearby => {
                    let entries = doc.nearby_entries();
                    if let Some(ent) = entries.get(row) {
                        if let Some(eid) = ent.enemy_id {
                            doc.select_enemy(eid);
                        } else {
                            doc.click_map_tile(ent.x, ent.y);
                            sync_hall_if_ended(doc, fs);
                        }
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                SideTab::Hall => {
                    if let Some(entry) = doc.hall.get(row) {
                        let s = entry.seed;
                        doc.start_new_run(s);
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                SideTab::Legend => SemanticOutcome::Unsupported,
            }
        }
        // Known static/unsupported action on valid node IDs
        NID_NEW_RUN
        | NID_NEW_SEED
        | NID_SAVE
        | NID_LOAD
        | NID_AUTO_EXPLORE
        | NID_DESCEND
        | NID_TOGGLE_TORCH
        | NID_TOGGLE_GRID
        | NID_MOVE_NW..=NID_MOVE_SE
        | NID_SKILL_FIREBALL..=NID_SKILL_DASH
        | NID_EQUIP_WEAPON..=NID_INTERACT
        | NID_DEPTH_BADGE
        | NID_VITALS
        | NID_MINIMAP_RADAR
        | NID_LOG_BASE..=NID_STATUS => SemanticOutcome::Unsupported,
        n if (NID_BAG_BASE..NID_BAG_BASE + INV_CAP as u32).contains(&n) => {
            SemanticOutcome::Unsupported
        }
        _ => SemanticOutcome::NotFound,
    }
}

fn sync_hall_if_ended(doc: &mut GameDoc, fs: &mut dyn FsBackend) {
    if doc.hall_recorded {
        if let Err(e) = persist::save_hall(&doc.hall, fs) {
            doc.sem_log.log_error(0, 0, "hall.save", HALL_PATH, &e);
        } else {
            doc.sem_log.log_file(
                0,
                LogActor::App,
                "hall.save",
                HALL_PATH,
                &format!("{} runs", doc.hall.len()),
            );
        }
    }
}
