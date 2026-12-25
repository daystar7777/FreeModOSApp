//! GridStudio Pro — 70+ Function Excel-Compatible Formula Engine (MIT License).
//!
//! Strictly `no_std + alloc` using `libm` and bounded recursion (`MAX_DEPTH = 32`)
//! so it executes safely within FreeModOS's 64 KiB bare-metal user stack.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use libm::{ceil, cos, exp, fabs, floor, log, log10, pow, round, sin, sqrt, tan, trunc};

pub const MAX_DEPTH: usize = 32;
pub const MAX_RANGE_CELLS: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CellAddr {
    pub col: usize,
    pub row: usize,
}

impl CellAddr {
    pub fn format_a1(self) -> String {
        let mut s = col_to_letters(self.col);
        s.push_str(&(self.row + 1).to_string());
        s
    }

    /// Parse an A1 cell reference such as `B5`, `$A$1`, `AA12`.
    pub fn parse_a1(s: &str) -> Option<Self> {
        let bytes = s.as_bytes();
        let mut i = 0usize;
        if i < bytes.len() && bytes[i] == b'$' {
            i += 1;
        }
        let col_start = i;
        let mut col_val: usize = 0;
        while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
            let ch = bytes[i].to_ascii_uppercase();
            col_val = col_val.checked_mul(26)?.checked_add((ch - b'A') as usize + 1)?;
            i += 1;
            if i - col_start > 3 {
                return None;
            }
        }
        if i == col_start {
            return None;
        }
        if i < bytes.len() && bytes[i] == b'$' {
            i += 1;
        }
        let row_start = i;
        let mut row_val: usize = 0;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            row_val = row_val.checked_mul(10)?.checked_add((bytes[i] - b'0') as usize)?;
            i += 1;
            if row_val > 1_048_576 {
                return None;
            }
        }
        if i == row_start || i != bytes.len() || row_val == 0 {
            return None;
        }
        Some(Self {
            col: col_val - 1,
            row: row_val - 1,
        })
    }
}

pub fn col_to_letters(mut col: usize) -> String {
    let mut rev = Vec::with_capacity(4);
    loop {
        rev.push((b'A' + (col % 26) as u8) as char);
        if col < 26 {
            break;
        }
        col = col / 26 - 1;
    }
    rev.into_iter().rev().collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormulaError {
    Div0,
    Value,
    Name,
    Ref,
    Na,
    Circ,
    Num,
}

impl FormulaError {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Div0 => "#DIV/0!",
            Self::Value => "#VALUE!",
            Self::Name => "#NAME?",
            Self::Ref => "#REF!",
            Self::Na => "#N/A",
            Self::Circ => "#CIRC!",
            Self::Num => "#NUM!",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "#DIV/0!" => Some(Self::Div0),
            "#VALUE!" => Some(Self::Value),
            "#NAME?" => Some(Self::Name),
            "#REF!" => Some(Self::Ref),
            "#N/A" => Some(Self::Na),
            "#CIRC!" => Some(Self::Circ),
            "#NUM!" => Some(Self::Num),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum CellValue {
    Empty,
    Num(f64),
    Text(String),
    Bool(bool),
    Err(FormulaError),
}

impl CellValue {
    pub fn as_num(&self) -> Result<f64, FormulaError> {
        match self {
            Self::Empty => Ok(0.0),
            Self::Num(n) => {
                if n.is_finite() {
                    Ok(*n)
                } else {
                    Err(FormulaError::Num)
                }
            }
            Self::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
            Self::Text(s) => parse_num_loose(s).ok_or(FormulaError::Value),
            Self::Err(e) => Err(*e),
        }
    }

    pub fn as_bool(&self) -> Result<bool, FormulaError> {
        match self {
            Self::Empty => Ok(false),
            Self::Bool(b) => Ok(*b),
            Self::Num(n) => Ok(fabs(*n) > 0.0),
            Self::Text(s) => {
                let u = s.trim().to_ascii_uppercase();
                if u == "TRUE" {
                    Ok(true)
                } else if u == "FALSE" {
                    Ok(false)
                } else {
                    Err(FormulaError::Value)
                }
            }
            Self::Err(e) => Err(*e),
        }
    }

    pub fn to_plain_string(&self) -> String {
        match self {
            Self::Empty => String::new(),
            Self::Num(n) => format_number_general(*n),
            Self::Text(s) => s.clone(),
            Self::Bool(true) => String::from("TRUE"),
            Self::Bool(false) => String::from("FALSE"),
            Self::Err(e) => String::from(e.as_str()),
        }
    }

    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Empty)
    }

    pub fn is_err(&self) -> bool {
        matches!(self, Self::Err(_))
    }
}

/// Normalize tiny near-zero values to positive `0.0`.
#[inline]
pub fn clean_zero(v: f64) -> f64 {
    if !v.is_finite() || fabs(v) < 1e-13 {
        0.0
    } else {
        v
    }
}

/// Format a number cleanly without trailing `.0` for integers (for XML `<v>` and General display).
pub fn format_number_general(raw: f64) -> String {
    if !raw.is_finite() {
        return String::from("#NUM!");
    }
    let v = clean_zero(raw);
    if v == 0.0 {
        return String::from("0");
    }
    let abs = fabs(v);
    if abs < 1e14 && fabs(v - round(v)) < 1e-9 {
        let iv = round(v) as i64;
        return format!("{iv}");
    }
    // Format with up to 10 significant fractional digits and trim trailing zeros
    let s = format_fixed_raw(v, 8, false);
    if s.contains('.') {
        let trimmed = s.trim_end_matches('0').trim_end_matches('.');
        if trimmed == "-0" || trimmed.is_empty() {
            String::from("0")
        } else {
            String::from(trimmed)
        }
    } else {
        s
    }
}

/// Format a finite `f64` with exact fixed decimal places and optional thousands commas (`no_std`).
pub fn format_fixed_raw(raw: f64, decimals: usize, thousands: bool) -> String {
    if !raw.is_finite() {
        return String::from("#NUM!");
    }
    let v = clean_zero(raw);
    let neg = v < 0.0;
    let abs = fabs(v);
    let dec = decimals.min(10);
    let scale = pow(10.0, dec as f64);
    let scaled = round(abs * scale);
    if scaled >= 9.0e18 {
        return if neg {
            String::from("-999999999999")
        } else {
            String::from("999999999999")
        };
    }
    let total = scaled as u64;
    let div = pow(10.0, dec as f64) as u64;
    let int_part = if dec == 0 { total } else { total / div };
    let frac_part = if dec == 0 { 0 } else { total % div };

    let int_str = if thousands {
        format_with_commas(int_part)
    } else {
        format!("{int_part}")
    };

    let mut out = String::new();
    if neg && total > 0 {
        out.push('-');
    }
    out.push_str(&int_str);
    if dec > 0 {
        out.push('.');
        let fstr = format!("{frac_part:0width$}", width = dec);
        out.push_str(&fstr);
    }
    out
}

