//! CircuitSim — Pure-integer electronic circuit & digital logic data model.
//! Zero floating-point arithmetic: voltages in millivolts (`mV`), currents in
//! microamps (`uA`), resistance in ohms (`Ω`), and power in microwatts (`uW`),
//! all stored in exact `i64`.

use alloc::{format, string::String, vec::Vec};

pub const GRID_STEP: i32 = 16;
pub const CANVAS_W: i32 = 544;
pub const CANVAS_H: i32 = 356;

/// Standard TTL/CMOS logic supply rail (`5.00 V = 5000 mV`).
pub const LOGIC_HIGH_MV: i64 = 5_000;
/// Logic HIGH detection threshold (`2.50 V = 2500 mV`).
pub const LOGIC_THRESH_MV: i64 = 2_500;
/// Typical LED forward voltage drop (`2.00 V = 2000 mV`).
pub const LED_VF_MV: i64 = 2_000;
/// Built-in protection resistance when an LED is wired directly to a logic output (`200 Ω` -> `15.0 mA` at `5.00 V`).
pub const LED_INTERNAL_OHM: i64 = 200;
/// Minimum LED current (`0.5 mA = 500 uA`) required to illuminate the LED.
pub const LED_LIT_MIN_UA: i64 = 500;

pub const SCOPE_HISTORY_LEN: usize = 32;
pub const MAX_UNDO: usize = 24;

/// 10 Electronic & Digital Logic Components.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompKind {
    Switch,
    Clock,
    DcSource,
    Resistor,
    Led,
    And,
    Or,
    Xor,
    Not,
    Nand,
}

impl CompKind {
    pub const ALL: [CompKind; 10] = [
        CompKind::Switch,
        CompKind::Clock,
        CompKind::DcSource,
        CompKind::Resistor,
        CompKind::Led,
        CompKind::And,
        CompKind::Or,
        CompKind::Xor,
        CompKind::Not,
        CompKind::Nand,
    ];

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::Switch,
            1 => Self::Clock,
            2 => Self::DcSource,
            3 => Self::Resistor,
            4 => Self::Led,
            5 => Self::And,
            6 => Self::Or,
            7 => Self::Xor,
            8 => Self::Not,
            _ => Self::Nand,
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Switch => "SW",
            Self::Clock => "CLK",
            Self::DcSource => "5V",
            Self::Resistor => "RES",
            Self::Led => "LED",
            Self::And => "AND",
            Self::Or => "OR",
            Self::Xor => "XOR",
            Self::Not => "NOT",
            Self::Nand => "NAND",
        }
    }

    pub const fn full_name(self) -> &'static str {
        match self {
            Self::Switch => "Input Switch",
            Self::Clock => "Clock Pulse",
            Self::DcSource => "DC Source (5V)",
            Self::Resistor => "Resistor",
            Self::Led => "LED",
            Self::And => "AND Gate",
            Self::Or => "OR Gate",
            Self::Xor => "XOR Gate",
            Self::Not => "NOT Gate",
            Self::Nand => "NAND Gate",
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::Switch => "SWITCH",
            Self::Clock => "CLOCK",
            Self::DcSource => "DCSOURCE",
            Self::Resistor => "RESISTOR",
            Self::Led => "LED",
            Self::And => "AND",
            Self::Or => "OR",
            Self::Xor => "XOR",
            Self::Not => "NOT",
            Self::Nand => "NAND",
        }
    }

    pub fn from_code(s: &str) -> Option<Self> {
        match s.trim() {
            "SWITCH" | "SW" | "Switch" => Some(Self::Switch),
            "CLOCK" | "CLK" | "Clock" => Some(Self::Clock),
            "DCSOURCE" | "VDC" | "5V" | "DcSource" => Some(Self::DcSource),
            "RESISTOR" | "RES" | "R" | "Resistor" => Some(Self::Resistor),
            "LED" | "Led" => Some(Self::Led),
            "AND" | "And" => Some(Self::And),
            "OR" | "Or" => Some(Self::Or),
            "XOR" | "Xor" => Some(Self::Xor),
            "NOT" | "Not" => Some(Self::Not),
            "NAND" | "Nand" => Some(Self::Nand),
            _ => None,
        }
    }

    pub const fn ref_prefix(self) -> &'static str {
        match self {
            Self::Switch => "SW",
            Self::Clock => "CLK",
            Self::DcSource => "V",
            Self::Resistor => "R",
            Self::Led => "D",
            Self::And | Self::Or | Self::Xor | Self::Not | Self::Nand => "U",
        }
    }

    pub const fn pin_count(self) -> usize {
        match self {
            Self::Switch | Self::Clock | Self::DcSource | Self::Led => 1,
            Self::Resistor | Self::Not => 2,
            Self::And | Self::Or | Self::Xor | Self::Nand => 3,
        }
    }

    /// Returns `(is_output, local_dx, local_dy)` for pin `pin_idx` at rotation `0`.
    pub const fn local_pin(self, pin_idx: usize) -> Option<(bool, i32, i32)> {
        match (self, pin_idx) {
            (Self::Switch, 0) => Some((true, 28, 0)),
            (Self::Clock, 0) => Some((true, 28, 0)),
            (Self::DcSource, 0) => Some((true, 24, 0)),
            (Self::Resistor, 0) => Some((false, -30, 0)),
            (Self::Resistor, 1) => Some((true, 30, 0)),
            (Self::Led, 0) => Some((false, -24, 0)),
            (Self::Not, 0) => Some((false, -28, 0)),
            (Self::Not, 1) => Some((true, 28, 0)),
            (Self::And | Self::Or | Self::Xor | Self::Nand, 0) => Some((false, -32, -10)),
            (Self::And | Self::Or | Self::Xor | Self::Nand, 1) => Some((false, -32, 10)),
            (Self::And | Self::Or | Self::Xor | Self::Nand, 2) => Some((true, 32, 0)),
            _ => None,
        }
    }

    pub const fn output_pin(self) -> Option<usize> {
        match self {
            Self::Switch | Self::Clock | Self::DcSource => Some(0),
            Self::Resistor | Self::Not => Some(1),
            Self::And | Self::Or | Self::Xor | Self::Nand => Some(2),
            Self::Led => None,
        }
    }

    pub const fn input_pin_count(self) -> usize {
        match self {
            Self::Switch | Self::Clock | Self::DcSource => 0,
            Self::Resistor | Self::Led | Self::Not => 1,
            Self::And | Self::Or | Self::Xor | Self::Nand => 2,
        }
    }

    /// Unrotated body dimensions `(width, height)`.
    pub const fn body_size(self) -> (i32, i32) {
        match self {
            Self::Switch | Self::Clock => (56, 28),
            Self::DcSource => (48, 36),
            Self::Resistor => (60, 24),
            Self::Led => (48, 30),
            Self::Not => (56, 32),
            Self::And | Self::Or | Self::Xor | Self::Nand => (64, 40),
        }
    }
}

