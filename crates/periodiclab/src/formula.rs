//! PeriodicLab — Pure-Integer Recursive Chemical Formula Parser & Stoichiometry Engine.
//!
//! Supports standard IUPAC chemical formulas with nested `(...)` / `[...]`, multi-digit
//! counts, repeated element merging (`CH3COOH`), and hydrate notation (`CuSO4.5H2O`).
//! Zero floats (`#![deny(clippy::float_arithmetic)]`): molar mass in milli-g/mol (`u64`),
//! mass percentages in basis points (`0..=10000` = `0.00%..=100.00%`) summing to `10000`.

use alloc::{format, string::String, vec::Vec};

use crate::elements::{by_symbol_exact, by_z, fmt_milli, fmt_pct_bp};

pub const SAMPLE_FORMULAS: [(&str, &str); 8] = [
    ("C6H12O6", "Glucose"),
    ("H2O", "Water"),
    ("H2SO4", "Sulfuric Acid"),
    ("Ca(OH)2", "Calcium Hydroxide"),
    ("Al2(SO4)3", "Aluminum Sulfate"),
    ("Fe2O3", "Iron(III) Oxide"),
    ("NaCl", "Sodium Chloride"),
    ("CH3COOH", "Acetic Acid"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormulaComponent {
    pub z: u8,
    pub count: u32,
    /// Subtotal mass in milli-g/mol (`count * element.mass_milli`).
    pub subtotal_milli: u64,
    /// Mass percentage in basis points (`0..=10000`, e.g. `4000` = `40.00%`).
    pub pct_bp: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormulaResult {
    pub formula: String,
    pub components: Vec<FormulaComponent>,
    /// Total molar mass in milli-g/mol (`180156` = `180.156 g/mol`).
    pub total_milli: u64,
    pub total_atoms: u32,
}

impl FormulaResult {
    pub fn molar_mass_str(&self) -> String {
        format!("{} g/mol", fmt_milli(self.total_milli))
    }

    /// Compact composition summary: `"C 40.00% · H 6.71% · O 53.29%"`.
    pub fn composition_summary(&self) -> String {
        let mut out = String::new();
        for (i, comp) in self.components.iter().enumerate() {
            if i > 0 {
                out.push_str(" · ");
            }
            let sym = by_z(comp.z).map(|e| e.symbol).unwrap_or("?");
            out.push_str(&format!("{} {}", sym, fmt_pct_bp(comp.pct_bp)));
        }
        out
    }

    /// Pure-ASCII composition summary for PDF Base-14 export (`"C 40.00% | H 6.71% | O 53.29%"`).
    pub fn composition_ascii(&self) -> String {
        let mut out = String::new();
        for (i, comp) in self.components.iter().enumerate() {
            if i > 0 {
                out.push_str(" | ");
            }
            let sym = by_z(comp.z).map(|e| e.symbol).unwrap_or("?");
            out.push_str(&format!("{} {}", sym, fmt_pct_bp(comp.pct_bp)));
        }
        out
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> Parser<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            bytes: s.as_bytes(),
            pos: 0,
            depth: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_number(&mut self) -> Result<u32, String> {
        let start = self.pos;
        let mut val: u32 = 0;
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() {
                let d = (b - b'0') as u32;
                val = val
                    .checked_mul(10)
                    .and_then(|v| v.checked_add(d))
                    .ok_or_else(|| String::from("Subscript count overflow"))?;
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return Ok(1);
        }
        if val == 0 {
            return Err(String::from("Subscript count must be >= 1"));
        }
        Ok(val)
    }

    /// Parse hydrate segments separated by `.`, `*`, or UTF-8 middle dot `·` (`0xC2 0xB7`).
    fn parse_full(&mut self) -> Result<Vec<(u8, u32)>, String> {
        let mut acc: Vec<(u8, u32)> = Vec::new();
        loop {
            self.skip_ws();
            if self.pos >= self.bytes.len() {
                break;
            }
            // Optional leading stoichiometric multiplier for a hydrate term (e.g. `5H2O`)
            let lead_mult = if self.peek().is_some_and(|b| b.is_ascii_digit()) {
                self.parse_number()?
            } else {
                1
            };
            let part = self.parse_group(None)?;
            if part.is_empty() {
                return Err(String::from("Empty formula term"));
            }
            merge_counts(&mut acc, &part, lead_mult)?;
            self.skip_ws();
            if let Some(b) = self.peek() {
                if b == b'.' || b == b'*' {
                    self.pos += 1;
                    self.skip_ws();
                    if self.pos >= self.bytes.len() {
                        return Err(String::from("Trailing hydrate separator"));
                    }
                    continue;
                }
                if b == 0xC2 && self.bytes.get(self.pos + 1) == Some(&0xB7) {
                    self.pos += 2;
                    self.skip_ws();
                    if self.pos >= self.bytes.len() {
                        return Err(String::from("Trailing hydrate separator"));
                    }
                    continue;
                }
                return Err(format!("Unexpected character '{}'", b as char));
            }
            break;
        }
        Ok(acc)
    }

    fn parse_group(&mut self, closing: Option<u8>) -> Result<Vec<(u8, u32)>, String> {
        if self.depth > 16 {
            return Err(String::from("Parentheses nesting too deep"));
        }
        let mut acc: Vec<(u8, u32)> = Vec::new();
        while self.pos < self.bytes.len() {
            self.skip_ws();
            let Some(b) = self.peek() else { break };

            // Check closing bracket
            if Some(b) == closing {
                self.pos += 1;
                if acc.is_empty() {
                    return Err(String::from("Empty parentheses group"));
                }
                return Ok(acc);
            }

            // Hydrate separator terminates top-level group
            if closing.is_none()
                && (b == b'.'
                    || b == b'*'
                    || (b == 0xC2 && self.bytes.get(self.pos + 1) == Some(&0xB7)))
            {
                break;
            }

            // Nested opening parenthesis/bracket
            if b == b'(' || b == b'[' {
                let expect = if b == b'(' { b')' } else { b']' };
                self.pos += 1;
                self.depth += 1;
                let sub = self.parse_group(Some(expect))?;
                self.depth -= 1;
                let mult = self.parse_number()?;
                merge_counts(&mut acc, &sub, mult)?;
                continue;
            }

            if b == b')' || b == b']' {
                return Err(format!("Unmatched '{}'", b as char));
            }

            // Element symbol: 1 uppercase + optional 1 lowercase ASCII letter
            if b.is_ascii_uppercase() {
                let start = self.pos;
                self.pos += 1;
                if self.peek().is_some_and(|c| c.is_ascii_lowercase()) {
                    self.pos += 1;
                }
                let sym = core::str::from_utf8(&self.bytes[start..self.pos])
                    .map_err(|_| String::from("Invalid UTF-8 in formula"))?;
                let elem = by_symbol_exact(sym)
                    .ok_or_else(|| format!("Unknown element symbol '{sym}'"))?;
                let cnt = self.parse_number()?;
                merge_counts(&mut acc, &[(elem.z, 1)], cnt)?;
                continue;
            }

            if b.is_ascii_lowercase() {
                return Err(format!(
                    "Unexpected '{}' (element symbols start uppercase)",
                    b as char
                ));
            }

            return Err(format!("Unexpected token '{}'", b as char));
        }

        if let Some(exp) = closing {
            return Err(format!("Unclosed group, expected '{}'", exp as char));
        }
        Ok(acc)
    }
}

fn merge_counts(dst: &mut Vec<(u8, u32)>, src: &[(u8, u32)], mult: u32) -> Result<(), String> {
    for &(z, c) in src {
        let add = c
            .checked_mul(mult)
            .ok_or_else(|| String::from("Atom count overflow"))?;
        if let Some(slot) = dst.iter_mut().find(|(ez, _)| *ez == z) {
            slot.1 = slot
                .1
                .checked_add(add)
                .ok_or_else(|| String::from("Atom count overflow"))?;
        } else {
            dst.push((z, add));
        }
    }
    Ok(())
}

/// Parse a chemical formula and calculate exact integer molar mass & mass composition (`%`).
pub fn parse_formula(input: &str) -> Result<FormulaResult, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(String::from("Enter a chemical formula (e.g. C6H12O6)"));
    }

    let mut parser = Parser::new(trimmed);
    let pairs = parser.parse_full()?;
    if pairs.is_empty() {
        return Err(String::from("No elements found in formula"));
    }

    let mut total_milli: u64 = 0;
    let mut total_atoms: u32 = 0;
    let mut components: Vec<FormulaComponent> = Vec::with_capacity(pairs.len());

    for (z, count) in pairs {
        let elem = by_z(z).ok_or_else(|| format!("Invalid atomic number {z}"))?;
        let subtotal = (count as u64)
            .checked_mul(elem.mass_milli as u64)
            .ok_or_else(|| String::from("Molar mass overflow"))?;
        total_milli = total_milli
            .checked_add(subtotal)
            .ok_or_else(|| String::from("Molar mass overflow"))?;
        total_atoms = total_atoms
            .checked_add(count)
            .ok_or_else(|| String::from("Atom count overflow"))?;
        components.push(FormulaComponent {
            z,
            count,
            subtotal_milli: subtotal,
            pct_bp: 0,
        });
    }

    if total_milli == 0 {
        return Err(String::from("Zero total mass"));
    }

    // Compute rounded basis points (0..=10000) and adjust the largest-mass component
    // by the tiny rounding residual so the displayed composition ALWAYS sums to 100.00%.
    let mut sum_bp: i64 = 0;
    let mut max_idx = 0usize;
    let mut max_sub: u64 = 0;
    for (i, comp) in components.iter_mut().enumerate() {
        let bp = ((comp.subtotal_milli as u128 * 10_000 + (total_milli as u128 / 2))
            / total_milli as u128) as u32;
        comp.pct_bp = bp;
        sum_bp += bp as i64;
        if comp.subtotal_milli > max_sub {
            max_sub = comp.subtotal_milli;
            max_idx = i;
        }
    }
    let residual = 10_000i64 - sum_bp;
    if residual != 0 {
        let cur = components[max_idx].pct_bp as i64 + residual;
        components[max_idx].pct_bp = cur.clamp(0, 10_000) as u32;
    }

    Ok(FormulaResult {
        formula: String::from(trimmed),
        components,
        total_milli,
        total_atoms,
    })
}
