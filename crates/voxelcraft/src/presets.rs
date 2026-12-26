//! VoxelCraft — Built-in 16×16×16 3D showcase presets (Fantasy Watchtower Island,
//! Cyber Mech, Floating Tree, and Blank Grid).
#![deny(clippy::float_arithmetic)]

use crate::model::{Preset, VoxelGrid};

// Palette 1-based indices matching `DEFAULT_PALETTE`
const SLATE: u8 = 1;
const STONE: u8 = 2;
const LIGHT_STONE: u8 = 3;
const FOAM: u8 = 4;
const DARK_OAK: u8 = 5;
const TIMBER: u8 = 6;
const SANDSTONE: u8 = 7;
const DEEP_PINE: u8 = 8;
const MOSS: u8 = 9;
const SUNLIT_LEAF: u8 = 10;
const DEEP_WATER: u8 = 11;
const SKY_CYAN: u8 = 12;
const AMBER: u8 = 13;
const GLOW_GOLD: u8 = 14;
const CRIMSON: u8 = 15;
const VIOLET: u8 = 16;

pub fn build_preset(preset: Preset) -> VoxelGrid {
    match preset {
        Preset::CastleTower => build_fantasy_watchtower_island(),
        Preset::CyberMech => build_cyber_mech(),
        Preset::FloatingTree => build_floating_tree(),
        Preset::BlankGrid => VoxelGrid::new_empty(),
    }
}

