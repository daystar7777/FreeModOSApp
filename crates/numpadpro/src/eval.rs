//! Natural-language math, unit, currency, timezone, developer base, chmod, and
//! 5-field cron evaluator — 100% pure integer Q4 `i128` fixed-point (`no_std + alloc`).

use alloc::{
    collections::BTreeMap,
    format,
    string::String,
    vec::Vec,
};

use crate::fixed::{
    format_q4, mul_div_round, parse_decimal_q4, q4_ceil, q4_cos_deg, q4_div, q4_floor, q4_from_int,
    q4_mul, q4_pow, q4_rem, q4_round, q4_sin_deg, q4_sqrt, q4_tan_deg, E_Q4, PI_Q4, SCALE,
};

// ============================================================================
// Units & Physical/Digital/Currency Dimensions
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Currency {
    Usd,
    Krw,
    Eur,
    Jpy,
    Gbp,
    Cny,
}

impl Currency {
    /// Reference rates per 1.0000 USD in Q4 fixed-point (`10_000 == 1.0000`).
    pub const fn rate_per_usd_q4(self) -> i128 {
        match self {
            Self::Usd => 10_000,     // 1.0000 USD
            Self::Krw => 13_500_000, // 1,350.00 KRW
            Self::Eur => 9_200,      // 0.9200 EUR
            Self::Jpy => 1_520_000,  // 152.00 JPY
            Self::Gbp => 7_900,      // 0.7900 GBP
            Self::Cny => 72_400,     // 7.2400 CNY
        }
    }

    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Usd => "$",
            Self::Krw => "₩",
            Self::Eur => "€",
            Self::Jpy => "¥",
            Self::Gbp => "£",
            Self::Cny => "¥",
        }
    }

    pub const fn zero_decimal_default(self) -> bool {
        matches!(self, Self::Krw | Self::Jpy)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LengthUnit {
    Mm,
    Cm,
    M,
    Km,
    In,
    Ft,
    Yd,
    Mi,
}

impl LengthUnit {
    /// Exact integer micrometers per unit (1 in = 25.4 mm exact).
    pub const fn um_factor(self) -> i128 {
        match self {
            Self::Mm => 1_000,
            Self::Cm => 10_000,
            Self::M => 1_000_000,
            Self::Km => 1_000_000_000,
            Self::In => 25_400,
            Self::Ft => 304_800,
            Self::Yd => 914_400,
            Self::Mi => 1_609_344_000,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Mm => "mm",
            Self::Cm => "cm",
            Self::M => "m",
            Self::Km => "km",
            Self::In => "in",
            Self::Ft => "ft",
            Self::Yd => "yd",
            Self::Mi => "mi",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MassUnit {
    Mg,
    G,
    Kg,
    Oz,
    Lb,
}

impl MassUnit {
    /// Exact integer nanograms per unit (1 lb = 0.45359237 kg exact).
    pub const fn ng_factor(self) -> i128 {
        match self {
            Self::Mg => 1_000_000,
            Self::G => 1_000_000_000,
            Self::Kg => 1_000_000_000_000,
            Self::Oz => 28_349_523_125,
            Self::Lb => 453_592_370_000,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Mg => "mg",
            Self::G => "g",
            Self::Kg => "kg",
            Self::Oz => "oz",
            Self::Lb => "lb",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TempUnit {
    C,
    F,
    K,
}

impl TempUnit {
    pub const fn label(self) -> &'static str {
        match self {
            Self::C => "°C",
            Self::F => "°F",
            Self::K => "K",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataUnit {
    B,
    Kb,
    Mb,
    Gb,
    Tb,
    KiB,
    MiB,
    GiB,
    TiB,
}

impl DataUnit {
    /// Exact integer bytes per unit (SI decimal vs IEC binary).
    pub const fn bytes_factor(self) -> i128 {
        match self {
            Self::B => 1,
            Self::Kb => 1_000,
            Self::Mb => 1_000_000,
            Self::Gb => 1_000_000_000,
            Self::Tb => 1_000_000_000_000,
            Self::KiB => 1_024,
            Self::MiB => 1_048_576,
            Self::GiB => 1_073_741_824,
            Self::TiB => 1_099_511_627_776,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::B => "B",
            Self::Kb => "KB",
            Self::Mb => "MB",
            Self::Gb => "GB",
            Self::Tb => "TB",
            Self::KiB => "KiB",
            Self::MiB => "MiB",
            Self::GiB => "GiB",
            Self::TiB => "TiB",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CssUnit {
    Px,
    Rem,
    Em,
    Pt,
}

impl CssUnit {
    /// Exact integer 1/3-pixel units (`1 px = 3`, `1 pt = 4`, `1 rem = base_px * 3`).
    pub const fn third_px_factor(self, css_base_px: i32) -> i128 {
        let base = if css_base_px <= 0 { 16 } else { css_base_px as i128 };
        match self {
            Self::Px => 3,
            Self::Pt => 4,
            Self::Rem | Self::Em => base * 3,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Px => "px",
            Self::Rem => "rem",
            Self::Em => "em",
            Self::Pt => "pt",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    None,
    Percent,
    Currency(Currency),
    Length(LengthUnit),
    Mass(MassUnit),
    Temp(TempUnit),
    Data(DataUnit),
    Css(CssUnit),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitFamily {
    None,
    Percent,
    Currency,
    Length,
    Mass,
    Temp,
    Data,
    Css,
}

impl Unit {
    pub const fn family(self) -> UnitFamily {
        match self {
            Self::None => UnitFamily::None,
            Self::Percent => UnitFamily::Percent,
            Self::Currency(_) => UnitFamily::Currency,
            Self::Length(_) => UnitFamily::Length,
            Self::Mass(_) => UnitFamily::Mass,
            Self::Temp(_) => UnitFamily::Temp,
            Self::Data(_) => UnitFamily::Data,
            Self::Css(_) => UnitFamily::Css,
        }
    }
}

/// Core Q4 fixed-point numeric quantity with attached semantic unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quantity {
    pub q4: i128,
    pub unit: Unit,
}

impl Quantity {
    pub const fn plain(q4: i128) -> Self {
        Self { q4, unit: Unit::None }
    }

    pub fn convert_to(self, target: Unit, css_base_px: i32) -> Result<Self, String> {
        if self.unit == target {
            return Ok(self);
        }
        match (self.unit, target) {
            (Unit::None, Unit::Percent) => Ok(Self {
                q4: self.q4.checked_mul(100).ok_or("Overflow")?,
                unit: Unit::Percent,
            }),
            (Unit::Percent, Unit::None) => Ok(Self {
                q4: mul_div_round(self.q4, 1, 100).ok_or("Overflow")?,
                unit: Unit::None,
            }),
            (Unit::Currency(from), Unit::Currency(to)) => {
                let q4 = mul_div_round(self.q4, to.rate_per_usd_q4(), from.rate_per_usd_q4())
                    .ok_or("Overflow")?;
                Ok(Self { q4, unit: Unit::Currency(to) })
            }
            (Unit::Length(from), Unit::Length(to)) => {
                let q4 = mul_div_round(self.q4, from.um_factor(), to.um_factor())
                    .ok_or("Overflow")?;
                Ok(Self { q4, unit: Unit::Length(to) })
            }
            (Unit::Mass(from), Unit::Mass(to)) => {
                let q4 = mul_div_round(self.q4, from.ng_factor(), to.ng_factor())
                    .ok_or("Overflow")?;
                Ok(Self { q4, unit: Unit::Mass(to) })
            }
            (Unit::Data(from), Unit::Data(to)) => {
                let q4 = mul_div_round(self.q4, from.bytes_factor(), to.bytes_factor())
                    .ok_or("Overflow")?;
                Ok(Self { q4, unit: Unit::Data(to) })
            }
            (Unit::Css(from), Unit::Css(to)) => {
                let q4 = mul_div_round(
                    self.q4,
                    from.third_px_factor(css_base_px),
                    to.third_px_factor(css_base_px),
                )
                .ok_or("Overflow")?;
                Ok(Self { q4, unit: Unit::Css(to) })
            }
            (Unit::Temp(from), Unit::Temp(to)) => {
                let c_q4 = match from {
                    TempUnit::C => self.q4,
                    TempUnit::F => {
                        let d = self.q4.checked_sub(32 * SCALE).ok_or("Overflow")?;
                        mul_div_round(d, 5, 9).ok_or("Overflow")?
                    }
                    TempUnit::K => self.q4.checked_sub(2_731_500).ok_or("Overflow")?,
                };
                let out_q4 = match to {
                    TempUnit::C => c_q4,
                    TempUnit::F => mul_div_round(c_q4, 9, 5)
                        .and_then(|v| v.checked_add(32 * SCALE))
                        .ok_or("Overflow")?,
                    TempUnit::K => c_q4.checked_add(2_731_500).ok_or("Overflow")?,
                };
                Ok(Self { q4: out_q4, unit: Unit::Temp(to) })
            }
            _ => Err(String::from("Incompatible unit conversion")),
        }
    }

    pub fn format_display(self) -> String {
        match self.unit {
            Unit::None => format_q4(self.q4, 4, 0),
            Unit::Percent => format!("{}%", format_q4(self.q4, 4, 0)),
            Unit::Currency(cur) => {
                let neg = self.q4 < 0;
                let abs_q4 = self.q4.abs();
                let num = if cur.zero_decimal_default() {
                    format_q4(abs_q4, 0, 0)
                } else {
                    format_q4(abs_q4, 2, 2)
                };
                let sign = if neg && abs_q4 > 0 { "-" } else { "" };
                if cur == Currency::Cny {
                    format!("{sign}CN¥{num}")
                } else {
                    format!("{sign}{}{num}", cur.symbol())
                }
            }
            Unit::Length(u) => format!("{} {}", format_q4(self.q4, 4, 0), u.label()),
            Unit::Mass(u) => format!("{} {}", format_q4(self.q4, 4, 0), u.label()),
            Unit::Temp(u) => format!("{} {}", format_q4(self.q4, 2, 0), u.label()),
            Unit::Data(u) => format!("{} {}", format_q4(self.q4, 4, 0), u.label()),
            Unit::Css(u) => format!("{} {}", format_q4(self.q4, 4, 0), u.label()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerKind {
    Empty,
    Comment,
    Number,
    Currency,
    Unit,
    Timezone,
    DevBase,
    Chmod,
    Cron,
    Aggregate,
    Error,
}

impl AnswerKind {
    pub const fn badge(self) -> &'static str {
        match self {
            Self::Empty | Self::Comment => "",
            Self::Number => "NUM",
            Self::Currency => "FX",
            Self::Unit => "UNIT",
            Self::Timezone => "TZ",
            Self::DevBase => "BASE",
            Self::Chmod => "PERM",
            Self::Cron => "CRON",
            Self::Aggregate => "SUM",
            Self::Error => "ERR",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineEval {
    pub kind: AnswerKind,
    pub display: String,
    pub quantity: Option<Quantity>,
    pub assigned_var: Option<String>,
}

impl LineEval {
    pub fn empty() -> Self {
        Self {
            kind: AnswerKind::Empty,
            display: String::new(),
            quantity: None,
            assigned_var: None,
        }
    }

    pub fn comment() -> Self {
        Self {
            kind: AnswerKind::Comment,
            display: String::new(),
            quantity: None,
            assigned_var: None,
        }
    }

    pub fn err(msg: impl Into<String>) -> Self {
        Self {
            kind: AnswerKind::Error,
            display: msg.into(),
            quantity: None,
            assigned_var: None,
        }
    }
}

// ============================================================================
// Unit Name Lookup
// ============================================================================

pub fn parse_unit_ident(raw: &str) -> Option<Unit> {
    // Handle exact case for IEC binary vs SI decimal first
    match raw {
        "KiB" | "kib" | "Kib" => return Some(Unit::Data(DataUnit::KiB)),
        "MiB" | "mib" | "Mib" => return Some(Unit::Data(DataUnit::MiB)),
        "GiB" | "gib" | "Gib" => return Some(Unit::Data(DataUnit::GiB)),
        "TiB" | "tib" | "Tib" => return Some(Unit::Data(DataUnit::TiB)),
        "°C" => return Some(Unit::Temp(TempUnit::C)),
        "°F" => return Some(Unit::Temp(TempUnit::F)),
        _ => {}
    }
    let low = raw.to_ascii_lowercase();
    match low.as_str() {
        // Currencies
        "usd" | "dollar" | "dollars" => Some(Unit::Currency(Currency::Usd)),
        "krw" | "won" => Some(Unit::Currency(Currency::Krw)),
        "eur" | "euro" | "euros" => Some(Unit::Currency(Currency::Eur)),
        "jpy" | "yen" => Some(Unit::Currency(Currency::Jpy)),
        "gbp" | "pound" | "pounds" => Some(Unit::Currency(Currency::Gbp)),
        "cny" | "rmb" | "yuan" => Some(Unit::Currency(Currency::Cny)),
        // Length
        "mm" | "millimeter" | "millimeters" => Some(Unit::Length(LengthUnit::Mm)),
        "cm" | "centimeter" | "centimeters" => Some(Unit::Length(LengthUnit::Cm)),
        "m" | "meter" | "meters" => Some(Unit::Length(LengthUnit::M)),
        "km" | "kilometer" | "kilometers" => Some(Unit::Length(LengthUnit::Km)),
        "in" | "inch" | "inches" => Some(Unit::Length(LengthUnit::In)),
        "ft" | "foot" | "feet" => Some(Unit::Length(LengthUnit::Ft)),
        "yd" | "yard" | "yards" => Some(Unit::Length(LengthUnit::Yd)),
        "mi" | "mile" | "miles" => Some(Unit::Length(LengthUnit::Mi)),
        // Mass
        "mg" | "milligram" | "milligrams" => Some(Unit::Mass(MassUnit::Mg)),
        "g" | "gram" | "grams" => Some(Unit::Mass(MassUnit::G)),
        "kg" | "kilogram" | "kilograms" => Some(Unit::Mass(MassUnit::Kg)),
        "oz" | "ounce" | "ounces" => Some(Unit::Mass(MassUnit::Oz)),
        "lb" | "lbs" | "pound_mass" => Some(Unit::Mass(MassUnit::Lb)),
        // Temperature
        "c" | "degc" | "celsius" => Some(Unit::Temp(TempUnit::C)),
        "f" | "degf" | "fahrenheit" => Some(Unit::Temp(TempUnit::F)),
        "k" | "kelvin" => Some(Unit::Temp(TempUnit::K)),
        // Data
        "b" | "byte" | "bytes" => Some(Unit::Data(DataUnit::B)),
        "kb" | "kilobyte" | "kilobytes" => Some(Unit::Data(DataUnit::Kb)),
        "mb" | "megabyte" | "megabytes" => Some(Unit::Data(DataUnit::Mb)),
        "gb" | "gigabyte" | "gigabytes" => Some(Unit::Data(DataUnit::Gb)),
        "tb" | "terabyte" | "terabytes" => Some(Unit::Data(DataUnit::Tb)),
        // CSS
        "px" => Some(Unit::Css(CssUnit::Px)),
        "rem" => Some(Unit::Css(CssUnit::Rem)),
        "em" => Some(Unit::Css(CssUnit::Em)),
        "pt" => Some(Unit::Css(CssUnit::Pt)),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadixTarget {
    Bin,
    Oct,
    Dec,
    Hex,
}

fn parse_radix_target(s: &str) -> Option<RadixTarget> {
    match s.to_ascii_lowercase().as_str() {
        "bin" | "binary" => Some(RadixTarget::Bin),
        "oct" | "octal" => Some(RadixTarget::Oct),
        "dec" | "decimal" => Some(RadixTarget::Dec),
        "hex" | "hexadecimal" => Some(RadixTarget::Hex),
        _ => None,
    }
}

fn format_radix(val: i128, target: RadixTarget) -> String {
    let neg = val < 0;
    let abs = val.unsigned_abs();
    let sign = if neg { "-" } else { "" };
    match target {
        RadixTarget::Bin => format!("{sign}0b{abs:b}"),
        RadixTarget::Oct => format!("{sign}0o{abs:o}"),
        RadixTarget::Dec => format!("{sign}{abs}"),
        RadixTarget::Hex => format!("{sign}0x{abs:X}"),
    }
}

// ============================================================================
// Timezone Converter (`HH:MM TZ1 in/to TZ2`)
// ============================================================================

fn timezone_offset_min(tz: &str) -> Option<(&'static str, i32)> {
    match tz.to_ascii_uppercase().as_str() {
        "UTC" => Some(("UTC", 0)),
        "GMT" => Some(("GMT", 0)),
        "CET" => Some(("CET", 60)),
        "CEST" => Some(("CEST", 120)),
        "EST" => Some(("EST", -300)),
        "EDT" => Some(("EDT", -240)),
        "CST" => Some(("CST", -360)),
        "CDT" => Some(("CDT", -300)),
        "MST" => Some(("MST", -420)),
        "MDT" => Some(("MDT", -360)),
        "PST" => Some(("PST", -480)),
        "PDT" => Some(("PDT", -420)),
        "IST" => Some(("IST", 330)),
        "SGT" => Some(("SGT", 480)),
        "HKT" => Some(("HKT", 480)),
        "KST" => Some(("KST", 540)),
        "JST" => Some(("JST", 540)),
        "AEST" => Some(("AEST", 600)),
        _ => None,
    }
}

pub fn try_eval_timezone(line: &str) -> Option<LineEval> {
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.len() != 4 {
        return None;
    }
    let sep = parts[2].to_ascii_lowercase();
    if sep != "in" && sep != "to" && sep != "as" {
        return None;
    }
    let (hh_s, mm_s) = parts[0].split_once(':')?;
    let (Ok(hh), Ok(mm)) = (hh_s.parse::<i32>(), mm_s.parse::<i32>()) else {
        return Some(LineEval::err("Invalid time format"));
    };
    let Some((_, from_off)) = timezone_offset_min(parts[1]) else {
        return None;
    };
    let Some((to_name, to_off)) = timezone_offset_min(parts[3]) else {
        return Some(LineEval::err(format!("Unknown timezone: {}", parts[3])));
    };
    if !(0..=23).contains(&hh) || !(0..=59).contains(&mm) {
        return Some(LineEval::err("Time must be 00:00..23:59"));
    }

    let total_min = hh * 60 + mm - from_off + to_off;
    let day_delta = total_min.div_euclid(1440);
    let rem = total_min.rem_euclid(1440);
    let out_h = rem / 60;
    let out_m = rem % 60;
    let suffix = match day_delta {
        0 => "",
        1 => " (next day)",
        -1 => " (prev day)",
        d if d > 1 => " (+days)",
        _ => " (-days)",
    };
    Some(LineEval {
        kind: AnswerKind::Timezone,
        display: format!("{out_h:02}:{out_m:02} {to_name}{suffix}"),
        quantity: None,
        assigned_var: None,
    })
}

// ============================================================================
// Unix `chmod` Permission Decoder
// ============================================================================

pub fn try_eval_chmod(line: &str) -> Option<LineEval> {
    let mut it = line.split_whitespace();
    let kw = it.next()?;
    if !kw.eq_ignore_ascii_case("chmod") {
        return None;
    }
    let arg = it.next()?;
    if it.next().is_some() {
        return Some(LineEval::err("Usage: chmod 755"));
    }

    // Symbolic -> octal (e.g. `chmod rwxr-xr-x`)
    if arg.len() == 9 && arg.bytes().all(|b| matches!(b, b'r' | b'w' | b'x' | b'-')) {
        let bs = arg.as_bytes();
        let mut digits = [0u8; 3];
        for g in 0..3 {
            let mut v = 0u8;
            if bs[g * 3] == b'r' {
                v |= 4;
            }
            if bs[g * 3 + 1] == b'w' {
                v |= 2;
            }
            if bs[g * 3 + 2] == b'x' {
                v |= 1;
            }
            digits[g] = v;
        }
        return Some(LineEval {
            kind: AnswerKind::Chmod,
            display: format!("0{}{}{}", digits[0], digits[1], digits[2]),
            quantity: None,
            assigned_var: None,
        });
    }

    // Octal -> symbolic (3 or 4 octal digits)
    if (arg.len() == 3 || arg.len() == 4) && arg.bytes().all(|b| (b'0'..=b'7').contains(&b)) {
        let mut bs = [0u8; 4];
        if arg.len() == 3 {
            bs[0] = 0;
            for (i, b) in arg.bytes().enumerate() {
                bs[i + 1] = b - b'0';
            }
        } else {
            for (i, b) in arg.bytes().enumerate() {
                bs[i] = b - b'0';
            }
        }
        let special = bs[0];
        let mut s = String::with_capacity(9);
        for g in 0..3 {
            let m = bs[g + 1];
            s.push(if (m & 4) != 0 { 'r' } else { '-' });
            s.push(if (m & 2) != 0 { 'w' } else { '-' });
            let exec = (m & 1) != 0;
            let ch = match (g, exec) {
                (0, true) if (special & 4) != 0 => 's',
                (0, false) if (special & 4) != 0 => 'S',
                (1, true) if (special & 2) != 0 => 's',
                (1, false) if (special & 2) != 0 => 'S',
                (2, true) if (special & 1) != 0 => 't',
                (2, false) if (special & 1) != 0 => 'T',
                (_, true) => 'x',
                (_, false) => '-',
            };
            s.push(ch);
        }
        return Some(LineEval {
            kind: AnswerKind::Chmod,
            display: s,
            quantity: None,
            assigned_var: None,
        });
    }

    Some(LineEval::err("Invalid chmod mode (use 000-7777)"))
}

// ============================================================================
// 5-Field Cron Expression Decoder (`cron <min> <hour> <dom> <mon> <dow>`)
// ============================================================================

const MONTH_NAMES: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const DOW_NAMES: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

fn parse_cron_atom(tok: &str, min: u32, max: u32, is_month: bool, is_dow: bool) -> Option<u32> {
    if is_month {
        let up = tok.to_ascii_uppercase();
        for (i, m) in MONTH_NAMES.iter().enumerate() {
            if up == m.to_ascii_uppercase() {
                return Some((i + 1) as u32);
            }
        }
    }
    if is_dow {
        let up = tok.to_ascii_uppercase();
        for (i, d) in DOW_NAMES.iter().enumerate() {
            if up == d.to_ascii_uppercase() {
                return Some(i as u32);
            }
        }
    }
    let n = tok.parse::<u32>().ok()?;
    if is_dow && n == 7 {
        return Some(0);
    }
    if n >= min && n <= max {
        Some(n)
    } else {
        None
    }
}

fn validate_cron_field(field: &str, min: u32, max: u32, is_month: bool, is_dow: bool) -> bool {
    if field.is_empty() {
        return false;
    }
    for part in field.split(',') {
        if part.is_empty() {
            return false;
        }
        let (range_part, step_part) = match part.split_once('/') {
            Some((r, s)) => (r, Some(s)),
            None => (part, None),
        };
        if let Some(sp) = step_part {
            let Ok(step) = sp.parse::<u32>() else {
                return false;
            };
            if step == 0 || step > max.max(1) {
                return false;
            }
        }
        if range_part == "*" {
            continue;
        }
        if let Some((a_s, b_s)) = range_part.split_once('-') {
            let Some(a) = parse_cron_atom(a_s, min, max, is_month, is_dow) else {
                return false;
            };
            let Some(b) = parse_cron_atom(b_s, min, max, is_month, is_dow) else {
                return false;
            };
            if !is_dow && a > b {
                return false;
            }
        } else if parse_cron_atom(range_part, min, max, is_month, is_dow).is_none() {
            return false;
        }
    }
    true
}

fn format_dow_field(dow: &str) -> String {
    if dow == "*" {
        return String::new();
    }
    let mut parts = Vec::new();
    for seg in dow.split(',') {
        if let Some((a_s, b_s)) = seg.split_once('-') {
            if let (Some(a), Some(b)) = (
                parse_cron_atom(a_s, 0, 7, false, true),
                parse_cron_atom(b_s, 0, 7, false, true),
            ) {
                parts.push(format!("{}-{}", DOW_NAMES[a as usize], DOW_NAMES[b as usize]));
                continue;
            }
        } else if let Some(a) = parse_cron_atom(seg, 0, 7, false, true) {
            parts.push(String::from(DOW_NAMES[a as usize]));
            continue;
        }
        parts.push(format!("dow {seg}"));
    }
    parts.join(", ")
}

fn format_month_field(mon: &str) -> String {
    if mon == "*" {
        return String::new();
    }
    let mut parts = Vec::new();
    for seg in mon.split(',') {
        if let Some((a_s, b_s)) = seg.split_once('-') {
            if let (Some(a), Some(b)) = (
                parse_cron_atom(a_s, 1, 12, true, false),
                parse_cron_atom(b_s, 1, 12, true, false),
            ) {
                parts.push(format!(
                    "{}-{}",
                    MONTH_NAMES[(a - 1) as usize],
                    MONTH_NAMES[(b - 1) as usize]
                ));
                continue;
            }
        } else if let Some(a) = parse_cron_atom(seg, 1, 12, true, false) {
            parts.push(String::from(MONTH_NAMES[(a - 1) as usize]));
            continue;
        }
        parts.push(format!("mon {seg}"));
    }
    parts.join(", ")
}

pub fn decode_cron_5field(min_f: &str, hr_f: &str, dom_f: &str, mon_f: &str, dow_f: &str) -> Result<String, String> {
    if !validate_cron_field(min_f, 0, 59, false, false) {
        return Err(String::from("Invalid cron minute (0-59)"));
    }
    if !validate_cron_field(hr_f, 0, 23, false, false) {
        return Err(String::from("Invalid cron hour (0-23)"));
    }
    if !validate_cron_field(dom_f, 1, 31, false, false) {
        return Err(String::from("Invalid cron day-of-month (1-31)"));
    }
    if !validate_cron_field(mon_f, 1, 12, true, false) {
        return Err(String::from("Invalid cron month (1-12)"));
    }
    if !validate_cron_field(dow_f, 0, 7, false, true) {
        return Err(String::from("Invalid cron weekday (0-7)"));
    }

    let mut clauses: Vec<String> = Vec::new();

    // Time clause (minute + hour)
    let min_num = min_f.parse::<u32>().ok();
    let hr_num = hr_f.parse::<u32>().ok();

    if let (Some(m), Some(h)) = (min_num, hr_num) {
        if dom_f == "*" && mon_f == "*" && dow_f == "*" {
            clauses.push(format!("Daily at {h:02}:{m:02}"));
        } else {
            clauses.push(format!("At {h:02}:{m:02}"));
        }
    } else {
        // Minute part
        if min_f == "*" {
            clauses.push(String::from("Every minute"));
        } else if let Some(step) = min_f.strip_prefix("*/") {
            clauses.push(format!("Every {step} min"));
        } else if let Some(m) = min_num {
            if hr_f == "*" {
                clauses.push(format!("Every hour at :{m:02}"));
            } else if let Some(hs) = hr_f.strip_prefix("*/") {
                clauses.push(format!("Every {hs} hours at :{m:02}"));
            } else {
                clauses.push(format!("At :{m:02}"));
            }
        } else {
            clauses.push(format!("At min {min_f}"));
        }

        // Hour part (unless already folded in above)
        let hr_already_handled =
            min_num.is_some() && (hr_f == "*" || hr_f.starts_with("*/"));
        if !hr_already_handled && hr_f != "*" {
            if let Some(hs) = hr_f.strip_prefix("*/") {
                clauses.push(format!("every {hs} hours"));
            } else if let Some((a_s, b_s)) = hr_f.split_once('-') {
                if let (Ok(a), Ok(b)) = (a_s.parse::<u32>(), b_s.parse::<u32>()) {
                    clauses.push(format!("{a:02}:00-{b:02}:59"));
                } else {
                    clauses.push(format!("hours {hr_f}"));
                }
            } else if let Some(h) = hr_num {
                clauses.push(format!("at {h:02}:xx"));
            } else {
                clauses.push(format!("hours {hr_f}"));
            }
        }
    }

    // Day-of-month & Month
    let mon_txt = format_month_field(mon_f);
    if dom_f != "*" && !mon_txt.is_empty() {
        clauses.push(format!("{mon_txt} {dom_f}"));
    } else {
        if dom_f != "*" {
            if let Some(ds) = dom_f.strip_prefix("*/") {
                clauses.push(format!("every {ds} days"));
            } else {
                clauses.push(format!("day {dom_f}"));
            }
        }
        if !mon_txt.is_empty() {
            clauses.push(format!("in {mon_txt}"));
        }
    }

    // Day-of-week
    let dow_txt = format_dow_field(dow_f);
    if !dow_txt.is_empty() {
        clauses.push(dow_txt);
    }

    Ok(clauses.join(", "))
}

pub fn try_eval_cron(line: &str) -> Option<LineEval> {
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.is_empty() || !parts[0].eq_ignore_ascii_case("cron") {
        return None;
    }
    if parts.len() != 6 {
        return Some(LineEval::err("Cron needs 5 fields: min hr dom mon dow"));
    }
    match decode_cron_5field(parts[1], parts[2], parts[3], parts[4], parts[5]) {
        Ok(desc) => Some(LineEval {
            kind: AnswerKind::Cron,
            display: desc,
            quantity: None,
            assigned_var: None,
        }),
        Err(e) => Some(LineEval::err(e)),
    }
}

// ============================================================================
// Expression Lexer & Recursive-Descent Parser (Pure Integer Q4)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    Num(i128),           // Q4 value
    RadixInt(i128),      // Raw integer from 0x / 0b / 0o literal
    Ident(String),
    CurrencySym(Currency),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Percent { attached: bool },
    LParen,
    RParen,
    Comma,
}

fn tokenize(input: &str) -> Result<Vec<Tok>, String> {
    let mut toks = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let n = chars.len();
    let mut i = 0usize;

    while i < n {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        match ch {
            '+' => {
                toks.push(Tok::Plus);
                i += 1;
            }
            '-' | '−' => {
                toks.push(Tok::Minus);
                i += 1;
            }
            '*' | '×' => {
                toks.push(Tok::Star);
                i += 1;
            }
            '/' | '÷' => {
                toks.push(Tok::Slash);
                i += 1;
            }
            '^' => {
                toks.push(Tok::Caret);
                i += 1;
            }
            '(' => {
                toks.push(Tok::LParen);
                i += 1;
            }
            ')' => {
                toks.push(Tok::RParen);
                i += 1;
            }
            ',' => {
                toks.push(Tok::Comma);
                i += 1;
            }
            '%' => {
                let attached = i > 0 && !chars[i - 1].is_whitespace();
                toks.push(Tok::Percent { attached });
                i += 1;
            }
            '$' => {
                toks.push(Tok::CurrencySym(Currency::Usd));
                i += 1;
            }
            '₩' => {
                toks.push(Tok::CurrencySym(Currency::Krw));
                i += 1;
            }
            '€' => {
                toks.push(Tok::CurrencySym(Currency::Eur));
                i += 1;
            }
            '¥' => {
                toks.push(Tok::CurrencySym(Currency::Jpy));
                i += 1;
            }
            '£' => {
                toks.push(Tok::CurrencySym(Currency::Gbp));
                i += 1;
            }
            '°' => {
                if i + 1 < n && (chars[i + 1] == 'C' || chars[i + 1] == 'c') {
                    toks.push(Tok::Ident(String::from("°C")));
                    i += 2;
                } else if i + 1 < n && (chars[i + 1] == 'F' || chars[i + 1] == 'f') {
                    toks.push(Tok::Ident(String::from("°F")));
                    i += 2;
                } else {
                    i += 1;
                }
            }
            '0'..='9' | '.' => {
                // Check radix prefix 0x, 0b, 0o
                if ch == '0' && i + 2 < n && matches!(chars[i + 1], 'x' | 'X' | 'b' | 'B' | 'o' | 'O') {
                    let radix: u32 = match chars[i + 1] {
                        'x' | 'X' => 16,
                        'b' | 'B' => 2,
                        _ => 8,
                    };
                    i += 2;
                    let mut digits = String::new();
                    while i < n {
                        let c = chars[i];
                        if c == '_' {
                            i += 1;
                            continue;
                        }
                        if c.is_digit(radix) {
                            digits.push(c);
                            i += 1;
                        } else {
                            break;
                        }
                    }
                    if digits.is_empty() {
                        return Err(String::from("Invalid radix literal"));
                    }
                    let val = i128::from_str_radix(&digits, radix)
                        .map_err(|_| String::from("Integer overflow"))?;
                    toks.push(Tok::RadixInt(val));
                    continue;
                }

                // Decimal number (allow `,` only when followed by 3 digits as thousands sep)
                let mut num_s = String::new();
                while i < n {
                    let c = chars[i];
                    if c.is_ascii_digit() || c == '.' || c == '_' {
                        num_s.push(c);
                        i += 1;
                    } else if c == ','
                        && i + 3 < n
                        && chars[i + 1].is_ascii_digit()
                        && chars[i + 2].is_ascii_digit()
                        && chars[i + 3].is_ascii_digit()
                    {
                        i += 1; // skip thousands comma
                    } else {
                        break;
                    }
                }
                let q4 = parse_decimal_q4(&num_s)
                    .ok_or_else(|| format!("Invalid number: {num_s}"))?;
                toks.push(Tok::Num(q4));
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let mut ident = String::new();
                while i < n && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    ident.push(chars[i]);
                    i += 1;
                }
                toks.push(Tok::Ident(ident));
            }
            _ => return Err(format!("Unexpected char '{ch}'")),
        }
    }
    Ok(toks)
}

struct EvalCtx<'a> {
    vars: &'a BTreeMap<String, Quantity>,
    prev: Option<Quantity>,
    section_vals: &'a [Quantity],
    all_vals: &'a [Quantity],
    css_base_px: i32,
}

impl<'a> EvalCtx<'a> {
    fn compute_aggregate(&self, avg: bool) -> Result<Quantity, String> {
        let pool = if !self.section_vals.is_empty() {
            self.section_vals
        } else {
            self.all_vals
        };
        if pool.is_empty() {
            return Ok(Quantity::plain(0));
        }

        // Check if all items share one summable family (ignoring Percent when mixed)
        let non_pct: Vec<Quantity> = pool
            .iter()
            .copied()
            .filter(|q| q.unit != Unit::Percent)
            .collect();
        let active: Vec<Quantity> = if !non_pct.is_empty() {
            non_pct
        } else {
            pool.to_vec()
        };

        let first_fam = active[0].unit.family();
        let all_same_fam = active.iter().all(|q| q.unit.family() == first_fam);

        let chosen: Vec<Quantity> = if all_same_fam {
            active
        } else {
            // Mixed-domain sheet (e.g. Power-User Mix): prefer Currency if >= 2 currency items,
            // else pick the family of the most recent summable item (excluding Temp).
            let currencies: Vec<Quantity> = active
                .iter()
                .copied()
                .filter(|q| q.unit.family() == UnitFamily::Currency)
                .collect();
            if currencies.len() >= 2 {
                currencies
            } else {
                let target_fam = active
                    .iter()
                    .rev()
                    .find(|q| q.unit.family() != UnitFamily::Temp)
                    .map(|q| q.unit.family())
                    .unwrap_or(first_fam);
                active
                    .iter()
                    .copied()
                    .filter(|q| q.unit.family() == target_fam)
                    .collect()
            }
        };

        if chosen.is_empty() {
            return Ok(Quantity::plain(0));
        }

        let target_unit = chosen[0].unit;
        let mut total_q4: i128 = 0;
        for q in &chosen {
            let conv = q.convert_to(target_unit, self.css_base_px)?;
            total_q4 = total_q4.checked_add(conv.q4).ok_or("Sum overflow")?;
        }
        if avg {
            let cnt = chosen.len() as i128;
            total_q4 = mul_div_round(total_q4, 1, cnt).ok_or("Avg overflow")?;
        }
        Ok(Quantity { q4: total_q4, unit: target_unit })
    }
}

struct Parser<'a> {
    toks: Vec<Tok>,
    pos: usize,
    ctx: &'a EvalCtx<'a>,
    used_aggregate: bool,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn peek_ident_eq(&self, kw: &str) -> bool {
        matches!(self.peek(), Some(Tok::Ident(s)) if s.eq_ignore_ascii_case(kw))
    }

    fn next(&mut self) -> Option<Tok> {
        if self.pos < self.toks.len() {
            let t = self.toks[self.pos].clone();
            self.pos += 1;
            Some(t)
        } else {
            None
        }
    }

    fn parse_conversion(&mut self) -> Result<(Quantity, Option<RadixTarget>), String> {
        let mut val = self.parse_add_sub()?;
        let mut radix_out = None;

        while matches!(self.peek(), Some(Tok::Ident(s)) if matches!(s.to_ascii_lowercase().as_str(), "in" | "to" | "as")) {
            self.pos += 1;
            let Some(Tok::Ident(target_s)) = self.next() else {
                return Err(String::from("Expected unit after in/to"));
            };
            if let Some(rt) = parse_radix_target(&target_s) {
                radix_out = Some(rt);
            } else if let Some(u) = parse_unit_ident(&target_s) {
                if val.unit == Unit::None {
                    // Allow `100 to USD` as tagging if plain? Only convert if compatible, else err
                    if u == Unit::Percent {
                        val = val.convert_to(u, self.ctx.css_base_px)?;
                    } else {
                        return Err(format!("Cannot convert plain number to {target_s}"));
                    }
                } else {
                    val = val.convert_to(u, self.ctx.css_base_px)?;
                }
                radix_out = None;
            } else {
                return Err(format!("Unknown unit: {target_s}"));
            }
        }
        Ok((val, radix_out))
    }

    fn parse_add_sub(&mut self) -> Result<Quantity, String> {
        let mut lhs = self.parse_mul_div()?;
        loop {
            match self.peek() {
                Some(Tok::Plus) => {
                    self.pos += 1;
                    let rhs = self.parse_mul_div()?;
                    lhs = self.apply_add_sub(lhs, rhs, false)?;
                }
                Some(Tok::Minus) => {
                    self.pos += 1;
                    let rhs = self.parse_mul_div()?;
                    lhs = self.apply_add_sub(lhs, rhs, true)?;
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn apply_add_sub(&self, lhs: Quantity, rhs: Quantity, sub: bool) -> Result<Quantity, String> {
        // `value + 10%` or `value - 15%`
        if rhs.unit == Unit::Percent && lhs.unit != Unit::Percent {
            let delta = mul_div_round(lhs.q4, rhs.q4, 100 * SCALE).ok_or("Overflow")?;
            let q4 = if sub {
                lhs.q4.checked_sub(delta)
            } else {
                lhs.q4.checked_add(delta)
            }
            .ok_or("Overflow")?;
            return Ok(Quantity { q4, unit: lhs.unit });
        }
        // Same unit family -> convert rhs to lhs's unit
        if lhs.unit == rhs.unit {
            let q4 = if sub {
                lhs.q4.checked_sub(rhs.q4)
            } else {
                lhs.q4.checked_add(rhs.q4)
            }
            .ok_or("Overflow")?;
            return Ok(Quantity { q4, unit: lhs.unit });
        }
        if lhs.unit.family() == rhs.unit.family() && lhs.unit.family() != UnitFamily::Temp {
            let rhs_c = rhs.convert_to(lhs.unit, self.ctx.css_base_px)?;
            let q4 = if sub {
                lhs.q4.checked_sub(rhs_c.q4)
            } else {
                lhs.q4.checked_add(rhs_c.q4)
            }
            .ok_or("Overflow")?;
            return Ok(Quantity { q4, unit: lhs.unit });
        }
        // Plain number added to a unit value adopts the unit
        if rhs.unit == Unit::None {
            let q4 = if sub {
                lhs.q4.checked_sub(rhs.q4)
            } else {
                lhs.q4.checked_add(rhs.q4)
            }
            .ok_or("Overflow")?;
            return Ok(Quantity { q4, unit: lhs.unit });
        }
        if lhs.unit == Unit::None {
            let q4 = if sub {
                lhs.q4.checked_sub(rhs.q4)
            } else {
                lhs.q4.checked_add(rhs.q4)
            }
            .ok_or("Overflow")?;
            return Ok(Quantity { q4, unit: rhs.unit });
        }
        Err(String::from("Incompatible units in +/-"))
    }

    fn parse_mul_div(&mut self) -> Result<Quantity, String> {
        let mut lhs = self.parse_percent_phrase()?;
        loop {
            match self.peek() {
                Some(Tok::Star) => {
                    self.pos += 1;
                    let rhs = self.parse_percent_phrase()?;
                    lhs = self.apply_mul(lhs, rhs)?;
                }
                Some(Tok::Slash) => {
                    self.pos += 1;
                    let rhs = self.parse_percent_phrase()?;
                    lhs = self.apply_div(lhs, rhs)?;
                }
                Some(Tok::Percent { attached: false }) => {
                    // Binary modulo `17 % 5`
                    self.pos += 1;
                    let rhs = self.parse_percent_phrase()?;
                    let q4 = q4_rem(lhs.q4, rhs.q4).ok_or("Division by zero")?;
                    lhs = Quantity { q4, unit: lhs.unit };
                }
                Some(Tok::Ident(s)) if s.eq_ignore_ascii_case("mod") => {
                    self.pos += 1;
                    let rhs = self.parse_percent_phrase()?;
                    let q4 = q4_rem(lhs.q4, rhs.q4).ok_or("Division by zero")?;
                    lhs = Quantity { q4, unit: lhs.unit };
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn apply_mul(&self, lhs: Quantity, rhs: Quantity) -> Result<Quantity, String> {
        if lhs.unit == Unit::Percent && rhs.unit != Unit::Percent {
            let q4 = mul_div_round(rhs.q4, lhs.q4, 100 * SCALE).ok_or("Overflow")?;
            return Ok(Quantity { q4, unit: rhs.unit });
        }
        if rhs.unit == Unit::Percent && lhs.unit != Unit::Percent {
            let q4 = mul_div_round(lhs.q4, rhs.q4, 100 * SCALE).ok_or("Overflow")?;
            return Ok(Quantity { q4, unit: lhs.unit });
        }
        let q4 = q4_mul(lhs.q4, rhs.q4).ok_or("Overflow")?;
        let unit = match (lhs.unit, rhs.unit) {
            (Unit::None, u) | (u, Unit::None) => u,
            (u, _) => u,
        };
        Ok(Quantity { q4, unit })
    }

    fn apply_div(&self, lhs: Quantity, rhs: Quantity) -> Result<Quantity, String> {
        if rhs.q4 == 0 {
            return Err(String::from("Division by zero"));
        }
        if lhs.unit != Unit::None && lhs.unit.family() == rhs.unit.family() && lhs.unit.family() != UnitFamily::Temp {
            let rhs_c = rhs.convert_to(lhs.unit, self.ctx.css_base_px)?;
            let q4 = q4_div(lhs.q4, rhs_c.q4).ok_or("Division by zero")?;
            return Ok(Quantity::plain(q4));
        }
        if rhs.unit == Unit::Percent {
            let q4 = mul_div_round(lhs.q4, 100 * SCALE, rhs.q4).ok_or("Overflow")?;
            return Ok(Quantity { q4, unit: lhs.unit });
        }
        let q4 = q4_div(lhs.q4, rhs.q4).ok_or("Overflow")?;
        Ok(Quantity { q4, unit: lhs.unit })
    }

    /// Natural-language percentage phrases: `20% of 500`, `15% off 120000`
    fn parse_percent_phrase(&mut self) -> Result<Quantity, String> {
        let lhs = self.parse_power()?;
        if lhs.unit == Unit::Percent {
            if self.peek_ident_eq("of") {
                self.pos += 1;
                let base = self.parse_power()?;
                let q4 = mul_div_round(base.q4, lhs.q4, 100 * SCALE).ok_or("Overflow")?;
                return Ok(Quantity { q4, unit: base.unit });
            }
            if self.peek_ident_eq("off") {
                self.pos += 1;
                let base = self.parse_power()?;
                let factor = (100 * SCALE).checked_sub(lhs.q4).ok_or("Overflow")?;
                let q4 = mul_div_round(base.q4, factor, 100 * SCALE).ok_or("Overflow")?;
                return Ok(Quantity { q4, unit: base.unit });
            }
        }
        Ok(lhs)
    }

    fn parse_power(&mut self) -> Result<Quantity, String> {
        let base = self.parse_unary()?;
        if matches!(self.peek(), Some(Tok::Caret)) {
            self.pos += 1;
            let exp = self.parse_power()?;
            let q4 = q4_pow(base.q4, exp.q4).ok_or("Invalid power")?;
            Ok(Quantity { q4, unit: base.unit })
        } else {
            Ok(base)
        }
    }

    fn parse_unary(&mut self) -> Result<Quantity, String> {
        match self.peek() {
            Some(Tok::Plus) => {
                self.pos += 1;
                self.parse_unary()
            }
            Some(Tok::Minus) => {
                self.pos += 1;
                let v = self.parse_unary()?;
                let q4 = v.q4.checked_neg().ok_or("Overflow")?;
                Ok(Quantity { q4, unit: v.unit })
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Result<Quantity, String> {
        let mut q = self.parse_primary()?;

        // Check postfix `%` (attached like `20%`, OR followed by `of`/`off`/operator/EOF)
        if let Some(&Tok::Percent { attached }) = self.peek() {
            let next_is_pct_kw = matches!(
                self.toks.get(self.pos + 1),
                Some(Tok::Ident(s)) if s.eq_ignore_ascii_case("of") || s.eq_ignore_ascii_case("off")
            );
            let next_is_end_or_op = matches!(
                self.toks.get(self.pos + 1),
                None | Some(Tok::Plus | Tok::Minus | Tok::Star | Tok::Slash | Tok::RParen | Tok::Comma)
            );
            if attached || next_is_pct_kw || next_is_end_or_op {
                self.pos += 1;
                q.unit = Unit::Percent;
                return Ok(q);
            }
        }

        // Check trailing unit identifier (e.g. `1920px`, `72 F`, `10 km`, `256 MiB`, `400000 KRW`, `24 in in mm`)
        if q.unit == Unit::None {
            if let Some(Tok::Ident(u_name)) = self.peek().cloned() {
                let is_in_kw = u_name.eq_ignore_ascii_case("in");
                let is_conversion_in = is_in_kw
                    && matches!(
                        self.toks.get(self.pos + 1),
                        Some(Tok::Ident(next_id))
                            if !matches!(next_id.to_ascii_lowercase().as_str(), "in" | "to" | "as")
                                && (parse_unit_ident(next_id).is_some()
                                    || parse_radix_target(next_id).is_some())
                    );
                if !is_conversion_in {
                    if let Some(u) = parse_unit_ident(&u_name) {
                        self.pos += 1;
                        q.unit = u;
                    }
                }
            }
        }
        Ok(q)
    }

    fn parse_primary(&mut self) -> Result<Quantity, String> {
        match self.next() {
            Some(Tok::CurrencySym(cur)) => {
                let inner = self.parse_unary()?;
                Ok(Quantity { q4: inner.q4, unit: Unit::Currency(cur) })
            }
            Some(Tok::Num(q4)) => Ok(Quantity::plain(q4)),
            Some(Tok::RadixInt(raw)) => {
                let q4 = q4_from_int(raw).ok_or("Integer overflow")?;
                Ok(Quantity::plain(q4))
            }
            Some(Tok::LParen) => {
                let (inner, _) = self.parse_conversion()?;
                if !matches!(self.next(), Some(Tok::RParen)) {
                    return Err(String::from("Missing ')'"));
                }
                Ok(inner)
            }
            Some(Tok::Ident(name)) => {
                // Function call: `sqrt(x)`, `sin(x)`, `cos(x)`, `tan(x)`, `abs(x)`, `round(x)`, `floor(x)`, `ceil(x)`, `min(a,b)`, `max(a,b)`
                if matches!(self.peek(), Some(Tok::LParen)) {
                    self.pos += 1;
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Some(Tok::RParen)) {
                        loop {
                            args.push(self.parse_add_sub()?);
                            if matches!(self.peek(), Some(Tok::Comma)) {
                                self.pos += 1;
                            } else {
                                break;
                            }
                        }
                    }
                    if !matches!(self.next(), Some(Tok::RParen)) {
                        return Err(format!("Missing ')' in {name}(...)"));
                    }
                    return self.eval_func(&name, &args);
                }

                // Variables first (so user `total = ...` shadows builtin alias if set)
                if let Some(&v) = self.ctx.vars.get(&name) {
                    return Ok(v);
                }
                let low = name.to_ascii_lowercase();
                if let Some(&v) = self.ctx.vars.get(&low) {
                    return Ok(v);
                }

                // Running aggregates & constants
                match low.as_str() {
                    "sum" => {
                        self.used_aggregate = true;
                        self.ctx.compute_aggregate(false)
                    }
                    "avg" | "mean" => {
                        self.used_aggregate = true;
                        self.ctx.compute_aggregate(true)
                    }
                    "prev" | "last" | "ans" => {
                        self.ctx.prev.ok_or_else(|| String::from("No previous value"))
                    }
                    "pi" => Ok(Quantity::plain(PI_Q4)),
                    "e" => Ok(Quantity::plain(E_Q4)),
                    _ => Err(format!("Unknown symbol: {name}")),
                }
            }
            Some(_) => Err(String::from("Unexpected token")),
            None => Err(String::from("Expected expression")),
        }
    }

    fn eval_func(&self, name: &str, args: &[Quantity]) -> Result<Quantity, String> {
        let low = name.to_ascii_lowercase();
        match low.as_str() {
            "sqrt" if args.len() == 1 => {
                let r = q4_sqrt(args[0].q4).ok_or("sqrt domain error")?;
                Ok(Quantity::plain(r))
            }
            "abs" if args.len() == 1 => {
                let r = args[0].q4.checked_abs().ok_or("Overflow")?;
                Ok(Quantity { q4: r, unit: args[0].unit })
            }
            "round" if args.len() == 1 => Ok(Quantity {
                q4: q4_round(args[0].q4),
                unit: args[0].unit,
            }),
            "floor" if args.len() == 1 => Ok(Quantity {
                q4: q4_floor(args[0].q4),
                unit: args[0].unit,
            }),
            "ceil" if args.len() == 1 => Ok(Quantity {
                q4: q4_ceil(args[0].q4),
                unit: args[0].unit,
            }),
            "sin" if args.len() == 1 => Ok(Quantity::plain(q4_sin_deg(args[0].q4))),
            "cos" if args.len() == 1 => Ok(Quantity::plain(q4_cos_deg(args[0].q4))),
            "tan" if args.len() == 1 => {
                let r = q4_tan_deg(args[0].q4).ok_or("tan undefined")?;
                Ok(Quantity::plain(r))
            }
            "min" if args.len() >= 2 => {
                let mut best = args[0];
                for &a in &args[1..] {
                    if a.q4 < best.q4 {
                        best = a;
                    }
                }
                Ok(best)
            }
            "max" if args.len() >= 2 => {
                let mut best = args[0];
                for &a in &args[1..] {
                    if a.q4 > best.q4 {
                        best = a;
                    }
                }
                Ok(best)
            }
            _ => Err(format!("Unknown function: {name}")),
        }
    }
}

/// Check if `line` is a variable assignment `<ident> = <expr>` (not `==`).
fn split_assignment(line: &str) -> Option<(&str, &str)> {
    let idx = line.find('=')?;
    let lhs = line[..idx].trim();
    let rhs = line[idx + 1..].trim();
    if rhs.starts_with('=') || lhs.is_empty() || rhs.is_empty() {
        return None;
    }
    let mut chars = lhs.chars();
    let first = chars.next()?;
    if !(first.is_ascii_alphabetic() || first == '_') {
        return None;
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    Some((lhs, rhs))
}

/// Evaluate a complete multi-line sheet, returning one `LineEval` per input line plus final variables.
pub fn evaluate_sheet(lines: &[String], css_base_px: i32) -> (Vec<LineEval>, BTreeMap<String, Quantity>) {
    let mut results = Vec::with_capacity(lines.len());
    let mut vars: BTreeMap<String, Quantity> = BTreeMap::new();
    let mut prev: Option<Quantity> = None;
    let mut section_vals: Vec<Quantity> = Vec::new();
    let mut all_vals: Vec<Quantity> = Vec::new();

    for raw in lines {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            section_vals.clear();
            results.push(LineEval::empty());
            continue;
        }
        if trimmed.starts_with('#') || trimmed.starts_with("//") {
            section_vals.clear();
            results.push(LineEval::comment());
            continue;
        }

        // Special natural-language statements (no assignment needed)
        if let Some(ev) = try_eval_cron(trimmed) {
            results.push(ev);
            continue;
        }
        if let Some(ev) = try_eval_chmod(trimmed) {
            results.push(ev);
            continue;
        }
        if let Some(ev) = try_eval_timezone(trimmed) {
            results.push(ev);
            continue;
        }

        let (assign_name, expr_str) = match split_assignment(trimmed) {
            Some((lhs, rhs)) => (Some(String::from(lhs)), rhs),
            None => (None, trimmed),
        };

        let ctx = EvalCtx {
            vars: &vars,
            prev,
            section_vals: &section_vals,
            all_vals: &all_vals,
            css_base_px,
        };

        let eval = match tokenize(expr_str) {
            Err(e) => LineEval::err(e),
            Ok(toks) => {
                if toks.is_empty() {
                    LineEval::empty()
                } else {
                    let mut parser = Parser {
                        toks,
                        pos: 0,
                        ctx: &ctx,
                        used_aggregate: false,
                    };
                    match parser.parse_conversion() {
                        Err(e) => LineEval::err(e),
                        Ok((qty, radix_opt)) => {
                            if parser.pos < parser.toks.len() {
                                LineEval::err("Unexpected trailing token")
                            } else if let Some(rt) = radix_opt {
                                let int_val = q4_round(qty.q4) / SCALE;
                                LineEval {
                                    kind: AnswerKind::DevBase,
                                    display: format_radix(int_val, rt),
                                    quantity: Some(Quantity::plain(int_val * SCALE)),
                                    assigned_var: assign_name.clone(),
                                }
                            } else {
                                let kind = if parser.used_aggregate {
                                    AnswerKind::Aggregate
                                } else {
                                    match qty.unit {
                                        Unit::Currency(_) => AnswerKind::Currency,
                                        Unit::Length(_)
                                        | Unit::Mass(_)
                                        | Unit::Temp(_)
                                        | Unit::Data(_)
                                        | Unit::Css(_) => AnswerKind::Unit,
                                        Unit::None | Unit::Percent => AnswerKind::Number,
                                    }
                                };
                                LineEval {
                                    kind,
                                    display: qty.format_display(),
                                    quantity: Some(qty),
                                    assigned_var: assign_name.clone(),
                                }
                            }
                        }
                    }
                }
            }
        };

        if let Some(q) = eval.quantity {
            prev = Some(q);
            if let Some(ref vname) = assign_name {
                vars.insert(vname.to_ascii_lowercase(), q);
            }
            if eval.kind != AnswerKind::Aggregate && eval.kind != AnswerKind::DevBase {
                section_vals.push(q);
                all_vals.push(q);
            }
        }
        results.push(eval);
    }

    (results, vars)
}