pub fn format_with_commas(n: u64) -> String {
    let raw = format!("{n}");
    let bytes = raw.as_bytes();
    let len = bytes.len();
    if len <= 3 {
        return raw;
    }
    let mut out = String::with_capacity(len + len / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

/// Parse a numeric string supporting optional leading `$`, commas, and trailing `%`.
pub fn parse_num_loose(s: &str) -> Option<f64> {
    let mut t = s.trim();
    if t.is_empty() {
        return None;
    }
    let mut neg = false;
    if let Some(rest) = t.strip_prefix('-') {
        neg = true;
        t = rest.trim();
    } else if let Some(rest) = t.strip_prefix('+') {
        t = rest.trim();
    }
    if let Some(rest) = t.strip_prefix('$') {
        t = rest.trim();
    }
    if let Some(rest) = t.strip_prefix('-') {
        neg = !neg;
        t = rest.trim();
    }
    let mut is_pct = false;
    if let Some(rest) = t.strip_suffix('%') {
        is_pct = true;
        t = rest.trim();
    }
    let cleaned: String = t.chars().filter(|&c| c != ',' && c != '_').collect();
    if cleaned.is_empty() {
        return None;
    }
    let mut val = cleaned.parse::<f64>().ok()?;
    if !val.is_finite() {
        return None;
    }
    if neg {
        val = -val;
    }
    if is_pct {
        val /= 100.0;
    }
    Some(clean_zero(val))
}

/// Context supplied by the Workbook during formula evaluation.
pub trait EvalContext {
    fn current_sheet(&self) -> usize;
    fn resolve_sheet(&self, name: &str) -> Option<usize>;
    fn eval_cell(&mut self, sheet: usize, col: usize, row: usize) -> CellValue;
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Ident(String),
    QuotedSheet(String),
    ErrLit(FormulaError),
    LParen,
    RParen,
    Comma,
    Colon,
    Bang,
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Amp,
    Percent,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

fn tokenize(input: &str) -> Result<Vec<Tok>, FormulaError> {
    let mut out = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        match b {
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
            b':' => {
                out.push(Tok::Colon);
                i += 1;
            }
            b'!' => {
                out.push(Tok::Bang);
                i += 1;
            }
            b'+' => {
                out.push(Tok::Plus);
                i += 1;
            }
            b'-' => {
                out.push(Tok::Minus);
                i += 1;
            }
            b'*' => {
                out.push(Tok::Star);
                i += 1;
            }
            b'/' => {
                out.push(Tok::Slash);
                i += 1;
            }
            b'^' => {
                out.push(Tok::Caret);
                i += 1;
            }
            b'&' => {
                out.push(Tok::Amp);
                i += 1;
            }
            b'%' => {
                out.push(Tok::Percent);
                i += 1;
            }
            b'=' => {
                out.push(Tok::Eq);
                i += 1;
            }
            b'<' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'>' {
                    out.push(Tok::Ne);
                    i += 2;
                } else if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                    out.push(Tok::Le);
                    i += 2;
                } else {
                    out.push(Tok::Lt);
                    i += 1;
                }
            }
            b'>' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                    out.push(Tok::Ge);
                    i += 2;
                } else {
                    out.push(Tok::Gt);
                    i += 1;
                }
            }
            b'"' => {
                i += 1;
                let mut s = String::new();
                while i < bytes.len() {
                    if bytes[i] == b'"' {
                        if i + 1 < bytes.len() && bytes[i + 1] == b'"' {
                            s.push('"');
                            i += 2;
                        } else {
                            i += 1;
                            break;
                        }
                    } else {
                        let ch = input[i..].chars().next().unwrap_or(' ');
                        s.push(ch);
                        i += ch.len_utf8();
                    }
                }
                out.push(Tok::Str(s));
            }
            b'\'' => {
                // Quoted sheet name: 'Q1 Budget'!E6
                i += 1;
                let mut s = String::new();
                while i < bytes.len() {
                    if bytes[i] == b'\'' {
                        if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                            s.push('\'');
                            i += 2;
                        } else {
                            i += 1;
                            break;
                        }
                    } else {
                        let ch = input[i..].chars().next().unwrap_or(' ');
                        s.push(ch);
                        i += ch.len_utf8();
                    }
                }
                out.push(Tok::QuotedSheet(s));
            }
            b'#' => {
                let start = i;
                i += 1;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric()
                        || matches!(bytes[i], b'/' | b'!' | b'?'))
                {
                    i += 1;
                    if matches!(bytes[i - 1], b'!' | b'?') {
                        break;
                    }
                }
                let raw = &input[start..i];
                let err = FormulaError::parse(raw).unwrap_or(FormulaError::Value);
                out.push(Tok::ErrLit(err));
            }
            b'0'..=b'9' | b'.' => {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                    i += 1;
                }
                if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
                    let save = i;
                    i += 1;
                    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
                        i += 1;
                    }
                    let exp_start = i;
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                    if i == exp_start {
                        i = save;
                    }
                }
                let num = input[start..i]
                    .parse::<f64>()
                    .map_err(|_| FormulaError::Value)?;
                out.push(Tok::Num(num));
            }
            _ => {
                let start = i;
                while i < bytes.len() {
                    let ch = input[i..].chars().next().unwrap_or(' ');
                    if ch.is_alphanumeric() || matches!(ch, '_' | '$' | '.') {
                        i += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                if i == start {
                    return Err(FormulaError::Value);
                }
                out.push(Tok::Ident(String::from(&input[start..i])));
            }
        }
    }
    Ok(out)
}

#[derive(Debug, Clone)]
enum Expr {
    Lit(CellValue),
    CellRef {
        sheet: Option<String>,
        addr: CellAddr,
    },
    RangeRef {
        sheet: Option<String>,
        start: CellAddr,
        end: CellAddr,
    },
    Unary {
        op: UnaryOp,
        rhs: alloc::boxed::Box<Expr>,
    },
    Binary {
        op: BinOp,
        lhs: alloc::boxed::Box<Expr>,
        rhs: alloc::boxed::Box<Expr>,
    },
    Call {
        name: String,
        args: Vec<Expr>,
    },
}

#[derive(Debug, Clone, Copy)]
enum UnaryOp {
    Plus,
    Neg,
    Percent,
}

