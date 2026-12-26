//! PeriodicLab — Complete 118-Element IUPAC Dataset, Phase Transitions,
//! Heatmap Color Scales, and Pure-Integer Trigonometry (`#![deny(clippy::float_arithmetic)]`).

use alloc::{format, string::String};
use gui_core::Color;

/// 10 authentic chemical families covering all 118 elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Category {
    AlkaliMetal = 0,
    AlkalineEarth = 1,
    TransitionMetal = 2,
    PostTransition = 3,
    Metalloid = 4,
    ReactiveNonmetal = 5,
    Halogen = 6,
    NobleGas = 7,
    Lanthanide = 8,
    Actinide = 9,
}

impl Category {
    pub const ALL: [Category; 10] = [
        Category::AlkaliMetal,
        Category::AlkalineEarth,
        Category::TransitionMetal,
        Category::PostTransition,
        Category::Metalloid,
        Category::ReactiveNonmetal,
        Category::Halogen,
        Category::NobleGas,
        Category::Lanthanide,
        Category::Actinide,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::AlkaliMetal => "Alkali Metal",
            Self::AlkalineEarth => "Alkaline Earth",
            Self::TransitionMetal => "Transition Metal",
            Self::PostTransition => "Post-Transition",
            Self::Metalloid => "Metalloid",
            Self::ReactiveNonmetal => "Reactive Nonmetal",
            Self::Halogen => "Halogen",
            Self::NobleGas => "Noble Gas",
            Self::Lanthanide => "Lanthanide",
            Self::Actinide => "Actinide",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::AlkaliMetal => "Alkali",
            Self::AlkalineEarth => "Alk.E",
            Self::TransitionMetal => "Trans",
            Self::PostTransition => "Post-M",
            Self::Metalloid => "Metld",
            Self::ReactiveNonmetal => "Nonmt",
            Self::Halogen => "Halog",
            Self::NobleGas => "Noble",
            Self::Lanthanide => "Lanth",
            Self::Actinide => "Actin",
        }
    }

    /// Vivid scientific accent RGB (`0xRRGGBB`) for badges, Bohr rings, and bars.
    pub const fn accent_rgb(self) -> u32 {
        match self {
            Self::AlkaliMetal => 0xF43F5E,      // Crimson Rose
            Self::AlkalineEarth => 0xF59E0B,    // Amber Gold
            Self::TransitionMetal => 0x3B82F6,  // Cobalt Blue
            Self::PostTransition => 0x14B8A6,   // Teal
            Self::Metalloid => 0x10B981,        // Emerald
            Self::ReactiveNonmetal => 0x22D3EE, // Luminous Cyan
            Self::Halogen => 0xA855F7,          // Electric Violet
            Self::NobleGas => 0xEC4899,         // Magenta Pink
            Self::Lanthanide => 0x6366F1,       // Indigo
            Self::Actinide => 0xFB923C,         // Coral Orange
        }
    }

    /// Dark-glass tile fill RGB (`0xRRGGBB`) with high readability for bright ink.
    pub const fn tile_bg_rgb(self) -> u32 {
        match self {
            Self::AlkaliMetal => 0x4A1826,
            Self::AlkalineEarth => 0x473110,
            Self::TransitionMetal => 0x182E54,
            Self::PostTransition => 0x113A3B,
            Self::Metalloid => 0x123B2D,
            Self::ReactiveNonmetal => 0x113A4D,
            Self::Halogen => 0x351B52,
            Self::NobleGas => 0x48193B,
            Self::Lanthanide => 0x222458,
            Self::Actinide => 0x4A2613,
        }
    }
}

/// Physical phase of an element at a given Kelvin temperature (1 atm).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Solid,
    Liquid,
    Gas,
    Unknown,
}

impl Phase {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Solid => "Solid",
            Self::Liquid => "Liquid",
            Self::Gas => "Gas",
            Self::Unknown => "Unknown",
        }
    }

    pub const fn accent_rgb(self) -> u32 {
        match self {
            Self::Solid => 0x60A5FA,   // Crisp Blue
            Self::Liquid => 0x2DD4BF,  // Luminous Aqua
            Self::Gas => 0xFB7185,     // Thermal Coral
            Self::Unknown => 0x64748B, // Muted Slate
        }
    }

    pub const fn tile_bg_rgb(self) -> u32 {
        match self {
            Self::Solid => 0x1A2F4F,
            Self::Liquid => 0x124240,
            Self::Gas => 0x4C1D2A,
            Self::Unknown => 0x222B38,
        }
    }
}

/// 4 interactive heatmap color-mapping modes for the Periodic Table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    Family,
    Phase,
    Electronegativity,
    Radius,
}