/// LED emission color (Amber for SUM, Emerald for CARRY/Q, Cyan, Red).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedColor {
    Amber,
    Emerald,
    Cyan,
    Red,
}

impl LedColor {
    pub const fn next(self) -> Self {
        match self {
            Self::Amber => Self::Emerald,
            Self::Emerald => Self::Cyan,
            Self::Cyan => Self::Red,
            Self::Red => Self::Amber,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Amber => "Amber",
            Self::Emerald => "Emerald",
            Self::Cyan => "Cyan",
            Self::Red => "Red",
        }
    }

    pub fn from_code(s: &str) -> Self {
        match s.trim() {
            "Emerald" => Self::Emerald,
            "Cyan" => Self::Cyan,
            "Red" => Self::Red,
            _ => Self::Amber,
        }
    }

    /// `(lit_rgb, glow_rgb, dim_rgb, hex_str)`
    pub const fn palette(self) -> (u32, u32, u32, &'static str) {
        match self {
            Self::Amber => (0xFB_BF_24, 0xF5_9E_0B, 0x45_2C_0A, "#FBBF24"),
            Self::Emerald => (0x34_D3_99, 0x10_B9_81, 0x0A_3B_2C, "#34D399"),
            Self::Cyan => (0x38_BD_F8, 0x0E_A5_E9, 0x0C_34_4A, "#38BDF8"),
            Self::Red => (0xFB_71_85, 0xF4_3F_5E, 0x4A_14_20, "#FB7185"),
        }
    }
}

/// 4 Curated Interactive Circuit Presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetKind {
    HalfAdder,
    FullAdder,
    SrNandLatch,
    LedDivider,
}