/// Default startup showcase: 16×16×16 **Fantasy Watchtower Island**
///
/// Features designed specifically for the default 45° isometric 3/4 view (`+X` right-front,
/// `+Z` left-front, `+Y` up):
/// - Layered floating rocky island base (`y = 0..4`) with tapered slate/timber cliffs & mossy top
/// - Medieval stone watchtower (`x = 2..8, z = 2..8, y = 4..14`) with slate plinth, masonry variation,
///   recessed dark oak doorway, glowing warm-gold windows on BOTH front faces (`+X` and `+Z`),
///   projecting battlements/crenellations, warm timber parapet floor, and a fluttering crimson flag
/// - Multi-tiered emerald pine tree (`x = 10..15, z = 2..7, y = 4..12`) with sunlit leaf tips
/// - Shimmering blue spring & cascading waterfall (`x = 8..13, z = 9..14`) pouring over the front
///   cliff edge down to `y = 0` with frothy white foam splash
pub fn build_fantasy_watchtower_island() -> VoxelGrid {
    let mut g = VoxelGrid::new_empty();

    // 1. Floating Island Underside & Cliff Base (y = 0..3)
    // Tapered craggy slate core hanging underneath the island
    g.fill_box(5, 0, 5, 9, 0, 9, SLATE);
    g.fill_box(4, 1, 4, 11, 1, 11, SLATE);
    // Carve corners on y=1 for organic craggy silhouette
    for &(x, z) in &[(4, 4), (11, 4), (4, 11), (11, 11)] {
        g.set(x, 1, z, 0);
    }
    // Earth & slate rocky cliff stratum (y = 2)
    g.fill_box(2, 2, 2, 13, 2, 13, TIMBER);
    for z in 2..=13 {
        for x in 2..=13 {
            let edge = x == 2 || x == 13 || z == 2 || z == 13;
            let corner = (x <= 3 || x >= 12) && (z <= 3 || z >= 12);
            if corner && (x + z) % 2 == 0 {
                g.set(x, 2, z, 0);
            } else if edge && (x + z) % 3 == 0 {
                g.set(x, 2, z, SLATE);
            } else if (x * 3 + z * 5) % 4 == 0 {
                g.set(x, 2, z, DARK_OAK);
            }
        }
    }

    // Upper cliff & mossy grass plateau (y = 3)
    g.fill_box(1, 3, 1, 14, 3, 14, MOSS);
    for &(x, z) in &[
        (1, 1),
        (2, 1),
        (1, 2),
        (14, 1),
        (13, 1),
        (14, 2),
        (1, 14),
        (2, 14),
        (1, 13),
        (14, 14),
        (13, 14),
        (14, 13),
    ] {
        g.set(x, 3, z, 0);
    }
    // Grass texture variation & cliff overhangs
    for z in 1..=14 {
        for x in 1..=14 {
            if g.get(x, 3, z) == MOSS {
                if (x + z * 2) % 5 == 0 {
                    g.set(x, 3, z, SUNLIT_LEAF);
                } else if (x * 3 + z) % 7 == 0 {
                    g.set(x, 3, z, DEEP_PINE);
                }
            }
        }
    }
    // Gentle mossy rise under the tower & pine tree (y = 4)
    g.fill_box(2, 4, 2, 11, 4, 9, MOSS);
    g.fill_box(11, 4, 3, 13, 4, 7, MOSS);
    for &(x, z) in &[(2, 2), (11, 2), (2, 9), (11, 9)] {
        g.set(x, 4, z, SUNLIT_LEAF);
    }
    // Mossy tufts along edges
    g.set(3, 4, 11, SUNLIT_LEAF);
    g.set(4, 4, 12, MOSS);
    g.set(13, 4, 8, DEEP_PINE);

    // 2. Cobblestone Path leading from Tower Door toward Front Cliff
    for &(x, z) in &[
        (5, 9),
        (5, 10),
        (6, 10),
        (6, 11),
        (7, 11),
        (8, 10),
    ] {
        g.set(x, 3, z, SANDSTONE);
    }
    g.set(5, 4, 9, LIGHT_STONE);

    // 3. Blue Spring Pool & Cascading Waterfall (front-right cliff x=9..12, z=9..14)
    // Recessed spring basin on plateau (y = 3..4)
    g.fill_box(9, 4, 8, 11, 4, 9, 0); // clear moss where pool sits
    g.fill_box(9, 3, 8, 12, 3, 11, DEEP_WATER);
    g.fill_box(10, 3, 9, 11, 3, 12, SKY_CYAN);
    // Stone rim around spring head
    g.set(8, 4, 8, STONE);
    g.set(9, 4, 7, SLATE);
    g.set(12, 4, 8, STONE);
    // Waterfall lip pouring over front +Z/+X cliff corner (z = 12..14)
    g.set(10, 3, 13, SKY_CYAN);
    g.set(11, 3, 13, SKY_CYAN);
    g.set(10, 2, 13, SKY_CYAN);
    g.set(11, 2, 13, DEEP_WATER);
    g.set(10, 2, 14, SKY_CYAN);
    g.set(11, 2, 14, SKY_CYAN);
    g.set(10, 1, 14, DEEP_WATER);
    g.set(11, 1, 14, SKY_CYAN);
    g.set(10, 0, 14, FOAM);
    g.set(11, 0, 14, SKY_CYAN);
    // Frothy splash pool mist at bottom (y = 0)
    g.set(9, 0, 14, FOAM);
    g.set(12, 0, 14, FOAM);
    g.set(10, 0, 13, DEEP_WATER);
    g.set(11, 0, 13, FOAM);
    // Crest foam at waterfall lip
    g.set(10, 3, 12, FOAM);

    // 4. Stone Watchtower (x = 3..8, z = 3..8, y = 4..14)
    // Heavy slate foundation plinth (y = 4..5)
    g.fill_box(3, 4, 3, 8, 5, 8, SLATE);
    // Bevel tower corners slightly at base for architectural heft
    g.set(3, 5, 3, STONE);
    g.set(8, 5, 8, STONE);

    // Main stone tower shaft (y = 6..11), hollow interior with masonry coursing
    for y in 6..=11 {
        for z in 3..=8 {
            for x in 3..=8 {
                let wall = x == 3 || x == 8 || z == 3 || z == 8;
                if wall {
                    let is_corner = (x == 3 || x == 8) && (z == 3 || z == 8);
                    let col = if is_corner && y % 2 == 0 {
                        LIGHT_STONE
                    } else if (x + y * 2 + z) % 5 == 0 {
                        SLATE
                    } else if (x * 2 + y + z) % 7 == 0 {
                        LIGHT_STONE
                    } else {
                        STONE
                    };
                    g.set(x, y, z, col);
                } else if y == 6 || y == 11 {
                    g.set(x, y, z, TIMBER); // interior floor & parapet deck
                }
            }
        }
    }

    // Recessed Dark Oak Arched Doorway on +Z front wall (x = 5..6, z = 8, y = 5..7)
    g.set(5, 5, 8, DARK_OAK);
    g.set(6, 5, 8, DARK_OAK);
    g.set(5, 6, 8, DARK_OAK);
    g.set(6, 6, 8, DARK_OAK);
    // Sandstone lintel & warm lantern sconce next to door
    g.set(5, 7, 8, SANDSTONE);
    g.set(6, 7, 8, SANDSTONE);
    g.set(7, 6, 8, AMBER);
    g.set(7, 6, 9, GLOW_GOLD); // hanging porch lantern

    // Glowing Warm-Gold Watchtower Windows on BOTH camera-facing walls (+Z and +X)!
    // +Z front tall glowing window (x = 5..6, z = 8, y = 9..10)
    g.set(5, 9, 8, GLOW_GOLD);
    g.set(6, 9, 8, GLOW_GOLD);
    g.set(5, 10, 8, GLOW_GOLD);
    g.set(6, 10, 8, AMBER);
    g.set(4, 9, 8, LIGHT_STONE);
    g.set(7, 9, 8, LIGHT_STONE);
    // Warm interior backing glow behind window
    g.set(5, 9, 7, AMBER);
    g.set(6, 9, 7, AMBER);

    // +X right-facing glowing window (x = 8, z = 5..6, y = 8..10)
    g.set(8, 8, 5, AMBER);
    g.set(8, 8, 6, AMBER);
    g.set(8, 9, 5, GLOW_GOLD);
    g.set(8, 9, 6, GLOW_GOLD);
    g.set(8, 10, 5, GLOW_GOLD);
    g.set(8, 10, 6, GLOW_GOLD);
    g.set(7, 9, 5, AMBER);
    g.set(7, 9, 6, AMBER);

    // Projecting Corbelled Battlements & Parapet Crown (x = 2..9, z = 2..9, y = 12..13)
    // Corbel ledge (y = 12)
    for z in 2..=9 {
        for x in 2..=9 {
            let outer = x == 2 || x == 9 || z == 2 || z == 9;
            if outer {
                let col = if (x + z) % 2 == 0 { LIGHT_STONE } else { STONE };
                g.set(x, 12, z, col);
            } else {
                g.set(x, 12, z, TIMBER); // wooden walkway roof deck
            }
        }
    }
    // Crenellations / Merlons around perimeter (y = 13)
    for z in 2..=9 {
        for x in 2..=9 {
            let outer = x == 2 || x == 9 || z == 2 || z == 9;
            if outer {
                let is_corner = (x == 2 || x == 9) && (z == 2 || z == 9);
                let merlon = is_corner
                    || ((x == 2 || x == 9) && (z == 4 || z == 7))
                    || ((z == 2 || z == 9) && (x == 4 || x == 7));
                if merlon {
                    g.set(x, 13, z, if is_corner { LIGHT_STONE } else { STONE });
                }
            }
        }
    }
    // Glowing Beacon Brazier in center of parapet roof (x = 5..6, z = 5..6, y = 13)
    g.set(5, 13, 5, SLATE);
    g.set(6, 13, 5, SLATE);
    g.set(5, 13, 6, AMBER);
    g.set(6, 13, 6, GLOW_GOLD);
    g.set(6, 14, 6, GLOW_GOLD);

    // Tall Corner Flagpole & Crimson Banner (x = 3, z = 3, y = 13..15)
    g.set(3, 13, 3, TIMBER);
    g.set(3, 14, 3, TIMBER);
    g.set(3, 15, 3, AMBER);
    g.set(4, 15, 3, CRIMSON);
    g.set(5, 15, 3, CRIMSON);
    g.set(4, 14, 3, CRIMSON);
    g.set(5, 14, 4, CRIMSON);

    // 5. Lush Emerald Pine Tree on the Right Plateau (center x = 12, z = 5, y = 5..12)
    // Trunk
    g.set(12, 5, 5, DARK_OAK);
    g.set(12, 6, 5, DARK_OAK);
    g.set(12, 7, 5, DARK_OAK);
    g.set(12, 8, 5, DARK_OAK);
    // Lower boughs (y = 6..7)
    for z in 3i32..=7 {
        for x in 10i32..=14 {
            let d = (x - 12).abs() + (z - 5).abs();
            if d <= 3 && !(x == 12 && z == 5) {
                let col = if d == 3 {
                    DEEP_PINE
                } else if (x + z) % 2 == 0 {
                    MOSS
                } else {
                    DEEP_PINE
                };
                g.set(x, 6, z, col);
            }
            if d <= 2 {
                g.set(x, 7, z, if d == 2 { MOSS } else { DEEP_PINE });
            }
        }
    }
    // Mid canopy (y = 8..9)
    for z in 3i32..=7 {
        for x in 10i32..=14 {
            let d = (x - 12).abs() + (z - 5).abs();
            if d <= 2 {
                g.set(x, 8, z, if (x + z) % 2 == 0 { SUNLIT_LEAF } else { MOSS });
            }
            if d <= 1 {
                g.set(x, 9, z, MOSS);
            }
        }
    }
    // Upper tier & crown spire (y = 10..12)
    g.set(12, 10, 5, MOSS);
    g.set(11, 10, 5, SUNLIT_LEAF);
    g.set(13, 10, 5, MOSS);
    g.set(12, 10, 4, DEEP_PINE);
    g.set(12, 10, 6, SUNLIT_LEAF);
    g.set(12, 11, 5, SUNLIT_LEAF);
    g.set(12, 12, 5, SUNLIT_LEAF);

    g
}

