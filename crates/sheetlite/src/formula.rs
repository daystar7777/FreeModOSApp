//! Spreadsheet formula tokenizer, recursive-descent parser, evaluator, and row-reference rewriter.
//! Supports `=SUM`, `=AVG`/`=AVERAGE`, `=MIN`, `=MAX`, `=COUNT`, `=COUNTA`, `=IF`,
//! `=ABS`, `=ROUND`, `=MEDIAN`, `=PRODUCT`, `=SUMIF`, `=COUNTIF`, `=LEN`, `=UPPER`, `=LOWER`, `=CONCAT`,
//! arithmetic (`+`, `-`, `*`, `/`, `&`), comparisons (`=`, `<>`, `!=`, `<`, `<=`, `>`, `>=`),
//! parentheses, cell refs (`A1`, `$B$2`), rectangular ranges (`B2:D8`), and cycle detection.

use crate::decimal::Dec;
use alloc::{format, string::String, vec::Vec};

pub const MAX_EVAL_DEPTH: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellAddr {
    pub col: usize,
    pub row: usize,
}

impl CellAddr {
    pub fn format_a1(self) -> String {
        let mut out = col_to_letters(self.col);
        out.push_str(&format!("{}", self.row + 1));
        out
    }
}

/// Convert 0-based column index to spreadsheet letters (`0 -> "A"`, `25 -> "Z"`, `26 -> "AA"`).
pub fn col_to_letters(mut col: usize) -> String {
    let mut rev = [0u8; 8];
    let mut len = 0usize;
    loop {
        rev[len] = b'A' + (col % 26) as u8;
        len += 1;
        if col < 26 {
            break;
        }
        col = col / 26 - 1;
        if len >= rev.len() {
            break;
        }
    }
    let mut out = String::with_capacity(len);
    for i in (0..len).rev() {
        out.push(rev[i] as char);
    }
    out
}

/// Parse an A1-style reference like `A1`, `b12`, `$C$4`, `C$2`.
/// Returns `(col, row, abs_col, abs_row)` with 0-based indices.
pub fn parse_cell_ref(s: &str, max_cols: usize, max_rows: usize) -> Option<(usize, usize, bool, bool)> {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let mut abs_col = false;
    if bytes.get(i) == Some(&b'$') {
        abs_col = true;
        i += 1;
    }
    let col_start = i;
    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
        i += 1;
    }
    if i == col_start || i - col_start > 3 {
        return None;
    }
    let mut col: usize = 0;
    for &b in &bytes[col_start..i] {
        let d = (b.to_ascii_uppercase() - b'A') as usize + 1;
        col = col.checked_mul(26)?.checked_add(d)?;
    }
    col = col.checked_sub(1)?;

    let mut abs_row = false;
    if bytes.get(i) == Some(&b'$') {
        abs_row = true;
        i += 1;
    }
    let row_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == row_start || i != bytes.len() {
        return None;
    }
    let mut row: usize = 0;
    for &b in &bytes[row_start..i] {
        let d = (b - b'0') as usize;
        row = row.checked_mul(10)?.checked_add(d)?;
    }
    if row == 0 {
        return None;
    }
    row -= 1;

    if col >= max_cols || row >= max_rows {
        return None;
    }
    Some((col, row, abs_col, abs_row))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormulaError {
    DivZero,
    Cycle,
    Ref,
    Value,
    Name,
    Syntax,
    Overflow,
}

impl FormulaError {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DivZero => "#DIV/0!",
            Self::Cycle => "#CYCLE!",
            Self::Ref => "#REF!",
            Self::Value => "#VALUE!",
            Self::Name => "#NAME?",
            Self::Syntax => "#ERR!",
            Self::Overflow => "#NUM!",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum CellValue {
    #[default]
    Empty,
    Number(Dec),
    Text(String),
    Bool(bool),
    Error(FormulaError),
}

impl CellValue {
    pub fn as_number(&self) -> Result<Dec, FormulaError> {
        match self {
            Self::Number(d) => Ok(*d),
            Self::Empty => Ok(Dec::ZERO),
            Self::Bool(b) => Ok(if *b { Dec::ONE } else { Dec::ZERO }),
            Self::Text(s) => Dec::parse(s).ok_or(FormulaError::Value),
            Self::Error(e) => Err(*e),
        }
    }