impl PresetKind {
    pub const ALL: [PresetKind; 4] = [
        PresetKind::HalfAdder,
        PresetKind::FullAdder,
        PresetKind::SrNandLatch,
        PresetKind::LedDivider,
    ];

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::HalfAdder,
            1 => Self::FullAdder,
            2 => Self::SrNandLatch,
            _ => Self::LedDivider,
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::HalfAdder => "Half",
            Self::FullAdder => "Full",
            Self::SrNandLatch => "Latch",
            Self::LedDivider => "DC",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::HalfAdder => "Half Adder (XOR + AND)",
            Self::FullAdder => "Full Adder (3-Input)",
            Self::SrNandLatch => "SR NAND Latch (Memory)",
            Self::LedDivider => "LED Resistor Divider (DC)",
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::HalfAdder => "half_adder",
            Self::FullAdder => "full_adder",
            Self::SrNandLatch => "sr_nand_latch",
            Self::LedDivider => "led_divider",
        }
    }

    pub fn from_code(s: &str) -> Self {
        match s.trim() {
            "full_adder" => Self::FullAdder,
            "sr_nand_latch" => Self::SrNandLatch,
            "led_divider" => Self::LedDivider,
            _ => Self::HalfAdder,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolMode {
    Select,
    Place,
    Wire,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    PathInput,
}

/// A placed electronic or digital logic component on the schematic canvas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Component {
    pub id: u32,
    pub kind: CompKind,
    pub label: String,
    /// Center position in canvas-local coordinates (`0..CANVAS_W`, `0..CANVAS_H`).
    pub x: i32,
    pub y: i32,
    /// Rotation in 90-degree clockwise steps (`0, 1, 2, 3`).
    pub rot: u8,
    /// Switch / Clock digital state (`false = 0 / LOW`, `true = 1 / HIGH`).
    pub switch_on: bool,
    /// DC source voltage in millivolts (`mV`), e.g. `5000` = `5.00 V`.
    pub voltage_mv: i64,
    /// Resistor resistance in ohms (`Ω`), e.g. `200`, `1000`, `1500`.
    pub resistance_ohm: i64,
    /// LED color selection.
    pub led_color: LedColor,
    /// Whether this component's output pin (`P2` on Resistor) ties directly to `GND (0 mV)`.
    pub to_gnd: bool,

    // --- Live simulated state (computed by `sim::solve`) ---
    /// Pin voltages in millivolts (`mV`), indexed by pin index (`0..3`).
    pub pin_mv: [i64; 3],
    /// Settled digital output state for gates / sequential feedback memory.
    pub logic_out: bool,
    /// Branch current through this component in microamps (`uA`).
    pub current_ua: i64,
    /// Voltage drop across this component in millivolts (`mV`).
    pub drop_mv: i64,
    /// Power dissipated by this component in microwatts (`uW`).
    pub power_uw: i64,
    /// Whether an LED is currently forward-biased and visibly glowing.
    pub led_lit: bool,
}

impl Component {
    pub fn new(id: u32, kind: CompKind, label: &str, x: i32, y: i32) -> Self {
        Self {
            id,
            kind,
            label: String::from(label),
            x,
            y,
            rot: 0,
            switch_on: false,
            voltage_mv: if kind == CompKind::DcSource { LOGIC_HIGH_MV } else { 0 },
            resistance_ohm: if kind == CompKind::Resistor { 1_000 } else { 0 },
            led_color: LedColor::Emerald,
            to_gnd: false,
            pin_mv: [0, 0, 0],
            logic_out: false,
            current_ua: 0,
            drop_mv: 0,
            power_uw: 0,
            led_lit: false,
        }
    }

    /// World-space (canvas-local) coordinates of `pin_idx`, accounting for rotation.
    pub fn pin_pos(&self, pin_idx: usize) -> Option<(i32, i32)> {
        let (_, dx, dy) = self.kind.local_pin(pin_idx)?;
        let (rx, ry) = rotate_offset(dx, dy, self.rot);
        Some((self.x + rx, self.y + ry))
    }

    pub fn body_bounds(&self) -> (i32, i32, i32, i32) {
        let (bw, bh) = self.kind.body_size();
        let (w, h) = if self.rot % 2 == 1 { (bh, bw) } else { (bw, bh) };
        (self.x - w / 2, self.y - h / 2, w, h)
    }

    /// Effective output voltage (`mV`) driven by this component.
    pub fn output_mv(&self) -> i64 {
        match self.kind.output_pin() {
            Some(p) => self.pin_mv[p],
            None => self.pin_mv[0],
        }
    }

    pub fn is_high(&self) -> bool {
        match self.kind {
            CompKind::Led => self.led_lit,
            CompKind::Switch | CompKind::Clock => self.switch_on,
            _ => self.output_mv() >= LOGIC_THRESH_MV,
        }
    }
}

#[inline]
pub const fn rotate_offset(dx: i32, dy: i32, rot: u8) -> (i32, i32) {
    match rot & 3 {
        0 => (dx, dy),
        1 => (-dy, dx),
        2 => (-dx, -dy),
        _ => (dy, -dx),
    }
}

/// A directed schematic wire connecting `from_comp:from_pin` -> `to_comp:to_pin`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wire {
    pub id: u32,
    pub from_comp: u32,
    pub from_pin: usize,
    pub to_comp: u32,
    pub to_pin: usize,
    /// Optional explicit elbow X offset in canvas coordinates for clean textbook schematics.
    pub elbow_x: Option<i32>,
    /// Optional explicit vertical bus Y for cross-coupled feedback wires (e.g., SR latch).
    pub bus_y: Option<i32>,
    /// Live simulated wire voltage in millivolts (`mV`).
    pub voltage_mv: i64,
    /// Live simulated wire current in microamps (`uA`).
    pub current_ua: i64,
}

