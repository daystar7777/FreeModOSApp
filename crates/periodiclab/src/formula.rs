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

/// Pure-integer balanced chemical equation result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalancedEquation {
    pub reactants: Vec<(u32, String)>,
    pub products: Vec<(u32, String)>,
    pub formatted: String,
}

fn gcd_u128(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    if a == 0 { 1 } else { a }
}

fn lcm_u128(a: u128, b: u128) -> Option<u128> {
    if a == 0 || b == 0 {
        return Some(0);
    }
    let g = gcd_u128(a, b);
    (a / g).checked_mul(b)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rat {
    num: i128,
    den: i128,
}

impl Rat {
    const ZERO: Rat = Rat { num: 0, den: 1 };
    const ONE: Rat = Rat { num: 1, den: 1 };

    fn new(mut num: i128, mut den: i128) -> Option<Self> {
        if den == 0 {
            return None;
        }
        if num == 0 {
            return Some(Self::ZERO);
        }
        if den < 0 {
            num = num.checked_neg()?;
            den = den.checked_neg()?;
        }
        let g = gcd_u128(num.unsigned_abs(), den.unsigned_abs()) as i128;
        Some(Self {
            num: num / g,
            den: den / g,
        })
    }

    fn sub(self, rhs: Self) -> Option<Self> {
        let num = self
            .num
            .checked_mul(rhs.den)?
            .checked_sub(rhs.num.checked_mul(self.den)?)?;
        let den = self.den.checked_mul(rhs.den)?;
        Self::new(num, den)
    }

    fn mul(self, rhs: Self) -> Option<Self> {
        let g1 = gcd_u128(self.num.unsigned_abs(), rhs.den.unsigned_abs()) as i128;
        let g2 = gcd_u128(rhs.num.unsigned_abs(), self.den.unsigned_abs()) as i128;
        let num = (self.num / g1).checked_mul(rhs.num / g2)?;
        let den = (self.den / g2).checked_mul(rhs.den / g1)?;
        Self::new(num, den)
    }

    fn div(self, rhs: Self) -> Option<Self> {
        if rhs.num == 0 {
            return None;
        }
        let inv = Self::new(rhs.den, rhs.num)?;
        self.mul(inv)
    }

    fn neg(self) -> Option<Self> {
        Some(Self {
            num: self.num.checked_neg()?,
            den: self.den,
        })
    }
}

fn strip_leading_coeff(species: &str) -> &str {
    let s = species.trim();
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i > 0 {
        let rest = s[i..].trim_start();
        if !rest.is_empty() {
            return rest;
        }
    }
    s
}

/// Balance a chemical reaction equation (`"H2 + O2 -> H2O"`, `"Fe + O2 = Fe2O3"`) using
/// exact pure-integer rational Gaussian elimination (zero floating-point arithmetic).
pub fn balance_equation(input: &str) -> Result<BalancedEquation, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(String::from("Enter an equation like H2 + O2 -> H2O"));
    }

    let (lhs_raw, rhs_raw) = if let Some(idx) = trimmed.find("->") {
        (&trimmed[..idx], &trimmed[idx + 2..])
    } else if let Some(idx) = trimmed.find("=>") {
        (&trimmed[..idx], &trimmed[idx + 2..])
    } else if let Some(idx) = trimmed.find('=') {
        (&trimmed[..idx], &trimmed[idx + 1..])
    } else {
        return Err(String::from("Equation must contain '->', '=>', or '='"));
    };

    let parse_side = |raw: &str| -> Result<Vec<(String, FormulaResult)>, String> {
        let mut out = Vec::new();
        for tok in raw.split('+') {
            let cleaned = strip_leading_coeff(tok);
            if cleaned.is_empty() {
                return Err(String::from("Empty species in equation"));
            }
            let res = parse_formula(cleaned)?;
            out.push((String::from(cleaned), res));
        }
        if out.is_empty() || out.len() > 6 {
            return Err(String::from("Each side must have 1..=6 species"));
        }
        Ok(out)
    };

    let reactants = parse_side(lhs_raw)?;
    let products = parse_side(rhs_raw)?;
    let n_react = reactants.len();
    let n_species = n_react + products.len();

    let mut elem_zs: Vec<u8> = Vec::new();
    for (_, r) in reactants.iter().chain(products.iter()) {
        for c in &r.components {
            if !elem_zs.contains(&c.z) {
                elem_zs.push(c.z);
            }
        }
    }
    let n_elems = elem_zs.len();
    if n_elems == 0 {
        return Err(String::from("No elements in equation"));
    }

    // Build E x N rational stoichiometry matrix (+count for reactants, -count for products).
    let mut mat: Vec<Vec<Rat>> = alloc::vec![alloc::vec![Rat::ZERO; n_species]; n_elems];
    for (col, (_, res)) in reactants.iter().enumerate() {
        for comp in &res.components {
            if let Some(row) = elem_zs.iter().position(|&z| z == comp.z) {
                mat[row][col] = Rat::new(comp.count as i128, 1)
                    .ok_or_else(|| String::from("Matrix overflow"))?;
            }
        }
    }
    for (p_idx, (_, res)) in products.iter().enumerate() {
        let col = n_react + p_idx;
        for comp in &res.components {
            if let Some(row) = elem_zs.iter().position(|&z| z == comp.z) {
                mat[row][col] = Rat::new(-(comp.count as i128), 1)
                    .ok_or_else(|| String::from("Matrix overflow"))?;
            }
        }
    }

    // Exact rational Gauss-Jordan RREF.
    let mut pivot_row = 0usize;
    let mut pivot_cols: Vec<usize> = Vec::new();
    for col in 0..n_species {
        if pivot_row >= n_elems {
            break;
        }
        let Some(found) = (pivot_row..n_elems).find(|&r| mat[r][col].num != 0) else {
            continue;
        };
        mat.swap(pivot_row, found);
        let pivot_val = mat[pivot_row][col];
        for c in col..n_species {
            mat[pivot_row][c] = mat[pivot_row][c]
                .div(pivot_val)
                .ok_or_else(|| String::from("Rational arithmetic overflow"))?;
        }
        for r in 0..n_elems {
            if r == pivot_row || mat[r][col].num == 0 {
                continue;
            }
            let factor = mat[r][col];
            for c in col..n_species {
                let prod = factor
                    .mul(mat[pivot_row][c])
                    .ok_or_else(|| String::from("Rational arithmetic overflow"))?;
                mat[r][c] = mat[r][c]
                    .sub(prod)
                    .ok_or_else(|| String::from("Rational arithmetic overflow"))?;
            }
        }
        pivot_cols.push(col);
        pivot_row += 1;
    }

    if pivot_cols.len() + 1 != n_species {
        return Err(String::from("Equation cannot be uniquely balanced"));
    }

    let free_col = (0..n_species)
        .find(|c| !pivot_cols.contains(c))
        .ok_or_else(|| String::from("No free variable found"))?;

    let mut sol: Vec<Rat> = alloc::vec![Rat::ZERO; n_species];
    sol[free_col] = Rat::ONE;
    for (row, &pcol) in pivot_cols.iter().enumerate() {
        sol[pcol] = mat[row][free_col]
            .neg()
            .ok_or_else(|| String::from("Rational negation overflow"))?;
    }

    let mut common_den: u128 = 1;
    for r in &sol {
        common_den = lcm_u128(common_den, r.den.unsigned_abs())
            .ok_or_else(|| String::from("Denominator LCM overflow"))?;
    }

    let mut ints: Vec<i128> = Vec::with_capacity(n_species);
    for r in &sol {
        let scale = (common_den / r.den.unsigned_abs()) as i128;
        let v = r
            .num
            .checked_mul(scale)
            .ok_or_else(|| String::from("Coefficient overflow"))?;
        ints.push(v);
    }

    if ints.iter().all(|&v| v < 0) {
        for v in &mut ints {
            *v = -*v;
        }
    }
    if ints.iter().any(|&v| v <= 0) {
        return Err(String::from("No positive integer balance exists"));
    }

    let mut g: u128 = ints[0].unsigned_abs();
    for &v in ints.iter().skip(1) {
        g = gcd_u128(g, v.unsigned_abs());
    }

    let mut coeffs: Vec<u32> = Vec::with_capacity(n_species);
    for &v in &ints {
        let reduced = v.unsigned_abs() / g;
        if reduced == 0 || reduced > 10_000 {
            return Err(String::from("Balanced coefficient out of range"));
        }
        coeffs.push(reduced as u32);
    }

    // Strict atom conservation verification across every element.
    for &z in &elem_zs {
        let mut lhs_sum: u64 = 0;
        for (i, (_, res)) in reactants.iter().enumerate() {
            let cnt = res
                .components
                .iter()
                .find(|c| c.z == z)
                .map(|c| c.count as u64)
                .unwrap_or(0);
            lhs_sum = lhs_sum.saturating_add(cnt.saturating_mul(coeffs[i] as u64));
        }
        let mut rhs_sum: u64 = 0;
        for (i, (_, res)) in products.iter().enumerate() {
            let cnt = res
                .components
                .iter()
                .find(|c| c.z == z)
                .map(|c| c.count as u64)
                .unwrap_or(0);
            rhs_sum = rhs_sum.saturating_add(cnt.saturating_mul(coeffs[n_react + i] as u64));
        }
        if lhs_sum != rhs_sum || lhs_sum == 0 {
            return Err(String::from("Atom conservation verification failed"));
        }
    }

    let mut out_react = Vec::with_capacity(n_react);
    let mut out_prod = Vec::with_capacity(products.len());
    let fmt_side = |items: &[(u32, String)]| -> String {
        let mut s = String::new();
        for (i, (c, f)) in items.iter().enumerate() {
            if i > 0 {
                s.push_str(" + ");
            }
            if *c == 1 {
                s.push_str(f);
            } else {
                s.push_str(&format!("{} {}", c, f));
            }
        }
        s
    };

    for (i, (name, _)) in reactants.into_iter().enumerate() {
        out_react.push((coeffs[i], name));
    }
    for (i, (name, _)) in products.into_iter().enumerate() {
        out_prod.push((coeffs[n_react + i], name));
    }
    let formatted = format!("{} -> {}", fmt_side(&out_react), fmt_side(&out_prod));

    Ok(BalancedEquation {
        reactants: out_react,
        products: out_prod,
        formatted,
    })
}

/// Pure-integer decimal parser returning milli-units (`"18.5"` -> `18_500`, `"90"` -> `90_000`).
pub fn parse_milli_u64(s: &str) -> Option<u64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    let mut parts = t.splitn(2, '.');
    let whole_str = parts.next()?;
    let frac_str = parts.next().unwrap_or("");
    if whole_str.is_empty() && frac_str.is_empty() {
        return None;
    }
    let whole: u64 = if whole_str.is_empty() {
        0
    } else {
        whole_str.parse::<u64>().ok()?
    };
    let mut frac: u64 = 0;
    let mut mult: u64 = 100;
    for b in frac_str.bytes().take(3) {
        if !b.is_ascii_digit() {
            return None;
        }
        frac += ((b - b'0') as u64) * mult;
        mult /= 10;
    }
    if frac_str.bytes().skip(3).any(|b| !b.is_ascii_digit()) {
        return None;
    }
    let total = whole.checked_mul(1000)?.checked_add(frac)?;
    if total == 0 {
        None
    } else {
        Some(total)
    }
}