/// Showcase Preset 2: 16×16×16 **Cyber Mech** (bipedal sci-fi robot with glowing cyan visor & cannons)
pub fn build_cyber_mech() -> VoxelGrid {
    let mut g = VoxelGrid::new_empty();

    // Heavy Armored Feet (y = 0..1)
    g.fill_box(4, 0, 5, 6, 1, 9, SLATE);
    g.fill_box(9, 0, 5, 11, 1, 9, SLATE);
    g.set(5, 1, 9, AMBER);
    g.set(10, 1, 9, AMBER);

    // Articulated Legs & Knees (y = 2..5)
    g.fill_box(4, 2, 6, 6, 5, 8, STONE);
    g.fill_box(9, 2, 6, 11, 5, 8, STONE);
    // Knee armor plates
    g.fill_box(4, 3, 9, 6, 4, 9, LIGHT_STONE);
    g.fill_box(9, 3, 9, 11, 4, 9, LIGHT_STONE);
    g.set(5, 4, 9, CRIMSON);
    g.set(10, 4, 9, CRIMSON);

    // Pelvis & Waist Thruster Unit (y = 5..6)
    g.fill_box(5, 5, 6, 10, 6, 8, SLATE);
    g.fill_box(6, 6, 9, 9, 6, 9, AMBER);

    // Bulky Armored Torso (y = 7..11)
    g.fill_box(4, 7, 5, 11, 11, 9, LIGHT_STONE);
    g.fill_box(5, 8, 10, 10, 10, 10, STONE);
    // Glowing Violet Reactor Core on Chest
    g.fill_box(7, 8, 10, 8, 9, 10, VIOLET);
    g.set(7, 9, 11, SKY_CYAN);
    g.set(8, 9, 11, SKY_CYAN);
    // Crimson Chest Stripes
    g.set(5, 10, 10, CRIMSON);
    g.set(10, 10, 10, CRIMSON);
    // Rear Jetpack Boosters
    g.fill_box(5, 8, 3, 6, 11, 4, SLATE);
    g.fill_box(9, 8, 3, 10, 11, 4, SLATE);
    g.set(5, 7, 3, SKY_CYAN);
    g.set(10, 7, 3, SKY_CYAN);

    // Massive Shoulder Pauldrons & Twin Rail Cannons (y = 10..13)
    g.fill_box(1, 9, 5, 3, 12, 9, STONE);
    g.fill_box(12, 9, 5, 14, 12, 9, STONE);
    g.fill_box(1, 11, 6, 3, 12, 8, CRIMSON);
    g.fill_box(12, 11, 6, 14, 12, 8, CRIMSON);
    // Shoulder cannon barrels facing +Z
    g.fill_box(2, 12, 8, 2, 13, 12, SLATE);
    g.set(2, 13, 13, GLOW_GOLD);
    g.fill_box(13, 12, 8, 13, 13, 12, SLATE);
    g.set(13, 13, 13, GLOW_GOLD);

    // Arms: Left Plasma Blaster & Right Energy Shield (y = 5..9)
    g.fill_box(1, 6, 6, 3, 8, 8, SLATE);
    g.fill_box(2, 6, 9, 2, 7, 13, DARK_OAK);
    g.set(2, 7, 13, SKY_CYAN);
    g.fill_box(12, 6, 6, 14, 8, 8, SLATE);
    g.fill_box(13, 5, 9, 15, 9, 10, LIGHT_STONE);
    g.fill_box(14, 6, 10, 14, 8, 10, SKY_CYAN);

    // Head Unit with Glowing Cyan Visor & Sensor Antenna (y = 12..15)
    g.fill_box(6, 12, 6, 9, 14, 9, LIGHT_STONE);
    g.fill_box(6, 13, 9, 9, 13, 9, SKY_CYAN);
    g.set(7, 14, 7, CRIMSON);
    g.set(8, 14, 7, CRIMSON);
    g.set(6, 15, 6, AMBER);
    g.set(9, 15, 6, AMBER);

    g
}

