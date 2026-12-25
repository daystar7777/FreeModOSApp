//! SciCalc expression lexer, recursive-descent AST parser, evaluator,
//! programmer bitwise arithmetic, unit converter, and clean number formatting.
//!
//! 100% original MIT-licensed `no_std + alloc` Rust. Zero panics on any input.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::f64::consts::{E, PI, TAU};

/// Golden ratio (1 + sqrt(5)) / 2.
pub const PHI: f64 = 1.618_033_988_749_895;
/// Speed of light in vacuum (m/s).
pub const SPEED_OF_LIGHT: f64 = 299_792_458.0;
/// Standard gravity (m/s^2).
pub const STD_GRAVITY: f64 = 9.806_65;

const MAX_TOKENS: usize = 512;
const MAX_PARSE_DEPTH: usize = 64;
const MAX_AST_NODES: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AngleMode {
    Deg,
    Rad,
}

impl AngleMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Deg => "DEG",
            Self::Rad => "RAD",
        }
    }

    pub const fn toggle(self) -> Self {
        match self {
            Self::Deg => Self::Rad,
            Self::Rad => Self::Deg,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitWidth {
    Bits64 = 64,
    Bits32 = 32,
    Bits16 = 16,
    Bits8 = 8,
}

impl BitWidth {
    pub const ALL: [Self; 4] = [Self::Bits64, Self::Bits32, Self::Bits16, Self::Bits8];

    pub const fn bits(self) -> u32 {
        self as u32
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Bits64 => "64-bit",
            Self::Bits32 => "32-bit",
            Self::Bits16 => "16-bit",
            Self::Bits8 => "8-bit",
        }
    }

    pub const fn mask(self) -> u64 {
        match self {
            Self::Bits64 => u64::MAX,
            Self::Bits32 => 0xFFFF_FFFF,
            Self::Bits16 => 0xFFFF,
            Self::Bits8 => 0xFF,
        }
    }

    pub const fn sign_extend(self, raw: u64) -> i64 {
        let masked = raw & self.mask();
        match self {
            Self::Bits64 => masked as i64,
            Self::Bits32 => (masked as u32) as i32 as i64,
            Self::Bits16 => (masked as u16) as i16 as i64,
            Self::Bits8 => (masked as u8) as i8 as i64,
        }
    }

    pub const fn hex_digits(self) -> usize {
        (self.bits() / 4) as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BuiltinConst {
    pub name: &'static str,
    pub value: f64,
    pub desc: &'static str,
}

pub const BUILTIN_CONSTS: [BuiltinConst; 6] = [
    BuiltinConst { name: "pi", value: PI, desc: "Archimedes' constant" },
    BuiltinConst { name: "e", value: E, desc: "Euler's number" },
    BuiltinConst { name: "tau", value: TAU, desc: "Circle constant (2 * pi)" },
    BuiltinConst { name: "phi", value: PHI, desc: "Golden ratio" },
    BuiltinConst { name: "c", value: SPEED_OF_LIGHT, desc: "Speed of light (m/s)" },
    BuiltinConst { name: "g", value: STD_GRAVITY, desc: "Standard gravity (m/s^2)" },
];

pub fn lookup_builtin_const(name: &str) -> Option<f64> {
    for c in &BUILTIN_CONSTS {
        if c.name.eq_ignore_ascii_case(name) {
            return Some(c.value);
        }
    }
    None
}

pub fn is_builtin_function(name: &str) -> bool {
    let low = ascii_lower(name);
    matches!(
        low.as_str(),
        "sin"
            | "cos"
            | "tan"
            | "asin"
            | "acos"
            | "atan"
            | "atan2"
            | "sinh"
            | "cosh"
            | "tanh"
            | "sqrt"
            | "cbrt"
            | "abs"
            | "ln"
            | "log"
            | "log10"
            | "log2"
            | "exp"
            | "floor"
            | "ceil"
            | "round"
            | "fact"
            | "ncr"
            | "npr"
            | "gcd"
            | "lcm"
            | "min"
            | "max"
            | "pow"
            | "and"
            | "or"
            | "xor"
            | "not"
            | "shl"
            | "shr"
            | "deg"
            | "rad"
    )
}

pub fn ascii_lower(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        out.push(ch.to_ascii_lowercase());
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct EvalValue {
    pub float: f64,
    /// Preserved exact 64-bit integer when the expression evaluated as exact integer math.
    pub int: Option<i64>,
}

impl EvalValue {
    pub const fn from_float(f: f64) -> Self {
        Self { float: f, int: None }
    }

    pub const fn from_int(i: i64) -> Self {
        Self { float: i as f64, int: Some(i) }
    }

    /// Best 64-bit integer representation for Programmer mode & bitwise operations.
    pub fn to_i64_saturating(&self) -> i64 {
        if let Some(i) = self.int {
            return i;
        }
        if !self.float.is_finite() {
            return 0;
        }
        let rounded = libm::trunc(self.float);
        if rounded >= (i64::MAX as f64) {
            i64::MAX
        } else if rounded <= (i64::MIN as f64) {
            i64::MIN
        } else {
            rounded as i64
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct EvalOutcome {
    pub assigned_var: Option<String>,
    pub value: EvalValue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvalError {
    pub message: String,
}

impl EvalError {
    fn new(msg: impl Into<String>) -> Self {
        Self { message: msg.into() }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct EvalOptions {
    pub angle_mode: AngleMode,
    /// When true (Programmer mode), `^` is parsed as bitwise XOR instead of exponentiation.
    pub caret_is_xor: bool,
    pub bit_width: BitWidth,
}

impl Default for EvalOptions {
    fn default() -> Self {
        Self {
            angle_mode: AngleMode::Deg,
            caret_is_xor: false,
            bit_width: BitWidth::Bits32,
        }
    }
}

/// Variable store mapping lowercase names to values (`ans` + user variables).
#[derive(Debug, Clone, Default)]
pub struct VarEnv {
    pub ans: EvalValue,
    pub vars: Vec<(String, EvalValue)>,
}

impl Default for EvalValue {
    fn default() -> Self {
        Self::from_int(0)
    }
}

impl VarEnv {
    pub fn new() -> Self {
        Self { ans: EvalValue::from_int(0), vars: Vec::new() }
    }

    pub fn get(&self, name: &str) -> Option<EvalValue> {
        let low = ascii_lower(name);
        if low == "ans" {
            return Some(self.ans.clone());
        }
        if let Some(c) = lookup_builtin_const(&low) {
            let exact = if low == "c" { Some(299_792_458) } else { None };
            return Some(EvalValue { float: c, int: exact });
        }
        for (k, v) in &self.vars {
            if k == &low {
                return Some(v.clone());
            }
        }
        None
    }

    pub fn set(&mut self, name: &str, val: EvalValue) -> Result<(), EvalError> {
        let low = ascii_lower(name);
        if low.is_empty() {
            return Err(EvalError::new("Empty variable name"));
        }
        if lookup_builtin_const(&low).is_some() {
            return Err(EvalError::new(format!("Cannot overwrite constant '{low}'")));
        }
        if is_builtin_function(&low) {
            return Err(EvalError::new(format!("Cannot overwrite function '{low}'")));
        }
        if low == "ans" {
            self.ans = val;
            return Ok(());
        }
        if let Some((_, slot)) = self.vars.iter_mut().find(|(k, _)| k == &low) {
            *slot = val;
            return Ok(());
        }
        if self.vars.len() >= 64 {
            return Err(EvalError::new("Variable limit reached (64)"));
        }
        self.vars.push((low, val));
        self.vars.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(())
    }

    pub fn remove(&mut self, name: &str) -> bool {
        let low = ascii_lower(name);
        if let Some(pos) = self.vars.iter().position(|(k, _)| k == &low) {
            self.vars.remove(pos);
            true
        } else {
            false
        }
    }

    pub fn clear_user_vars(&mut self) {
        self.vars.clear();
    }
}

// ---------------------------------------------------------------------------
// Lexer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num { f: f64, int: Option<i64> },
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    StarStar,
    Bang,
    Amp,
    Pipe,
    Tilde,
    Shl,
    Shr,
    LParen,
    RParen,
    Comma,
    Assign,
}

fn tokenize(input: &str) -> Result<Vec<Tok>, EvalError> {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut out = Vec::new();

    while i < len {
        if out.len() >= MAX_TOKENS {
            return Err(EvalError::new("Expression too long"));
        }
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }

        // Prefixed base literals: 0x / 0b / 0o
        if b == b'0' && i + 1 < len {
            let next = bytes[i + 1];
            if matches!(next, b'x' | b'X' | b'b' | b'B' | b'o' | b'O') {
                let (radix, label): (u32, &str) = match next {
                    b'x' | b'X' => (16, "hex"),
                    b'b' | b'B' => (2, "binary"),
                    _ => (8, "octal"),
                };
                i += 2;
                let mut acc: u64 = 0;
                let mut digits = 0usize;
                while i < len {
                    let ch = bytes[i];
                    if ch == b'_' {
                        i += 1;
                        continue;
                    }
                    let d = match ch {
                        b'0'..=b'9' => (ch - b'0') as u32,
                        b'a'..=b'f' => (ch - b'a' + 10) as u32,
                        b'A'..=b'F' => (ch - b'A' + 10) as u32,
                        _ => break,
                    };
                    if d >= radix {
                        return Err(EvalError::new(format!(
                            "Invalid digit '{}' in {label} literal",
                            ch as char
                        )));
                    }
                    acc = acc
                        .checked_mul(radix as u64)
                        .and_then(|v| v.checked_add(d as u64))
                        .ok_or_else(|| EvalError::new(format!("{label} literal overflow (>64 bits)")))?;
                    digits += 1;
                    i += 1;
                }
                if digits == 0 {
                    return Err(EvalError::new(format!("Expected digits after {label} prefix")));
                }
                let as_i64 = acc as i64;
                // Keep exact bit pattern in int; float uses unsigned value if small or signed.
                out.push(Tok::Num { f: acc as f64, int: Some(as_i64) });
                continue;
            }
        }

        // Decimal integer / floating-point / scientific notation
        if b.is_ascii_digit() || (b == b'.' && i + 1 < len && bytes[i + 1].is_ascii_digit()) {
            let mut s = String::new();
            let mut has_dot = false;
            let mut has_exp = false;
            while i < len {
                let c = bytes[i];
                if c.is_ascii_digit() {
                    s.push(c as char);
                    i += 1;
                } else if c == b'_' {
                    i += 1;
                } else if c == b'.' && !has_dot && !has_exp {
                    has_dot = true;
                    s.push('.');
                    i += 1;
                } else {
                    break;
                }
            }
            // Scientific notation exponent ONLY if 'e'/'E' is followed by [+-]? digit
            if i < len && (bytes[i] == b'e' || bytes[i] == b'E') {
                let mut look = i + 1;
                if look < len && (bytes[look] == b'+' || bytes[look] == b'-') {
                    look += 1;
                }
                if look < len && bytes[look].is_ascii_digit() {
                    has_exp = true;
                    s.push('e');
                    i += 1;
                    if bytes[i] == b'+' || bytes[i] == b'-' {
                        s.push(bytes[i] as char);
                        i += 1;
                    }
                    while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                        if bytes[i] != b'_' {
                            s.push(bytes[i] as char);
                        }
                        i += 1;
                    }
                }
            }
            let exact_int = if !has_dot && !has_exp {
                s.parse::<i64>().ok()
            } else {
                None
            };
            let f = s
                .parse::<f64>()
                .map_err(|_| EvalError::new(format!("Invalid number '{s}'")))?;
            if !f.is_finite() {
                return Err(EvalError::new(format!("Number overflow '{s}'")));
            }
            out.push(Tok::Num { f, int: exact_int });
            continue;
        }

        // Identifiers (variables, constants, functions)
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let ident = &input[start..i];
            out.push(Tok::Ident(String::from(ident)));
            continue;
        }

        // Multi-char & single-char operators
        match b {
            b'+' => {
                out.push(Tok::Plus);
                i += 1;
            }
            b'-' => {
                out.push(Tok::Minus);
                i += 1;
            }
            b'*' => {
                if i + 1 < len && bytes[i + 1] == b'*' {
                    out.push(Tok::StarStar);
                    i += 2;
                } else {
                    out.push(Tok::Star);
                    i += 1;
                }
            }
            b'/' => {
                out.push(Tok::Slash);
                i += 1;
            }
            b'%' => {
                out.push(Tok::Percent);
                i += 1;
            }
            b'^' => {
                out.push(Tok::Caret);
                i += 1;
            }
            b'!' => {
                out.push(Tok::Bang);
                i += 1;
            }
            b'&' => {
                out.push(Tok::Amp);
                i += 1;
            }
            b'|' => {
                out.push(Tok::Pipe);
                i += 1;
            }
            b'~' => {
                out.push(Tok::Tilde);
                i += 1;
            }
            b'<' if i + 1 < len && bytes[i + 1] == b'<' => {
                out.push(Tok::Shl);
                i += 2;
            }
            b'>' if i + 1 < len && bytes[i + 1] == b'>' => {
                out.push(Tok::Shr);
                i += 2;
            }
            b'(' => {
                out.push(Tok::LParen);
                i += 1;
            }
            b')' => {
                out.push(Tok::RParen);
                i += 1;
            }
            b',' => {
                out.push(Tok::Comma);
                i += 1;
            }
            b'=' => {
                out.push(Tok::Assign);
                i += 1;
            }
            _ => {
                // Handle common Unicode math glyphs gracefully if pasted
                let rest = &input[i..];
                if let Some(ch) = rest.chars().next() {
                    let clen = ch.len_utf8();
                    match ch {
                        '\u{00D7}' => out.push(Tok::Star),  // ×
                        '\u{00F7}' => out.push(Tok::Slash), // ÷
                        '\u{2212}' => out.push(Tok::Minus), // −
                        '\u{03C0}' => out.push(Tok::Ident(String::from("pi"))),
                        '\u{03C4}' => out.push(Tok::Ident(String::from("tau"))),
                        '\u{03C6}' => out.push(Tok::Ident(String::from("phi"))),
                        _ => {
                            return Err(EvalError::new(format!("Unexpected character '{ch}'")));
                        }
                    }
                    i += clen;
                } else {
                    return Err(EvalError::new("Unexpected byte in input"));
                }
            }
        }
    }

    Ok(out)
}

// ---------------------------------------------------------------------------
// AST & Recursive-Descent Parser
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UnOp {
    Neg,
    Pos,
    BitNot,
    Fact,
}

#[derive(Debug, Clone)]
enum Expr {
    Num(EvalValue),
    Var(String),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}

#[derive(Debug, Clone)]
enum Stmt {
    Assign(String, Expr),
    Expr(Expr),
}

struct Parser<'a> {
    toks: &'a [Tok],
    pos: usize,
    depth: usize,
    nodes: usize,
    caret_is_xor: bool,
}

impl<'a> Parser<'a> {
    fn new(toks: &'a [Tok], caret_is_xor: bool) -> Self {
        Self { toks, pos: 0, depth: 0, nodes: 0, caret_is_xor }
    }

    fn peek(&self) -> Option<&'a Tok> {
        self.toks.get(self.pos)
    }

    fn peek_at(&self, offset: usize) -> Option<&'a Tok> {
        self.toks.get(self.pos + offset)
    }

    fn next(&mut self) -> Option<&'a Tok> {
        let t = self.toks.get(self.pos);
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn bump_node(&mut self) -> Result<(), EvalError> {
        self.nodes += 1;
        if self.nodes > MAX_AST_NODES {
            return Err(EvalError::new("Expression too complex"));
        }
        Ok(())
    }

    fn enter(&mut self) -> Result<(), EvalError> {
        self.depth += 1;
        if self.depth > MAX_PARSE_DEPTH {
            return Err(EvalError::new("Parentheses/expression nested too deeply"));
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn parse_stmt(&mut self) -> Result<Stmt, EvalError> {
        if let (Some(Tok::Ident(name)), Some(Tok::Assign)) = (self.peek(), self.peek_at(1)) {
            let var_name = name.clone();
            self.pos += 2;
            let rhs = self.parse_bitor()?;
            if self.peek().is_some() {
                return Err(EvalError::new("Unexpected trailing tokens"));
            }
            return Ok(Stmt::Assign(var_name, rhs));
        }
        let e = self.parse_bitor()?;
        if self.peek().is_some() {
            return Err(EvalError::new("Unexpected trailing tokens"));
        }
        Ok(Stmt::Expr(e))
    }

    // Precedence (low -> high):
    //   bitor   : bitxor ( '|' bitxor )*
    //   bitxor  : bitand ( '^' bitand )*       [only when caret_is_xor == true]
    //   bitand  : shift  ( '&' shift )*
    //   shift   : add    ( ('<<' | '>>') add )*
    //   add     : mul    ( ('+' | '-') mul )*
    //   mul     : unary  ( ('*' | '/' | '%' | implicit) unary )*
    //   unary   : ('+' | '-' | '~') unary | power
    //   power   : postfix ( ('^' [when !caret_is_xor] | '**') unary )?
    //   postfix : primary ('!')*
    //   primary : Num | Ident | Ident '(' args ')' | '(' expr ')'

    fn parse_bitor(&mut self) -> Result<Expr, EvalError> {
        self.enter()?;
        let mut lhs = self.parse_bitxor()?;
        while matches!(self.peek(), Some(Tok::Pipe)) {
            self.next();
            let rhs = self.parse_bitxor()?;
            self.bump_node()?;
            lhs = Expr::Binary(BinOp::BitOr, Box::new(lhs), Box::new(rhs));
        }
        self.leave();
        Ok(lhs)
    }

    fn parse_bitxor(&mut self) -> Result<Expr, EvalError> {
        let mut lhs = self.parse_bitand()?;
        while self.caret_is_xor && matches!(self.peek(), Some(Tok::Caret)) {
            self.next();
            let rhs = self.parse_bitand()?;
            self.bump_node()?;
            lhs = Expr::Binary(BinOp::BitXor, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_bitand(&mut self) -> Result<Expr, EvalError> {
        let mut lhs = self.parse_shift()?;
        while matches!(self.peek(), Some(Tok::Amp)) {
            self.next();
            let rhs = self.parse_shift()?;
            self.bump_node()?;
            lhs = Expr::Binary(BinOp::BitAnd, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_shift(&mut self) -> Result<Expr, EvalError> {
        let mut lhs = self.parse_add()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Shl) => BinOp::Shl,
                Some(Tok::Shr) => BinOp::Shr,
                _ => break,
            };
            self.next();
            let rhs = self.parse_add()?;
            self.bump_node()?;
            lhs = Expr::Binary(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_add(&mut self) -> Result<Expr, EvalError> {
        let mut lhs = self.parse_mul()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Plus) => BinOp::Add,
                Some(Tok::Minus) => BinOp::Sub,
                _ => break,
            };
            self.next();
            let rhs = self.parse_mul()?;
            self.bump_node()?;
            lhs = Expr::Binary(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<Expr, EvalError> {
        let mut lhs = self.parse_unary()?;
        loop {
            match self.peek() {
                Some(Tok::Star) => {
                    self.next();
                    let rhs = self.parse_unary()?;
                    self.bump_node()?;
                    lhs = Expr::Binary(BinOp::Mul, Box::new(lhs), Box::new(rhs));
                }
                Some(Tok::Slash) => {
                    self.next();
                    let rhs = self.parse_unary()?;
                    self.bump_node()?;
                    lhs = Expr::Binary(BinOp::Div, Box::new(lhs), Box::new(rhs));
                }
                Some(Tok::Percent) => {
                    self.next();
                    let rhs = self.parse_unary()?;
                    self.bump_node()?;
                    lhs = Expr::Binary(BinOp::Rem, Box::new(lhs), Box::new(rhs));
                }
                // Implicit multiplication: `2pi`, `3(4+5)`, `(2+3)(4+5)`, `2sin(30)`
                Some(Tok::LParen | Tok::Ident(_)) => {
                    let rhs = self.parse_power()?;
                    self.bump_node()?;
                    lhs = Expr::Binary(BinOp::Mul, Box::new(lhs), Box::new(rhs));
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<Expr, EvalError> {
        self.enter()?;
        let res = match self.peek() {
            Some(Tok::Minus) => {
                self.next();
                let inner = self.parse_unary()?;
                self.bump_node()?;
                Ok(Expr::Unary(UnOp::Neg, Box::new(inner)))
            }
            Some(Tok::Plus) => {
                self.next();
                let inner = self.parse_unary()?;
                self.bump_node()?;
                Ok(Expr::Unary(UnOp::Pos, Box::new(inner)))
            }
            Some(Tok::Tilde) => {
                self.next();
                let inner = self.parse_unary()?;
                self.bump_node()?;
                Ok(Expr::Unary(UnOp::BitNot, Box::new(inner)))
            }
            _ => self.parse_power(),
        };
        self.leave();
        res
    }

    fn parse_power(&mut self) -> Result<Expr, EvalError> {
        let base = self.parse_postfix()?;
        let is_pow = match self.peek() {
            Some(Tok::StarStar) => true,
            Some(Tok::Caret) if !self.caret_is_xor => true,
            _ => false,
        };
        if is_pow {
            self.next();
            // Right-associative power, allowing `2^-3` and `2^3^2 == 512`.
            let exp = self.parse_unary()?;
            self.bump_node()?;
            return Ok(Expr::Binary(BinOp::Pow, Box::new(base), Box::new(exp)));
        }
        Ok(base)
    }

    fn parse_postfix(&mut self) -> Result<Expr, EvalError> {
        let mut expr = self.parse_primary()?;
        while matches!(self.peek(), Some(Tok::Bang)) {
            self.next();
            self.bump_node()?;
            expr = Expr::Unary(UnOp::Fact, Box::new(expr));
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr, EvalError> {
        match self.next() {
            Some(Tok::Num { f, int }) => {
                self.bump_node()?;
                Ok(Expr::Num(EvalValue { float: *f, int: *int }))
            }
            Some(Tok::Ident(name)) => {
                let ident = name.clone();
                if is_builtin_function(&ident) && matches!(self.peek(), Some(Tok::LParen)) {
                    self.next(); // consume '('
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Some(Tok::RParen)) {
                        loop {
                            args.push(self.parse_bitor()?);
                            if matches!(self.peek(), Some(Tok::Comma)) {
                                self.next();
                            } else {
                                break;
                            }
                        }
                    }
                    if !matches!(self.next(), Some(Tok::RParen)) {
                        return Err(EvalError::new(format!(
                            "Missing ')' after {ident}(...)"
                        )));
                    }
                    self.bump_node()?;
                    return Ok(Expr::Call(ident, args));
                }
                self.bump_node()?;
                Ok(Expr::Var(ident))
            }
            Some(Tok::LParen) => {
                let inner = self.parse_bitor()?;
                if !matches!(self.next(), Some(Tok::RParen)) {
                    return Err(EvalError::new("Unmatched '(' — missing ')'"));
                }
                Ok(inner)
            }
            Some(Tok::RParen) => Err(EvalError::new("Unexpected ')'")),
            Some(Tok::Assign) => Err(EvalError::new("Unexpected '=' (use: name = expr)")),
            Some(_) => Err(EvalError::new("Unexpected operator or token")),
            None => Err(EvalError::new("Unexpected end of expression")),
        }
    }
}

// ---------------------------------------------------------------------------
// Evaluator
// ---------------------------------------------------------------------------

pub fn eval_statement(
    input: &str,
    env: &mut VarEnv,
    opts: EvalOptions,
) -> Result<EvalOutcome, EvalError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(EvalError::new("Empty expression"));
    }
    let toks = tokenize(trimmed)?;
    if toks.is_empty() {
        return Err(EvalError::new("Empty expression"));
    }
    let mut parser = Parser::new(&toks, opts.caret_is_xor);
    let stmt = parser.parse_stmt()?;
    match stmt {
        Stmt::Assign(name, expr) => {
            let val = eval_expr(&expr, env, opts)?;
            let low = ascii_lower(&name);
            env.set(&low, val.clone())?;
            env.ans = val.clone();
            Ok(EvalOutcome { assigned_var: Some(low), value: val })
        }
        Stmt::Expr(expr) => {
            let val = eval_expr(&expr, env, opts)?;
            env.ans = val.clone();
            Ok(EvalOutcome { assigned_var: None, value: val })
        }
    }
}

/// Evaluate an expression WITHOUT mutating `env` (used for live typing preview).
pub fn preview_statement(
    input: &str,
    env: &VarEnv,
    opts: EvalOptions,
) -> Result<EvalOutcome, EvalError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(EvalError::new("Empty expression"));
    }
    let toks = tokenize(trimmed)?;
    if toks.is_empty() {
        return Err(EvalError::new("Empty expression"));
    }
    let mut parser = Parser::new(&toks, opts.caret_is_xor);
    let stmt = parser.parse_stmt()?;
    match stmt {
        Stmt::Assign(name, expr) => {
            let low = ascii_lower(&name);
            if lookup_builtin_const(&low).is_some() {
                return Err(EvalError::new(format!("Cannot overwrite constant '{low}'")));
            }
            if is_builtin_function(&low) {
                return Err(EvalError::new(format!("Cannot overwrite function '{low}'")));
            }
            let val = eval_expr(&expr, env, opts)?;
            Ok(EvalOutcome { assigned_var: Some(low), value: val })
        }
        Stmt::Expr(expr) => {
            let val = eval_expr(&expr, env, opts)?;
            Ok(EvalOutcome { assigned_var: None, value: val })
        }
    }
}

fn eval_expr(expr: &Expr, env: &VarEnv, opts: EvalOptions) -> Result<EvalValue, EvalError> {
    match expr {
        Expr::Num(v) => Ok(v.clone()),
        Expr::Var(name) => env
            .get(name)
            .ok_or_else(|| EvalError::new(format!("Unknown identifier '{name}'"))),
        Expr::Unary(op, inner) => {
            let v = eval_expr(inner, env, opts)?;
            match op {
                UnOp::Pos => Ok(v),
                UnOp::Neg => {
                    let exact = v.int.and_then(|i| i.checked_neg());
                    let f = -v.float;
                    Ok(EvalValue { float: if f == 0.0 { 0.0 } else { f }, int: exact })
                }
                UnOp::BitNot => {
                    let bits = !v.to_i64_saturating();
                    let masked = (bits as u64) & opts.bit_width.mask();
                    let signed = opts.bit_width.sign_extend(masked);
                    Ok(EvalValue::from_int(signed))
                }
                UnOp::Fact => eval_factorial(v.float),
            }
        }
        Expr::Binary(op, l, r) => {
            let lv = eval_expr(l, env, opts)?;
            let rv = eval_expr(r, env, opts)?;
            eval_binary(*op, &lv, &rv, opts)
        }
        Expr::Call(name, args) => {
            let mut vals = Vec::with_capacity(args.len());
            for a in args {
                vals.push(eval_expr(a, env, opts)?);
            }
            eval_call(name, &vals, opts)
        }
    }
}

fn eval_binary(
    op: BinOp,
    lv: &EvalValue,
    rv: &EvalValue,
    opts: EvalOptions,
) -> Result<EvalValue, EvalError> {
    match op {
        BinOp::Add => {
            let exact = match (lv.int, rv.int) {
                (Some(a), Some(b)) => a.checked_add(b),
                _ => None,
            };
            let f = lv.float + rv.float;
            check_finite(f)?;
            Ok(EvalValue { float: f, int: exact })
        }
        BinOp::Sub => {
            let exact = match (lv.int, rv.int) {
                (Some(a), Some(b)) => a.checked_sub(b),
                _ => None,
            };
            let f = lv.float - rv.float;
            check_finite(f)?;
            Ok(EvalValue { float: f, int: exact })
        }
        BinOp::Mul => {
            let exact = match (lv.int, rv.int) {
                (Some(a), Some(b)) => a.checked_mul(b),
                _ => None,
            };
            let f = lv.float * rv.float;
            check_finite(f)?;
            Ok(EvalValue { float: f, int: exact })
        }
        BinOp::Div => {
            if rv.float == 0.0 && rv.int.unwrap_or(0) == 0 {
                return Err(EvalError::new("Division by zero"));
            }
            if opts.caret_is_xor {
                // Programmer mode uses integer division when both operands are exact ints.
                if let (Some(a), Some(b)) = (lv.int, rv.int) {
                    if b == 0 {
                        return Err(EvalError::new("Division by zero"));
                    }
                    let q = a.wrapping_div(b);
                    return Ok(EvalValue::from_int(q));
                }
            }
            let exact = match (lv.int, rv.int) {
                (Some(a), Some(b)) if b != 0 && a.checked_rem(b) == Some(0) => a.checked_div(b),
                _ => None,
            };
            let f = lv.float / rv.float;
            check_finite(f)?;
            Ok(EvalValue { float: f, int: exact })
        }
        BinOp::Rem => {
            if rv.float == 0.0 && rv.int.unwrap_or(0) == 0 {
                return Err(EvalError::new("Modulo by zero"));
            }
            if let (Some(a), Some(b)) = (lv.int, rv.int) {
                if b == 0 {
                    return Err(EvalError::new("Modulo by zero"));
                }
                let rem = a.wrapping_rem(b);
                return Ok(EvalValue::from_int(rem));
            }
            let f = libm::fmod(lv.float, rv.float);
            check_finite(f)?;
            Ok(EvalValue::from_float(f))
        }
        BinOp::Pow => {
            if let (Some(a), Some(b)) = (lv.int, rv.int) {
                if (0..=62).contains(&b) {
                    if let Some(p) = a.checked_pow(b as u32) {
                        return Ok(EvalValue::from_int(p));
                    }
                }
            }
            let f = libm::pow(lv.float, rv.float);
            if f.is_nan() {
                return Err(EvalError::new("Invalid power (complex result)"));
            }
            check_finite(f)?;
            Ok(EvalValue::from_float(f))
        }
        BinOp::BitAnd => {
            let r = lv.to_i64_saturating() & rv.to_i64_saturating();
            Ok(EvalValue::from_int(r))
        }
        BinOp::BitOr => {
            let r = lv.to_i64_saturating() | rv.to_i64_saturating();
            Ok(EvalValue::from_int(r))
        }
        BinOp::BitXor => {
            let r = lv.to_i64_saturating() ^ rv.to_i64_saturating();
            Ok(EvalValue::from_int(r))
        }
        BinOp::Shl => {
            let shift = rv.to_i64_saturating();
            if !(0..=63).contains(&shift) {
                return Err(EvalError::new("Shift count must be in 0..=63"));
            }
            let raw = ((lv.to_i64_saturating() as u64).wrapping_shl(shift as u32)) & opts.bit_width.mask();
            let val = if opts.caret_is_xor {
                opts.bit_width.sign_extend(raw)
            } else {
                lv.to_i64_saturating().wrapping_shl(shift as u32)
            };
            Ok(EvalValue::from_int(val))
        }
        BinOp::Shr => {
            let shift = rv.to_i64_saturating();
            if !(0..=63).contains(&shift) {
                return Err(EvalError::new("Shift count must be in 0..=63"));
            }
            let val = ((lv.to_i64_saturating() as u64) & opts.bit_width.mask())
                .wrapping_shr(shift as u32) as i64;
            Ok(EvalValue::from_int(val))
        }
    }
}

fn check_finite(f: f64) -> Result<(), EvalError> {
    if f.is_nan() {
        Err(EvalError::new("Result is undefined (NaN)"))
    } else if !f.is_finite() {
        Err(EvalError::new("Numeric overflow (Infinity)"))
    } else {
        Ok(())
    }
}

fn expect_argc(name: &str, args: &[EvalValue], want: usize) -> Result<(), EvalError> {
    if args.len() != want {
        Err(EvalError::new(format!(
            "{name}() expects {want} argument(s), got {}",
            args.len()
        )))
    } else {
        Ok(())
    }
}

fn expect_nonneg_int(name: &str, v: f64) -> Result<u64, EvalError> {
    if !v.is_finite() || v < 0.0 || libm::fabs(v - libm::round(v)) > 1e-9 {
        return Err(EvalError::new(format!(
            "{name}() requires non-negative integer arguments"
        )));
    }
    let r = libm::round(v);
    if r > 1_000_000_000_000.0 {
        return Err(EvalError::new(format!("{name}() argument too large")));
    }
    Ok(r as u64)
}

fn eval_factorial(v: f64) -> Result<EvalValue, EvalError> {
    let n = expect_nonneg_int("fact", v)?;
    if n > 170 {
        return Err(EvalError::new("fact(n) overflow (max n = 170)"));
    }
    if n <= 20 {
        let mut acc: i64 = 1;
        for k in 2..=n {
            acc = acc.saturating_mul(k as i64);
        }
        return Ok(EvalValue::from_int(acc));
    }
    let mut acc = 1.0f64;
    for k in 2..=n {
        acc *= k as f64;
    }
    check_finite(acc)?;
    Ok(EvalValue::from_float(acc))
}

fn eval_ncr(n: u64, k: u64) -> Result<EvalValue, EvalError> {
    if k > n {
        return Ok(EvalValue::from_int(0));
    }
    let k = k.min(n - k);
    if k == 0 {
        return Ok(EvalValue::from_int(1));
    }
    if k > 1000 && n > 2000 {
        return Err(EvalError::new("ncr() overflow"));
    }
    let mut exact: Option<u128> = Some(1);
    let mut flt: f64 = 1.0;
    for i in 1..=k {
        let num = n - k + i;
        flt = flt * (num as f64) / (i as f64);
        if !flt.is_finite() {
            return Err(EvalError::new("ncr() overflow"));
        }
        if let Some(cur) = exact {
            exact = cur.checked_mul(num as u128).map(|p| p / (i as u128));
        }
    }
    if let Some(e) = exact {
        if e <= i64::MAX as u128 {
            return Ok(EvalValue::from_int(e as i64));
        }
    }
    Ok(EvalValue::from_float(libm::round(flt)))
}

fn eval_npr(n: u64, k: u64) -> Result<EvalValue, EvalError> {
    if k > n {
        return Ok(EvalValue::from_int(0));
    }
    let mut exact: Option<u128> = Some(1);
    let mut flt: f64 = 1.0;
    for i in 0..k {
        let factor = n - i;
        flt *= factor as f64;
        if !flt.is_finite() {
            return Err(EvalError::new("npr() overflow"));
        }
        if let Some(cur) = exact {
            exact = cur.checked_mul(factor as u128);
        }
    }
    if let Some(e) = exact {
        if e <= i64::MAX as u128 {
            return Ok(EvalValue::from_int(e as i64));
        }
    }
    Ok(EvalValue::from_float(libm::round(flt)))
}

pub fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

fn snap_zero(v: f64) -> f64 {
    if libm::fabs(v) < 1e-15 { 0.0 } else { v }
}

fn eval_call(name: &str, args: &[EvalValue], opts: EvalOptions) -> Result<EvalValue, EvalError> {
    let low = ascii_lower(name);
    let to_rad = |x: f64| match opts.angle_mode {
        AngleMode::Deg => x * (PI / 180.0),
        AngleMode::Rad => x,
    };
    let from_rad = |x: f64| match opts.angle_mode {
        AngleMode::Deg => x * (180.0 / PI),
        AngleMode::Rad => x,
    };

    match low.as_str() {
        "sin" => {
            expect_argc("sin", args, 1)?;
            let x = args[0].float;
            if opts.angle_mode == AngleMode::Deg {
                let m = libm::fmod(x, 180.0);
                if libm::fabs(m) < 1e-12 || libm::fabs(libm::fabs(m) - 180.0) < 1e-12 {
                    return Ok(EvalValue::from_int(0));
                }
            }
            Ok(EvalValue::from_float(snap_zero(libm::sin(to_rad(x)))))
        }
        "cos" => {
            expect_argc("cos", args, 1)?;
            let x = args[0].float;
            if opts.angle_mode == AngleMode::Deg {
                let m = libm::fmod(libm::fabs(x), 180.0);
                if libm::fabs(m - 90.0) < 1e-12 {
                    return Ok(EvalValue::from_int(0));
                }
            }
            Ok(EvalValue::from_float(snap_zero(libm::cos(to_rad(x)))))
        }
        "tan" => {
            expect_argc("tan", args, 1)?;
            let x = args[0].float;
            if opts.angle_mode == AngleMode::Deg {
                let m = libm::fmod(libm::fabs(x), 180.0);
                if libm::fabs(m - 90.0) < 1e-12 {
                    return Err(EvalError::new("tan() undefined at 90 + 180k deg"));
                }
                if libm::fabs(m) < 1e-12 || libm::fabs(m - 180.0) < 1e-12 {
                    return Ok(EvalValue::from_int(0));
                }
            }
            let r = libm::tan(to_rad(x));
            check_finite(r)?;
            Ok(EvalValue::from_float(snap_zero(r)))
        }
        "asin" => {
            expect_argc("asin", args, 1)?;
            let x = args[0].float;
            if !(-1.0..=1.0).contains(&x) {
                return Err(EvalError::new("asin() domain is [-1, 1]"));
            }
            Ok(EvalValue::from_float(snap_zero(from_rad(libm::asin(x)))))
        }
        "acos" => {
            expect_argc("acos", args, 1)?;
            let x = args[0].float;
            if !(-1.0..=1.0).contains(&x) {
                return Err(EvalError::new("acos() domain is [-1, 1]"));
            }
            Ok(EvalValue::from_float(snap_zero(from_rad(libm::acos(x)))))
        }
        "atan" => {
            expect_argc("atan", args, 1)?;
            Ok(EvalValue::from_float(snap_zero(from_rad(libm::atan(args[0].float)))))
        }
        "atan2" => {
            expect_argc("atan2", args, 2)?;
            Ok(EvalValue::from_float(snap_zero(from_rad(libm::atan2(
                args[0].float,
                args[1].float,
            )))))
        }
        "sinh" => {
            expect_argc("sinh", args, 1)?;
            let r = libm::sinh(args[0].float);
            check_finite(r)?;
            Ok(EvalValue::from_float(r))
        }
        "cosh" => {
            expect_argc("cosh", args, 1)?;
            let r = libm::cosh(args[0].float);
            check_finite(r)?;
            Ok(EvalValue::from_float(r))
        }
        "tanh" => {
            expect_argc("tanh", args, 1)?;
            Ok(EvalValue::from_float(libm::tanh(args[0].float)))
        }
        "sqrt" => {
            expect_argc("sqrt", args, 1)?;
            let x = args[0].float;
            if x < 0.0 {
                return Err(EvalError::new("sqrt() domain is x >= 0"));
            }
            Ok(EvalValue::from_float(libm::sqrt(x)))
        }
        "cbrt" => {
            expect_argc("cbrt", args, 1)?;
            Ok(EvalValue::from_float(libm::cbrt(args[0].float)))
        }
        "abs" => {
            expect_argc("abs", args, 1)?;
            let exact = args[0].int.and_then(|i| i.checked_abs());
            Ok(EvalValue { float: libm::fabs(args[0].float), int: exact })
        }
        "ln" => {
            expect_argc("ln", args, 1)?;
            let x = args[0].float;
            if x <= 0.0 {
                return Err(EvalError::new("ln() domain is x > 0"));
            }
            Ok(EvalValue::from_float(libm::log(x)))
        }
        "log10" => {
            expect_argc("log10", args, 1)?;
            let x = args[0].float;
            if x <= 0.0 {
                return Err(EvalError::new("log10() domain is x > 0"));
            }
            Ok(EvalValue::from_float(libm::log10(x)))
        }
        "log" => {
            if args.len() == 1 {
                let x = args[0].float;
                if x <= 0.0 {
                    return Err(EvalError::new("log() domain is x > 0"));
                }
                Ok(EvalValue::from_float(libm::log10(x)))
            } else if args.len() == 2 {
                let (x, base) = (args[0].float, args[1].float);
                if x <= 0.0 || base <= 0.0 || base == 1.0 {
                    return Err(EvalError::new("log(x, base) requires x>0, base>0, base!=1"));
                }
                Ok(EvalValue::from_float(libm::log(x) / libm::log(base)))
            } else {
                Err(EvalError::new("log() expects 1 or 2 arguments"))
            }
        }
        "log2" => {
            expect_argc("log2", args, 1)?;
            let x = args[0].float;
            if x <= 0.0 {
                return Err(EvalError::new("log2() domain is x > 0"));
            }
            Ok(EvalValue::from_float(libm::log2(x)))
        }
        "exp" => {
            expect_argc("exp", args, 1)?;
            let r = libm::exp(args[0].float);
            check_finite(r)?;
            Ok(EvalValue::from_float(r))
        }
        "floor" => {
            expect_argc("floor", args, 1)?;
            let r = libm::floor(args[0].float);
            let exact = if r >= (i64::MIN as f64) && r <= (i64::MAX as f64) {
                Some(r as i64)
            } else {
                None
            };
            Ok(EvalValue { float: r, int: exact })
        }
        "ceil" => {
            expect_argc("ceil", args, 1)?;
            let r = libm::ceil(args[0].float);
            let exact = if r >= (i64::MIN as f64) && r <= (i64::MAX as f64) {
                Some(r as i64)
            } else {
                None
            };
            Ok(EvalValue { float: r, int: exact })
        }
        "round" => {
            expect_argc("round", args, 1)?;
            let r = libm::round(args[0].float);
            let exact = if r >= (i64::MIN as f64) && r <= (i64::MAX as f64) {
                Some(r as i64)
            } else {
                None
            };
            Ok(EvalValue { float: r, int: exact })
        }
        "fact" => {
            expect_argc("fact", args, 1)?;
            eval_factorial(args[0].float)
        }
        "ncr" => {
            expect_argc("ncr", args, 2)?;
            let n = expect_nonneg_int("ncr", args[0].float)?;
            let k = expect_nonneg_int("ncr", args[1].float)?;
            eval_ncr(n, k)
        }
        "npr" => {
            expect_argc("npr", args, 2)?;
            let n = expect_nonneg_int("npr", args[0].float)?;
            let k = expect_nonneg_int("npr", args[1].float)?;
            eval_npr(n, k)
        }
        "gcd" => {
            if args.len() < 2 {
                return Err(EvalError::new("gcd() expects at least 2 arguments"));
            }
            let mut g = args[0].to_i64_saturating().unsigned_abs();
            for a in &args[1..] {
                g = gcd_u64(g, a.to_i64_saturating().unsigned_abs());
            }
            Ok(EvalValue::from_int(g.min(i64::MAX as u64) as i64))
        }
        "lcm" => {
            expect_argc("lcm", args, 2)?;
            let a = args[0].to_i64_saturating().unsigned_abs();
            let b = args[1].to_i64_saturating().unsigned_abs();
            if a == 0 || b == 0 {
                return Ok(EvalValue::from_int(0));
            }
            let g = gcd_u64(a, b);
            let l = (a / g).checked_mul(b).ok_or_else(|| EvalError::new("lcm() overflow"))?;
            Ok(EvalValue::from_int(l.min(i64::MAX as u64) as i64))
        }
        "min" => {
            if args.len() < 2 {
                return Err(EvalError::new("min() expects at least 2 arguments"));
            }
            let mut best = &args[0];
            for a in &args[1..] {
                if a.float < best.float {
                    best = a;
                }
            }
            Ok(best.clone())
        }
        "max" => {
            if args.len() < 2 {
                return Err(EvalError::new("max() expects at least 2 arguments"));
            }
            let mut best = &args[0];
            for a in &args[1..] {
                if a.float > best.float {
                    best = a;
                }
            }
            Ok(best.clone())
        }
        "pow" => {
            expect_argc("pow", args, 2)?;
            eval_binary(BinOp::Pow, &args[0], &args[1], opts)
        }
        "and" => {
            expect_argc("and", args, 2)?;
            Ok(EvalValue::from_int(
                args[0].to_i64_saturating() & args[1].to_i64_saturating(),
            ))
        }
        "or" => {
            expect_argc("or", args, 2)?;
            Ok(EvalValue::from_int(
                args[0].to_i64_saturating() | args[1].to_i64_saturating(),
            ))
        }
        "xor" => {
            expect_argc("xor", args, 2)?;
            Ok(EvalValue::from_int(
                args[0].to_i64_saturating() ^ args[1].to_i64_saturating(),
            ))
        }
        "not" => {
            expect_argc("not", args, 1)?;
            let masked = (!(args[0].to_i64_saturating() as u64)) & opts.bit_width.mask();
            Ok(EvalValue::from_int(opts.bit_width.sign_extend(masked)))
        }
        "shl" => {
            expect_argc("shl", args, 2)?;
            eval_binary(BinOp::Shl, &args[0], &args[1], opts)
        }
        "shr" => {
            expect_argc("shr", args, 2)?;
            eval_binary(BinOp::Shr, &args[0], &args[1], opts)
        }
        "deg" => {
            expect_argc("deg", args, 1)?;
            Ok(EvalValue::from_float(args[0].float * (180.0 / PI)))
        }
        "rad" => {
            expect_argc("rad", args, 1)?;
            Ok(EvalValue::from_float(args[0].float * (PI / 180.0)))
        }
        _ => Err(EvalError::new(format!("Unknown function '{name}'"))),
    }
}

// ---------------------------------------------------------------------------
// Clean Number & Base Formatting
// ---------------------------------------------------------------------------

pub fn format_eval_value(v: &EvalValue) -> String {
    if let Some(i) = v.int {
        return format!("{i}");
    }
    format_f64(v.float)
}

pub fn format_f64(val: f64) -> String {
    if val.is_nan() {
        return String::from("NaN");
    }
    if !val.is_finite() {
        return String::from(if val.is_sign_negative() { "-Infinity" } else { "Infinity" });
    }
    let v = if val == 0.0 || libm::fabs(val) < 1e-300 { 0.0 } else { val };
    if v == 0.0 {
        return String::from("0");
    }
    let av = libm::fabs(v);
    // Clean exact-ish integers within f64 precision
    if av < 1e12 {
        let r = libm::round(v);
        if libm::fabs(v - r) <= 1e-11 * av.max(1.0) {
            return format!("{}", r as i64);
        }
    }
    if !(1e-6..1e12).contains(&av) {
        let raw = format!("{v:.8e}");
        return trim_sci(&raw);
    }
    let raw = if av < 0.01 {
        format!("{v:.10}")
    } else {
        format!("{v:.8}")
    };
    trim_fixed(&raw)
}

fn trim_fixed(s: &str) -> String {
    if !s.contains('.') {
        return String::from(s);
    }
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" || trimmed.is_empty() {
        String::from("0")
    } else {
        String::from(trimmed)
    }
}

fn trim_sci(s: &str) -> String {
    let Some((mant, exp)) = s.split_once('e') else {
        return String::from(s);
    };
    let clean_mant = trim_fixed(mant);
    format!("{clean_mant}e{exp}")
}

/// Format an integer value in HEX, DEC, OCT, BIN according to active `BitWidth` & `signed`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseStrings {
    pub hex_display: String,
    pub hex_raw: String,
    pub dec_display: String,
    pub dec_raw: String,
    pub oct_display: String,
    pub oct_raw: String,
    pub bin_display: String,
    pub bin_raw: String,
}

pub fn format_bases(raw_i64: i64, width: BitWidth, signed: bool) -> BaseStrings {
    let masked = (raw_i64 as u64) & width.mask();
    let hex_raw = format!("0x{masked:X}");
    let hex_display = group_hex(masked, width.hex_digits());

    let signed_val = width.sign_extend(masked);
    let dec_raw = if signed {
        format!("{signed_val}")
    } else {
        format!("{masked}")
    };
    let dec_display = if signed && signed_val < 0 {
        format!("{signed_val}  (u{}: {masked})", width.bits())
    } else {
        format!("{masked}")
    };

    let oct_raw = format!("0o{masked:o}");
    let oct_display = oct_raw.clone();

    let bin_raw = format!("0b{masked:b}");
    let bin_display = group_bin(masked, width.bits() as usize);

    BaseStrings {
        hex_display,
        hex_raw,
        dec_display,
        dec_raw,
        oct_display,
        oct_raw,
        bin_display,
        bin_raw,
    }
}

fn group_hex(v: u64, digits: usize) -> String {
    let full = format!("{v:0width$X}", width = digits);
    let bytes = full.as_bytes();
    let mut out = String::with_capacity(digits + digits / 4 + 2);
    out.push_str("0x");
    for (idx, &b) in bytes.iter().enumerate() {
        if idx > 0 && (bytes.len() - idx) % 4 == 0 {
            out.push('_');
        }
        out.push(b as char);
    }
    out
}

fn group_bin(v: u64, bits: usize) -> String {
    // Show significant nibbles (at least 8 bits, up to 32 bits neatly grouped; for 64-bit
    // show compact minimal nibbles if high 32 bits are zero, or upper..lower summary).
    let show_bits = if bits <= 32 {
        bits
    } else if (v >> 32) == 0 {
        32
    } else {
        64
    };
    let mut out = String::with_capacity(show_bits + show_bits / 4 + 2);
    for pos in (0..show_bits).rev() {
        let bit = (v >> pos) & 1;
        out.push(if bit != 0 { '1' } else { '0' });
        if pos > 0 && pos % 4 == 0 {
            out.push(' ');
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Unit Converter (Length, Mass, Temperature, Data Storage, Time)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitCategory {
    Length,
    Mass,
    Temperature,
    DataStorage,
    Time,
}

impl UnitCategory {
    pub const ALL: [Self; 5] = [
        Self::Length,
        Self::Mass,
        Self::Temperature,
        Self::DataStorage,
        Self::Time,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::Length => 0,
            Self::Mass => 1,
            Self::Temperature => 2,
            Self::DataStorage => 3,
            Self::Time => 4,
        }
    }

    pub const fn from_index(idx: usize) -> Option<Self> {
        match idx {
            0 => Some(Self::Length),
            1 => Some(Self::Mass),
            2 => Some(Self::Temperature),
            3 => Some(Self::DataStorage),
            4 => Some(Self::Time),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Length => "Length",
            Self::Mass => "Mass",
            Self::Temperature => "Temperature",
            Self::DataStorage => "Data Storage",
            Self::Time => "Time",
        }
    }

    pub fn units(self) -> &'static [UnitDef] {
        match self {
            Self::Length => &UNITS_LENGTH,
            Self::Mass => &UNITS_MASS,
            Self::Temperature => &UNITS_TEMP,
            Self::DataStorage => &UNITS_DATA,
            Self::Time => &UNITS_TIME,
        }
    }

    /// Helpful default (from_idx, to_idx) pair when switching categories.
    pub const fn default_pair(self) -> (usize, usize) {
        match self {
            Self::Length => (2, 3),      // m -> km
            Self::Mass => (2, 5),        // kg -> lb
            Self::Temperature => (0, 1), // C -> F
            Self::DataStorage => (4, 6), // MiB -> GiB
            Self::Time => (2, 3),        // min -> h
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct UnitDef {
    pub symbol: &'static str,
    pub name: &'static str,
    /// Linear scale factor to the category's base unit (ignored for Temperature).
    pub to_base: f64,
}

pub const UNITS_LENGTH: [UnitDef; 8] = [
    UnitDef { symbol: "mm", name: "Millimeter", to_base: 0.001 },
    UnitDef { symbol: "cm", name: "Centimeter", to_base: 0.01 },
    UnitDef { symbol: "m", name: "Meter", to_base: 1.0 },
    UnitDef { symbol: "km", name: "Kilometer", to_base: 1000.0 },
    UnitDef { symbol: "in", name: "Inch", to_base: 0.0254 },
    UnitDef { symbol: "ft", name: "Foot", to_base: 0.3048 },
    UnitDef { symbol: "yd", name: "Yard", to_base: 0.9144 },
    UnitDef { symbol: "mi", name: "Mile", to_base: 1609.344 },
];

pub const UNITS_MASS: [UnitDef; 6] = [
    UnitDef { symbol: "mg", name: "Milligram", to_base: 0.000_001 },
    UnitDef { symbol: "g", name: "Gram", to_base: 0.001 },
    UnitDef { symbol: "kg", name: "Kilogram", to_base: 1.0 },
    UnitDef { symbol: "t", name: "Metric Ton", to_base: 1000.0 },
    UnitDef { symbol: "oz", name: "Ounce", to_base: 0.028_349_523_125 },
    UnitDef { symbol: "lb", name: "Pound", to_base: 0.453_592_37 },
];

pub const UNITS_TEMP: [UnitDef; 3] = [
    UnitDef { symbol: "C", name: "Celsius", to_base: 1.0 },
    UnitDef { symbol: "F", name: "Fahrenheit", to_base: 1.0 },
    UnitDef { symbol: "K", name: "Kelvin", to_base: 1.0 },
];

pub const UNITS_DATA: [UnitDef; 9] = [
    UnitDef { symbol: "B", name: "Byte", to_base: 1.0 },
    UnitDef { symbol: "KB", name: "Kilobyte (10^3)", to_base: 1_000.0 },
    UnitDef { symbol: "KiB", name: "Kibibyte (2^10)", to_base: 1_024.0 },
    UnitDef { symbol: "MB", name: "Megabyte (10^6)", to_base: 1_000_000.0 },
    UnitDef { symbol: "MiB", name: "Mebibyte (2^20)", to_base: 1_048_576.0 },
    UnitDef { symbol: "GB", name: "Gigabyte (10^9)", to_base: 1_000_000_000.0 },
    UnitDef { symbol: "GiB", name: "Gibibyte (2^30)", to_base: 1_073_741_824.0 },
    UnitDef { symbol: "TB", name: "Terabyte (10^12)", to_base: 1_000_000_000_000.0 },
    UnitDef { symbol: "TiB", name: "Tebibyte (2^40)", to_base: 1_099_511_627_776.0 },
];

pub const UNITS_TIME: [UnitDef; 6] = [
    UnitDef { symbol: "ms", name: "Millisecond", to_base: 0.001 },
    UnitDef { symbol: "s", name: "Second", to_base: 1.0 },
    UnitDef { symbol: "min", name: "Minute", to_base: 60.0 },
    UnitDef { symbol: "h", name: "Hour", to_base: 3_600.0 },
    UnitDef { symbol: "d", name: "Day", to_base: 86_400.0 },
    UnitDef { symbol: "wk", name: "Week", to_base: 604_800.0 },
];

pub fn convert_unit(cat: UnitCategory, from_idx: usize, to_idx: usize, value: f64) -> Option<f64> {
    let units = cat.units();
    let from = units.get(from_idx)?;
    let to = units.get(to_idx)?;
    if !value.is_finite() {
        return None;
    }
    if cat == UnitCategory::Temperature {
        let celsius = match from_idx {
            0 => value,
            1 => (value - 32.0) * (5.0 / 9.0),
            2 => value - 273.15,
            _ => return None,
        };
        let out = match to_idx {
            0 => celsius,
            1 => celsius * (9.0 / 5.0) + 32.0,
            2 => celsius + 273.15,
            _ => return None,
        };
        return out.is_finite().then_some(out);
    }
    let base = value * from.to_base;
    let out = base / to.to_base;
    out.is_finite().then_some(out)
}