    pub fn as_bool(&self) -> Result<bool, FormulaError> {
        match self {
            Self::Bool(b) => Ok(*b),
            Self::Number(d) => Ok(!d.is_zero()),
            Self::Empty => Ok(false),
            Self::Text(s) => {
                let t = s.trim();
                if t.eq_ignore_ascii_case("true") {
                    Ok(true)
                } else if t.eq_ignore_ascii_case("false") || t.is_empty() {
                    Ok(false)
                } else {
                    Err(FormulaError::Value)
                }
            }
            Self::Error(e) => Err(*e),
        }
    }

    pub fn as_plain_string(&self) -> String {
        match self {
            Self::Empty => String::new(),
            Self::Number(d) => d.format_general(),
            Self::Text(s) => s.clone(),
            Self::Bool(b) => String::from(if *b { "TRUE" } else { "FALSE" }),
            Self::Error(e) => String::from(e.as_str()),
        }
    }
}

/// Read-only sheet lookup interface used by the formula evaluator.
pub trait SheetResolver {
    fn cols(&self) -> usize;
    fn rows(&self) -> usize;
    fn eval_cell(&mut self, col: usize, row: usize) -> CellValue;
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Number(Dec),
    Str(String),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Amp,
    LParen,
    RParen,
    Comma,
    Colon,
    Eq,
    Neq,
    Lt,
    Le,
    Gt,
    Ge,
}

fn tokenize(src: &str) -> Result<Vec<Token>, FormulaError> {
    let bytes = src.as_bytes();
    let mut i = 0usize;
    let mut tokens = Vec::new();

    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        match b {
            b'+' => {
                tokens.push(Token::Plus);
                i += 1;
            }
            b'-' => {
                tokens.push(Token::Minus);
                i += 1;
            }
            b'*' => {
                tokens.push(Token::Star);
                i += 1;
            }
            b'/' => {
                tokens.push(Token::Slash);
                i += 1;
            }
            b'&' => {
                tokens.push(Token::Amp);
                i += 1;
            }
            b'(' => {
                tokens.push(Token::LParen);
                i += 1;
            }
            b')' => {
                tokens.push(Token::RParen);
                i += 1;
            }
            b',' => {
                tokens.push(Token::Comma);
                i += 1;
            }
            b':' => {
                tokens.push(Token::Colon);
                i += 1;
            }
            b'=' => {
                tokens.push(Token::Eq);
                i += 1;
            }
            b'<' => {
                if bytes.get(i + 1) == Some(&b'=') {
                    tokens.push(Token::Le);
                    i += 2;
                } else if bytes.get(i + 1) == Some(&b'>') {
                    tokens.push(Token::Neq);
                    i += 2;
                } else {
                    tokens.push(Token::Lt);
                    i += 1;
                }
            }
            b'>' => {
                if bytes.get(i + 1) == Some(&b'=') {
                    tokens.push(Token::Ge);
                    i += 2;
                } else {
                    tokens.push(Token::Gt);
                    i += 1;
                }
            }
            b'!' => {
                if bytes.get(i + 1) == Some(&b'=') {
                    tokens.push(Token::Neq);
                    i += 2;
                } else {
                    return Err(FormulaError::Syntax);
                }
            }
            b'"' => {
                i += 1;
                let mut s = String::new();
                let mut closed = false;
                while i < bytes.len() {
                    if bytes[i] == b'"' {
                        if bytes.get(i + 1) == Some(&b'"') {
                            s.push('"');
                            i += 2;
                        } else {
                            i += 1;
                            closed = true;
                            break;
                        }
                    } else {
                        // Copy valid UTF-8 char
                        let ch = src[i..].chars().next().unwrap_or('?');
                        s.push(ch);
                        i += ch.len_utf8();
                    }
                }
                if !closed {
                    return Err(FormulaError::Syntax);
                }
                tokens.push(Token::Str(s));
            }
            b'0'..=b'9' | b'.' => {
                let start = i;
                let mut dots = 0usize;
                while i < bytes.len() {
                    let c = bytes[i];
                    if c.is_ascii_digit() {
                        i += 1;
                    } else if c == b'.' && dots == 0 {
                        dots += 1;
                        i += 1;
                    } else {
                        break;
                    }
                }
                let mut end = i;
                if bytes.get(i) == Some(&b'%') {
                    i += 1;
                    end = i;
                }
                let slice = &src[start..end];
                let num = Dec::parse(slice).ok_or(FormulaError::Syntax)?;
                tokens.push(Token::Number(num));
            }
            b'A'..=b'Z' | b'a'..=b'z' | b'$' | b'_' => {
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'$' || bytes[i] == b'_')
                {
                    i += 1;
                }
                tokens.push(Token::Ident(String::from(&src[start..i])));
            }
            _ => return Err(FormulaError::Syntax),
        }
    }
    Ok(tokens)
}