impl ColorMode {
    pub const ALL: [ColorMode; 4] = [
        ColorMode::Family,
        ColorMode::Phase,
        ColorMode::Electronegativity,
        ColorMode::Radius,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Family => "Chemical Family",
            Self::Phase => "Phase at Temp",
            Self::Electronegativity => "Electronegativity",
            Self::Radius => "Atomic Radius",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Family => "Family",
            Self::Phase => "Phase",
            Self::Electronegativity => "ENeg",
            Self::Radius => "Radius",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Element {
    pub z: u8,
    pub symbol: &'static str,
    pub name_en: &'static str,
    pub name_ko: &'static str,
    /// Standard IUPAC atomic weight in milli-u (`12011` = `12.011 u`).
    pub mass_milli: u32,
    pub category: Category,
    pub period: u8,
    /// IUPAC group `1..=18` (`3` for Lanthanides/Actinides).
    pub group: u8,
    /// Electrons per principal shell `K..Q` (`n = 1..=7`); exact sum == `z`.
    pub shells: [u8; 7],
    pub config: &'static str,
    /// Pauling electronegativity in hundredths (`344` = `3.44`, `0` = N/A).
    pub eneg_x100: u16,
    /// Atomic radius in picometers (`0` = N/A).
    pub radius_pm: u16,
    /// Melting point in Kelvin (`0` = unknown / no 1 atm melting point).
    pub melt_k: i32,
    /// Boiling point in Kelvin (`0` = unknown).
    pub boil_k: i32,
}

impl Element {
    /// Grid position `(row, col)` on the standard 18-col periodic table:
    /// - Rows `0..=6` = Periods 1..7
    /// - Row `7`, cols `3..=17` = Lanthanides (`57..=71`)
    /// - Row `8`, cols `3..=17` = Actinides (`89..=103`)
    pub const fn grid_pos(&self) -> (u8, u8) {
        if self.z >= 57 && self.z <= 71 {
            (7, 3 + (self.z - 57))
        } else if self.z >= 89 && self.z <= 103 {
            (8, 3 + (self.z - 89))
        } else {
            (self.period - 1, self.group - 1)
        }
    }

    /// Determine physical phase at temperature `temp_k` (Kelvin, 1 atm).
    pub const fn phase_at(&self, temp_k: i32) -> Phase {
        if self.melt_k <= 0 && self.boil_k <= 0 {
            return Phase::Unknown;
        }
        // Helium: remains liquid down to 0 K at 1 atm, boils at 4 K
        if self.melt_k <= 0 && self.boil_k > 0 {
            return if temp_k < self.boil_k {
                Phase::Liquid
            } else {
                Phase::Gas
            };
        }
        // Known melting point
        if temp_k < self.melt_k {
            Phase::Solid
        } else if self.boil_k > self.melt_k && temp_k < self.boil_k {
            Phase::Liquid
        } else {
            Phase::Gas
        }
    }

    /// Number of occupied electron shells (highest non-zero shell index + 1).
    pub const fn shell_count(&self) -> usize {
        let mut idx = 7;
        while idx > 0 {
            if self.shells[idx - 1] > 0 {
                return idx;
            }
            idx -= 1;
        }
        0
    }

    /// Valence electrons (electrons in the outermost occupied shell).
    pub const fn valence_electrons(&self) -> u8 {
        let n = self.shell_count();
        if n == 0 {
            0
        } else {
            self.shells[n - 1]
        }
    }

    /// Orbital block (`"s"`, `"p"`, `"d"`, `"f"`).
    pub const fn block(&self) -> &'static str {
        if (self.z >= 57 && self.z <= 71) || (self.z >= 89 && self.z <= 103) {
            "f"
        } else if self.z == 2 || self.group <= 2 {
            "s"
        } else if self.group >= 13 {
            "p"
        } else {
            "d"
        }
    }

    /// Format occupied shells as comma-separated string (e.g. `"2, 4"`).
    pub fn shells_string(&self) -> String {
        let n = self.shell_count();
        let mut s = String::new();
        for i in 0..n {
            if i > 0 {
                s.push_str(", ");
            }
            s.push_str(&format!("{}", self.shells[i]));
        }
        s
    }

    /// Format shells compactly for CSV (`"2,4"`).
    pub fn shells_csv(&self) -> String {
        let n = self.shell_count();
        let mut s = String::new();
        for i in 0..n {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!("{}", self.shells[i]));
        }
        s
    }

    /// Compute `(tile_bg_rgb, accent_rgb)` for the active heatmap mode and temperature.
    pub fn tile_colors(&self, mode: ColorMode, temp_k: i32) -> (u32, u32) {
        match mode {
            ColorMode::Family => (self.category.tile_bg_rgb(), self.category.accent_rgb()),
            ColorMode::Phase => {
                let ph = self.phase_at(temp_k);
                (ph.tile_bg_rgb(), ph.accent_rgb())
            }
            ColorMode::Electronegativity => {
                if self.eneg_x100 == 0 {
                    (0x1E2532, 0x52627A)
                } else {
                    // Range 70 (Fr) .. 398 (F) -> t in 0..=255
                    let clamped = self.eneg_x100.clamp(70, 398) as u32;
                    let t = ((clamped - 70) * 255) / (398 - 70);
                    heatmap_ramp_eneg(t)
                }
            }
            ColorMode::Radius => {
                if self.radius_pm == 0 {
                    (0x1E2532, 0x52627A)
                } else {
                    // Range 31 (He) .. 298 (Cs) -> t in 0..=255
                    let clamped = self.radius_pm.clamp(31, 298) as u32;
                    let t = ((clamped - 31) * 255) / (298 - 31);
                    heatmap_ramp_radius(t)
                }
            }
        }
    }
}

/// Pure-integer RGB lerp (`t` in `0..=255`).
#[inline]
pub const fn lerp_rgb(c0: u32, c1: u32, t: u32) -> u32 {
    let t = if t > 255 { 255 } else { t };
    let inv = 255 - t;
    let r0 = (c0 >> 16) & 0xFF;
    let g0 = (c0 >> 8) & 0xFF;
    let b0 = c0 & 0xFF;
    let r1 = (c1 >> 16) & 0xFF;
    let g1 = (c1 >> 8) & 0xFF;
    let b1 = c1 & 0xFF;
    let r = (r0 * inv + r1 * t + 127) / 255;
    let g = (g0 * inv + g1 * t + 127) / 255;
    let b = (b0 * inv + b1 * t + 127) / 255;
    (r << 16) | (g << 8) | b
}