impl Wire {
    pub fn new(id: u32, from_comp: u32, from_pin: usize, to_comp: u32, to_pin: usize) -> Self {
        Self {
            id,
            from_comp,
            from_pin,
            to_comp,
            to_pin,
            elbow_x: None,
            bus_y: None,
            voltage_mv: 0,
            current_ua: 0,
        }
    }

    pub fn with_elbow(mut self, ex: i32) -> Self {
        self.elbow_x = Some(ex);
        self
    }

    pub fn with_bus(mut self, ex: i32, by: i32) -> Self {
        self.elbow_x = Some(ex);
        self.bus_y = Some(by);
        self
    }
}

/// One of the 4 Logic Analyzer / Scope channels recording the last 32 ticks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeChannel {
    pub name: String,
    /// Component ID being probed (`0` if unassigned).
    pub comp_id: u32,
    /// Color accent (`0xRRGGBB`).
    pub color_rgb: u32,
    /// Circular/shifted 32-tick sample buffer in millivolts (`0..=15000 mV`).
    pub samples_mv: Vec<i64>,
}

impl ScopeChannel {
    pub fn new(name: &str, comp_id: u32, color_rgb: u32) -> Self {
        Self {
            name: String::from(name),
            comp_id,
            color_rgb,
            samples_mv: Vec::with_capacity(SCOPE_HISTORY_LEN),
        }
    }

    pub fn push_sample(&mut self, mv: i64) {
        if self.samples_mv.len() >= SCOPE_HISTORY_LEN {
            self.samples_mv.remove(0);
        }
        self.samples_mv.push(mv);
    }

    pub fn latest_mv(&self) -> i64 {
        self.samples_mv.last().copied().unwrap_or(0)
    }

    pub fn latest_high(&self) -> bool {
        self.latest_mv() >= LOGIC_THRESH_MV
    }
}

/// Summary of global electrical telemetry computed by `sim::solve`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SimTelemetry {
    pub vcc_mv: i64,
    pub total_current_ua: i64,
    pub total_power_uw: i64,
    /// Value (`0..=15`) displayed on the 7-Segment Hex Display widget.
    pub hex_value: u8,
    /// Human-readable binary / readout subtitle for the 7-Seg panel.
    pub hex_subtitle: String,
    /// Divider-specific readouts when a divider topology is detected (`V_in, R1, R2, V_out, I_div_uA, I_led_uA, P_r1_uW, P_r2_uW, P_r3_uW`).
    pub divider: Option<DividerTelemetry>,
    /// Number of relaxation iterations needed to settle.
    pub settle_passes: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DividerTelemetry {
    pub vin_mv: i64,
    pub r1_ohm: i64,
    pub r2_ohm: i64,
    pub r3_ohm: i64,
    pub vout_mv: i64,
    pub i_div_ua: i64,
    pub i_led_ua: i64,
    pub p_r1_uw: i64,
    pub p_r2_uw: i64,
    pub p_r3_uw: i64,
    pub led_lit: bool,
}

/// Undo/Redo state snapshot (up to `MAX_UNDO = 24` levels).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditSnapshot {
    pub preset: PresetKind,
    pub title: String,
    pub components: Vec<Component>,
    pub wires: Vec<Wire>,
    pub next_comp_id: u32,
    pub next_wire_id: u32,
    pub selected_comp: Option<u32>,
    pub selected_wire: Option<u32>,
    pub tick_count: u64,
}

