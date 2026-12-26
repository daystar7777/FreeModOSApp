//! Arcade Coin-In, DIP Switch Editor, and 2-Tier Global/Per-Game Button Mapping Engine.
//!
//! Supports:
//! - Authentic Arcade Coin 1..2 pulse timing (`5`/`6` + Pad Select) with HUD feedback & counter
//! - 1P/2P Start (`1`/`2`), Service (`9`), Test/DIP (`F2`), Tilt (`T`), Reset (`F3`)
//! - OR multi-bind (keyboard + gamepad bridge keys per logical action)
//! - AND combo macros (e.g., fighting 3-button simultaneous press)
//! - Per-button Turbo / Auto-Fire (`Off`, `10Hz`, `15Hz`, `30Hz`)
//! - Conflict detection, 5 one-click presets, and CRC32-keyed per-game overrides.

use alloc::{format, string::String, vec::Vec};

// Standard Win32 / FreeModOS Virtual-Key codes (mirrors `winproto::VK_*`).
pub const VK_BACK: u16 = 0x08;
pub const VK_TAB: u16 = 0x09;
pub const VK_RETURN: u16 = 0x0D;
pub const VK_SHIFT: u16 = 0x10;
pub const VK_SPACE: u16 = 0x20;
pub const VK_LEFT: u16 = 0x25;
pub const VK_UP: u16 = 0x26;
pub const VK_RIGHT: u16 = 0x27;
pub const VK_DOWN: u16 = 0x28;
pub const VK_0: u16 = 0x30;
pub const VK_1: u16 = 0x31;
pub const VK_2: u16 = 0x32;
pub const VK_3: u16 = 0x33;
pub const VK_4: u16 = 0x34;
pub const VK_5: u16 = 0x35;
pub const VK_6: u16 = 0x36;
pub const VK_7: u16 = 0x37;
pub const VK_8: u16 = 0x38;
pub const VK_9: u16 = 0x39;
pub const VK_A: u16 = 0x41;
pub const VK_C: u16 = 0x43;
pub const VK_D: u16 = 0x44;
pub const VK_E: u16 = 0x45;
pub const VK_F: u16 = 0x46;
pub const VK_I: u16 = 0x49;
pub const VK_J: u16 = 0x4A;
pub const VK_K: u16 = 0x4B;
pub const VK_L: u16 = 0x4C;
pub const VK_M: u16 = 0x4D;
pub const VK_N: u16 = 0x4E;
pub const VK_O: u16 = 0x4F;
pub const VK_Q: u16 = 0x51;
pub const VK_R: u16 = 0x52;
pub const VK_S: u16 = 0x53;
pub const VK_T: u16 = 0x54;
pub const VK_U: u16 = 0x55;
pub const VK_W: u16 = 0x57;
pub const VK_X: u16 = 0x58;
pub const VK_Z: u16 = 0x5A;
pub const VK_F2: u16 = 0x71;
pub const VK_F3: u16 = 0x72;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum ActionId {
    Up = 0,
    Down = 1,
    Left = 2,
    Right = 3,
    BtnA = 4,
    BtnB = 5,
    BtnX = 6,
    BtnY = 7,
    BtnL1 = 8,
    BtnR1 = 9,
    Coin1 = 10,
    Start1 = 11,
    Coin2 = 12,
    Start2 = 13,
    Service = 14,
    TestDip = 15,
    Tilt = 16,
    Macro1 = 17,
}