/// Scale RGB brightness by `num / 255` (pure integer).
#[inline]
pub const fn scale_rgb(c: u32, num: u32) -> u32 {
    let r = (((c >> 16) & 0xFF) * num + 127) / 255;
    let g = (((c >> 8) & 0xFF) * num + 127) / 255;
    let b = ((c & 0xFF) * num + 127) / 255;
    let r = if r > 255 { 255 } else { r };
    let g = if g > 255 { 255 } else { g };
    let b = if b > 255 { 255 } else { b };
    (r << 16) | (g << 8) | b
}

/// Thermal electronegativity ramp: deep indigo (low) -> teal -> amber -> fiery crimson (F 3.98).
fn heatmap_ramp_eneg(t: u32) -> (u32, u32) {
    let accent = if t < 128 {
        lerp_rgb(0x38BDF8, 0xF59E0B, t * 2)
    } else {
        lerp_rgb(0xF59E0B, 0xF43F5E, (t - 128) * 2)
    };
    let bg = lerp_rgb(0x101828, accent, 86);
    (bg, accent)
}

/// Atomic radius ramp: cool violet (small, He 31pm) -> cyan -> luminous emerald (large, Cs 298pm).
fn heatmap_ramp_radius(t: u32) -> (u32, u32) {
    let accent = if t < 128 {
        lerp_rgb(0x818CF8, 0x22D3EE, t * 2)
    } else {
        lerp_rgb(0x22D3EE, 0x34D399, (t - 128) * 2)
    };
    let bg = lerp_rgb(0x101828, accent, 86);
    (bg, accent)
}

/// Convert `0xRRGGBB` to `gui_core::Color`.
#[inline]
pub const fn rgb_color(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

/// Format milli-units (`12011` -> `"12.011"`).
pub fn fmt_milli(val: u64) -> String {
    format!("{}.{:03}", val / 1000, val % 1000)
}

/// Format hundredths (`344` -> `"3.44"`).
pub fn fmt_hundredths(val: u32) -> String {
    format!("{}.{:02}", val / 100, val % 100)
}

/// Format basis points (`4000` -> `"40.00%"`).
pub fn fmt_pct_bp(bp: u32) -> String {
    format!("{}.{:02}%", bp / 100, bp % 100)
}

/// Quarter-wave `sin(deg) * 1000` table for `deg` in `0..=90` (pure integer, ZERO floats!).
const SIN_TABLE: [i32; 91] = [
    0, 17, 35, 52, 70, 87, 105, 122, 139, 156,
    174, 191, 208, 225, 242, 259, 276, 292, 309, 326,
    342, 358, 375, 391, 407, 423, 438, 454, 469, 485,
    500, 515, 530, 545, 559, 574, 588, 602, 616, 629,
    643, 656, 669, 682, 695, 707, 719, 731, 743, 755,
    766, 777, 788, 799, 809, 819, 829, 839, 848, 857,
    866, 875, 883, 891, 899, 906, 914, 921, 927, 934,
    940, 946, 951, 956, 961, 966, 970, 974, 978, 982,
    985, 988, 990, 993, 995, 996, 998, 999, 999, 1000,
    1000,
];

/// Pure-integer `sin(deg) * 1000` for any degree angle `deg`.
pub const fn sin_milli(deg: i32) -> i32 {
    let mut a = deg % 360;
    if a < 0 {
        a += 360;
    }
    if a <= 90 {
        SIN_TABLE[a as usize]
    } else if a <= 180 {
        SIN_TABLE[(180 - a) as usize]
    } else if a <= 270 {
        -SIN_TABLE[(a - 180) as usize]
    } else {
        -SIN_TABLE[(360 - a) as usize]
    }
}

/// Pure-integer `cos(deg) * 1000` for any degree angle `deg`.
pub const fn cos_milli(deg: i32) -> i32 {
    sin_milli(deg + 90)
}

/// Famous quick-jump elements (`H, C, N, O, Na, Fe, Cu, Ag, Au, U`).
pub const QUICK_ELEMENT_ZS: [u8; 10] = [1, 6, 7, 8, 11, 26, 29, 47, 79, 92];

/// Look up an element by atomic number (`1..=118`).
#[inline]
pub const fn by_z(z: u8) -> Option<&'static Element> {
    if z >= 1 && z <= 118 {
        Some(&ELEMENTS[(z - 1) as usize])
    } else {
        None
    }
}

/// Look up an element by exact case-sensitive IUPAC symbol (used by formula parser).
pub fn by_symbol_exact(sym: &str) -> Option<&'static Element> {
    ELEMENTS.iter().find(|e| e.symbol == sym)
}

/// Look up an element by flexible user query: Z (`"79"`), symbol (`"au"`), English (`"gold"`),
/// or Korean (`"금"`). Exact matches win over substring matches.
pub fn find_by_query(query: &str) -> Option<&'static Element> {
    let q = query.trim();
    if q.is_empty() {
        return None;
    }
    if let Ok(z) = q.parse::<u8>() {
        if let Some(el) = by_z(z) {
            return Some(el);
        }
    }
    let ql = q.to_ascii_lowercase();
    // Exact symbol or exact name first
    if let Some(el) = ELEMENTS.iter().find(|e| {
        e.symbol.eq_ignore_ascii_case(q)
            || e.name_en.eq_ignore_ascii_case(q)
            || e.name_ko == q
    }) {
        return Some(el);
    }
    // Prefix / substring match
    ELEMENTS.iter().find(|e| {
        e.symbol.to_ascii_lowercase().starts_with(&ql)
            || e.name_en.to_ascii_lowercase().contains(&ql)
            || e.name_ko.contains(q)
    })
}