/// Showcase Preset 3: 16×16×16 **Floating Tree** (arcane sky island with crystals & lantern blossoms)
pub fn build_floating_tree() -> VoxelGrid {
    let mut g = VoxelGrid::new_empty();

    // Arcane Violet Crystal Spike hanging beneath island (y = 0..2)
    g.set(7, 0, 7, VIOLET);
    g.set(8, 0, 8, VIOLET);
    g.fill_box(7, 1, 7, 8, 2, 8, VIOLET);
    g.set(6, 2, 8, SKY_CYAN);
    g.set(9, 2, 7, SKY_CYAN);

    // Floating Earth & Slate Island (y = 2..4)
    g.fill_box(5, 2, 5, 10, 2, 10, SLATE);
    g.fill_box(4, 3, 4, 11, 3, 11, TIMBER);
    g.fill_box(3, 4, 3, 12, 4, 12, MOSS);
    for &(x, z) in &[
        (3, 3),
        (12, 3),
        (3, 12),
        (12, 12),
        (4, 3),
        (3, 4),
        (11, 12),
        (12, 11),
    ] {
        g.set(x, 4, z, 0);
    }
    // Sunlit grass highlights & hanging vines
    g.set(5, 4, 10, SUNLIT_LEAF);
    g.set(10, 4, 5, SUNLIT_LEAF);
    g.set(4, 3, 9, DEEP_PINE);
    g.set(4, 2, 9, MOSS);
    g.set(11, 3, 6, DEEP_PINE);
    g.set(11, 2, 6, MOSS);

    // Gnarled Roots & Twisted Dark-Oak Trunk (y = 5..10)
    g.set(6, 5, 7, DARK_OAK);
    g.set(9, 5, 8, DARK_OAK);
    g.set(7, 5, 9, TIMBER);
    g.fill_box(7, 5, 7, 8, 9, 8, DARK_OAK);
    g.set(8, 7, 7, TIMBER);
    g.set(7, 8, 8, TIMBER);
    // Outstretched branches
    g.fill_box(5, 9, 7, 10, 9, 8, DARK_OAK);
    g.fill_box(7, 9, 5, 8, 9, 10, DARK_OAK);

    // Billowing Layered Emerald Canopy (y = 9..15)
    for y in 10..=14 {
        let radius = match y {
            10 => 4,
            11 => 5,
            12 => 5,
            13 => 4,
            _ => 2,
        };
        for z in 2i32..=13 {
            for x in 2i32..=13 {
                let dx = (x * 2 - 15).abs();
                let dz = (z * 2 - 15).abs();
                let dist = dx * dx + dz * dz;
                if dist <= radius * radius * 4 {
                    let col = if y >= 13 && (x + z) % 2 == 0 {
                        SUNLIT_LEAF
                    } else if y == 10 {
                        DEEP_PINE
                    } else if (x * 3 + y + z * 2) % 5 == 0 {
                        SUNLIT_LEAF
                    } else {
                        MOSS
                    };
                    g.set(x, y, z, col);
                }
            }
        }
    }
    // Crown peak
    g.fill_box(7, 15, 7, 8, 15, 8, SUNLIT_LEAF);

    // Glowing Golden Lantern Blossoms & Arcane Petals
    for &(x, y, z) in &[
        (4, 11, 9),
        (11, 11, 6),
        (9, 12, 11),
        (6, 13, 5),
        (10, 10, 10),
    ] {
        g.set(x, y, z, GLOW_GOLD);
    }
    // Floating magic orbs around the tree
    g.set(3, 8, 11, VIOLET);
    g.set(12, 7, 4, SKY_CYAN);
    g.set(12, 13, 11, AMBER);

    g
}