#[derive(Debug, Clone, Copy)]
enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Concat,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn peek_at(&self, off: usize) -> Option<&Tok> {
        self.toks.get(self.pos + off)
    }

    fn bump(&mut self) -> Option<Tok> {
        if self.pos < self.toks.len() {
            let t = self.toks[self.pos].clone();
            self.pos += 1;
            Some(t)
        } else {
            None
        }
    }

    fn parse_expr(&mut self, depth: usize) -> Result<Expr, FormulaError> {
        if depth >= MAX_DEPTH {
            return Err(FormulaError::Value);
        }
        self.parse_cmp(depth + 1)
    }

    fn parse_cmp(&mut self, depth: usize) -> Result<Expr, FormulaError> {
        let mut lhs = self.parse_concat(depth)?;
        loop {
            let op = match self.peek() {
                Some(Tok::Eq) => BinOp::Eq,
                Some(Tok::Ne) => BinOp::Ne,
                Some(Tok::Lt) => BinOp::Lt,
                Some(Tok::Le) => BinOp::Le,
                Some(Tok::Gt) => BinOp::Gt,
                Some(Tok::Ge) => BinOp::Ge,
                _ => break,
            };
            self.bump();
            let rhs = self.parse_concat(depth)?;
            lhs = Expr::Binary {
                op,
                lhs: alloc::boxed::Box::new(lhs),
                rhs: alloc::boxed::Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_concat(&mut self, depth: usize) -> Result<Expr, FormulaError> {
        let mut lhs = self.parse_add(depth)?;
        while matches!(self.peek(), Some(Tok::Amp)) {
            self.bump();
            let rhs = self.parse_add(depth)?;
            lhs = Expr::Binary {
                op: BinOp::Concat,
                lhs: alloc::boxed::Box::new(lhs),
                rhs: alloc::boxed::Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_add(&mut self, depth: usize) -> Result<Expr, FormulaError> {
        let mut lhs = self.parse_mul(depth)?;
        loop {
            let op = match self.peek() {
                Some(Tok::Plus) => BinOp::Add,
                Some(Tok::Minus) => BinOp::Sub,
                _ => break,
            };
            self.bump();
            let rhs = self.parse_mul(depth)?;
            lhs = Expr::Binary {
                op,
                lhs: alloc::boxed::Box::new(lhs),
                rhs: alloc::boxed::Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self, depth: usize) -> Result<Expr, FormulaError> {
        let mut lhs = self.parse_pow(depth)?;
        loop {
            let op = match self.peek() {
                Some(Tok::Star) => BinOp::Mul,
                Some(Tok::Slash) => BinOp::Div,
                _ => break,
            };
            self.bump();
            let rhs = self.parse_pow(depth)?;
            lhs = Expr::Binary {
                op,
                lhs: alloc::boxed::Box::new(lhs),
                rhs: alloc::boxed::Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_pow(&mut self, depth: usize) -> Result<Expr, FormulaError> {
        let mut lhs = self.parse_unary(depth)?;
        while matches!(self.peek(), Some(Tok::Caret)) {
            self.bump();
            let rhs = self.parse_unary(depth)?;
            lhs = Expr::Binary {
                op: BinOp::Pow,
                lhs: alloc::boxed::Box::new(lhs),
                rhs: alloc::boxed::Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self, depth: usize) -> Result<Expr, FormulaError> {
        if depth >= MAX_DEPTH {
            return Err(FormulaError::Value);
        }
        match self.peek() {
            Some(Tok::Plus) => {
                self.bump();
                let rhs = self.parse_unary(depth + 1)?;
                Ok(Expr::Unary {
                    op: UnaryOp::Plus,
                    rhs: alloc::boxed::Box::new(rhs),
                })
            }
            Some(Tok::Minus) => {
                self.bump();
                let rhs = self.parse_unary(depth + 1)?;
                Ok(Expr::Unary {
                    op: UnaryOp::Neg,
                    rhs: alloc::boxed::Box::new(rhs),
                })
            }
            _ => {
                let mut expr = self.parse_primary(depth + 1)?;
                while matches!(self.peek(), Some(Tok::Percent)) {
                    self.bump();
                    expr = Expr::Unary {
                        op: UnaryOp::Percent,
                        rhs: alloc::boxed::Box::new(expr),
                    };
                }
                Ok(expr)
            }
        }
    }

    fn parse_primary(&mut self, depth: usize) -> Result<Expr, FormulaError> {
        if depth >= MAX_DEPTH {
            return Err(FormulaError::Value);
        }
        match self.bump() {
            Some(Tok::Num(n)) => Ok(Expr::Lit(CellValue::Num(n))),
            Some(Tok::Str(s)) => Ok(Expr::Lit(CellValue::Text(s))),
            Some(Tok::ErrLit(e)) => Ok(Expr::Lit(CellValue::Err(e))),
            Some(Tok::LParen) => {
                let inner = self.parse_expr(depth)?;
                if !matches!(self.bump(), Some(Tok::RParen)) {
                    return Err(FormulaError::Value);
                }
                Ok(inner)
            }
            Some(Tok::QuotedSheet(sheet_name)) => {
                if !matches!(self.bump(), Some(Tok::Bang)) {
                    return Err(FormulaError::Ref);
                }
                self.parse_ref_after_sheet(Some(sheet_name))
            }
            Some(Tok::Ident(ident)) => {
                // Sheet2!A1 or Sheet2!A1:B5
                if matches!(self.peek(), Some(Tok::Bang)) {
                    self.bump();
                    return self.parse_ref_after_sheet(Some(ident));
                }
                // Function call: NAME(arg1, arg2, ...)
                if matches!(self.peek(), Some(Tok::LParen)) {
                    self.bump();
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Some(Tok::RParen)) {
                        loop {
                            if matches!(self.peek(), Some(Tok::Comma)) {
                                args.push(Expr::Lit(CellValue::Empty));
                            } else {
                                args.push(self.parse_expr(depth)?);
                            }
                            if matches!(self.peek(), Some(Tok::Comma)) {
                                self.bump();
                                if matches!(self.peek(), Some(Tok::RParen)) {
                                    args.push(Expr::Lit(CellValue::Empty));
                                    break;
                                }
                            } else {
                                break;
                            }
                        }
                    }
                    if !matches!(self.bump(), Some(Tok::RParen)) {
                        return Err(FormulaError::Value);
                    }
                    return Ok(Expr::Call {
                        name: ident.to_ascii_uppercase(),
                        args,
                    });
                }
                // Boolean literals
                let up = ident.to_ascii_uppercase();
                if up == "TRUE" {
                    return Ok(Expr::Lit(CellValue::Bool(true)));
                }
                if up == "FALSE" {
                    return Ok(Expr::Lit(CellValue::Bool(false)));
                }
                // Cell reference or range A1 / A1:B5
                let Some(start) = CellAddr::parse_a1(&ident) else {
                    return Err(FormulaError::Name);
                };
                if matches!(self.peek(), Some(Tok::Colon)) {
                    self.bump();
                    if let Some(Tok::Ident(end_id)) = self.bump() {
                        let Some(end) = CellAddr::parse_a1(&end_id) else {
                            return Err(FormulaError::Ref);
                        };
                        return Ok(Expr::RangeRef {
                            sheet: None,
                            start,
                            end,
                        });
                    }
                    return Err(FormulaError::Ref);
                }
                Ok(Expr::CellRef {
                    sheet: None,
                    addr: start,
                })
            }
            _ => Err(FormulaError::Value),
        }
    }

    fn parse_ref_after_sheet(&mut self, sheet: Option<String>) -> Result<Expr, FormulaError> {
        let Some(Tok::Ident(first)) = self.bump() else {
            return Err(FormulaError::Ref);
        };
        let Some(start) = CellAddr::parse_a1(&first) else {
            return Err(FormulaError::Ref);
        };
        if matches!(self.peek(), Some(Tok::Colon)) {
            self.bump();
            // Handle optional duplicate sheet prefix on range end or plain cell ref
            let end_ident = match self.peek() {
                Some(Tok::Ident(_)) if matches!(self.peek_at(1), Some(Tok::Bang)) => {
                    self.bump();
                    self.bump();
                    match self.bump() {
                        Some(Tok::Ident(id)) => id,
                        _ => return Err(FormulaError::Ref),
                    }
                }
                _ => match self.bump() {
                    Some(Tok::Ident(id)) => id,
                    _ => return Err(FormulaError::Ref),
                },
            };
            let Some(end) = CellAddr::parse_a1(&end_ident) else {
                return Err(FormulaError::Ref);
            };
            return Ok(Expr::RangeRef { sheet, start, end });
        }
        Ok(Expr::CellRef { sheet, addr: start })
    }
}

/// Evaluate a formula string (with or without leading `=`).
pub fn eval_formula(formula: &str, ctx: &mut dyn EvalContext) -> CellValue {
    let body = formula.trim().strip_prefix('=').unwrap_or(formula).trim();
    if body.is_empty() {
        return CellValue::Empty;
    }
    let toks = match tokenize(body) {
        Ok(t) => t,
        Err(e) => return CellValue::Err(e),
    };
    if toks.is_empty() {
        return CellValue::Empty;
    }
    let mut parser = Parser { toks, pos: 0 };
    let expr = match parser.parse_expr(0) {
        Ok(e) => e,
        Err(e) => return CellValue::Err(e),
    };
    if parser.pos < parser.toks.len() {
        return CellValue::Err(FormulaError::Value);
    }
    eval_expr(&expr, ctx, 0)
}

fn resolve_sheet_idx(sheet: &Option<String>, ctx: &dyn EvalContext) -> Result<usize, FormulaError> {
    match sheet {
        None => Ok(ctx.current_sheet()),
        Some(name) => ctx.resolve_sheet(name).ok_or(FormulaError::Ref),
    }
}

#[derive(Debug, Clone)]
struct RectRange {
    sheet: usize,
    c0: usize,
    r0: usize,
    c1: usize,
    r1: usize,
}

impl RectRange {
    fn rows(&self) -> usize {
        self.r1 - self.r0 + 1
    }
    fn cols(&self) -> usize {
        self.c1 - self.c0 + 1
    }
    fn cell_count(&self) -> usize {
        self.rows().saturating_mul(self.cols())
    }
}

fn expr_to_range(expr: &Expr, ctx: &dyn EvalContext) -> Result<RectRange, FormulaError> {
    match expr {
        Expr::RangeRef { sheet, start, end } => {
            let s = resolve_sheet_idx(sheet, ctx)?;
            let r = RectRange {
                sheet: s,
                c0: start.col.min(end.col),
                r0: start.row.min(end.row),
                c1: start.col.max(end.col),
                r1: start.row.max(end.row),
            };
            if r.cell_count() > MAX_RANGE_CELLS {
                return Err(FormulaError::Ref);
            }
            Ok(r)
        }
        Expr::CellRef { sheet, addr } => {
            let s = resolve_sheet_idx(sheet, ctx)?;
            Ok(RectRange {
                sheet: s,
                c0: addr.col,
                r0: addr.row,
                c1: addr.col,
                r1: addr.row,
            })
        }
        _ => Err(FormulaError::Value),
    }
}

fn eval_expr(expr: &Expr, ctx: &mut dyn EvalContext, depth: usize) -> CellValue {
    if depth >= MAX_DEPTH {
        return CellValue::Err(FormulaError::Value);
    }
    match expr {
        Expr::Lit(v) => v.clone(),
        Expr::CellRef { sheet, addr } => match resolve_sheet_idx(sheet, ctx) {
            Ok(s) => ctx.eval_cell(s, addr.col, addr.row),
            Err(e) => CellValue::Err(e),
        },
        Expr::RangeRef { .. } => CellValue::Err(FormulaError::Value),
        Expr::Unary { op, rhs } => {
            let v = eval_expr(rhs, ctx, depth + 1);
            match v.as_num() {
                Ok(n) => match op {
                    UnaryOp::Plus => CellValue::Num(clean_zero(n)),
                    UnaryOp::Neg => CellValue::Num(clean_zero(-n)),
                    UnaryOp::Percent => CellValue::Num(clean_zero(n / 100.0)),
                },
                Err(e) => CellValue::Err(e),
            }
        }
        Expr::Binary { op, lhs, rhs } => {
            let lv = eval_expr(lhs, ctx, depth + 1);
            if let CellValue::Err(e) = lv {
                return CellValue::Err(e);
            }
            let rv = eval_expr(rhs, ctx, depth + 1);
            if let CellValue::Err(e) = rv {
                return CellValue::Err(e);
            }
            eval_binary(*op, lv, rv)
        }
        Expr::Call { name, args } => eval_call(name, args, ctx, depth + 1),
    }
}

fn eval_binary(op: BinOp, lv: CellValue, rv: CellValue) -> CellValue {
    match op {
        BinOp::Concat => {
            let mut s = lv.to_plain_string();
            s.push_str(&rv.to_plain_string());
            CellValue::Text(s)
        }
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            let ord = compare_values(&lv, &rv);
            let res = match op {
                BinOp::Eq => ord == 0,
                BinOp::Ne => ord != 0,
                BinOp::Lt => ord < 0,
                BinOp::Le => ord <= 0,
                BinOp::Gt => ord > 0,
                BinOp::Ge => ord >= 0,
                _ => false,
            };
            CellValue::Bool(res)
        }
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Pow => {
            let a = match lv.as_num() {
                Ok(n) => n,
                Err(e) => return CellValue::Err(e),
            };
            let b = match rv.as_num() {
                Ok(n) => n,
                Err(e) => return CellValue::Err(e),
            };
            let res = match op {
                BinOp::Add => a + b,
                BinOp::Sub => a - b,
                BinOp::Mul => a * b,
                BinOp::Div => {
                    if fabs(b) < 1e-15 {
                        return CellValue::Err(FormulaError::Div0);
                    }
                    a / b
                }
                BinOp::Pow => {
                    let p = pow(a, b);
                    if !p.is_finite() {
                        return CellValue::Err(FormulaError::Num);
                    }
                    p
                }
                _ => 0.0,
            };
            if !res.is_finite() {
                CellValue::Err(FormulaError::Num)
            } else {
                CellValue::Num(clean_zero(res))
            }
        }
    }
}

/// Excel comparison order: Number < Text < Bool (Empty coerces to 0 / "" / false against peer).
fn compare_values(a: &CellValue, b: &CellValue) -> i32 {
    match (a, b) {
        (CellValue::Empty, CellValue::Empty) => 0,
        (CellValue::Empty, CellValue::Num(y)) => cmp_f64(0.0, *y),
        (CellValue::Num(x), CellValue::Empty) => cmp_f64(*x, 0.0),
        (CellValue::Empty, CellValue::Text(y)) => "".cmp(y.as_str()) as i32,
        (CellValue::Text(x), CellValue::Empty) => x.as_str().cmp("") as i32,
        (CellValue::Empty, CellValue::Bool(y)) => false.cmp(y) as i32,
        (CellValue::Bool(x), CellValue::Empty) => x.cmp(&false) as i32,
        (CellValue::Num(x), CellValue::Num(y)) => cmp_f64(*x, *y),
        (CellValue::Text(x), CellValue::Text(y)) => {
            x.to_lowercase().cmp(&y.to_lowercase()) as i32
        }
        (CellValue::Bool(x), CellValue::Bool(y)) => x.cmp(y) as i32,
        (CellValue::Num(_), _) => -1,
        (_, CellValue::Num(_)) => 1,
        (CellValue::Text(_), CellValue::Bool(_)) => -1,
        (CellValue::Bool(_), CellValue::Text(_)) => 1,
        _ => 0,
    }
}

fn cmp_f64(a: f64, b: f64) -> i32 {
    if fabs(a - b) <= 1e-11 {
        0
    } else if a < b {
        -1
    } else {
        1
    }
}

/// Collect values from arguments (expanding ranges); `skip_range_non_numeric` matches Excel `SUM`/`AVERAGE`.
fn collect_numbers(
    args: &[Expr],
    ctx: &mut dyn EvalContext,
    depth: usize,
) -> Result<Vec<f64>, FormulaError> {
    let mut nums = Vec::new();
    for arg in args {
        match arg {
            Expr::RangeRef { .. } => {
                let r = expr_to_range(arg, ctx)?;
                for row in r.r0..=r.r1 {
                    for col in r.c0..=r.c1 {
                        match ctx.eval_cell(r.sheet, col, row) {
                            CellValue::Num(n) => nums.push(n),
                            CellValue::Err(e) => return Err(e),
                            _ => {}
                        }
                    }
                }
            }
            _ => {
                let v = eval_expr(arg, ctx, depth);
                match v {
                    CellValue::Num(n) => nums.push(n),
                    CellValue::Bool(b) => nums.push(if b { 1.0 } else { 0.0 }),
                    CellValue::Text(ref s) => {
                        if let Some(n) = parse_num_loose(s) {
                            nums.push(n);
                        } else if !matches!(arg, Expr::CellRef { .. }) {
                            return Err(FormulaError::Value);
                        }
                    }
                    CellValue::Empty => {}
                    CellValue::Err(e) => return Err(e),
                }
            }
        }
    }
    Ok(nums)
}

fn collect_all_values(
    args: &[Expr],
    ctx: &mut dyn EvalContext,
    depth: usize,
) -> Result<Vec<CellValue>, FormulaError> {
    let mut vals = Vec::new();
    for arg in args {
        match arg {
            Expr::RangeRef { .. } => {
                let r = expr_to_range(arg, ctx)?;
                for row in r.r0..=r.r1 {
                    for col in r.c0..=r.c1 {
                        vals.push(ctx.eval_cell(r.sheet, col, row));
                    }
                }
            }
            _ => vals.push(eval_expr(arg, ctx, depth)),
        }
    }
    Ok(vals)
}

/// Wildcard matching (`*` any seq, `?` any single char), case-insensitive.
fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_p = Some(pi);
            star_t = ti;
            pi += 1;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn matches_criteria(cell: &CellValue, crit: &CellValue) -> bool {
    if matches!(cell, CellValue::Err(_)) {
        return false;
    }
    match crit {
        CellValue::Num(target) => match cell {
            CellValue::Num(n) => cmp_f64(*n, *target) == 0,
            _ => false,
        },
        CellValue::Bool(tb) => matches!(cell, CellValue::Bool(cb) if cb == tb),
        CellValue::Empty => cell.is_empty(),
        CellValue::Err(_) => false,
        CellValue::Text(raw) => {
            let s = raw.trim();
            if let Some(rest) = s.strip_prefix(">=") {
                return crit_cmp_num(cell, rest, |c| c >= 0);
            }
            if let Some(rest) = s.strip_prefix("<=") {
                return crit_cmp_num(cell, rest, |c| c <= 0);
            }
            if let Some(rest) = s.strip_prefix("<>") {
                if let Some(tn) = parse_num_loose(rest) {
                    return match cell {
                        CellValue::Num(cn) => cmp_f64(*cn, tn) != 0,
                        _ => true,
                    };
                }
                return !wildcard_match(rest, &cell.to_plain_string());
            }
            if let Some(rest) = s.strip_prefix('>') {
                return crit_cmp_num(cell, rest, |c| c > 0);
            }
            if let Some(rest) = s.strip_prefix('<') {
                return crit_cmp_num(cell, rest, |c| c < 0);
            }
            if let Some(rest) = s.strip_prefix('=') {
                if rest.is_empty() {
                    return cell.is_empty();
                }
                if let Some(tn) = parse_num_loose(rest) {
                    return matches!(cell, CellValue::Num(cn) if cmp_f64(*cn, tn) == 0);
                }
                return wildcard_match(rest, &cell.to_plain_string());
            }
            if let Some(tn) = parse_num_loose(s) {
                if let CellValue::Num(cn) = cell {
                    return cmp_f64(*cn, tn) == 0;
                }
            }
            wildcard_match(s, &cell.to_plain_string())
        }
    }
}

fn crit_cmp_num(cell: &CellValue, num_str: &str, pred: impl Fn(i32) -> bool) -> bool {
    let Some(target) = parse_num_loose(num_str) else {
        return false;
    };
    match cell {
        CellValue::Num(cn) => pred(cmp_f64(*cn, target)),
        _ => false,
    }
}

fn eval_call(name: &str, args: &[Expr], ctx: &mut dyn EvalContext, depth: usize) -> CellValue {
    if depth >= MAX_DEPTH {
        return CellValue::Err(FormulaError::Value);
    }

    // Helper closures for common arg extraction
    let need_num = |idx: usize, ctx: &mut dyn EvalContext| -> Result<f64, FormulaError> {
        let e = args.get(idx).ok_or(FormulaError::Value)?;
        eval_expr(e, ctx, depth).as_num()
    };
    let opt_num =
        |idx: usize, default: f64, ctx: &mut dyn EvalContext| -> Result<f64, FormulaError> {
            match args.get(idx) {
                None => Ok(default),
                Some(Expr::Lit(CellValue::Empty)) => Ok(default),
                Some(e) => {
                    let v = eval_expr(e, ctx, depth);
                    if v.is_empty() {
                        Ok(default)
                    } else {
                        v.as_num()
                    }
                }
            }
        };
    let need_str = |idx: usize, ctx: &mut dyn EvalContext| -> Result<String, FormulaError> {
        let e = args.get(idx).ok_or(FormulaError::Value)?;
        match eval_expr(e, ctx, depth) {
            CellValue::Err(er) => Err(er),
            v => Ok(v.to_plain_string()),
        }
    };

    match name {
        // ============================================================
        // 1. MATH & TRIG (22 functions)
        // ============================================================
        "SUM" => match collect_numbers(args, ctx, depth) {
            Ok(ns) => CellValue::Num(clean_zero(ns.into_iter().sum())),
            Err(e) => CellValue::Err(e),
        },
        "ABS" => match need_num(0, ctx) {
            Ok(n) => CellValue::Num(clean_zero(fabs(n))),
            Err(e) => CellValue::Err(e),
        },
        "ROUND" => match (need_num(0, ctx), opt_num(1, 0.0, ctx)) {
            (Ok(n), Ok(d)) => {
                let factor = pow(10.0, trunc(d));
                if !factor.is_finite() || factor == 0.0 {
                    CellValue::Err(FormulaError::Num)
                } else {
                    CellValue::Num(clean_zero(round(n * factor) / factor))
                }
            }
            (Err(e), _) | (_, Err(e)) => CellValue::Err(e),
        },
        "ROUNDUP" => match (need_num(0, ctx), opt_num(1, 0.0, ctx)) {
            (Ok(n), Ok(d)) => {
                let factor = pow(10.0, trunc(d));
                let r = if n >= 0.0 {
                    ceil(n * factor) / factor
                } else {
                    floor(n * factor) / factor
                };
                CellValue::Num(clean_zero(r))
            }
            (Err(e), _) | (_, Err(e)) => CellValue::Err(e),
        },
        "ROUNDDOWN" | "TRUNC" => match (need_num(0, ctx), opt_num(1, 0.0, ctx)) {
            (Ok(n), Ok(d)) => {
                let factor = pow(10.0, trunc(d));
                CellValue::Num(clean_zero(trunc(n * factor) / factor))
            }
            (Err(e), _) | (_, Err(e)) => CellValue::Err(e),
        },
        "INT" => match need_num(0, ctx) {
            Ok(n) => CellValue::Num(clean_zero(floor(n))),
            Err(e) => CellValue::Err(e),
        },
        "MOD" => match (need_num(0, ctx), need_num(1, ctx)) {
            (Ok(n), Ok(d)) => {
                if fabs(d) < 1e-15 {
                    CellValue::Err(FormulaError::Div0)
                } else {
                    // Excel MOD preserves divisor sign: n - d * floor(n / d)
                    CellValue::Num(clean_zero(n - d * floor(n / d)))
                }
            }
            (Err(e), _) | (_, Err(e)) => CellValue::Err(e),
        },
        "POWER" => match (need_num(0, ctx), need_num(1, ctx)) {
            (Ok(a), Ok(b)) => {
                let r = pow(a, b);
                if r.is_finite() {
                    CellValue::Num(clean_zero(r))
                } else {
                    CellValue::Err(FormulaError::Num)
                }
            }
            (Err(e), _) | (_, Err(e)) => CellValue::Err(e),
        },
        "SQRT" => match need_num(0, ctx) {
            Ok(n) if n < 0.0 => CellValue::Err(FormulaError::Num),
            Ok(n) => CellValue::Num(clean_zero(sqrt(n))),
            Err(e) => CellValue::Err(e),
        },
        "PRODUCT" => match collect_numbers(args, ctx, depth) {
            Ok(ns) => {
                if ns.is_empty() {
                    CellValue::Num(0.0)
                } else {
                    let prod = ns.into_iter().fold(1.0, |acc, x| acc * x);
                    CellValue::Num(clean_zero(prod))
                }
            }
            Err(e) => CellValue::Err(e),
        },
        "FLOOR" | "FLOOR.MATH" => match (need_num(0, ctx), opt_num(1, 1.0, ctx)) {
            (Ok(n), Ok(sig)) => {
                if fabs(sig) < 1e-15 {
                    CellValue::Err(FormulaError::Div0)
                } else {
                    CellValue::Num(clean_zero(floor(n / sig) * sig))
                }
            }
            (Err(e), _) | (_, Err(e)) => CellValue::Err(e),
        },
        "CEILING" | "CEILING.MATH" => match (need_num(0, ctx), opt_num(1, 1.0, ctx)) {
            (Ok(n), Ok(sig)) => {
                if fabs(sig) < 1e-15 {
                    CellValue::Err(FormulaError::Div0)
                } else {
                    CellValue::Num(clean_zero(ceil(n / sig) * sig))
                }
            }
            (Err(e), _) | (_, Err(e)) => CellValue::Err(e),
        },
        "EXP" => match need_num(0, ctx) {
            Ok(n) => {
                let r = exp(n);
                if r.is_finite() {
                    CellValue::Num(clean_zero(r))
                } else {
                    CellValue::Err(FormulaError::Num)
                }
            }
            Err(e) => CellValue::Err(e),
        },
        "LN" => match need_num(0, ctx) {
            Ok(n) if n <= 0.0 => CellValue::Err(FormulaError::Num),
            Ok(n) => CellValue::Num(clean_zero(log(n))),
            Err(e) => CellValue::Err(e),
        },
        "LOG" => match (need_num(0, ctx), opt_num(1, 10.0, ctx)) {
            (Ok(n), Ok(base)) if n <= 0.0 || base <= 0.0 || fabs(base - 1.0) < 1e-15 => {
                CellValue::Err(FormulaError::Num)
            }
            (Ok(n), Ok(base)) => CellValue::Num(clean_zero(log(n) / log(base))),
            (Err(e), _) | (_, Err(e)) => CellValue::Err(e),
        },
        "LOG10" => match need_num(0, ctx) {
            Ok(n) if n <= 0.0 => CellValue::Err(FormulaError::Num),
            Ok(n) => CellValue::Num(clean_zero(log10(n))),
            Err(e) => CellValue::Err(e),
        },
        "PI" => CellValue::Num(core::f64::consts::PI),
        "SIN" => match need_num(0, ctx) {
            Ok(n) => CellValue::Num(clean_zero(sin(n))),
            Err(e) => CellValue::Err(e),
        },
        "COS" => match need_num(0, ctx) {
            Ok(n) => CellValue::Num(clean_zero(cos(n))),
            Err(e) => CellValue::Err(e),
        },
        "TAN" => match need_num(0, ctx) {
            Ok(n) => CellValue::Num(clean_zero(tan(n))),
            Err(e) => CellValue::Err(e),
        },
        "SIGN" => match need_num(0, ctx) {
            Ok(n) => {
                let s = if n > 0.0 {
                    1.0
                } else if n < 0.0 {
                    -1.0
                } else {
                    0.0
                };
                CellValue::Num(s)
            }
            Err(e) => CellValue::Err(e),
        },

        // ============================================================
        // 2. STATISTICAL (10+ functions)
        // ============================================================
        "AVERAGE" | "AVG" => match collect_numbers(args, ctx, depth) {
            Ok(ns) if ns.is_empty() => CellValue::Err(FormulaError::Div0),
            Ok(ns) => {
                let sum: f64 = ns.iter().sum();
                CellValue::Num(clean_zero(sum / ns.len() as f64))
            }
            Err(e) => CellValue::Err(e),
        },
        "MIN" => match collect_numbers(args, ctx, depth) {
            Ok(ns) => {
                let m = ns.into_iter().fold(None, |acc: Option<f64>, x| {
                    Some(match acc {
                        Some(a) if a < x => a,
                        _ => x,
                    })
                });
                CellValue::Num(clean_zero(m.unwrap_or(0.0)))
            }
            Err(e) => CellValue::Err(e),
        },
        "MAX" => match collect_numbers(args, ctx, depth) {
            Ok(ns) => {
                let m = ns.into_iter().fold(None, |acc: Option<f64>, x| {
                    Some(match acc {
                        Some(a) if a > x => a,
                        _ => x,
                    })
                });
                CellValue::Num(clean_zero(m.unwrap_or(0.0)))
            }
            Err(e) => CellValue::Err(e),
        },
        "COUNT" => match collect_numbers(args, ctx, depth) {
            Ok(ns) => CellValue::Num(ns.len() as f64),
            Err(_) => {
                // Excel COUNT ignores non-numeric values in cells/args
                let mut cnt = 0usize;
                for arg in args {
                    if let Ok(vals) = collect_all_values(core::slice::from_ref(arg), ctx, depth) {
                        for v in vals {
                            if matches!(v, CellValue::Num(_)) {
                                cnt += 1;
                            }
                        }
                    }
                }
                CellValue::Num(cnt as f64)
            }
        },
        "COUNTA" => match collect_all_values(args, ctx, depth) {
            Ok(vals) => {
                let cnt = vals.iter().filter(|v| !v.is_empty()).count();
                CellValue::Num(cnt as f64)
            }
            Err(e) => CellValue::Err(e),
        },
        "COUNTBLANK" => match collect_all_values(args, ctx, depth) {
            Ok(vals) => {
                let cnt = vals
                    .iter()
                    .filter(|v| matches!(v, CellValue::Empty) || matches!(v, CellValue::Text(s) if s.is_empty()))
                    .count();
                CellValue::Num(cnt as f64)
            }
            Err(e) => CellValue::Err(e),
        },
        "MEDIAN" => match collect_numbers(args, ctx, depth) {
            Ok(mut ns) if !ns.is_empty() => {
                ns.sort_by(|a, b| a.partial_cmp(b).unwrap_or(core::cmp::Ordering::Equal));
                let mid = ns.len() / 2;
                let med = if ns.len() % 2 == 1 {
                    ns[mid]
                } else {
                    (ns[mid - 1] + ns[mid]) / 2.0
                };
                CellValue::Num(clean_zero(med))
            }
            Ok(_) => CellValue::Err(FormulaError::Num),
            Err(e) => CellValue::Err(e),
        },
        "VAR" | "VAR.S" | "STDEV" | "STDEV.S" | "VARP" | "VAR.P" | "STDEVP" | "STDEV.P" => {
            let pop = matches!(name, "VARP" | "VAR.P" | "STDEVP" | "STDEV.P");
            let is_std = name.starts_with("STDEV");
            match collect_numbers(args, ctx, depth) {
                Ok(ns) => {
                    let min_n = if pop { 1 } else { 2 };
                    if ns.len() < min_n {
                        return CellValue::Err(FormulaError::Div0);
                    }
                    let mean = ns.iter().sum::<f64>() / ns.len() as f64;
                    let sum_sq: f64 = ns.iter().map(|&x| (x - mean) * (x - mean)).sum();
                    let denom = if pop { ns.len() } else { ns.len() - 1 } as f64;
                    let var = sum_sq / denom;
                    let res = if is_std { sqrt(var) } else { var };
                    CellValue::Num(clean_zero(res))
                }
                Err(e) => CellValue::Err(e),
            }
        }
        "SUMPRODUCT" => {
            if args.is_empty() {
                return CellValue::Err(FormulaError::Value);
            }
            let mut arrays: Vec<Vec<f64>> = Vec::with_capacity(args.len());
            for arg in args {
                match collect_all_values(core::slice::from_ref(arg), ctx, depth) {
                    Ok(vals) => {
                        let mut nums = Vec::with_capacity(vals.len());
                        for v in vals {
                            match v {
                                CellValue::Num(n) => nums.push(n),
                                CellValue::Bool(b) => nums.push(if b { 1.0 } else { 0.0 }),
                                CellValue::Err(e) => return CellValue::Err(e),
                                _ => nums.push(0.0),
                            }
                        }
                        arrays.push(nums);
                    }
                    Err(e) => return CellValue::Err(e),
                }
            }
            let len = arrays[0].len();
            if arrays.iter().any(|a| a.len() != len) {
                return CellValue::Err(FormulaError::Value);
            }
            let mut total = 0.0;
            for i in 0..len {
                let mut prod = 1.0;
                for a in &arrays {
                    prod *= a[i];
                }
                total += prod;
            }
            CellValue::Num(clean_zero(total))
        }

        // ============================================================
        // 3. CONDITIONAL, LOGICAL & INFO (15+ functions)
        // ============================================================
        "SUMIF" | "AVERAGEIF" => {
            if args.len() < 2 {
                return CellValue::Err(FormulaError::Value);
            }
            let range = match expr_to_range(&args[0], ctx) {
                Ok(r) => r,
                Err(e) => return CellValue::Err(e),
            };
            let crit = eval_expr(&args[1], ctx, depth);
            let sum_range = if let Some(sr_expr) = args.get(2) {
                match expr_to_range(sr_expr, ctx) {
                    Ok(r) => r,
                    Err(e) => return CellValue::Err(e),
                }
            } else {
                range.clone()
            };
            let mut sum = 0.0;
            let mut cnt = 0usize;
            for dr in 0..range.rows() {
                for dc in 0..range.cols() {
                    let cv = ctx.eval_cell(range.sheet, range.c0 + dc, range.r0 + dr);
                    if matches_criteria(&cv, &crit) {
                        let sv = ctx.eval_cell(sum_range.sheet, sum_range.c0 + dc, sum_range.r0 + dr);
                        if let CellValue::Num(n) = sv {
                            sum += n;
                            cnt += 1;
                        }
                    }
                }
            }
            if name == "AVERAGEIF" {
                if cnt == 0 {
                    CellValue::Err(FormulaError::Div0)
                } else {
                    CellValue::Num(clean_zero(sum / cnt as f64))
                }
            } else {
                CellValue::Num(clean_zero(sum))
            }
        }
        "COUNTIF" => {
            if args.len() < 2 {
                return CellValue::Err(FormulaError::Value);
            }
            let range = match expr_to_range(&args[0], ctx) {
                Ok(r) => r,
                Err(e) => return CellValue::Err(e),
            };
            let crit = eval_expr(&args[1], ctx, depth);
            let mut cnt = 0usize;
            for r in range.r0..=range.r1 {
                for c in range.c0..=range.c1 {
                    let cv = ctx.eval_cell(range.sheet, c, r);
                    if matches_criteria(&cv, &crit) {
                        cnt += 1;
                    }
                }
            }
            CellValue::Num(cnt as f64)
        }
        "IF" => {
            if args.len() < 2 {
                return CellValue::Err(FormulaError::Value);
            }
            let cond = eval_expr(&args[0], ctx, depth);
            match cond.as_bool() {
                Ok(true) => eval_expr(&args[1], ctx, depth),
                Ok(false) => {
                    if let Some(f_expr) = args.get(2) {
                        eval_expr(f_expr, ctx, depth)
                    } else {
                        CellValue::Bool(false)
                    }
                }
                Err(e) => CellValue::Err(e),
            }
        }
        "IFS" => {
            if args.len() < 2 || args.len() % 2 != 0 {
                return CellValue::Err(FormulaError::Value);
            }
            let mut i = 0;
            while i + 1 < args.len() {
                let cond = eval_expr(&args[i], ctx, depth);
                match cond.as_bool() {
                    Ok(true) => return eval_expr(&args[i + 1], ctx, depth),
                    Ok(false) => i += 2,
                    Err(e) => return CellValue::Err(e),
                }
            }
            CellValue::Err(FormulaError::Na)
        }
        "IFERROR" => {
            if args.len() < 2 {
                return CellValue::Err(FormulaError::Value);
            }
            let v = eval_expr(&args[0], ctx, depth);
            if v.is_err() {
                eval_expr(&args[1], ctx, depth)
            } else {
                v
            }
        }
        "IFNA" => {
            if args.len() < 2 {
                return CellValue::Err(FormulaError::Value);
            }
            let v = eval_expr(&args[0], ctx, depth);
            if matches!(v, CellValue::Err(FormulaError::Na)) {
                eval_expr(&args[1], ctx, depth)
            } else {
                v
            }
        }
        "AND" | "OR" | "XOR" => match collect_all_values(args, ctx, depth) {
            Ok(vals) => {
                let mut bools = Vec::new();
                for v in vals {
                    match v {
                        CellValue::Bool(b) => bools.push(b),
                        CellValue::Num(n) => bools.push(fabs(n) > 0.0),
                        CellValue::Err(e) => return CellValue::Err(e),
                        _ => {}
                    }
                }
                if bools.is_empty() {
                    return CellValue::Err(FormulaError::Value);
                }
                let res = match name {
                    "AND" => bools.iter().all(|&b| b),
                    "OR" => bools.iter().any(|&b| b),
                    _ => bools.iter().filter(|&&b| b).count() % 2 == 1,
                };
                CellValue::Bool(res)
            }
            Err(e) => CellValue::Err(e),
        },
        "NOT" => {
            let Some(e) = args.first() else {
                return CellValue::Err(FormulaError::Value);
            };
            match eval_expr(e, ctx, depth).as_bool() {
                Ok(b) => CellValue::Bool(!b),
                Err(er) => CellValue::Err(er),
            }
        }
        "ISBLANK" => {
            let Some(e) = args.first() else {
                return CellValue::Err(FormulaError::Value);
            };
            CellValue::Bool(eval_expr(e, ctx, depth).is_empty())
        }
        "ISNUMBER" => {
            let Some(e) = args.first() else {
                return CellValue::Err(FormulaError::Value);
            };
            CellValue::Bool(matches!(eval_expr(e, ctx, depth), CellValue::Num(_)))
        }
        "ISTEXT" => {
            let Some(e) = args.first() else {
                return CellValue::Err(FormulaError::Value);
            };
            CellValue::Bool(matches!(eval_expr(e, ctx, depth), CellValue::Text(_)))
        }
        "ISERROR" => {
            let Some(e) = args.first() else {
                return CellValue::Err(FormulaError::Value);
            };
            CellValue::Bool(eval_expr(e, ctx, depth).is_err())
        }
        "ISNA" => {
            let Some(e) = args.first() else {
                return CellValue::Err(FormulaError::Value);
            };
            CellValue::Bool(matches!(
                eval_expr(e, ctx, depth),
                CellValue::Err(FormulaError::Na)
            ))
        }

        // ============================================================
        // 4. LOOKUP & REFERENCE (5 functions)
        // ============================================================
        "VLOOKUP" => {
            if args.len() < 3 {
                return CellValue::Err(FormulaError::Value);
            }
            let key = eval_expr(&args[0], ctx, depth);
            if let CellValue::Err(e) = key {
                return CellValue::Err(e);
            }
            let table = match expr_to_range(&args[1], ctx) {
                Ok(r) => r,
                Err(e) => return CellValue::Err(e),
            };
            let col_idx = match need_num(2, ctx) {
                Ok(n) => trunc(n) as isize,
                Err(e) => return CellValue::Err(e),
            };
            if col_idx < 1 || (col_idx as usize) > table.cols() {
                return CellValue::Err(FormulaError::Ref);
            }
            let approx = match args.get(3) {
                None => true,
                Some(e) => match eval_expr(e, ctx, depth).as_bool() {
                    Ok(b) => b,
                    Err(er) => return CellValue::Err(er),
                },
            };
            let target_col = table.c0 + (col_idx as usize - 1);
            if !approx {
                for r in table.r0..=table.r1 {
                    let cv = ctx.eval_cell(table.sheet, table.c0, r);
                    if compare_values(&cv, &key) == 0 {
                        return ctx.eval_cell(table.sheet, target_col, r);
                    }
                }
                CellValue::Err(FormulaError::Na)
            } else {
                let mut best_row = None;
                for r in table.r0..=table.r1 {
                    let cv = ctx.eval_cell(table.sheet, table.c0, r);
                    let cmp = compare_values(&cv, &key);
                    if cmp <= 0 {
                        best_row = Some(r);
                    } else {
                        break;
                    }
                }
                match best_row {
                    Some(r) => ctx.eval_cell(table.sheet, target_col, r),
                    None => CellValue::Err(FormulaError::Na),
                }
            }
        }
        "HLOOKUP" => {
            if args.len() < 3 {
                return CellValue::Err(FormulaError::Value);
            }
            let key = eval_expr(&args[0], ctx, depth);
            if let CellValue::Err(e) = key {
                return CellValue::Err(e);
            }
            let table = match expr_to_range(&args[1], ctx) {
                Ok(r) => r,
                Err(e) => return CellValue::Err(e),
            };
            let row_idx = match need_num(2, ctx) {
                Ok(n) => trunc(n) as isize,
                Err(e) => return CellValue::Err(e),
            };
            if row_idx < 1 || (row_idx as usize) > table.rows() {
                return CellValue::Err(FormulaError::Ref);
            }
            let approx = match args.get(3) {
                None => true,
                Some(e) => match eval_expr(e, ctx, depth).as_bool() {
                    Ok(b) => b,
                    Err(er) => return CellValue::Err(er),
                },
            };
            let target_row = table.r0 + (row_idx as usize - 1);
            if !approx {
                for c in table.c0..=table.c1 {
                    let cv = ctx.eval_cell(table.sheet, c, table.r0);
                    if compare_values(&cv, &key) == 0 {
                        return ctx.eval_cell(table.sheet, c, target_row);
                    }
                }
                CellValue::Err(FormulaError::Na)
            } else {
                let mut best_col = None;
                for c in table.c0..=table.c1 {
                    let cv = ctx.eval_cell(table.sheet, c, table.r0);
                    if compare_values(&cv, &key) <= 0 {
                        best_col = Some(c);
                    } else {
                        break;
                    }
                }
                match best_col {
                    Some(c) => ctx.eval_cell(table.sheet, c, target_row),
                    None => CellValue::Err(FormulaError::Na),
                }
            }
        }
        "INDEX" => {
            if args.len() < 2 {
                return CellValue::Err(FormulaError::Value);
            }
            let range = match expr_to_range(&args[0], ctx) {
                Ok(r) => r,
                Err(e) => return CellValue::Err(e),
            };
            let r_num = match need_num(1, ctx) {
                Ok(n) => trunc(n) as isize,
                Err(e) => return CellValue::Err(e),
            };
            let c_num = match opt_num(2, 1.0, ctx) {
                Ok(n) => trunc(n) as isize,
                Err(e) => return CellValue::Err(e),
            };
            // Support 1D horizontal range with single index argument INDEX(A1:E1, 3)
            let (rr, cc) = if args.len() == 2 && range.rows() == 1 && range.cols() > 1 {
                (1isize, r_num)
            } else {
                (r_num, c_num)
            };
            if rr < 1 || (rr as usize) > range.rows() || cc < 1 || (cc as usize) > range.cols() {
                return CellValue::Err(FormulaError::Ref);
            }
            ctx.eval_cell(
                range.sheet,
                range.c0 + (cc as usize - 1),
                range.r0 + (rr as usize - 1),
            )
        }
        "MATCH" => {
            if args.len() < 2 {
                return CellValue::Err(FormulaError::Value);
            }
            let key = eval_expr(&args[0], ctx, depth);
            if let CellValue::Err(e) = key {
                return CellValue::Err(e);
            }
            let range = match expr_to_range(&args[1], ctx) {
                Ok(r) => r,
                Err(e) => return CellValue::Err(e),
            };
            let mtype = match opt_num(2, 1.0, ctx) {
                Ok(n) => trunc(n) as i32,
                Err(e) => return CellValue::Err(e),
            };
            // Flatten 1D row or column range
            let mut items = Vec::new();
            if range.cols() == 1 {
                for r in range.r0..=range.r1 {
                    items.push(ctx.eval_cell(range.sheet, range.c0, r));
                }
            } else if range.rows() == 1 {
                for c in range.c0..=range.c1 {
                    items.push(ctx.eval_cell(range.sheet, c, range.r0));
                }
            } else {
                return CellValue::Err(FormulaError::Na);
            }
            if mtype == 0 {
                for (idx, it) in items.iter().enumerate() {
                    if compare_values(it, &key) == 0 {
                        return CellValue::Num((idx + 1) as f64);
                    }
                }
                CellValue::Err(FormulaError::Na)
            } else if mtype > 0 {
                let mut best = None;
                for (idx, it) in items.iter().enumerate() {
                    if compare_values(it, &key) <= 0 {
                        best = Some(idx + 1);
                    } else {
                        break;
                    }
                }
                match best {
                    Some(i) => CellValue::Num(i as f64),
                    None => CellValue::Err(FormulaError::Na),
                }
            } else {
                let mut best = None;
                for (idx, it) in items.iter().enumerate() {
                    if compare_values(it, &key) >= 0 {
                        best = Some(idx + 1);
                    } else {
                        break;
                    }
                }
                match best {
                    Some(i) => CellValue::Num(i as f64),
                    None => CellValue::Err(FormulaError::Na),
                }
            }
        }
        "CHOOSE" => {
            if args.len() < 2 {
                return CellValue::Err(FormulaError::Value);
            }
            let idx = match need_num(0, ctx) {
                Ok(n) => trunc(n) as isize,
                Err(e) => return CellValue::Err(e),
            };
            if idx < 1 || (idx as usize) >= args.len() {
                return CellValue::Err(FormulaError::Value);
            }
            eval_expr(&args[idx as usize], ctx, depth)
        }

        // ============================================================
        // 5. TEXT (14 functions)
        // ============================================================
        "CONCAT" | "CONCATENATE" => match collect_all_values(args, ctx, depth) {
            Ok(vals) => {
                let mut out = String::new();
                for v in vals {
                    if let CellValue::Err(e) = v {
                        return CellValue::Err(e);
                    }
                    out.push_str(&v.to_plain_string());
                }
                CellValue::Text(out)
            }
            Err(e) => CellValue::Err(e),
        },
        "LEN" => match need_str(0, ctx) {
            Ok(s) => CellValue::Num(s.chars().count() as f64),
            Err(e) => CellValue::Err(e),
        },
        "LEFT" => match (need_str(0, ctx), opt_num(1, 1.0, ctx)) {
            (Ok(s), Ok(n)) => {
                if n < 0.0 {
                    return CellValue::Err(FormulaError::Value);
                }
                let take = trunc(n) as usize;
                CellValue::Text(s.chars().take(take).collect())
            }
            (Err(e), _) | (_, Err(e)) => CellValue::Err(e),
        },
        "RIGHT" => match (need_str(0, ctx), opt_num(1, 1.0, ctx)) {
            (Ok(s), Ok(n)) => {
                if n < 0.0 {
                    return CellValue::Err(FormulaError::Value);
                }
                let chars: Vec<char> = s.chars().collect();
                let take = (trunc(n) as usize).min(chars.len());
                CellValue::Text(chars[chars.len() - take..].iter().collect())
            }
            (Err(e), _) | (_, Err(e)) => CellValue::Err(e),
        },
        "MID" => match (need_str(0, ctx), need_num(1, ctx), need_num(2, ctx)) {
            (Ok(s), Ok(start), Ok(count)) => {
                if start < 1.0 || count < 0.0 {
                    return CellValue::Err(FormulaError::Value);
                }
                let skip = (trunc(start) as usize).saturating_sub(1);
                let take = trunc(count) as usize;
                CellValue::Text(s.chars().skip(skip).take(take).collect())
            }
            (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => CellValue::Err(e),
        },
        "UPPER" => match need_str(0, ctx) {
            Ok(s) => CellValue::Text(s.to_uppercase()),
            Err(e) => CellValue::Err(e),
        },
        "LOWER" => match need_str(0, ctx) {
            Ok(s) => CellValue::Text(s.to_lowercase()),
            Err(e) => CellValue::Err(e),
        },
        "TRIM" => match need_str(0, ctx) {
            Ok(s) => {
                let parts: Vec<&str> = s.split_whitespace().collect();
                CellValue::Text(parts.join(" "))
            }
            Err(e) => CellValue::Err(e),
        },
        "FIND" => match (need_str(0, ctx), need_str(1, ctx), opt_num(2, 1.0, ctx)) {
            (Ok(needle), Ok(hay), Ok(start)) => {
                if start < 1.0 {
                    return CellValue::Err(FormulaError::Value);
                }
                let hay_chars: Vec<char> = hay.chars().collect();
                let ned_chars: Vec<char> = needle.chars().collect();
                let s0 = (trunc(start) as usize).saturating_sub(1);
                if s0 > hay_chars.len() {
                    return CellValue::Err(FormulaError::Value);
                }
                if ned_chars.is_empty() {
                    return CellValue::Num((s0 + 1) as f64);
                }
                if hay_chars.len() >= ned_chars.len() {
                    for pos in s0..=(hay_chars.len() - ned_chars.len()) {
                        if hay_chars[pos..pos + ned_chars.len()] == ned_chars[..] {
                            return CellValue::Num((pos + 1) as f64);
                        }
                    }
                }
                CellValue::Err(FormulaError::Value)
            }
            (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => CellValue::Err(e),
        },
        "SEARCH" => match (need_str(0, ctx), need_str(1, ctx), opt_num(2, 1.0, ctx)) {
            (Ok(needle), Ok(hay), Ok(start)) => {
                if start < 1.0 {
                    return CellValue::Err(FormulaError::Value);
                }
                let hay_chars: Vec<char> = hay.to_lowercase().chars().collect();
                let ned_chars: Vec<char> = needle.to_lowercase().chars().collect();
                let s0 = (trunc(start) as usize).saturating_sub(1);
                if s0 > hay_chars.len() {
                    return CellValue::Err(FormulaError::Value);
                }
                if ned_chars.is_empty() {
                    return CellValue::Num((s0 + 1) as f64);
                }
                // Support ? and * wildcards in SEARCH, or simple case-insensitive substring
                if needle.contains('*') || needle.contains('?') {
                    for pos in s0..hay_chars.len() {
                        for end in pos..=hay_chars.len() {
                            let sub: String = hay_chars[pos..end].iter().collect();
                            if wildcard_match(&needle, &sub) {
                                return CellValue::Num((pos + 1) as f64);
                            }
                        }
                    }
                } else if hay_chars.len() >= ned_chars.len() {
                    for pos in s0..=(hay_chars.len() - ned_chars.len()) {
                        if hay_chars[pos..pos + ned_chars.len()] == ned_chars[..] {
                            return CellValue::Num((pos + 1) as f64);
                        }
                    }
                }
                CellValue::Err(FormulaError::Value)
            }
            (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => CellValue::Err(e),
        },
        "SUBSTITUTE" => match (need_str(0, ctx), need_str(1, ctx), need_str(2, ctx)) {
            (Ok(text), Ok(old), Ok(new)) => {
                if old.is_empty() {
                    return CellValue::Text(text);
                }
                if args.len() >= 4 {
                    let inst = match need_num(3, ctx) {
                        Ok(n) if n >= 1.0 => trunc(n) as usize,
                        Ok(_) => return CellValue::Err(FormulaError::Value),
                        Err(e) => return CellValue::Err(e),
                    };
                    let mut out = String::new();
                    let mut rest = text.as_str();
                    let mut count = 0usize;
                    while let Some(idx) = rest.find(&old) {
                        count += 1;
                        out.push_str(&rest[..idx]);
                        if count == inst {
                            out.push_str(&new);
                            out.push_str(&rest[idx + old.len()..]);
                            return CellValue::Text(out);
                        } else {
                            out.push_str(&old);
                            rest = &rest[idx + old.len()..];
                        }
                    }
                    out.push_str(rest);
                    CellValue::Text(out)
                } else {
                    CellValue::Text(text.replace(&old, &new))
                }
            }
            (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => CellValue::Err(e),
        },
        "TEXT" => {
            if args.len() < 2 {
                return CellValue::Err(FormulaError::Value);
            }
            let val = eval_expr(&args[0], ctx, depth);
            let fmt = match need_str(1, ctx) {
                Ok(s) => s,
                Err(e) => return CellValue::Err(e),
            };
            match val {
                CellValue::Err(e) => CellValue::Err(e),
                CellValue::Text(s) => CellValue::Text(s),
                _ => match val.as_num() {
                    Ok(n) => CellValue::Text(format_excel_text(n, &fmt)),
                    Err(e) => CellValue::Err(e),
                },
            }
        }
        "VALUE" => match need_str(0, ctx) {
            Ok(s) => match parse_num_loose(&s) {
                Some(n) => CellValue::Num(n),
                None => CellValue::Err(FormulaError::Value),
            },
            Err(e) => CellValue::Err(e),
        },

        // ============================================================
        // 6. FINANCIAL (4 functions)
        // ============================================================
        "PMT" => {
            let rate = match need_num(0, ctx) {
                Ok(v) => v,
                Err(e) => return CellValue::Err(e),
            };
            let nper = match need_num(1, ctx) {
                Ok(v) => v,
                Err(e) => return CellValue::Err(e),
            };
            let pv = match need_num(2, ctx) {
                Ok(v) => v,
                Err(e) => return CellValue::Err(e),
            };
            let fv = match opt_num(3, 0.0, ctx) {
                Ok(v) => v,
                Err(e) => return CellValue::Err(e),
            };
            let ptype = match opt_num(4, 0.0, ctx) {
                Ok(v) => if v != 0.0 { 1.0 } else { 0.0 },
                Err(e) => return CellValue::Err(e),
            };
            if fabs(nper) < 1e-15 {
                return CellValue::Err(FormulaError::Num);
            }
            let res = if fabs(rate) < 1e-15 {
                -(pv + fv) / nper
            } else {
                let pvif = pow(1.0 + rate, nper);
                -(rate * (pv * pvif + fv)) / ((1.0 + rate * ptype) * (pvif - 1.0))
            };
            if res.is_finite() {
                CellValue::Num(clean_zero(res))
            } else {
                CellValue::Err(FormulaError::Num)
            }
        }
        "FV" => {
            let rate = match need_num(0, ctx) {
                Ok(v) => v,
                Err(e) => return CellValue::Err(e),
            };
            let nper = match need_num(1, ctx) {
                Ok(v) => v,
                Err(e) => return CellValue::Err(e),
            };
            let pmt = match need_num(2, ctx) {
                Ok(v) => v,
                Err(e) => return CellValue::Err(e),
            };
            let pv = match opt_num(3, 0.0, ctx) {
                Ok(v) => v,
                Err(e) => return CellValue::Err(e),
            };
            let ptype = match opt_num(4, 0.0, ctx) {
                Ok(v) => if v != 0.0 { 1.0 } else { 0.0 },
                Err(e) => return CellValue::Err(e),
            };
            let res = if fabs(rate) < 1e-15 {
                -(pv + pmt * nper)
            } else {
                let pvif = pow(1.0 + rate, nper);
                -(pv * pvif + pmt * (1.0 + rate * ptype) * (pvif - 1.0) / rate)
            };
            if res.is_finite() {
                CellValue::Num(clean_zero(res))
            } else {
                CellValue::Err(FormulaError::Num)
            }
        }
        "PV" => {
            let rate = match need_num(0, ctx) {
                Ok(v) => v,
                Err(e) => return CellValue::Err(e),
            };
            let nper = match need_num(1, ctx) {
                Ok(v) => v,
                Err(e) => return CellValue::Err(e),
            };
            let pmt = match need_num(2, ctx) {
                Ok(v) => v,
                Err(e) => return CellValue::Err(e),
            };
            let fv = match opt_num(3, 0.0, ctx) {
                Ok(v) => v,
                Err(e) => return CellValue::Err(e),
            };
            let ptype = match opt_num(4, 0.0, ctx) {
                Ok(v) => if v != 0.0 { 1.0 } else { 0.0 },
                Err(e) => return CellValue::Err(e),
            };
            let res = if fabs(rate) < 1e-15 {
                -(fv + pmt * nper)
            } else {
                let pvif = pow(1.0 + rate, nper);
                -(fv + pmt * (1.0 + rate * ptype) * (pvif - 1.0) / rate) / pvif
            };
            if res.is_finite() {
                CellValue::Num(clean_zero(res))
            } else {
                CellValue::Err(FormulaError::Num)
            }
        }
        "NPV" => {
            if args.len() < 2 {
                return CellValue::Err(FormulaError::Value);
            }
            let rate = match need_num(0, ctx) {
                Ok(v) => v,
                Err(e) => return CellValue::Err(e),
            };
            if fabs(1.0 + rate) < 1e-15 {
                return CellValue::Err(FormulaError::Div0);
            }
            let cfs = match collect_numbers(&args[1..], ctx, depth) {
                Ok(v) => v,
                Err(e) => return CellValue::Err(e),
            };
            let mut total = 0.0;
            for (i, cf) in cfs.into_iter().enumerate() {
                total += cf / pow(1.0 + rate, (i + 1) as f64);
            }
            if total.is_finite() {
                CellValue::Num(clean_zero(total))
            } else {
                CellValue::Err(FormulaError::Num)
            }
        }
        _ => CellValue::Err(FormulaError::Name),
    }
}

/// Format a number according to common Excel `TEXT(val, fmt)` format strings.
pub fn format_excel_text(raw: f64, fmt: &str) -> String {
    let f = fmt.trim();
    if f.is_empty() || f.eq_ignore_ascii_case("General") {
        return format_number_general(raw);
    }
    let is_pct = f.contains('%');
    let has_dollar = f.contains('$');
    let thousands = f.contains(',');
    let val = if is_pct { raw * 100.0 } else { raw };
    let decimals = if let Some(dot) = f.find('.') {
        f[dot + 1..]
            .chars()
            .take_while(|&c| c == '0' || c == '#')
            .count()
    } else {
        0
    };
    let v = clean_zero(val);
    let neg = v < 0.0;
    let body = format_fixed_raw(fabs(v), decimals, thousands);
    let mut out = String::new();
    if neg && body != "0" && !body.chars().all(|c| c == '0' || c == '.') {
        out.push('-');
    }
    if has_dollar {
        out.push('$');
    }
    out.push_str(&body);
    if is_pct {
        out.push('%');
    }
    out
}

/// Complete catalog of supported Excel function names (for verification & help).
pub const SUPPORTED_FUNCTIONS: &[&str] = &[
    // Math & Trig (22)
    "SUM", "ABS", "ROUND", "ROUNDUP", "ROUNDDOWN", "INT", "MOD", "POWER", "SQRT", "PRODUCT",
    "FLOOR", "CEILING", "EXP", "LN", "LOG", "LOG10", "PI", "SIN", "COS", "TAN", "SIGN", "TRUNC",
    // Statistical (10)
    "AVERAGE", "MIN", "MAX", "COUNT", "COUNTA", "COUNTBLANK", "MEDIAN", "STDEV", "VAR",
    "SUMPRODUCT",
    // Conditional & Logical & Info (15)
    "SUMIF", "COUNTIF", "AVERAGEIF", "IF", "IFS", "IFERROR", "IFNA", "AND", "OR", "NOT", "XOR",
    "ISBLANK", "ISNUMBER", "ISTEXT", "ISERROR",
    // Lookup (5)
    "VLOOKUP", "HLOOKUP", "INDEX", "MATCH", "CHOOSE",
    // Text (14)
    "CONCAT", "CONCATENATE", "LEN", "LEFT", "RIGHT", "MID", "UPPER", "LOWER", "TRIM", "FIND",
    "SEARCH", "SUBSTITUTE", "TEXT", "VALUE",
    // Financial (4)
    "PMT", "FV", "PV", "NPV",
];