/// Check whether an element matches a search string (empty query matches all).
pub fn matches_search(el: &Element, query: &str) -> bool {
    let q = query.trim();
    if q.is_empty() {
        return true;
    }
    if let Ok(z) = q.parse::<u8>() {
        if el.z == z {
            return true;
        }
    }
    let ql = q.to_ascii_lowercase();
    el.symbol.to_ascii_lowercase().contains(&ql)
        || el.name_en.to_ascii_lowercase().contains(&ql)
        || el.name_ko.contains(q)
        || el.category.name().to_ascii_lowercase().contains(&ql)
}

macro_rules! el {
    ($z:expr, $sym:expr, $en:expr, $ko:expr, $mass:expr, $cat:ident, $p:expr, $g:expr, $sh:expr, $cfg:expr, $eneg:expr, $rad:expr, $melt:expr, $boil:expr) => {
        Element {
            z: $z,
            symbol: $sym,
            name_en: $en,
            name_ko: $ko,
            mass_milli: $mass,
            category: Category::$cat,
            period: $p,
            group: $g,
            shells: $sh,
            config: $cfg,
            eneg_x100: $eneg,
            radius_pm: $rad,
            melt_k: $melt,
            boil_k: $boil,
        }
    };
}

/// Complete 118-element IUPAC periodic table dataset (`H` 1 through `Og` 118).
pub const ELEMENTS: [Element; 118] = [
    // Period 1
    el!(1,   "H",  "Hydrogen",     "수소",         1008,   ReactiveNonmetal, 1,  1, [1,0,0,0,0,0,0],              "1s1",                     220,  53,   14,   20),
    el!(2,   "He", "Helium",       "헬륨",         4003,   NobleGas,         1, 18, [2,0,0,0,0,0,0],              "1s2",                       0,  31,    0,    4),
    // Period 2
    el!(3,   "Li", "Lithium",      "리튬",         6940,   AlkaliMetal,      2,  1, [2,1,0,0,0,0,0],              "[He] 2s1",                 98, 167,  454, 1603),
    el!(4,   "Be", "Beryllium",    "베릴륨",       9012,   AlkalineEarth,    2,  2, [2,2,0,0,0,0,0],              "[He] 2s2",                157, 112, 1560, 2742),
    el!(5,   "B",  "Boron",        "붕소",        10810,   Metalloid,        2, 13, [2,3,0,0,0,0,0],              "[He] 2s2 2p1",            204,  87, 2349, 4200),
    el!(6,   "C",  "Carbon",       "탄소",        12011,   ReactiveNonmetal, 2, 14, [2,4,0,0,0,0,0],              "[He] 2s2 2p2",            255,  67, 3915, 3915),
    el!(7,   "N",  "Nitrogen",     "질소",        14007,   ReactiveNonmetal, 2, 15, [2,5,0,0,0,0,0],              "[He] 2s2 2p3",            304,  56,   63,   77),
    el!(8,   "O",  "Oxygen",       "산소",        15999,   ReactiveNonmetal, 2, 16, [2,6,0,0,0,0,0],              "[He] 2s2 2p4",            344,  48,   54,   90),
    el!(9,   "F",  "Fluorine",     "플루오린",    18998,   Halogen,          2, 17, [2,7,0,0,0,0,0],              "[He] 2s2 2p5",            398,  42,   53,   85),
    el!(10,  "Ne", "Neon",         "네온",        20180,   NobleGas,         2, 18, [2,8,0,0,0,0,0],              "[He] 2s2 2p6",              0,  38,   25,   27),
    // Period 3
    el!(11,  "Na", "Sodium",       "나트륨",      22990,   AlkaliMetal,      3,  1, [2,8,1,0,0,0,0],              "[Ne] 3s1",                 93, 190,  371, 1156),
    el!(12,  "Mg", "Magnesium",    "마그네슘",    24305,   AlkalineEarth,    3,  2, [2,8,2,0,0,0,0],              "[Ne] 3s2",                131, 145,  923, 1363),
    el!(13,  "Al", "Aluminum",     "알루미늄",    26982,   PostTransition,   3, 13, [2,8,3,0,0,0,0],              "[Ne] 3s2 3p1",            161, 118,  933, 2743),
    el!(14,  "Si", "Silicon",      "규소",        28085,   Metalloid,        3, 14, [2,8,4,0,0,0,0],              "[Ne] 3s2 3p2",            190, 111, 1687, 3538),
    el!(15,  "P",  "Phosphorus",   "인",          30974,   ReactiveNonmetal, 3, 15, [2,8,5,0,0,0,0],              "[Ne] 3s2 3p3",            219,  98,  317,  554),
    el!(16,  "S",  "Sulfur",       "황",          32060,   ReactiveNonmetal, 3, 16, [2,8,6,0,0,0,0],              "[Ne] 3s2 3p4",            258,  88,  388,  718),
    el!(17,  "Cl", "Chlorine",     "염소",        35450,   Halogen,          3, 17, [2,8,7,0,0,0,0],              "[Ne] 3s2 3p5",            316,  79,  172,  239),
    el!(18,  "Ar", "Argon",        "아르곤",      39948,   NobleGas,         3, 18, [2,8,8,0,0,0,0],              "[Ne] 3s2 3p6",              0,  71,   84,   87),
    // Period 4
    el!(19,  "K",  "Potassium",    "칼륨",        39098,   AlkaliMetal,      4,  1, [2,8,8,1,0,0,0],              "[Ar] 4s1",                 82, 243,  337, 1032),
    el!(20,  "Ca", "Calcium",      "칼슘",        40078,   AlkalineEarth,    4,  2, [2,8,8,2,0,0,0],              "[Ar] 4s2",                100, 194, 1115, 1757),
    el!(21,  "Sc", "Scandium",     "스칸듐",      44956,   TransitionMetal,  4,  3, [2,8,9,2,0,0,0],              "[Ar] 3d1 4s2",            136, 184, 1814, 3109),
    el!(22,  "Ti", "Titanium",     "티타늄",      47867,   TransitionMetal,  4,  4, [2,8,10,2,0,0,0],             "[Ar] 3d2 4s2",            154, 176, 1941, 3560),
    el!(23,  "V",  "Vanadium",     "바나듐",      50942,   TransitionMetal,  4,  5, [2,8,11,2,0,0,0],             "[Ar] 3d3 4s2",            163, 171, 2183, 3680),
    el!(24,  "Cr", "Chromium",     "크로뮴",      51996,   TransitionMetal,  4,  6, [2,8,13,1,0,0,0],             "[Ar] 3d5 4s1",            166, 166, 2180, 2944),
    el!(25,  "Mn", "Manganese",    "망가니즈",    54938,   TransitionMetal,  4,  7, [2,8,13,2,0,0,0],             "[Ar] 3d5 4s2",            155, 161, 1519, 2334),
    el!(26,  "Fe", "Iron",         "철",          55845,   TransitionMetal,  4,  8, [2,8,14,2,0,0,0],             "[Ar] 3d6 4s2",            183, 156, 1811, 3134),
    el!(27,  "Co", "Cobalt",       "코발트",      58933,   TransitionMetal,  4,  9, [2,8,15,2,0,0,0],             "[Ar] 3d7 4s2",            188, 152, 1768, 3200),
    el!(28,  "Ni", "Nickel",       "니켈",        58693,   TransitionMetal,  4, 10, [2,8,16,2,0,0,0],             "[Ar] 3d8 4s2",            191, 149, 1728, 3003),
    el!(29,  "Cu", "Copper",       "구리",        63546,   TransitionMetal,  4, 11, [2,8,18,1,0,0,0],             "[Ar] 3d10 4s1",           190, 145, 1358, 2835),
    el!(30,  "Zn", "Zinc",         "아연",        65380,   TransitionMetal,  4, 12, [2,8,18,2,0,0,0],             "[Ar] 3d10 4s2",           165, 142,  693, 1180),
    el!(31,  "Ga", "Gallium",      "갈륨",        69723,   PostTransition,   4, 13, [2,8,18,3,0,0,0],             "[Ar] 3d10 4s2 4p1",       181, 136,  303, 2673),
    el!(32,  "Ge", "Germanium",    "저마늄",      72630,   Metalloid,        4, 14, [2,8,18,4,0,0,0],             "[Ar] 3d10 4s2 4p2",       201, 125, 1211, 3106),
    el!(33,  "As", "Arsenic",      "비소",        74922,   Metalloid,        4, 15, [2,8,18,5,0,0,0],             "[Ar] 3d10 4s2 4p3",       218, 114,  887,  887),
    el!(34,  "Se", "Selenium",     "셀레늄",      78971,   ReactiveNonmetal, 4, 16, [2,8,18,6,0,0,0],             "[Ar] 3d10 4s2 4p4",       255, 103,  494,  958),
    el!(35,  "Br", "Bromine",      "브로민",      79904,   Halogen,          4, 17, [2,8,18,7,0,0,0],             "[Ar] 3d10 4s2 4p5",       296,  94,  266,  332),
    el!(36,  "Kr", "Krypton",      "크립톤",      83798,   NobleGas,         4, 18, [2,8,18,8,0,0,0],             "[Ar] 3d10 4s2 4p6",       300,  88,  116,  120),
    // Period 5
    el!(37,  "Rb", "Rubidium",     "루비듐",      85468,   AlkaliMetal,      5,  1, [2,8,18,8,1,0,0],             "[Kr] 5s1",                 82, 265,  312,  961),
    el!(38,  "Sr", "Strontium",    "스트론튬",    87620,   AlkalineEarth,    5,  2, [2,8,18,8,2,0,0],             "[Kr] 5s2",                 95, 219, 1050, 1650),
    el!(39,  "Y",  "Yttrium",      "이트륨",      88906,   TransitionMetal,  5,  3, [2,8,18,9,2,0,0],             "[Kr] 4d1 5s2",            122, 212, 1799, 3203),
    el!(40,  "Zr", "Zirconium",    "지르코늄",    91224,   TransitionMetal,  5,  4, [2,8,18,10,2,0,0],            "[Kr] 4d2 5s2",            133, 206, 2128, 4650),
    el!(41,  "Nb", "Niobium",      "나이오븀",    92906,   TransitionMetal,  5,  5, [2,8,18,12,1,0,0],            "[Kr] 4d4 5s1",            160, 198, 2750, 5017),
    el!(42,  "Mo", "Molybdenum",   "몰리브데넘",  95950,   TransitionMetal,  5,  6, [2,8,18,13,1,0,0],            "[Kr] 4d5 5s1",            216, 190, 2896, 4912),
    el!(43,  "Tc", "Technetium",   "테크네튬",    98000,   TransitionMetal,  5,  7, [2,8,18,13,2,0,0],            "[Kr] 4d5 5s2",            190, 183, 2430, 4538),
    el!(44,  "Ru", "Ruthenium",    "루테늄",     101070,   TransitionMetal,  5,  8, [2,8,18,15,1,0,0],            "[Kr] 4d7 5s1",            220, 178, 2607, 4423),
    el!(45,  "Rh", "Rhodium",      "로듐",       102906,   TransitionMetal,  5,  9, [2,8,18,16,1,0,0],            "[Kr] 4d8 5s1",            228, 173, 2237, 3968),
    el!(46,  "Pd", "Palladium",    "팔라듐",     106420,   TransitionMetal,  5, 10, [2,8,18,18,0,0,0],            "[Kr] 4d10",               220, 169, 1828, 3236),
    el!(47,  "Ag", "Silver",       "은",         107868,   TransitionMetal,  5, 11, [2,8,18,18,1,0,0],            "[Kr] 4d10 5s1",           193, 165, 1235, 2435),
    el!(48,  "Cd", "Cadmium",      "카드뮴",     112414,   TransitionMetal,  5, 12, [2,8,18,18,2,0,0],            "[Kr] 4d10 5s2",           169, 161,  594, 1040),
    el!(49,  "In", "Indium",       "인듐",       114818,   PostTransition,   5, 13, [2,8,18,18,3,0,0],            "[Kr] 4d10 5s2 5p1",       178, 156,  430, 2345),
    el!(50,  "Sn", "Tin",          "주석",       118710,   PostTransition,   5, 14, [2,8,18,18,4,0,0],            "[Kr] 4d10 5s2 5p2",       196, 145,  505, 2875),
    el!(51,  "Sb", "Antimony",     "안티모니",   121760,   Metalloid,        5, 15, [2,8,18,18,5,0,0],            "[Kr] 4d10 5s2 5p3",       205, 133,  904, 1908),
    el!(52,  "Te", "Tellurium",    "텔루륨",     127600,   Metalloid,        5, 16, [2,8,18,18,6,0,0],            "[Kr] 4d10 5s2 5p4",       210, 123,  723, 1261),
    el!(53,  "I",  "Iodine",       "아이오딘",   126904,   Halogen,          5, 17, [2,8,18,18,7,0,0],            "[Kr] 4d10 5s2 5p5",       266, 115,  387,  457),
    el!(54,  "Xe", "Xenon",        "제논",       131293,   NobleGas,         5, 18, [2,8,18,18,8,0,0],            "[Kr] 4d10 5s2 5p6",       260, 108,  161,  165),
    // Period 6 + Lanthanides (57..=71)
    el!(55,  "Cs", "Cesium",       "세슘",       132905,   AlkaliMetal,      6,  1, [2,8,18,18,8,1,0],            "[Xe] 6s1",                 79, 298,  302,  944),
    el!(56,  "Ba", "Barium",       "바륨",       137327,   AlkalineEarth,    6,  2, [2,8,18,18,8,2,0],            "[Xe] 6s2",                 89, 253, 1000, 2118),
    el!(57,  "La", "Lanthanum",    "란타넘",     138905,   Lanthanide,       6,  3, [2,8,18,18,9,2,0],            "[Xe] 5d1 6s2",            110, 195, 1193, 3737),
    el!(58,  "Ce", "Cerium",       "세륨",       140116,   Lanthanide,       6,  3, [2,8,18,19,9,2,0],            "[Xe] 4f1 5d1 6s2",        112, 185, 1068, 3716),
    el!(59,  "Pr", "Praseodymium", "프라세오디뮴",140908,  Lanthanide,       6,  3, [2,8,18,21,8,2,0],            "[Xe] 4f3 6s2",            113, 247, 1208, 3403),
    el!(60,  "Nd", "Neodymium",    "네오디뮴",   144242,   Lanthanide,       6,  3, [2,8,18,22,8,2,0],            "[Xe] 4f4 6s2",            114, 206, 1297, 3347),
    el!(61,  "Pm", "Promethium",   "프로메튬",   145000,   Lanthanide,       6,  3, [2,8,18,23,8,2,0],            "[Xe] 4f5 6s2",            113, 205, 1315, 3273),
    el!(62,  "Sm", "Samarium",     "사마륨",     150360,   Lanthanide,       6,  3, [2,8,18,24,8,2,0],            "[Xe] 4f6 6s2",            117, 238, 1345, 2173),
    el!(63,  "Eu", "Europium",     "유로퓸",     151964,   Lanthanide,       6,  3, [2,8,18,25,8,2,0],            "[Xe] 4f7 6s2",            120, 231, 1099, 1802),
    el!(64,  "Gd", "Gadolinium",   "가돌리늄",   157250,   Lanthanide,       6,  3, [2,8,18,25,9,2,0],            "[Xe] 4f7 5d1 6s2",        120, 233, 1585, 3546),
    el!(65,  "Tb", "Terbium",      "터븀",       158925,   Lanthanide,       6,  3, [2,8,18,27,8,2,0],            "[Xe] 4f9 6s2",            110, 225, 1629, 3396),
    el!(66,  "Dy", "Dysprosium",   "디스프로슘", 162500,   Lanthanide,       6,  3, [2,8,18,28,8,2,0],            "[Xe] 4f10 6s2",           122, 228, 1680, 2840),
    el!(67,  "Ho", "Holmium",      "홀뮴",       164930,   Lanthanide,       6,  3, [2,8,18,29,8,2,0],            "[Xe] 4f11 6s2",           123, 226, 1734, 2873),
    el!(68,  "Er", "Erbium",       "어븀",       167259,   Lanthanide,       6,  3, [2,8,18,30,8,2,0],            "[Xe] 4f12 6s2",           124, 226, 1802, 3141),
    el!(69,  "Tm", "Thulium",      "툴륨",       168934,   Lanthanide,       6,  3, [2,8,18,31,8,2,0],            "[Xe] 4f13 6s2",           125, 222, 1818, 2223),
    el!(70,  "Yb", "Ytterbium",    "이터븀",     173045,   Lanthanide,       6,  3, [2,8,18,32,8,2,0],            "[Xe] 4f14 6s2",           110, 222, 1097, 1469),
    el!(71,  "Lu", "Lutetium",     "루테튬",     174967,   Lanthanide,       6,  3, [2,8,18,32,9,2,0],            "[Xe] 4f14 5d1 6s2",       127, 217, 1925, 3675),
    el!(72,  "Hf", "Hafnium",      "하프늄",     178490,   TransitionMetal,  6,  4, [2,8,18,32,10,2,0],           "[Xe] 4f14 5d2 6s2",       130, 208, 2506, 4876),
    el!(73,  "Ta", "Tantalum",     "탄탈럼",     180948,   TransitionMetal,  6,  5, [2,8,18,32,11,2,0],           "[Xe] 4f14 5d3 6s2",       150, 200, 3290, 5731),
    el!(74,  "W",  "Tungsten",     "텅스텐",     183840,   TransitionMetal,  6,  6, [2,8,18,32,12,2,0],           "[Xe] 4f14 5d4 6s2",       236, 193, 3695, 5828),
    el!(75,  "Re", "Rhenium",      "레늄",       186207,   TransitionMetal,  6,  7, [2,8,18,32,13,2,0],           "[Xe] 4f14 5d5 6s2",       190, 188, 3459, 5869),
    el!(76,  "Os", "Osmium",       "오스뮴",     190230,   TransitionMetal,  6,  8, [2,8,18,32,14,2,0],           "[Xe] 4f14 5d6 6s2",       220, 185, 3306, 5285),
    el!(77,  "Ir", "Iridium",      "이리듐",     192217,   TransitionMetal,  6,  9, [2,8,18,32,15,2,0],           "[Xe] 4f14 5d7 6s2",       220, 180, 2719, 4403),
    el!(78,  "Pt", "Platinum",     "백금",       195084,   TransitionMetal,  6, 10, [2,8,18,32,17,1,0],           "[Xe] 4f14 5d9 6s1",       228, 177, 2041, 4098),
    el!(79,  "Au", "Gold",         "금",         196967,   TransitionMetal,  6, 11, [2,8,18,32,18,1,0],           "[Xe] 4f14 5d10 6s1",      254, 174, 1337, 3243),
    el!(80,  "Hg", "Mercury",      "수은",       200592,   TransitionMetal,  6, 12, [2,8,18,32,18,2,0],           "[Xe] 4f14 5d10 6s2",      200, 171,  234,  630),
    el!(81,  "Tl", "Thallium",     "탈륨",       204380,   PostTransition,   6, 13, [2,8,18,32,18,3,0],           "[Xe] 4f14 5d10 6s2 6p1",  162, 156,  577, 1746),
    el!(82,  "Pb", "Lead",         "납",         207200,   PostTransition,   6, 14, [2,8,18,32,18,4,0],           "[Xe] 4f14 5d10 6s2 6p2",  233, 154,  601, 2022),
    el!(83,  "Bi", "Bismuth",      "비스무트",   208980,   PostTransition,   6, 15, [2,8,18,32,18,5,0],           "[Xe] 4f14 5d10 6s2 6p3",  202, 143,  545, 1837),
    el!(84,  "Po", "Polonium",     "폴로늄",     209000,   PostTransition,   6, 16, [2,8,18,32,18,6,0],           "[Xe] 4f14 5d10 6s2 6p4",  200, 135,  527, 1235),
    el!(85,  "At", "Astatine",     "아스타틴",   210000,   Halogen,          6, 17, [2,8,18,32,18,7,0],           "[Xe] 4f14 5d10 6s2 6p5",  220, 127,  575,  610),
    el!(86,  "Rn", "Radon",        "라돈",       222000,   NobleGas,         6, 18, [2,8,18,32,18,8,0],           "[Xe] 4f14 5d10 6s2 6p6",  220, 120,  202,  211),
    // Period 7 + Actinides (89..=103)
    el!(87,  "Fr", "Francium",     "프랑슘",     223000,   AlkaliMetal,      7,  1, [2,8,18,32,18,8,1],           "[Rn] 7s1",                 70, 270,  300,  950),
    el!(88,  "Ra", "Radium",       "라듐",       226000,   AlkalineEarth,    7,  2, [2,8,18,32,18,8,2],           "[Rn] 7s2",                 90, 221,  973, 2010),
    el!(89,  "Ac", "Actinium",     "악티늄",     227000,   Actinide,         7,  3, [2,8,18,32,18,9,2],           "[Rn] 6d1 7s2",            110, 195, 1323, 3471),
    el!(90,  "Th", "Thorium",      "토륨",       232038,   Actinide,         7,  3, [2,8,18,32,18,10,2],          "[Rn] 6d2 7s2",            130, 180, 2023, 5061),
    el!(91,  "Pa", "Protactinium", "프로트악티늄",231036,  Actinide,         7,  3, [2,8,18,32,20,9,2],           "[Rn] 5f2 6d1 7s2",        150, 180, 1841, 4300),
    el!(92,  "U",  "Uranium",      "우라늄",     238029,   Actinide,         7,  3, [2,8,18,32,21,9,2],           "[Rn] 5f3 6d1 7s2",        138, 175, 1405, 4404),
    el!(93,  "Np", "Neptunium",    "넵투늄",     237000,   Actinide,         7,  3, [2,8,18,32,22,9,2],           "[Rn] 5f4 6d1 7s2",        136, 175,  912, 4447),
    el!(94,  "Pu", "Plutonium",    "플루토늄",   244000,   Actinide,         7,  3, [2,8,18,32,24,8,2],           "[Rn] 5f6 7s2",            128, 175,  913, 3505),
    el!(95,  "Am", "Americium",    "아메리슘",   243000,   Actinide,         7,  3, [2,8,18,32,25,8,2],           "[Rn] 5f7 7s2",            113, 175, 1449, 2880),
    el!(96,  "Cm", "Curium",       "퀴륨",       247000,   Actinide,         7,  3, [2,8,18,32,25,9,2],           "[Rn] 5f7 6d1 7s2",        128, 176, 1613, 3383),
    el!(97,  "Bk", "Berkelium",    "버클륨",     247000,   Actinide,         7,  3, [2,8,18,32,27,8,2],           "[Rn] 5f9 7s2",            130, 176, 1259, 2900),
    el!(98,  "Cf", "Californium",  "캘리포늄",   251000,   Actinide,         7,  3, [2,8,18,32,28,8,2],           "[Rn] 5f10 7s2",           130, 176, 1173, 1743),
    el!(99,  "Es", "Einsteinium",  "아인슈타이늄",252000,  Actinide,         7,  3, [2,8,18,32,29,8,2],           "[Rn] 5f11 7s2",           130, 176, 1133, 1269),
    el!(100, "Fm", "Fermium",      "페르뮴",     257000,   Actinide,         7,  3, [2,8,18,32,30,8,2],           "[Rn] 5f12 7s2",           130, 176, 1800,    0),
    el!(101, "Md", "Mendelevium",  "멘델레븀",   258000,   Actinide,         7,  3, [2,8,18,32,31,8,2],           "[Rn] 5f13 7s2",           130, 176, 1100,    0),
    el!(102, "No", "Nobelium",     "노벨륨",     259000,   Actinide,         7,  3, [2,8,18,32,32,8,2],           "[Rn] 5f14 7s2",           130, 176, 1100,    0),
    el!(103, "Lr", "Lawrencium",   "로렌슘",     266000,   Actinide,         7,  3, [2,8,18,32,32,8,3],           "[Rn] 5f14 7s2 7p1",       130, 171, 1900,    0),
    el!(104, "Rf", "Rutherfordium","러더포듐",   267000,   TransitionMetal,  7,  4, [2,8,18,32,32,10,2],          "[Rn] 5f14 6d2 7s2",         0, 157,    0,    0),
    el!(105, "Db", "Dubnium",      "더브늄",     268000,   TransitionMetal,  7,  5, [2,8,18,32,32,11,2],          "[Rn] 5f14 6d3 7s2",         0, 149,    0,    0),
    el!(106, "Sg", "Seaborgium",   "시보귬",     269000,   TransitionMetal,  7,  6, [2,8,18,32,32,12,2],          "[Rn] 5f14 6d4 7s2",         0, 143,    0,    0),
    el!(107, "Bh", "Bohrium",      "보륨",       270000,   TransitionMetal,  7,  7, [2,8,18,32,32,13,2],          "[Rn] 5f14 6d5 7s2",         0, 141,    0,    0),
    el!(108, "Hs", "Hassium",      "하슘",       277000,   TransitionMetal,  7,  8, [2,8,18,32,32,14,2],          "[Rn] 5f14 6d6 7s2",         0, 134,    0,    0),
    el!(109, "Mt", "Meitnerium",   "마이트너륨", 278000,   TransitionMetal,  7,  9, [2,8,18,32,32,15,2],          "[Rn] 5f14 6d7 7s2",         0, 129,    0,    0),
    el!(110, "Ds", "Darmstadtium", "다름슈타튬", 281000,   TransitionMetal,  7, 10, [2,8,18,32,32,17,1],          "[Rn] 5f14 6d9 7s1",         0, 128,    0,    0),
    el!(111, "Rg", "Roentgenium",  "뢴트게늄",   282000,   TransitionMetal,  7, 11, [2,8,18,32,32,18,1],          "[Rn] 5f14 6d10 7s1",        0, 121,    0,    0),
    el!(112, "Cn", "Copernicium",  "코페르니슘", 285000,   TransitionMetal,  7, 12, [2,8,18,32,32,18,2],          "[Rn] 5f14 6d10 7s2",        0, 122,    0,    0),
    el!(113, "Nh", "Nihonium",     "니호늄",     286000,   PostTransition,   7, 13, [2,8,18,32,32,18,3],          "[Rn] 5f14 6d10 7s2 7p1",    0, 136,    0,    0),
    el!(114, "Fl", "Flerovium",    "플레로븀",   289000,   PostTransition,   7, 14, [2,8,18,32,32,18,4],          "[Rn] 5f14 6d10 7s2 7p2",    0, 143,    0,    0),
    el!(115, "Mc", "Moscovium",    "모스코븀",   290000,   PostTransition,   7, 15, [2,8,18,32,32,18,5],          "[Rn] 5f14 6d10 7s2 7p3",    0, 162,    0,    0),
    el!(116, "Lv", "Livermorium",  "리버모륨",   293000,   PostTransition,   7, 16, [2,8,18,32,32,18,6],          "[Rn] 5f14 6d10 7s2 7p4",    0, 175,    0,    0),
    el!(117, "Ts", "Tennessine",   "테네신",     294000,   Halogen,          7, 17, [2,8,18,32,32,18,7],          "[Rn] 5f14 6d10 7s2 7p5",    0, 165,    0,    0),
    el!(118, "Og", "Oganesson",    "오가네손",   294000,   NobleGas,         7, 18, [2,8,18,32,32,18,8],          "[Rn] 5f14 6d10 7s2 7p6",    0, 157,    0,    0),
];