impl ActionId {
    pub const ALL: [Self; 18] = [
        Self::Up,
        Self::Down,
        Self::Left,
        Self::Right,
        Self::BtnA,
        Self::BtnB,
        Self::BtnX,
        Self::BtnY,
        Self::BtnL1,
        Self::BtnR1,
        Self::Coin1,
        Self::Start1,
        Self::Coin2,
        Self::Start2,
        Self::Service,
        Self::TestDip,
        Self::Tilt,
        Self::Macro1,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Up => "1P Up",
            Self::Down => "1P Down",
            Self::Left => "1P Left",
            Self::Right => "1P Right",
            Self::BtnA => "Button A / Fire 1",
            Self::BtnB => "Button B / Fire 2",
            Self::BtnX => "Button X / Fire 3",
            Self::BtnY => "Button Y / Fire 4",
            Self::BtnL1 => "L1 / Fire 5",
            Self::BtnR1 => "R1 / Fire 6",
            Self::Coin1 => "Coin 1 (Select)",
            Self::Start1 => "1P Start",
            Self::Coin2 => "Coin 2 (2P Select)",
            Self::Start2 => "2P Start",
            Self::Service => "Arcade Service",
            Self::TestDip => "Test / DIP Menu",
            Self::Tilt => "Cabinet Tilt",
            Self::Macro1 => "Macro (A+B+X)",
        }
    }

    pub fn bit(self) -> u32 {
        1u32 << (self as usize)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurboRate {
    Off,
    Hz10,
    Hz15,
    Hz30,
}

impl TurboRate {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Hz10,
            Self::Hz10 => Self::Hz15,
            Self::Hz15 => Self::Hz30,
            Self::Hz30 => Self::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Hz10 => "10Hz",
            Self::Hz15 => "15Hz",
            Self::Hz30 => "30Hz",
        }
    }

    pub fn active_on_frame(self, frame: u64) -> bool {
        match self {
            Self::Off => true,
            Self::Hz10 => (frame % 6) < 3,
            Self::Hz15 => (frame % 4) < 2,
            Self::Hz30 => (frame % 2) == 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionBinding {
    /// Primary VK (e.g., Keyboard or Gamepad Bridge mapped key).
    pub primary_vk: u16,
    /// Secondary OR-bound VK (allows Keyboard + Pad simultaneous control).
    pub secondary_vk: u16,
    pub turbo: TurboRate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputPreset {
    Arcade6Btn,
    NeoGeo4Btn,
    ShmupTurbo,
    Handheld2Btn,
    Local2PKeyboard,
}

impl InputPreset {
    pub const ALL: [Self; 5] = [
        Self::Arcade6Btn,
        Self::NeoGeo4Btn,
        Self::ShmupTurbo,
        Self::Handheld2Btn,
        Self::Local2PKeyboard,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Arcade6Btn => "Arcade 6-Btn (MAME)",
            Self::NeoGeo4Btn => "NeoGeo 4-Btn",
            Self::ShmupTurbo => "Shmup (15Hz Turbo)",
            Self::Handheld2Btn => "Handheld 2-Btn",
            Self::Local2PKeyboard => "Local 2P Keyboard",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Arcade6Btn => "arcade-6btn",
            Self::NeoGeo4Btn => "neogeo-4btn",
            Self::ShmupTurbo => "shmup-turbo",
            Self::Handheld2Btn => "handheld-2btn",
            Self::Local2PKeyboard => "local-2p",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputProfile {
    pub preset: InputPreset,
    pub bindings: [ActionBinding; 18],
    /// Bitmask of actions pressed simultaneously when `Macro1` is held.
    pub macro1_mask: u32,
}

impl InputProfile {
    pub fn from_preset(preset: InputPreset) -> Self {
        let mut b = [ActionBinding {
            primary_vk: 0,
            secondary_vk: 0,
            turbo: TurboRate::Off,
        }; 18];
        // Common defaults aligned with `fmplayer-core/src/gamepad.rs` (`Arcade` profile)
        b[ActionId::Up as usize] = ActionBinding { primary_vk: VK_UP, secondary_vk: VK_W, turbo: TurboRate::Off };
        b[ActionId::Down as usize] = ActionBinding { primary_vk: VK_DOWN, secondary_vk: VK_S, turbo: TurboRate::Off };
        b[ActionId::Left as usize] = ActionBinding { primary_vk: VK_LEFT, secondary_vk: VK_A, turbo: TurboRate::Off };
        b[ActionId::Right as usize] = ActionBinding { primary_vk: VK_RIGHT, secondary_vk: VK_D, turbo: TurboRate::Off };
        b[ActionId::BtnA as usize] = ActionBinding { primary_vk: VK_Z, secondary_vk: VK_SPACE, turbo: TurboRate::Off };
        b[ActionId::BtnB as usize] = ActionBinding { primary_vk: VK_X, secondary_vk: 0, turbo: TurboRate::Off };
        b[ActionId::BtnX as usize] = ActionBinding { primary_vk: VK_A, secondary_vk: 0, turbo: TurboRate::Off };
        b[ActionId::BtnY as usize] = ActionBinding { primary_vk: VK_S, secondary_vk: 0, turbo: TurboRate::Off };
        b[ActionId::BtnL1 as usize] = ActionBinding { primary_vk: VK_Q, secondary_vk: 0, turbo: TurboRate::Off };
        b[ActionId::BtnR1 as usize] = ActionBinding { primary_vk: VK_W, secondary_vk: 0, turbo: TurboRate::Off };
        b[ActionId::Coin1 as usize] = ActionBinding { primary_vk: VK_5, secondary_vk: VK_SHIFT, turbo: TurboRate::Off };
        b[ActionId::Start1 as usize] = ActionBinding { primary_vk: VK_1, secondary_vk: VK_RETURN, turbo: TurboRate::Off };
        b[ActionId::Coin2 as usize] = ActionBinding { primary_vk: VK_6, secondary_vk: 0, turbo: TurboRate::Off };
        b[ActionId::Start2 as usize] = ActionBinding { primary_vk: VK_2, secondary_vk: 0, turbo: TurboRate::Off };
        b[ActionId::Service as usize] = ActionBinding { primary_vk: VK_9, secondary_vk: 0, turbo: TurboRate::Off };
        b[ActionId::TestDip as usize] = ActionBinding { primary_vk: VK_F2, secondary_vk: 0, turbo: TurboRate::Off };
        b[ActionId::Tilt as usize] = ActionBinding { primary_vk: VK_T, secondary_vk: 0, turbo: TurboRate::Off };
        b[ActionId::Macro1 as usize] = ActionBinding { primary_vk: VK_E, secondary_vk: 0, turbo: TurboRate::Off };

        match preset {
            InputPreset::Arcade6Btn => {
                // Separate WASD so A/S don't collide with BtnX/BtnY
                b[ActionId::Up as usize].secondary_vk = 0;
                b[ActionId::Down as usize].secondary_vk = 0;
                b[ActionId::Left as usize].secondary_vk = 0;
                b[ActionId::Right as usize].secondary_vk = 0;
                b[ActionId::BtnX as usize].primary_vk = VK_C;
                b[ActionId::BtnY as usize].primary_vk = VK_A;
                b[ActionId::BtnL1 as usize].primary_vk = VK_S;
                b[ActionId::BtnR1 as usize].primary_vk = VK_D;
            }
            InputPreset::NeoGeo4Btn => {
                b[ActionId::Up as usize].secondary_vk = 0;
                b[ActionId::Down as usize].secondary_vk = 0;
                b[ActionId::Left as usize].secondary_vk = 0;
                b[ActionId::Right as usize].secondary_vk = 0;
                b[ActionId::BtnA as usize].primary_vk = VK_Z;
                b[ActionId::BtnB as usize].primary_vk = VK_X;
                b[ActionId::BtnX as usize].primary_vk = VK_C;
                b[ActionId::BtnY as usize].primary_vk = VK_F;
            }
            InputPreset::ShmupTurbo => {
                b[ActionId::Up as usize].secondary_vk = 0;
                b[ActionId::Down as usize].secondary_vk = 0;
                b[ActionId::Left as usize].secondary_vk = 0;
                b[ActionId::Right as usize].secondary_vk = 0;
                b[ActionId::BtnA as usize].turbo = TurboRate::Hz15;
                b[ActionId::BtnB as usize].turbo = TurboRate::Off;
            }
            InputPreset::Handheld2Btn => {
                b[ActionId::BtnX as usize].primary_vk = 0;
                b[ActionId::BtnY as usize].primary_vk = 0;
                b[ActionId::BtnL1 as usize].primary_vk = VK_Q;
                b[ActionId::BtnR1 as usize].primary_vk = VK_E;
            }
            InputPreset::Local2PKeyboard => {
                b[ActionId::Up as usize] = ActionBinding { primary_vk: VK_W, secondary_vk: 0, turbo: TurboRate::Off };
                b[ActionId::Down as usize] = ActionBinding { primary_vk: VK_S, secondary_vk: 0, turbo: TurboRate::Off };
                b[ActionId::Left as usize] = ActionBinding { primary_vk: VK_A, secondary_vk: 0, turbo: TurboRate::Off };
                b[ActionId::Right as usize] = ActionBinding { primary_vk: VK_D, secondary_vk: 0, turbo: TurboRate::Off };
                b[ActionId::BtnA as usize] = ActionBinding { primary_vk: VK_F, secondary_vk: 0, turbo: TurboRate::Off };
                b[ActionId::BtnB as usize] = ActionBinding { primary_vk: VK_R, secondary_vk: 0, turbo: TurboRate::Off };
                b[ActionId::BtnX as usize] = ActionBinding { primary_vk: VK_I, secondary_vk: 0, turbo: TurboRate::Off };
                b[ActionId::BtnY as usize] = ActionBinding { primary_vk: VK_K, secondary_vk: 0, turbo: TurboRate::Off };
                b[ActionId::BtnL1 as usize] = ActionBinding { primary_vk: VK_J, secondary_vk: 0, turbo: TurboRate::Off };
                b[ActionId::BtnR1 as usize] = ActionBinding { primary_vk: VK_L, secondary_vk: 0, turbo: TurboRate::Off };
            }
        }
        Self {
            preset,
            bindings: b,
            macro1_mask: ActionId::BtnA.bit() | ActionId::BtnB.bit() | ActionId::BtnX.bit(),
        }
    }

    pub fn bind_primary(&mut self, action: ActionId, vk: u16) {
        self.bindings[action as usize].primary_vk = vk;
    }

    pub fn clear_action(&mut self, action: ActionId) {
        self.bindings[action as usize].primary_vk = 0;
        self.bindings[action as usize].secondary_vk = 0;
    }

    pub fn cycle_turbo(&mut self, action: ActionId) -> TurboRate {
        let next = self.bindings[action as usize].turbo.next();
        self.bindings[action as usize].turbo = next;
        next
    }

    /// Detects duplicate non-zero VK bindings across distinct actions.
    pub fn find_conflicts(&self) -> Vec<(ActionId, ActionId, u16)> {
        let mut out = Vec::new();
        for i in 0..ActionId::ALL.len() {
            for j in (i + 1)..ActionId::ALL.len() {
                let a = self.bindings[i];
                let b = self.bindings[j];
                for &va in &[a.primary_vk, a.secondary_vk] {
                    if va != 0 && (va == b.primary_vk || va == b.secondary_vk) {
                        out.push((ActionId::ALL[i], ActionId::ALL[j], va));
                    }
                }
            }
        }
        out
    }

    /// Evaluates active logical action bitmask from currently held VKs + frame counter (for Turbo).
    pub fn evaluate(&self, held_vks: &[bool; 256], frame: u64) -> u32 {
        let mut mask = 0u32;
        for &act in &ActionId::ALL {
            let bind = self.bindings[act as usize];
            let p = (bind.primary_vk as usize) < 256 && bind.primary_vk != 0 && held_vks[bind.primary_vk as usize];
            let s = (bind.secondary_vk as usize) < 256 && bind.secondary_vk != 0 && held_vks[bind.secondary_vk as usize];
            if (p || s) && bind.turbo.active_on_frame(frame) {
                mask |= act.bit();
            }
        }
        if (mask & ActionId::Macro1.bit()) != 0 {
            mask |= self.macro1_mask;
        }
        mask
    }

    pub fn serialize(&self) -> String {
        let mut out = format!("preset={}\nmacro1={:08X}\n", self.preset.id(), self.macro1_mask);
        for &act in &ActionId::ALL {
            let b = self.bindings[act as usize];
            out.push_str(&format!(
                "b{}={},{},{}\n",
                act as usize,
                b.primary_vk,
                b.secondary_vk,
                b.turbo as u8
            ));
        }
        out
    }
}

/// Arcade DIP Switch settings persisted per ROM CRC32.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DipSwitches {
    pub difficulty: u8, // 0=Easy, 1=Normal, 2=Hard, 3=Very Hard
    pub lives: u8,      // 1..=5
    pub coins_per_credit: u8, // 1..=4
    pub free_play: bool,
    pub demo_sound: bool,
}

impl Default for DipSwitches {
    fn default() -> Self {
        Self {
            difficulty: 1,
            lives: 3,
            coins_per_credit: 1,
            free_play: false,
            demo_sound: true,
        }
    }
}

impl DipSwitches {
    pub fn difficulty_label(self) -> &'static str {
        match self.difficulty {
            0 => "Easy",
            1 => "Normal",
            2 => "Hard",
            _ => "Very Hard",
        }
    }
}

/// 2-tier per-CRC32 override + authentic arcade coin pulse tracker.
#[derive(Debug, Clone)]
pub struct InputManager {
    pub global: InputProfile,
    pub per_game: Vec<(u32, InputProfile)>,
    pub dips: Vec<(u32, DipSwitches)>,
    pub held_vks: [bool; 256],
    pub coin_pulse_frames: [u8; 2], // 60ms (~4 frames @ 60Hz) authentic arcade coin pulse
    pub coin_hud_frames: u8,
    pub session_coins: u32,
    pub credits: u32,
    pub capturing_action: Option<ActionId>,
}

impl Default for InputManager {
    fn default() -> Self {
        Self::new()
    }
}

impl InputManager {
    pub fn new() -> Self {
        Self {
            global: InputProfile::from_preset(InputPreset::Arcade6Btn),
            per_game: Vec::new(),
            dips: Vec::new(),
            held_vks: [false; 256],
            coin_pulse_frames: [0, 0],
            coin_hud_frames: 0,
            session_coins: 0,
            credits: 0,
            capturing_action: None,
        }
    }

    pub fn active_profile(&self, crc: u32) -> &InputProfile {
        self.per_game
            .iter()
            .find(|(c, _)| *c == crc && crc != 0)
            .map(|(_, p)| p)
            .unwrap_or(&self.global)
    }

    pub fn active_profile_mut(&mut self, crc: u32, per_game_mode: bool) -> &mut InputProfile {
        if !per_game_mode || crc == 0 {
            return &mut self.global;
        }
        if let Some(pos) = self.per_game.iter().position(|(c, _)| *c == crc) {
            return &mut self.per_game[pos].1;
        }
        let cloned = self.global.clone();
        self.per_game.push((crc, cloned));
        &mut self.per_game.last_mut().unwrap().1
    }

    pub fn dip_for(&self, crc: u32) -> DipSwitches {
        self.dips
            .iter()
            .find(|(c, _)| *c == crc && crc != 0)
            .map(|(_, d)| *d)
            .unwrap_or_default()
    }

    pub fn dip_for_mut(&mut self, crc: u32) -> &mut DipSwitches {
        if let Some(pos) = self.dips.iter().position(|(c, _)| *c == crc) {
            return &mut self.dips[pos].1;
        }
        self.dips.push((crc, DipSwitches::default()));
        &mut self.dips.last_mut().unwrap().1
    }

    /// Triggers an authentic 4-frame (~66ms) arcade coin switch pulse and updates credits.
    pub fn insert_coin(&mut self, slot: usize, crc: u32) {
        let idx = slot.min(1);
        self.coin_pulse_frames[idx] = 4;
        self.coin_hud_frames = 75; // ~1.25s HUD toast
        self.session_coins = self.session_coins.saturating_add(1);
        let cpc = self.dip_for(crc).coins_per_credit.max(1) as u32;
        if self.session_coins % cpc == 0 {
            self.credits = self.credits.saturating_add(1).min(99);
        }
    }

    pub fn on_key(&mut self, vk: u16, down: bool, crc: u32, per_game_mode: bool) -> bool {
        if down {
            if let Some(act) = self.capturing_action.take() {
                self.active_profile_mut(crc, per_game_mode).bind_primary(act, vk);
                return true;
            }
        }
        let idx = vk as usize;
        if idx >= 256 {
            return false;
        }
        let was_down = self.held_vks[idx];
        self.held_vks[idx] = down;
        // Rising edge on Coin1/Coin2 triggers authentic coin pulse + counter!
        if down && !was_down {
            let prof = self.active_profile(crc);
            let c1 = prof.bindings[ActionId::Coin1 as usize];
            let c2 = prof.bindings[ActionId::Coin2 as usize];
            if vk != 0 && (vk == c1.primary_vk || vk == c1.secondary_vk) {
                self.insert_coin(0, crc);
            } else if vk != 0 && (vk == c2.primary_vk || vk == c2.secondary_vk) {
                self.insert_coin(1, crc);
            }
        }
        false
    }

    pub fn release_all_keys(&mut self) {
        self.held_vks = [false; 256];
    }

    pub fn tick_frame(&mut self, crc: u32, frame: u64) -> u32 {
        let mut mask = self.active_profile(crc).evaluate(&self.held_vks, frame);
        if self.coin_pulse_frames[0] > 0 {
            mask |= ActionId::Coin1.bit();
            self.coin_pulse_frames[0] -= 1;
        }
        if self.coin_pulse_frames[1] > 0 {
            mask |= ActionId::Coin2.bit();
            self.coin_pulse_frames[1] -= 1;
        }
        if self.coin_hud_frames > 0 {
            self.coin_hud_frames -= 1;
        }
        mask
    }
}

pub fn vk_name(vk: u16) -> String {
    match vk {
        0 => String::from("---"),
        VK_BACK => String::from("Bksp"),
        VK_TAB => String::from("Tab"),
        VK_RETURN => String::from("Enter"),
        VK_SHIFT => String::from("Shift"),
        VK_SPACE => String::from("Space"),
        VK_LEFT => String::from("Left"),
        VK_UP => String::from("Up"),
        VK_RIGHT => String::from("Right"),
        VK_DOWN => String::from("Down"),
        VK_F2 => String::from("F2"),
        VK_F3 => String::from("F3"),
        0x30..=0x39 => format!("{}", (vk as u8) as char),
        0x41..=0x5A => format!("{}", (vk as u8) as char),
        _ => format!("VK{:02X}", vk),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coin_pulse_and_turbo_and_macro_work() {
        let mut im = InputManager::new();
        let crc = 0xCAFE_BABE;
        // Coin 1 key ('5') triggers 4-frame coin pulse and increments credit
        im.on_key(VK_5, true, crc, false);
        im.on_key(VK_5, false, crc, false);
        assert_eq!(im.session_coins, 1);
        assert_eq!(im.credits, 1);
        let m0 = im.tick_frame(crc, 0);
        assert_ne!(m0 & ActionId::Coin1.bit(), 0);
        for f in 1..4 {
            assert_ne!(im.tick_frame(crc, f) & ActionId::Coin1.bit(), 0);
        }
        assert_eq!(im.tick_frame(crc, 4) & ActionId::Coin1.bit(), 0);

        // Macro1 ('E') asserts A+B+X simultaneously
        im.on_key(VK_E, true, crc, false);
        let mm = im.tick_frame(crc, 5);
        assert_ne!(mm & ActionId::BtnA.bit(), 0);
        assert_ne!(mm & ActionId::BtnB.bit(), 0);
        assert_ne!(mm & ActionId::BtnX.bit(), 0);
        im.on_key(VK_E, false, crc, false);

        // Shmup preset enables 15Hz Turbo on BtnA (2 frames ON, 2 frames OFF)
        im.global = InputProfile::from_preset(InputPreset::ShmupTurbo);
        im.on_key(VK_Z, true, crc, false);
        assert_ne!(im.tick_frame(crc, 0) & ActionId::BtnA.bit(), 0);
        assert_eq!(im.tick_frame(crc, 2) & ActionId::BtnA.bit(), 0);
    }

    #[test]
    fn per_game_override_isolates_from_global_and_detects_conflicts() {
        let mut im = InputManager::new();
        im.capturing_action = Some(ActionId::BtnA);
        assert!(im.on_key(VK_K, true, 0x1234, true));
        assert_eq!(im.active_profile(0x1234).bindings[ActionId::BtnA as usize].primary_vk, VK_K);
        assert_eq!(im.active_profile(0x9999).bindings[ActionId::BtnA as usize].primary_vk, VK_Z);
        // Intentional conflict check
        im.active_profile_mut(0x1234, true).bind_primary(ActionId::BtnB, VK_K);
        assert!(!im.active_profile(0x1234).find_conflicts().is_empty());
    }
}