#[derive(Debug, Clone)]
enum ArgVal {
    Scalar(CellValue),
    Range {
        c0: usize,
        r0: usize,
        c1: usize,
        r1: usize,
    },
}

struct Parser<'a, R: SheetResolver> {
    tokens: Vec<Token>,
    pos: usize,
    resolver: &'a mut R,
    depth: usize,
}

impl<'a, R: SheetResolver> Parser<'a, R> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn peek2(&self) -> Option<&Token> {
        self.tokens.get(self.pos + 1)
    }

    fn bump(&mut self) -> Option<Token> {
        if self.pos < self.tokens.len() {
            let tok = self.tokens[self.pos].clone();
            self.pos += 1;
            Some(tok)
        } else {
            None
        }
    }

    fn parse_expr(&mut self) -> CellValue {
        if self.depth > MAX_EVAL_DEPTH {
            return CellValue::Error(FormulaError::Cycle);
        }
        self.depth += 1;
        let res = self.parse_comparison();
        self.depth -= 1;
        res
    }

    fn parse_comparison(&mut self) -> CellValue {
        let left = self.parse_additive();
        let op = match self.peek() {
            Some(Token::Eq) => 0,
            Some(Token::Neq) => 1,
            Some(Token::Lt) => 2,
            Some(Token::Le) => 3,
            Some(Token::Gt) => 4,
            Some(Token::Ge) => 5,
            _ => return left,
        };
        self.bump();
        let right = self.parse_additive();
        if let CellValue::Error(e) = left {
            return CellValue::Error(e);
        }
        if let CellValue::Error(e) = right {
            return CellValue::Error(e);
        }
        let ord = compare_values(&left, &right);
        let result = match op {
            0 => ord == core::cmp::Ordering::Equal,
            1 => ord != core::cmp::Ordering::Equal,
            2 => ord == core::cmp::Ordering::Less,
            3 => ord != core::cmp::Ordering::Greater,
            4 => ord == core::cmp::Ordering::Greater,
            _ => ord != core::cmp::Ordering::Less,
        };
        CellValue::Bool(result)
    }

    fn parse_additive(&mut self) -> CellValue {
        let mut acc = self.parse_multiplicative();
        loop {
            match self.peek() {
                Some(Token::Plus) => {
                    self.bump();
                    let rhs = self.parse_multiplicative();
                    acc = binary_num_op(acc, rhs, |a, b| {
                        a.checked_add(b).ok_or(FormulaError::Overflow)
                    });
                }
                Some(Token::Minus) => {
                    self.bump();
                    let rhs = self.parse_multiplicative();
                    acc = binary_num_op(acc, rhs, |a, b| {
                        a.checked_sub(b).ok_or(FormulaError::Overflow)
                    });
                }
                Some(Token::Amp) => {
                    self.bump();
                    let rhs = self.parse_multiplicative();
                    if let CellValue::Error(e) = acc {
                        acc = CellValue::Error(e);
                    } else if let CellValue::Error(e) = rhs {
                        acc = CellValue::Error(e);
                    } else {
                        let mut s = acc.as_plain_string();
                        s.push_str(&rhs.as_plain_string());
                        acc = CellValue::Text(s);
                    }
                }
                _ => break,
            }
        }
        acc
    }

    fn parse_multiplicative(&mut self) -> CellValue {
        let mut acc = self.parse_unary();
        loop {
            match self.peek() {
                Some(Token::Star) => {
                    self.bump();
                    let rhs = self.parse_unary();
                    acc = binary_num_op(acc, rhs, |a, b| {
                        a.checked_mul(b).ok_or(FormulaError::Overflow)
                    });
                }
                Some(Token::Slash) => {
                    self.bump();
                    let rhs = self.parse_unary();
                    acc = binary_num_op(acc, rhs, |a, b| {
                        if b.is_zero() {
                            Err(FormulaError::DivZero)
                        } else {
                            a.checked_div(b).ok_or(FormulaError::Overflow)
                        }
                    });
                }
                _ => break,
            }
        }
        acc
    }

    fn parse_unary(&mut self) -> CellValue {
        match self.peek() {
            Some(Token::Plus) => {
                self.bump();
                let v = self.parse_unary();
                match v.as_number() {
                    Ok(d) => CellValue::Number(d),
                    Err(e) => CellValue::Error(e),
                }
            }
            Some(Token::Minus) => {
                self.bump();
                let v = self.parse_unary();
                match v.as_number() {
                    Ok(d) => match d.checked_neg() {
                        Some(n) => CellValue::Number(n),
                        None => CellValue::Error(FormulaError::Overflow),
                    },
                    Err(e) => CellValue::Error(e),
                }
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> CellValue {
        match self.bump() {
            Some(Token::Number(d)) => CellValue::Number(d),
            Some(Token::Str(s)) => CellValue::Text(s),
            Some(Token::LParen) => {
                let inner = self.parse_expr();
                if matches!(self.peek(), Some(Token::RParen)) {
                    self.bump();
                    inner
                } else {
                    CellValue::Error(FormulaError::Syntax)
                }
            }
            Some(Token::Ident(name)) => {
                if matches!(self.peek(), Some(Token::LParen)) {
                    self.bump(); // consume '('
                    self.eval_function(&name)
                } else if name.eq_ignore_ascii_case("TRUE") {
                    CellValue::Bool(true)
                } else if name.eq_ignore_ascii_case("FALSE") {
                    CellValue::Bool(false)
                } else {
                    let cols = self.resolver.cols();
                    let rows = self.resolver.rows();
                    if let Some((c, r, _, _)) = parse_cell_ref(&name, cols, rows) {
                        self.resolver.eval_cell(c, r)
                    } else if looks_like_cell_ref(&name) {
                        CellValue::Error(FormulaError::Ref)
                    } else {
                        CellValue::Error(FormulaError::Name)
                    }
                }
            }
            _ => CellValue::Error(FormulaError::Syntax),
        }
    }

    /// Skip tokens of an unevaluated expression argument inside `IF(...)` (balanced parens).
    fn skip_expr_tokens(&mut self) -> Result<(), FormulaError> {
        let mut parens = 0usize;
        while let Some(tok) = self.peek() {
            match tok {
                Token::LParen => {
                    parens += 1;
                    self.bump();
                }
                Token::RParen => {
                    if parens == 0 {
                        return Ok(());
                    }
                    parens -= 1;
                    self.bump();
                }
                Token::Comma if parens == 0 => return Ok(()),
                _ => {
                    self.bump();
                }
            }
        }
        Err(FormulaError::Syntax)
    }

    fn parse_arg(&mut self) -> Result<ArgVal, FormulaError> {
        // Check for range `Ident : Ident`
        if let (Some(Token::Ident(a)), Some(Token::Colon)) = (self.peek(), self.peek2()) {
            let start_ref = a.clone();
            self.bump(); // Ident
            self.bump(); // Colon
            let Some(Token::Ident(end_ref)) = self.bump() else {
                return Err(FormulaError::Syntax);
            };
            let cols = self.resolver.cols();
            let rows = self.resolver.rows();
            let (c0, r0, _, _) =
                parse_cell_ref(&start_ref, cols, rows).ok_or(FormulaError::Ref)?;
            let (c1, r1, _, _) = parse_cell_ref(&end_ref, cols, rows).ok_or(FormulaError::Ref)?;
            return Ok(ArgVal::Range {
                c0: c0.min(c1),
                r0: r0.min(r1),
                c1: c0.max(c1),
                r1: r0.max(r1),
            });
        }
        Ok(ArgVal::Scalar(self.parse_expr()))
    }

    fn parse_arg_list(&mut self) -> Result<Vec<ArgVal>, FormulaError> {
        let mut args = Vec::new();
        if matches!(self.peek(), Some(Token::RParen)) {
            self.bump();
            return Ok(args);
        }
        loop {
            args.push(self.parse_arg()?);
            match self.peek() {
                Some(Token::Comma) => {
                    self.bump();
                }
                Some(Token::RParen) => {
                    self.bump();
                    break;
                }
                _ => return Err(FormulaError::Syntax),
            }
        }
        Ok(args)
    }

    fn collect_numbers(&mut self, args: &[ArgVal]) -> Result<Vec<Dec>, FormulaError> {
        let mut nums = Vec::new();
        for arg in args {
            match arg {
                ArgVal::Scalar(v) => match v {
                    CellValue::Number(d) => nums.push(*d),
                    CellValue::Bool(b) => nums.push(if *b { Dec::ONE } else { Dec::ZERO }),
                    CellValue::Empty => {}
                    CellValue::Text(s) => {
                        if let Some(d) = Dec::parse(s) {
                            nums.push(d);
                        }
                    }
                    CellValue::Error(e) => return Err(*e),
                },
                ArgVal::Range { c0, r0, c1, r1 } => {
                    for r in *r0..=*r1 {
                        for c in *c0..=*c1 {
                            match self.resolver.eval_cell(c, r) {
                                CellValue::Number(d) => nums.push(d),
                                CellValue::Error(e) => return Err(e),
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        Ok(nums)
    }

    fn eval_function(&mut self, raw_name: &str) -> CellValue {
        let name = raw_name.to_ascii_uppercase();

        // Short-circuiting IF(cond, then_expr, [else_expr])
        if name == "IF" {
            let cond = self.parse_expr();
            let cond_bool = match cond.as_bool() {
                Ok(b) => b,
                Err(e) => {
                    // Consume remaining tokens up to matching ')'
                    let _ = self.skip_to_rparen();
                    return CellValue::Error(e);
                }
            };
            if !matches!(self.peek(), Some(Token::Comma)) {
                return CellValue::Error(FormulaError::Syntax);
            }
            self.bump(); // ','

            if cond_bool {
                let then_val = self.parse_expr();
                if matches!(self.peek(), Some(Token::Comma)) {
                    self.bump();
                    if self.skip_expr_tokens().is_err() {
                        return CellValue::Error(FormulaError::Syntax);
                    }
                }
                if !matches!(self.bump(), Some(Token::RParen)) {
                    return CellValue::Error(FormulaError::Syntax);
                }
                return then_val;
            } else {
                if self.skip_expr_tokens().is_err() {
                    return CellValue::Error(FormulaError::Syntax);
                }
                if matches!(self.peek(), Some(Token::Comma)) {
                    self.bump();
                    let else_val = self.parse_expr();
                    if !matches!(self.bump(), Some(Token::RParen)) {
                        return CellValue::Error(FormulaError::Syntax);
                    }
                    return else_val;
                }
                if !matches!(self.bump(), Some(Token::RParen)) {
                    return CellValue::Error(FormulaError::Syntax);
                }
                return CellValue::Bool(false);
            }
        }

        let args = match self.parse_arg_list() {
            Ok(a) => a,
            Err(e) => return CellValue::Error(e),
        };

        match name.as_str() {
            "SUM" => {
                let nums = match self.collect_numbers(&args) {
                    Ok(v) => v,
                    Err(e) => return CellValue::Error(e),
                };
                let mut sum = Dec::ZERO;
                for n in nums {
                    match sum.checked_add(n) {
                        Some(s) => sum = s,
                        None => return CellValue::Error(FormulaError::Overflow),
                    }
                }
                CellValue::Number(sum)
            }
            "AVG" | "AVERAGE" => {
                let nums = match self.collect_numbers(&args) {
                    Ok(v) => v,
                    Err(e) => return CellValue::Error(e),
                };
                if nums.is_empty() {
                    return CellValue::Error(FormulaError::DivZero);
                }
                let mut sum = Dec::ZERO;
                for n in &nums {
                    match sum.checked_add(*n) {
                        Some(s) => sum = s,
                        None => return CellValue::Error(FormulaError::Overflow),
                    }
                }
                match sum.checked_div(Dec::from_int(nums.len() as i64)) {
                    Some(v) => CellValue::Number(v),
                    None => CellValue::Error(FormulaError::DivZero),
                }
            }
            "MIN" => {
                let nums = match self.collect_numbers(&args) {
                    Ok(v) => v,
                    Err(e) => return CellValue::Error(e),
                };
                if let Some(&m) = nums.iter().min() {
                    CellValue::Number(m)
                } else {
                    CellValue::Number(Dec::ZERO)
                }
            }
            "MAX" => {
                let nums = match self.collect_numbers(&args) {
                    Ok(v) => v,
                    Err(e) => return CellValue::Error(e),
                };
                if let Some(&m) = nums.iter().max() {
                    CellValue::Number(m)
                } else {
                    CellValue::Number(Dec::ZERO)
                }
            }
            "MEDIAN" => {
                let mut nums = match self.collect_numbers(&args) {
                    Ok(v) => v,
                    Err(e) => return CellValue::Error(e),
                };
                if nums.is_empty() {
                    return CellValue::Error(FormulaError::DivZero);
                }
                nums.sort_unstable();
                let mid = nums.len() / 2;
                if nums.len() % 2 == 1 {
                    CellValue::Number(nums[mid])
                } else {
                    match nums[mid - 1]
                        .checked_add(nums[mid])
                        .and_then(|s| s.checked_div(Dec::from_int(2)))
                    {
                        Some(v) => CellValue::Number(v),
                        None => CellValue::Error(FormulaError::Overflow),
                    }
                }
            }
            "PRODUCT" => {
                let nums = match self.collect_numbers(&args) {
                    Ok(v) => v,
                    Err(e) => return CellValue::Error(e),
                };
                if nums.is_empty() {
                    return CellValue::Number(Dec::ZERO);
                }
                let mut prod = Dec::ONE;
                for n in nums {
                    match prod.checked_mul(n) {
                        Some(p) => prod = p,
                        None => return CellValue::Error(FormulaError::Overflow),
                    }
                }
                CellValue::Number(prod)
            }
            "COUNT" => {
                let nums = match self.collect_numbers(&args) {
                    Ok(v) => v,
                    Err(e) => return CellValue::Error(e),
                };
                CellValue::Number(Dec::from_int(nums.len() as i64))
            }
            "COUNTA" => {
                let mut cnt: i64 = 0;
                for arg in &args {
                    match arg {
                        ArgVal::Scalar(v) => {
                            if !matches!(v, CellValue::Empty) {
                                cnt += 1;
                            }
                        }
                        ArgVal::Range { c0, r0, c1, r1 } => {
                            for r in *r0..=*r1 {
                                for c in *c0..=*c1 {
                                    if !matches!(self.resolver.eval_cell(c, r), CellValue::Empty) {
                                        cnt += 1;
                                    }
                                }
                            }
                        }
                    }
                }
                CellValue::Number(Dec::from_int(cnt))
            }
            "ABS" => {
                if args.len() != 1 {
                    return CellValue::Error(FormulaError::Syntax);
                }
                match scalar_arg(&args[0]).and_then(|v| v.as_number()) {
                    Ok(d) => match d.checked_abs() {
                        Some(a) => CellValue::Number(a),
                        None => CellValue::Error(FormulaError::Overflow),
                    },
                    Err(e) => CellValue::Error(e),
                }
            }
            "ROUND" => {
                if args.is_empty() || args.len() > 2 {
                    return CellValue::Error(FormulaError::Syntax);
                }
                let val = match scalar_arg(&args[0]).and_then(|v| v.as_number()) {
                    Ok(d) => d,
                    Err(e) => return CellValue::Error(e),
                };
                let digits = if args.len() == 2 {
                    match scalar_arg(&args[1]).and_then(|v| v.as_number()) {
                        Ok(d) => d.to_i64_trunc() as i32,
                        Err(e) => return CellValue::Error(e),
                    }
                } else {
                    0
                };
                CellValue::Number(val.round(digits))
            }
            "COUNTIF" => {
                if args.len() != 2 {
                    return CellValue::Error(FormulaError::Syntax);
                }
                let ArgVal::Range { c0, r0, c1, r1 } = args[0] else {
                    return CellValue::Error(FormulaError::Value);
                };
                let crit = match scalar_arg(&args[1]) {
                    Ok(v) => v,
                    Err(e) => return CellValue::Error(e),
                };
                let mut count: i64 = 0;
                for r in r0..=r1 {
                    for c in c0..=c1 {
                        let cell_v = self.resolver.eval_cell(c, r);
                        if matches_criteria(&cell_v, crit) {
                            count += 1;
                        }
                    }
                }
                CellValue::Number(Dec::from_int(count))
            }
            "SUMIF" => {
                if args.len() < 2 || args.len() > 3 {
                    return CellValue::Error(FormulaError::Syntax);
                }
                let ArgVal::Range { c0, r0, c1, r1 } = args[0] else {
                    return CellValue::Error(FormulaError::Value);
                };
                let crit = match scalar_arg(&args[1]) {
                    Ok(v) => v,
                    Err(e) => return CellValue::Error(e),
                };
                let (sc0, sr0) = if args.len() == 3 {
                    match args[2] {
                        ArgVal::Range { c0, r0, .. } => (c0, r0),
                        _ => return CellValue::Error(FormulaError::Value),
                    }
                } else {
                    (c0, r0)
                };
                let mut sum = Dec::ZERO;
                let cols = self.resolver.cols();
                let rows = self.resolver.rows();
                for dr in 0..=(r1 - r0) {
                    for dc in 0..=(c1 - c0) {
                        let test_v = self.resolver.eval_cell(c0 + dc, r0 + dr);
                        if matches_criteria(&test_v, crit) {
                            let tc = sc0 + dc;
                            let tr = sr0 + dr;
                            if tc < cols && tr < rows {
                                if let CellValue::Number(d) = self.resolver.eval_cell(tc, tr) {
                                    match sum.checked_add(d) {
                                        Some(next) => sum = next,
                                        None => return CellValue::Error(FormulaError::Overflow),
                                    }
                                }
                            }
                        }
                    }
                }
                CellValue::Number(sum)
            }
            "LEN" => {
                if args.len() != 1 {
                    return CellValue::Error(FormulaError::Syntax);
                }
                match scalar_arg(&args[0]) {
                    Ok(CellValue::Error(e)) => CellValue::Error(*e),
                    Ok(v) => CellValue::Number(Dec::from_int(v.as_plain_string().chars().count() as i64)),
                    Err(e) => CellValue::Error(e),
                }
            }
            "UPPER" => {
                if args.len() != 1 {
                    return CellValue::Error(FormulaError::Syntax);
                }
                match scalar_arg(&args[0]) {
                    Ok(CellValue::Error(e)) => CellValue::Error(*e),
                    Ok(v) => CellValue::Text(v.as_plain_string().to_ascii_uppercase()),
                    Err(e) => CellValue::Error(e),
                }
            }
            "LOWER" => {
                if args.len() != 1 {
                    return CellValue::Error(FormulaError::Syntax);
                }
                match scalar_arg(&args[0]) {
                    Ok(CellValue::Error(e)) => CellValue::Error(*e),
                    Ok(v) => CellValue::Text(v.as_plain_string().to_ascii_lowercase()),
                    Err(e) => CellValue::Error(e),
                }
            }
            "CONCAT" => {
                let mut out = String::new();
                for arg in &args {
                    match arg {
                        ArgVal::Scalar(CellValue::Error(e)) => return CellValue::Error(*e),
                        ArgVal::Scalar(v) => out.push_str(&v.as_plain_string()),
                        ArgVal::Range { c0, r0, c1, r1 } => {
                            for r in *r0..=*r1 {
                                for c in *c0..=*c1 {
                                    let v = self.resolver.eval_cell(c, r);
                                    if let CellValue::Error(e) = v {
                                        return CellValue::Error(e);
                                    }
                                    out.push_str(&v.as_plain_string());
                                }
                            }
                        }
                    }
                }
                CellValue::Text(out)
            }
            _ => CellValue::Error(FormulaError::Name),
        }
    }

    fn skip_to_rparen(&mut self) -> Result<(), FormulaError> {
        let mut depth = 1usize;
        while let Some(tok) = self.bump() {
            match tok {
                Token::LParen => depth += 1,
                Token::RParen => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(());
                    }
                }
                _ => {}
            }
        }
        Err(FormulaError::Syntax)
    }
}

fn scalar_arg(arg: &ArgVal) -> Result<&CellValue, FormulaError> {
    match arg {
        ArgVal::Scalar(v) => Ok(v),
        ArgVal::Range { .. } => Err(FormulaError::Value),
    }
}

fn looks_like_cell_ref(s: &str) -> bool {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    if bytes.get(i) == Some(&b'$') {
        i += 1;
    }
    let alpha_start = i;
    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
        i += 1;
    }
    if i == alpha_start || i - alpha_start > 3 {
        return false;
    }
    if bytes.get(i) == Some(&b'$') {
        i += 1;
    }
    let digit_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    i > digit_start && i == bytes.len()
}

fn binary_num_op(
    left: CellValue,
    right: CellValue,
    op: impl FnOnce(Dec, Dec) -> Result<Dec, FormulaError>,
) -> CellValue {
    if let CellValue::Error(e) = left {
        return CellValue::Error(e);
    }
    if let CellValue::Error(e) = right {
        return CellValue::Error(e);
    }
    let a = match left.as_number() {
        Ok(d) => d,
        Err(e) => return CellValue::Error(e),
    };
    let b = match right.as_number() {
        Ok(d) => d,
        Err(e) => return CellValue::Error(e),
    };
    match op(a, b) {
        Ok(res) => CellValue::Number(res),
        Err(e) => CellValue::Error(e),
    }
}

fn compare_values(a: &CellValue, b: &CellValue) -> core::cmp::Ordering {
    match (a, b) {
        (CellValue::Number(x), CellValue::Number(y)) => x.cmp(y),
        (CellValue::Number(x), CellValue::Empty) => x.cmp(&Dec::ZERO),
        (CellValue::Empty, CellValue::Number(y)) => Dec::ZERO.cmp(y),
        (CellValue::Bool(x), CellValue::Bool(y)) => x.cmp(y),
        (CellValue::Empty, CellValue::Empty) => core::cmp::Ordering::Equal,
        (CellValue::Text(x), CellValue::Text(y)) => {
            x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase())
        }
        (CellValue::Text(x), CellValue::Empty) => x.as_str().cmp(""),
        (CellValue::Empty, CellValue::Text(y)) => "".cmp(y.as_str()),
        _ => a
            .as_plain_string()
            .to_ascii_lowercase()
            .cmp(&b.as_plain_string().to_ascii_lowercase()),
    }
}

fn matches_criteria(cell: &CellValue, crit: &CellValue) -> bool {
    match crit {
        CellValue::Number(n) => matches!(cell, CellValue::Number(c) if c == n),
        CellValue::Bool(b) => matches!(cell, CellValue::Bool(c) if c == b),
        CellValue::Empty => matches!(cell, CellValue::Empty),
        CellValue::Error(_) => false,
        CellValue::Text(s) => {
            let trimmed = s.trim();
            let (op, rest) = if let Some(r) = trimmed.strip_prefix(">=") {
                (Some(">="), r.trim())
            } else if let Some(r) = trimmed.strip_prefix("<=") {
                (Some("<="), r.trim())
            } else if let Some(r) = trimmed.strip_prefix("<>") {
                (Some("<>"), r.trim())
            } else if let Some(r) = trimmed.strip_prefix("!=") {
                (Some("<>"), r.trim())
            } else if let Some(r) = trimmed.strip_prefix('>') {
                (Some(">"), r.trim())
            } else if let Some(r) = trimmed.strip_prefix('<') {
                (Some("<"), r.trim())
            } else if let Some(r) = trimmed.strip_prefix('=') {
                (Some("="), r.trim())
            } else {
                (None, trimmed)
            };

            if let Some(op) = op {
                let target = if let Some(n) = Dec::parse(rest) {
                    CellValue::Number(n)
                } else {
                    CellValue::Text(String::from(rest))
                };
                if matches!(cell, CellValue::Empty) {
                    return false;
                }
                let ord = compare_values(cell, &target);
                match op {
                    "=" => ord == core::cmp::Ordering::Equal,
                    "<>" => ord != core::cmp::Ordering::Equal,
                    ">" => ord == core::cmp::Ordering::Greater,
                    ">=" => ord != core::cmp::Ordering::Less,
                    "<" => ord == core::cmp::Ordering::Less,
                    "<=" => ord != core::cmp::Ordering::Greater,
                    _ => false,
                }
            } else if let Some(n) = Dec::parse(trimmed) {
                matches!(cell, CellValue::Number(c) if *c == n)
            } else {
                cell.as_plain_string().eq_ignore_ascii_case(trimmed)
            }
        }
    }
}

/// Evaluate a formula string (with or without leading `=`).
pub fn evaluate_formula<R: SheetResolver>(formula: &str, resolver: &mut R) -> CellValue {
    let body = formula.trim().strip_prefix('=').unwrap_or(formula.trim());
    if body.is_empty() {
        return CellValue::Error(FormulaError::Syntax);
    }
    let tokens = match tokenize(body) {
        Ok(t) => t,
        Err(e) => return CellValue::Error(e),
    };
    if tokens.is_empty() {
        return CellValue::Error(FormulaError::Syntax);
    }
    let mut parser = Parser {
        tokens,
        pos: 0,
        resolver,
        depth: 0,
    };
    let val = parser.parse_expr();
    if parser.pos != parser.tokens.len() && !matches!(val, CellValue::Error(_)) {
        return CellValue::Error(FormulaError::Syntax);
    }
    val
}

/// Rewrite same-row relative cell references inside a formula when sorting moves `old_row` to `new_row`.
/// Absolute row references (`$2`) and references to other rows are left untouched.
pub fn rewrite_row_refs(formula: &str, old_row: usize, new_row: usize, max_cols: usize, max_rows: usize) -> String {
    if !formula.trim_start().starts_with('=') || old_row == new_row {
        return String::from(formula);
    }
    let bytes = formula.as_bytes();
    let mut out = String::with_capacity(formula.len() + 4);
    let mut i = 0usize;
    let mut in_quotes = false;

    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            in_quotes = !in_quotes;
            out.push('"');
            i += 1;
            continue;
        }
        if !in_quotes && (b.is_ascii_alphabetic() || b == b'$') {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'$') {
                i += 1;
            }
            let ident = &formula[start..i];
            // Do not rewrite function calls like `LOG10(...)`
            let is_func = bytes.get(i) == Some(&b'(');
            if !is_func {
                if let Some((col, row, abs_col, abs_row)) = parse_cell_ref(ident, max_cols, max_rows) {
                    if !abs_row && row == old_row {
                        if abs_col {
                            out.push('$');
                        }
                        out.push_str(&col_to_letters(col));
                        out.push_str(&format!("{}", new_row + 1));
                        continue;
                    }
                }
            }
            out.push_str(ident);
        } else {
            let ch = formula[i..].chars().next().unwrap_or('?');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}
