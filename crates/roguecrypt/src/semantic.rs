//! RogueCrypt — OS-Native Semantic UI tree builder (`<= 96` nodes, ~40 labeled
//! interactive controls, zero overlap) and `OP_SEMANTIC_ACT` router for autonomous
//! LLM gameplay via `fmos-bus ui-tree` / `ui-act`.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::game::GameDoc;
use crate::layout::{self, STATUS_RECT, VIEWPORT_RECT};
use crate::model::{FocusField, SideTab, INV_CAP, MAX_DEPTH, MAX_HALL};
use crate::persist;

// Stable unique non-zero semantic node IDs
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

// Combat Log & Status (85..=88)
pub const NID_LOG_BASE: u32 = 85; // 85..=87 (latest 3 log entries)
pub const NID_STATUS: u32 = 88;

/// Build the bounded (`<= 96` nodes, 35-80 interactive controls) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &GameDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top Toolbar (12 interactive + 1 readout)
    tree.button(NID_NEW_RUN, layout::new_run_rect(), "New Run", true, false);
    tree.textbox(
        NID_SEED_INPUT,
        layout::seed_input_rect(),
        "Dungeon Seed",
        &doc.seed_input,
        doc.focus == FocusField::SeedInput,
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
    tree.button(
        NID_CYCLE_TARGET,
        layout::cycle_target_rect(),
        "Cycle Target (Tab)",
        true,
        doc.selected_enemy_id.is_some(),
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

    // 2. Dungeon Viewport Document (`Role::Document`) + Vitals & Minimap Radar
    let map_summary = doc.dungeon_map_summary();
    tree.document(
        NID_DUNGEON_MAP,
        VIEWPORT_RECT,
        "Dungeon Map",
        &map_summary,
        doc.focus == FocusField::None,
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

    // 6. Bottom-Right Tabs + Rows (3 tabs + 3..5 items)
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
                    tree.list_item(
                        NID_INFO_ROW_BASE + row as u32,
                        layout::info_row_rect(row),
                        &ent.label,
                        &ent.detail,
                        selected,
                    );
                } else {
                    tree.label_val(
                        NID_INFO_ROW_BASE + row as u32,
                        layout::info_row_rect(row),
                        "Nearby",
                        "All clear",
                    );
                }
            }
        }
        SideTab::Hall => {
            if doc.hall.is_empty() {
                tree.label_val(
                    NID_INFO_ROW_BASE,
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
                    tree.list_item(
                        NID_INFO_ROW_BASE + row as u32,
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
                tree.label_val(
                    NID_INFO_ROW_BASE + row as u32,
                    layout::info_row_rect(row),
                    lbl,
                    val,
                );
            }
        }
    }

    // 7. Combat Log (latest 3 lines) + Status Bar
    let log_len = doc.logs.len();
    let start = log_len.saturating_sub(3);
    for idx in 0..3 {
        let val = doc
            .logs
            .get(start + idx)
            .map(|e| format!("T{}: {}", e.turn, e.text))
            .unwrap_or_else(String::new);
        let lbl = format!("Log {}", idx + 1);
        tree.label_val(NID_LOG_BASE + idx as u32, layout::log_line_rect(idx), &lbl, &val);
    }

    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);
    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` against `GameDoc` & `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut GameDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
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
            _ => SemanticOutcome::Unsupported,
        },
        NID_NEW_SEED if is_click => {
            doc.apply_or_roll_seed();
            SemanticOutcome::Ok
        }
        NID_SAVE if is_click => {
            if let Err(e) = persist::save_game(doc, fs) {
                doc.status = format!("Save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD if is_click => {
            if let Err(e) = persist::load_game(doc, fs) {
                doc.status = format!("Load failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_AUTO_EXPLORE if is_click => {
            doc.auto_explore_step();
            if doc.hall_recorded {
                let _ = persist::save_hall(&doc.hall, fs);
            }
            SemanticOutcome::Ok
        }
        NID_DESCEND if is_click => {
            doc.descend_stairs();
            if doc.hall_recorded {
                let _ = persist::save_hall(&doc.hall, fs);
            }
            SemanticOutcome::Ok
        }
        NID_CYCLE_TARGET if is_click => {
            doc.cycle_target();
            SemanticOutcome::Ok
        }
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
        NID_BTN_HALL | NID_TAB_HALL if is_click => {
            doc.side_tab = SideTab::Hall;
            doc.status = format!("Hall of Fame ({} recorded runs)", doc.hall.len());
            SemanticOutcome::Ok
        }
        NID_BTN_HELP | NID_TAB_LEGEND if is_click => {
            doc.side_tab = SideTab::Legend;
            doc.status = String::from("Legend & Controls");
            SemanticOutcome::Ok
        }
        NID_TAB_NEARBY if is_click => {
            doc.side_tab = SideTab::Nearby;
            doc.status = String::from("Showing nearby visible threats & loot");
            SemanticOutcome::Ok
        }

        // Dungeon Map Document supports Focus, Invoke (wait/interact), and direct SetValue commands!
        NID_DUNGEON_MAP => match action {
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::None;
                doc.auto_explore_step();
                if doc.hall_recorded {
                    let _ = persist::save_hall(&doc.hall, fs);
                }
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(cmd) => {
                doc.focus = FocusField::None;
                doc.execute_text_command(cmd);
                if doc.hall_recorded {
                    let _ = persist::save_hall(&doc.hall, fs);
                }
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
        _ => SemanticOutcome::NotFound,
    }
}

fn sync_hall_if_ended(doc: &GameDoc, fs: &mut dyn FsBackend) {
    if doc.hall_recorded {
        let _ = persist::save_hall(&doc.hall, fs);
    }
}