// ============================================================================
// Pure-Integer Engineering Unit Formatters (Zero Floats!)
// ============================================================================

/// Format millivolts (`mV`) as `"5.00V"` or `"-1.25V"`.
pub fn fmt_mv(mv: i64) -> String {
    let neg = mv < 0;
    let abs = mv.unsigned_abs();
    let v = abs / 1000;
    let centi = (abs % 1000) / 10;
    if neg {
        format!("-{v}.{centi:02}V")
    } else {
        format!("{v}.{centi:02}V")
    }
}

/// Format microamps (`uA`) as `"15.0mA"` (or `"250uA"` if `< 1000 uA` and `> 0`).
pub fn fmt_ua(ua: i64) -> String {
    let abs = ua.unsigned_abs();
    let neg = if ua < 0 { "-" } else { "" };
    if abs > 0 && abs < 1000 {
        format!("{neg}{abs}uA")
    } else {
        let ma = abs / 1000;
        let tenth = (abs % 1000) / 100;
        format!("{neg}{ma}.{tenth}mA")
    }
}

/// Format microwatts (`uW`) as `"45.0mW"` (or `"400uW"` if `< 1000 uW` and `> 0`).
pub fn fmt_uw(uw: i64) -> String {
    let abs = uw.unsigned_abs();
    if abs > 0 && abs < 1000 {
        format!("{abs}uW")
    } else {
        let mw = abs / 1000;
        let tenth = (abs % 1000) / 100;
        format!("{mw}.{tenth}mW")
    }
}

/// Format resistance in ohms (`Ω`) as `"200Ω"` or `"1.5kΩ"`.
pub fn fmt_ohm(ohm: i64) -> String {
    let a = ohm.max(1);
    if a >= 1000 {
        let k = a / 1000;
        let tenth = (a % 1000) / 100;
        if tenth == 0 {
            format!("{k}kΩ")
        } else {
            format!("{k}.{tenth}kΩ")
        }
    } else {
        format!("{a}Ω")
    }
}

/// ASCII-safe resistance formatter for PDF Base-14 Helvetica/Courier and SPICE netlists.
pub fn fmt_ohm_ascii(ohm: i64) -> String {
    let a = ohm.max(1);
    if a >= 1000 {
        let k = a / 1000;
        let tenth = (a % 1000) / 100;
        if tenth == 0 {
            format!("{k}k")
        } else {
            format!("{k}.{tenth}k")
        }
    } else {
        format!("{a}R")
    }
}

/// Snap a coordinate to the 16px PCB grid.
#[inline]
pub const fn snap_grid(v: i32) -> i32 {
    let half = GRID_STEP / 2;
    ((v + half) / GRID_STEP) * GRID_STEP
}

/// 7-Segment LED bitmask (`bits 0..6 = a,b,c,d,e,f,g`) for hex digits `0..=F`.
/// Segment layout:
/// ```text
///   --a--
///  |     |
///  f     b
///  |     |
///   --g--
///  |     |
///  e     c
///  |     |
///   --d--
/// ```
pub const fn seven_seg_mask(hex: u8) -> u8 {
    match hex & 0x0F {
        0x0 => 0b011_1111, // a,b,c,d,e,f
        0x1 => 0b000_0110, // b,c
        0x2 => 0b101_1011, // a,b,d,e,g
        0x3 => 0b100_1111, // a,b,c,d,g
        0x4 => 0b110_0110, // b,c,f,g
        0x5 => 0b110_1101, // a,c,d,f,g
        0x6 => 0b111_1101, // a,c,d,e,f,g
        0x7 => 0b000_0111, // a,b,c
        0x8 => 0b111_1111, // a..g
        0x9 => 0b110_1111, // a,b,c,d,f,g
        0xA => 0b111_0111, // a,b,c,e,f,g
        0xB => 0b111_1100, // c,d,e,f,g
        0xC => 0b011_1001, // a,d,e,f
        0xD => 0b101_1110, // b,c,d,e,g
        0xE => 0b111_1001, // a,d,e,f,g
        _ => 0b111_0001,   // a,e,f,g
    }
}

pub const fn hex_char(v: u8) -> char {
    match v & 0x0F {
        0 => '0',
        1 => '1',
        2 => '2',
        3 => '3',
        4 => '4',
        5 => '5',
        6 => '6',
        7 => '7',
        8 => '8',
        9 => '9',
        10 => 'A',
        11 => 'B',
        12 => 'C',
        13 => 'D',
        14 => 'E',
        _ => 'F',
    }
}
