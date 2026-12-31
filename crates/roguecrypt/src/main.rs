//! RogueCrypt — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! turn-based procedural dungeon roguelike RPG engineered for both human play
//! and autonomous LLM semantic gameplay.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod dungeon;
mod fov;
mod game;
mod layout;
mod model;
mod persist;
mod semantic;
mod sprites;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = game::GameDoc::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::{format, vec};
    use app_semantic::{Role, SemanticAction, SemanticOutcome, ST_INTERACTIVE};
    use gui_core::Color;
    use studio_io::{FsBackend, MemoryFs};

    use crate::dungeon::{generate_level, is_reachable};
    use crate::fov::{compute_fov, has_los};
    use crate::game::GameDoc;
    use crate::layout::{WIN_H, WIN_W};
    use crate::model::{
        map_idx, Enemy, EnemyKind, HallEntry, RunOutcome, SideTab, Tile, HALL_PATH, MAP_H,
        MAP_LEN, MAP_W, MAX_DEPTH, SAVE_PATH, SHOWCASE_SEED,
    };
    use crate::persist;
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, merge_semantic_log, schema_json, COMMANDS,
        NID_APP_CTL, NID_AUTO_EXPLORE, NID_CYCLE_TARGET, NID_DESCEND, NID_DUNGEON_MAP,
        NID_INTERACT, NID_LOAD, NID_LOG_SCROLL, NID_MOVE_E, NID_MOVE_N, NID_MOVE_S, NID_MOVE_W,
        NID_NEW_RUN, NID_NEW_SEED, NID_SAVE, NID_SEED_INPUT, NID_SKILL_DASH, NID_SKILL_FIREBALL,
        NID_SKILL_SHIELD, NID_TAB_HALL, NID_TAB_LEGEND, NID_TAB_NEARBY, NID_TOGGLE_GRID,
        NID_TOGGLE_TORCH, NID_USE_POTION, NID_USE_SCROLL, NID_WAIT,
    };
    use crate::sprites;

    fn rects_overlap(a: gui_core::Rect, b: gui_core::Rect) -> bool {
        a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
    }

    #[test]
    fn showcase_depth1_opens_rich_playable_chamber_with_visible_chest_potion_and_foes() {
        let doc = GameDoc::new();
        assert_eq!(doc.seed, SHOWCASE_SEED);
        assert_eq!(doc.depth, 1);
        assert_eq!(doc.outcome, RunOutcome::Active);

        // Hero stands in torchlit chamber with visible floor, corridors, chest, potion, goblin, skeleton
        assert!(doc.is_visible(doc.hero.x, doc.hero.y));
        assert!(
            doc.chests.iter().any(|c| !c.opened && doc.is_visible(c.x, c.y)),
            "Showcase must show a visible gold treasure chest"
        );
        assert!(
            doc.items.iter().any(|i| doc.is_visible(i.x, i.y)),
            "Showcase must show a visible glowing health potion"
        );
        let vis_foes = doc.visible_enemies();
        assert!(
            vis_foes.iter().any(|e| e.kind == EnemyKind::Goblin),
            "Showcase must have a visible Goblin"
        );
        assert!(
            vis_foes.iter().any(|e| e.kind == EnemyKind::Skeleton),
            "Showcase must have a visible Skeleton"
        );
        assert!(is_reachable(&doc.tiles, (doc.hero.x, doc.hero.y), doc.stairs_pos));
        assert!(doc.logs.len() >= 3);
    }

    #[test]
    fn deterministic_dungeon_connectivity_across_10_seeds_and_all_5_depths() {
        let seeds: [u32; 10] = [
            SHOWCASE_SEED,
            10001,
            20489,
            31337,
            55555,
            64012,
            77777,
            88123,
            99991,
            0xCAFE_BABE,
        ];
        for &seed in &seeds {
            for depth in 1..=MAX_DEPTH {
                let mut eid1 = 1;
                let lvl1 = generate_level(seed, depth, &mut eid1);
                let mut eid2 = 1;
                let lvl2 = generate_level(seed, depth, &mut eid2);

                // Strictly deterministic
                assert_eq!(lvl1.tiles, lvl2.tiles, "seed {seed} depth {depth} nondeterministic tiles");
                assert_eq!(lvl1.hero_start, lvl2.hero_start);
                assert_eq!(lvl1.stairs_pos, lvl2.stairs_pos);
                assert_eq!(lvl1.enemies, lvl2.enemies);

                // Strictly reachable stairs & valid spawn
                assert!(
                    lvl1.tiles[map_idx(lvl1.hero_start.0, lvl1.hero_start.1)].is_walkable(),
                    "hero spawn not walkable on seed {seed} depth {depth}"
                );
                assert_eq!(
                    lvl1.tiles[map_idx(lvl1.stairs_pos.0, lvl1.stairs_pos.1)],
                    Tile::StairsDown
                );
                assert!(
                    is_reachable(&lvl1.tiles, lvl1.hero_start, lvl1.stairs_pos),
                    "stairs unreachable on seed {seed} depth {depth}"
                );

                // Depth 5 always spawns the Crypt Lord Boss
                if depth == MAX_DEPTH {
                    assert!(
                        lvl1.enemies.iter().any(|e| e.kind == EnemyKind::CryptLord),
                        "Depth 5 must spawn Crypt Lord on seed {seed}"
                    );
                }
            }
        }
    }

    #[test]
    fn pure_integer_fov_visibility_and_wall_occlusion() {
        let mut tiles = vec![Tile::Floor; MAP_LEN];
        // Build vertical stone wall at x = 10 spanning y = 4..=16
        for y in 4..=16 {
            tiles[map_idx(10, y)] = Tile::Wall;
        }
        let mut vis = vec![false; MAP_LEN];
        let mut exp = vec![false; MAP_LEN];
        let mut light = vec![0u8; MAP_LEN];

        compute_fov(&tiles, 7, 10, 0, &mut vis, &mut exp, &mut light);

        // Origin is brightly lit
        assert!(vis[map_idx(7, 10)]);
        assert_eq!(light[map_idx(7, 10)], 255);

        // Wall itself is visible, tile directly behind wall is occluded!
        assert!(vis[map_idx(10, 10)], "facing wall must be visible");
        assert!(!vis[map_idx(11, 10)], "tile behind wall must be occluded");
        assert!(!vis[map_idx(12, 10)], "deep tile behind wall must be occluded");
        assert!(!has_los(&tiles, 7, 10, 12, 10));

        // Open side has clear LOS & monotonically decreasing torchlight with distance
        assert!(vis[map_idx(4, 10)]);
        assert!(light[map_idx(7, 10)] > light[map_idx(5, 10)]);
        assert!(light[map_idx(5, 10)] > light[map_idx(2, 10)]);

        // Move hero away: previously seen tiles remain explored (fog-of-war) even when no longer visible
        compute_fov(&tiles, 2, 2, 1, &mut vis, &mut exp, &mut light);
        assert!(!vis[map_idx(7, 10)]);
        assert!(exp[map_idx(7, 10)]);
    }

    #[test]
    fn combat_skills_potion_chest_levelup_and_descend_progression() {
        let mut doc = GameDoc::new();

        // 1. Cast Iron Shield (+4 DEF for 6 turns, costs 4 MP)
        let base_def = doc.hero.total_def();
        let mp0 = doc.hero.mp;
        assert!(doc.cast_iron_shield());
        assert_eq!(doc.hero.mp, mp0 - 4);
        assert_eq!(doc.hero.total_def(), base_def + 4);
        assert!(doc.hero.shield_turns >= 5);

        // 2. Cast Fireball against visible Goblin / Skeleton (costs 5 MP)
        let total_hp_before: i32 = doc.enemies.iter().map(|e| e.hp).sum();
        assert!(doc.cast_fireball());
        let total_hp_after: i32 = doc.enemies.iter().map(|e| e.hp).sum();
        assert!(total_hp_after < total_hp_before, "Fireball must damage visible enemy");

        // 3. Use Mana Scroll to recover MP
        let mp_before_scroll = doc.hero.mp;
        assert!(doc.use_mana_scroll());
        assert!(doc.hero.mp > mp_before_scroll);

        // 4. Blink Step tactical dash moves hero cleanly
        let pos0 = (doc.hero.x, doc.hero.y);
        doc.hero.facing_dx = 0;
        doc.hero.facing_dy = -1;
        assert!(doc.cast_blink_step());
        assert_ne!((doc.hero.x, doc.hero.y), pos0);

        // 5. Bump-to-attack melee combat & level-up progression
        doc.enemies.clear();
        let ex = doc.hero.x + 1;
        let ey = doc.hero.y;
        doc.tiles[map_idx(ex, ey)] = Tile::Floor;
        let mut dummy = Enemy::new(900, EnemyKind::Goblin, ex, ey, 1);
        dummy.hp = 4;
        dummy.xp_value = 30; // Guarantees Level 1 -> Level 2
        doc.enemies.push(dummy);
        doc.recompute_fov();

        let lv0 = doc.hero.level;
        assert!(doc.step_dir(1, 0));
        assert!(!doc.enemies[0].alive(), "bump melee must slay adjacent weakened goblin");
        assert!(doc.hero.level > lv0, "slaying high-XP foe must trigger Level Up");

        // 6. Health Potion heals damaged hero
        doc.hero.hp = 10;
        let pots0 = doc.hero.potions;
        assert!(doc.use_potion());
        assert_eq!(doc.hero.potions, pots0 - 1);
        assert!(doc.hero.hp > 10);

        // 7. Opening Chest awards gold + gear
        let cx = doc.chests[0].x;
        let cy = doc.chests[0].y;
        doc.hero.x = cx - 1;
        doc.hero.y = cy;
        doc.tiles[map_idx(cx - 1, cy)] = Tile::Floor;
        let gold0 = doc.hero.gold;
        assert!(doc.step_dir(1, 0));
        assert!(doc.chests[0].opened);
        assert!(doc.hero.gold > gold0);

        // 8. Descend stairs advances depth 1 -> 2 -> ... -> 5 and defeats Crypt Lord for Victory!
        for expected_depth in 2..=MAX_DEPTH {
            doc.hero.x = doc.stairs_pos.0;
            doc.hero.y = doc.stairs_pos.1;
            assert!(doc.descend_stairs());
            assert_eq!(doc.depth, expected_depth);
        }
        assert!(doc.enemies.iter().any(|e| e.kind == EnemyKind::CryptLord && e.alive()));

        // On Depth 5, cannot win while Crypt Lord lives
        doc.hero.x = doc.stairs_pos.0;
        doc.hero.y = doc.stairs_pos.1;
        assert!(doc.descend_stairs());
        assert_eq!(doc.outcome, RunOutcome::Active);

        // Slay Crypt Lord -> claim Crypt Altar -> Victory!
        for e in &mut doc.enemies {
            if e.kind == EnemyKind::CryptLord {
                e.hp = 0;
            }
        }
        assert!(doc.descend_stairs());
        assert_eq!(doc.outcome, RunOutcome::Victory);
        assert_eq!(doc.hall.len(), 1);
        assert!(doc.hall[0].victory);
    }

    #[test]
    fn enemy_ai_chases_when_visible_and_attacks_when_adjacent() {
        let mut doc = GameDoc::new();
        doc.enemies.clear();
        doc.tiles = vec![Tile::Floor; MAP_LEN];
        doc.hero.x = 5;
        doc.hero.y = 5;
        doc.enemies.push(Enemy::new(50, EnemyKind::Skeleton, 8, 5, 1));
        doc.recompute_fov();

        // Wait 2 turns -> Skeleton sees hero, gets alerted, closes distance from 3 to 1
        assert!(doc.wait_turn());
        assert!(doc.enemies[0].alerted);
        assert!(doc.enemies[0].x < 8, "alerted enemy must chase hero");
        assert!(doc.wait_turn());

        // Now adjacent -> waiting lets Skeleton strike hero
        let hp_before = doc.hero.hp;
        assert!(doc.wait_turn());
        assert!(doc.hero.hp < hp_before, "adjacent enemy must attack hero on its turn");
    }

    #[test]
    fn save_load_and_hall_of_fame_persistence_via_memory_fs() {
        let mut fs = MemoryFs::new();
        let mut doc = GameDoc::new();
        doc.step_dir(1, 0);
        doc.cast_iron_shield();
        doc.hero.gold = 142;
        doc.score = 380;

        // Populate 6 hall runs -> must keep sorted Top 5
        doc.hall = vec![
            HallEntry { seed: 111, depth: 2, level: 2, turns: 40, gold: 30, score: 200, victory: false },
            HallEntry { seed: 222, depth: 5, level: 6, turns: 180, gold: 250, score: 1500, victory: true },
            HallEntry { seed: 333, depth: 3, level: 4, turns: 90, gold: 80, score: 650, victory: false },
            HallEntry { seed: 444, depth: 4, level: 5, turns: 120, gold: 140, score: 920, victory: false },
            HallEntry { seed: 555, depth: 1, level: 1, turns: 15, gold: 10, score: 90, victory: false },
            HallEntry { seed: 666, depth: 5, level: 7, turns: 160, gold: 300, score: 1850, victory: true },
        ];
        doc.hall.sort_by(|a, b| b.score.cmp(&a.score));
        doc.hall.truncate(5);

        persist::save_game(&mut doc, &mut fs).expect("save_game must succeed");
        assert!(fs.read_file(SAVE_PATH, 65536).is_ok());
        assert!(fs.read_file(HALL_PATH, 16384).is_ok());

        let mut loaded = GameDoc::new();
        loaded.start_new_run(99999);
        assert_ne!(loaded.seed, doc.seed);

        persist::load_game(&mut loaded, &fs).expect("load_game must succeed");
        persist::load_hall(&mut loaded, &fs);

        assert_eq!(loaded.seed, doc.seed);
        assert_eq!(loaded.depth, doc.depth);
        assert_eq!(loaded.turn, doc.turn);
        assert_eq!(loaded.score, doc.score);
        assert_eq!(loaded.hero.x, doc.hero.x);
        assert_eq!(loaded.hero.y, doc.hero.y);
        assert_eq!(loaded.hero.hp, doc.hero.hp);
        assert_eq!(loaded.hero.mp, doc.hero.mp);
        assert_eq!(loaded.hero.gold, 142);
        assert_eq!(loaded.hero.shield_turns, doc.hero.shield_turns);
        assert_eq!(loaded.tiles, doc.tiles);
        assert_eq!(loaded.explored, doc.explored);
        assert_eq!(loaded.hall.len(), 5);
        assert_eq!(loaded.hall[0].score, 1850);
        assert_eq!(loaded.hall[1].score, 1500);
        assert_eq!(loaded.hall[4].score, 200);
    }

    #[test]
    fn semantic_tree_invariants_zero_overlap_and_autonomous_llm_gameplay() {
        let mut doc = GameDoc::new();
        let mut fs = MemoryFs::new();

        // Validate across all 3 side tabs (Nearby, Hall, Legend)
        for tab in [SideTab::Nearby, SideTab::Hall, SideTab::Legend] {
            doc.side_tab = tab;
            if tab == SideTab::Hall {
                doc.hall.push(HallEntry {
                    seed: 42719,
                    depth: 3,
                    level: 4,
                    turns: 88,
                    gold: 110,
                    score: 740,
                    victory: false,
                });
            }
            let tree = build_semantic_tree(&doc);
            tree.assert_valid_v3(WIN_W, WIN_H);

            let interactive = tree
                .nodes()
                .iter()
                .filter(|n| (n.states & ST_INTERACTIVE) != 0)
                .count();
            assert!(
                (35..=80).contains(&interactive),
                "tab {:?}: expected 35..=80 interactive controls, got {}",
                tab,
                interactive
            );
            assert!(tree.len() <= 96);

            // Strict pairwise non-overlap across EVERY semantic node rect!
            let nodes = tree.nodes();
            for i in 0..nodes.len() {
                for j in (i + 1)..nodes.len() {
                    assert!(
                        !rects_overlap(nodes[i].rect, nodes[j].rect),
                        "tab {:?}: semantic overlap between {} ('{}' {:?}) and {} ('{}' {:?})",
                        tab,
                        nodes[i].id,
                        nodes[i].label,
                        nodes[i].rect,
                        nodes[j].id,
                        nodes[j].label,
                        nodes[j].rect
                    );
                }
            }

            // Dungeon Map Role::Canvas exists and has structured readout
            let map_node = tree.find(NID_DUNGEON_MAP).expect("NID_DUNGEON_MAP missing");
            assert_eq!(map_node.role, Role::Canvas);
            assert!(map_node.value.contains("D1/5"));
            assert!(map_node.value.contains("@("));
            assert!(map_node.value.contains("HP"));
        }

        // Autonomous LLM play-turn simulation via handle_semantic_act ONLY!
        doc = GameDoc::new();
        let fp0 = build_semantic_tree(&doc).fingerprint();

        // 1. Directional move East
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_MOVE_E, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.turn, 1);
        assert_ne!(build_semantic_tree(&doc).fingerprint(), fp0);

        // 2. Cast Fireball, Iron Shield, Blink Dash, Wait
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SKILL_FIREBALL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SKILL_SHIELD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SKILL_DASH, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_WAIT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // 3. Consumables, Interact, Auto-Explore, Descend Stairs, Toggles, Tabs
        for nid in [
            NID_USE_POTION,
            NID_USE_SCROLL,
            NID_INTERACT,
            NID_AUTO_EXPLORE,
            NID_DESCEND,
            NID_MOVE_N,
            NID_MOVE_S,
            NID_MOVE_W,
            NID_TAB_HALL,
            NID_TAB_LEGEND,
            NID_TAB_NEARBY,
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, nid, SemanticAction::Invoke),
                SemanticOutcome::Ok
            );
        }
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TOGGLE_TORCH, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TOGGLE_GRID, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );

        // 4. Direct command via Dungeon Map Document SetValue
        let t_before = doc.turn;
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_DUNGEON_MAP,
                SemanticAction::SetValue("wait")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.turn, t_before + 1);

        // 5. Save & Load + Seed SetValue + New Seed + New Run
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SAVE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_SEED_INPUT,
                SemanticAction::SetValue("77889")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_NEW_SEED, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.seed, 77889);
        assert_eq!(doc.turn, 0);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOAD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.seed, SHOWCASE_SEED);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_NEW_RUN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.turn, 0);
    }

    #[test]
    fn pixel_art_sprites_are_strictly_16x16_and_lighting_shader_is_valid() {
        let all_sprites: [&[&str; 16]; 13] = [
            &sprites::SPRITE_HERO,
            &sprites::SPRITE_GOBLIN,
            &sprites::SPRITE_SKELETON,
            &sprites::SPRITE_SLIME,
            &sprites::SPRITE_WRAITH,
            &sprites::SPRITE_BOSS,
            &sprites::SPRITE_CHEST_CLOSED,
            &sprites::SPRITE_CHEST_OPEN,
            &sprites::SPRITE_POTION,
            &sprites::SPRITE_SCROLL,
            &sprites::SPRITE_GOLD,
            &sprites::SPRITE_SWORD,
            &sprites::SPRITE_ARMOR,
        ];
        for (idx, spr) in all_sprites.iter().enumerate() {
            assert_eq!(spr.len(), 16, "sprite {idx} must have 16 rows");
            let mut opaque = 0usize;
            for (r, row) in spr.iter().enumerate() {
                assert_eq!(row.len(), 16, "sprite {idx} row {r} must be 16 chars");
                for &b in row.as_bytes() {
                    if b != b'.' {
                        assert!(
                            sprites::palette_char(b).is_some(),
                            "sprite {idx} row {r} unknown palette char '{}'",
                            b as char
                        );
                        opaque += 1;
                    }
                }
            }
            assert!(opaque >= 30, "sprite {idx} too sparse ({opaque} px)");
        }

        // Pure-integer torchlight vs fog-of-war vs unexplored ordering
        let base = Color::rgb(120, 110, 100);
        let lit = sprites::shade_pixel(base, true, true, 240, true);
        let fog = sprites::shade_pixel(base, false, true, 0, true);
        let dark = sprites::shade_pixel(base, false, false, 0, true);
        assert!(lit.r > fog.r && fog.b > fog.r, "fog-of-war must be cool blue tinted");
        assert!(fog.b > dark.b, "fog-of-war must be lighter than unexplored void");
        assert_eq!(format!("{:?}", (MAP_W, MAP_H)), "(32, 22)");
    }

    #[test]
    fn auto_explore_halts_on_foes_and_navigates_when_clear() {
        let mut doc = GameDoc::new();
        // On Showcase start, Goblin & Skeleton are visible -> Auto-Explore halts & targets foe
        assert!(doc.auto_explore_step());
        assert!(doc.selected_enemy_id.is_some());
        assert!(doc.status.contains("Auto-Explore halted"));

        // Clear enemies -> Auto-Explore steps toward visible loot/chest/frontier
        doc.enemies.clear();
        let pos0 = (doc.hero.x, doc.hero.y);
        assert!(doc.auto_explore_step());
        assert_ne!((doc.hero.x, doc.hero.y), pos0, "Auto-Explore must advance when room is clear");
    }

    #[test]
    fn crypt_lord_boss_telegraphs_and_unleashes_dark_nova() {
        let mut doc = GameDoc::new();
        doc.depth = MAX_DEPTH;
        doc.enemies.clear();
        doc.tiles = vec![Tile::Floor; MAP_LEN];
        doc.hero.x = 10;
        doc.hero.y = 10;
        doc.hero.hp = 80;
        doc.hero.max_hp = 80;
        doc.enemies.push(Enemy::new(999, EnemyKind::CryptLord, 12, 10, MAX_DEPTH));
        doc.recompute_fov();

        // Wait 3 turns: boss spots hero, charges Dark Nova (telegraph on turn 2), unleashes on turn 3
        let mut saw_telegraph = false;
        let mut saw_nova = false;
        for _ in 0..4 {
            doc.wait_turn();
            if doc.logs.iter().any(|l| l.text.contains("charges DARK NOVA")) {
                saw_telegraph = true;
            }
            if doc.logs.iter().any(|l| l.text.contains("DARK NOVA")) {
                saw_nova = true;
            }
        }
        assert!(saw_telegraph, "Crypt Lord must telegraph Dark Nova");
        assert!(saw_nova, "Crypt Lord must unleash Dark Nova");
    }

    #[test]
    fn layout_hit_testing_and_corrupt_save_resilience() {
        use crate::layout::{hit_ui, screen_to_tile, UiTarget, MAP_ORIGIN_X, MAP_ORIGIN_Y, TILE_PX};
        assert_eq!(screen_to_tile(MAP_ORIGIN_X, MAP_ORIGIN_Y), Some((0, 0)));
        assert_eq!(
            screen_to_tile(MAP_ORIGIN_X + 7 * TILE_PX + 4, MAP_ORIGIN_Y + 10 * TILE_PX + 4),
            Some((7, 10))
        );
        assert_eq!(screen_to_tile(0, 0), None);
        assert_eq!(hit_ui(15, 45, SideTab::Nearby), Some(UiTarget::NewRun));
        assert_eq!(hit_ui(620, 235, SideTab::Nearby), Some(UiTarget::MoveDir(0, -1)));
        assert_eq!(hit_ui(620, 265, SideTab::Nearby), Some(UiTarget::Wait));
        assert_eq!(hit_ui(760, 235, SideTab::Nearby), Some(UiTarget::SkillFireball));

        let mut doc = GameDoc::new();
        assert!(persist::deserialize_save_json(&mut doc, "{corrupt json").is_err());
        assert!(persist::deserialize_hall_json("invalid").is_empty());
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_scroll_and_adjust() {
        let mut doc = GameDoc::new();
        let mut fs = MemoryFs::new();

        // NID_APP_CTL Command + SetValue fallback
        let t0 = doc.turn;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("move e")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.turn, t0 + 1);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("wait")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.turn, t0 + 2);

        // Skills, consumables, attack, descend, auto, bag, torch, grid, tab, save, load, seed, new
        for cmd in [
            "shield",
            "fireball",
            "scroll",
            "potion",
            "dash n",
            "interact",
            "auto",
            "descend",
            "target next",
            "target prev",
            "attack",
            "torch off",
            "torch toggle",
            "grid on",
            "grid off",
            "tab hall",
            "tab legend",
            "tab nearby",
            "save",
            "seed 55123",
            "load",
            "new",
            "log.scroll up",
            "log.scroll top",
            "log.scroll bottom",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "command '{cmd}' should return Ok"
            );
        }

        // Scroll on NID_DUNGEON_MAP moves hero; Scroll & Adjust on NID_LOG_SCROLL scroll log
        let turn_before = doc.turn;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DUNGEON_MAP, SemanticAction::Scroll("e")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.turn, turn_before + 1);

        for i in 0..8 {
            doc.push_log(crate::model::LogKind::Info, &format!("Extra log line {i}"));
        }
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOG_SCROLL, SemanticAction::Scroll("up")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.log_scroll, 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOG_SCROLL, SemanticAction::Adjust("+2")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.log_scroll, 3);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOG_SCROLL, SemanticAction::Scroll("bottom")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.log_scroll, 0);

        // Adjust on NID_SEED_INPUT & NID_CYCLE_TARGET
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SEED_INPUT, SemanticAction::Adjust("+10")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.seed_input, format!("{}", SHOWCASE_SEED + 10));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CYCLE_TARGET, SemanticAction::Adjust("inc")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CYCLE_TARGET, SemanticAction::Adjust("dec")),
            SemanticOutcome::Ok
        );

        // Malformed commands return Unsupported cleanly
        for bad in ["", "unknown_verb", "bag 9", "tab invalid", "torch maybe", "log.scroll bogus"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for '{bad}'"
            );
        }

        build_semantic_tree(&doc).assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_logger_bounded_redacted_and_dispatch_logged() {
        let mut doc = GameDoc::new();
        let mut fs = MemoryFs::new();
        let tree = build_semantic_tree(&doc);
        let mut log = core::mem::replace(
            &mut doc.sem_log,
            app_semantic::SemanticLogger::new("roguecrypt"),
        );

        let out = app_semantic::dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("wait")),
            &mut log,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        let domain_log = core::mem::replace(&mut doc.sem_log, log);
        merge_semantic_log(&mut doc.sem_log, &domain_log);
        assert!(doc.sem_log.len() >= 2);
        assert_eq!(doc.sem_log.entries()[0].kind, app_semantic::LogKind::Cmd);

        app_semantic::assert_logger_bounded_and_redacted(&mut doc.sem_log);
    }

    #[test]
    fn schema_json_is_valid_bounded_and_synced_with_disk() {
        let doc = GameDoc::new();
        let generated = schema_json(&doc);
        assert!(
            generated.len() <= app_semantic::SCHEMA_JSON_MAX,
            "roguecrypt schema exceeded 8 KiB: {}B",
            generated.len()
        );
        assert!(generated.contains("\"app_id\":\"roguecrypt\""));
        for c in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", c.verb);
            assert!(generated.contains(&needle), "missing verb {}", c.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= app_semantic::SCHEMA_JSON_MAX);
        assert_eq!(
            disk, generated,
            "checked-in roguecrypt/semantic.schema.json is out of sync with schema_json(&GameDoc::new())"
        );
    }
}
