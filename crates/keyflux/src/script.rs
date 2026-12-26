//! Pure-Rust FIPS 180-4 SHA-1 + Redis-compatible Mini-Lua Script Interpreter
//! (`EVAL`, `EVALSHA`, `SCRIPT LOAD|EXISTS|FLUSH|LIST`, zero-float, `no_std + alloc`).
//!
//! Supports the idioms used in real Redis Lua scripts (including `redis-py` `register_script`):
//! - `KEYS[1..n]`, `ARGV[1..n]` (1-indexed), `local x = ...`, assignment `x = ...`
//! - `redis.call(...)`, `redis.pcall(...)`
//! - `tonumber`, `tostring`, `type`, `math.floor`, `math.abs`, `math.min`, `math.max`,
//!   `string.len`, `table.insert`, `#tbl`, `{a, b}`, `{ok='...'}`, `{err='...'}`
//! - `if ... then ... elseif ... then ... else ... end`, `for i = a, b [, step] do ... end`,
//!   `while ... do ... end`, `return expr`, `-- comments`
//! - Operators: `+`, `-`, `*`, `/`, `%`, `..`, `==`, `~=`, `<`, `<=`, `>`, `>=`, `and`, `or`, `not`
//! - Step-budget sandbox (`MAX_SCRIPT_STEPS = 10_000`) preventing runaway loops.

#![deny(clippy::float_arithmetic)]

use crate::resp::RespValue;
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};

pub const MAX_SCRIPT_STEPS: usize = 10_000;

/// Compute standard FIPS 180-4 SHA-1 digest as 40-char lowercase hex string.
/// Matches `redis-py` / Redis `SCRIPT LOAD` / `EVALSHA` hashes byte-for-byte!
pub fn sha1_hex(data: &[u8]) -> String {
    let mut h0: u32 = 0x6745_2301;
    let mut h1: u32 = 0xEFCD_AB89;
    let mut h2: u32 = 0x98BA_DCFE;
    let mut h3: u32 = 0x1032_5476;
    let mut h4: u32 = 0xC3D2_E1F0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 80];
    for chunk in msg.chunks_exact(64) {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    format!("{h0:08x}{h1:08x}{h2:08x}{h3:08x}{h4:08x}")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LuaVal {
    Nil,
    Bool(bool),
    Int(i64),
    Str(Vec<u8>),
    Array(Vec<LuaVal>),
    StatusOk(String),
    StatusErr(String),
}

impl LuaVal {
    pub fn is_truthy(&self) -> bool {
        !matches!(self, Self::Nil | Self::Bool(false))
    }

    pub fn to_int(&self) -> Option<i64> {
        match self {
            Self::Int(n) => Some(*n),
            Self::Str(b) => core::str::from_utf8(b).ok()?.trim().parse::<i64>().ok(),
            _ => None,
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        match self {
            Self::Str(b) => b.clone(),
            Self::Int(n) => format!("{n}").into_bytes(),
            Self::Bool(b) => if *b { b"1".to_vec() } else { b"0".to_vec() },
            Self::Nil => Vec::new(),
            Self::StatusOk(s) | Self::StatusErr(s) => s.as_bytes().to_vec(),
            Self::Array(_) => b"table".to_vec(),
        }
    }

    pub fn from_resp(val: RespValue) -> Self {
        match val {
            RespValue::Null | RespValue::NullArray => Self::Bool(false), // Standard Redis Lua conversion!
            RespValue::Integer(n) => Self::Int(n),
            RespValue::BulkString(b) => Self::Str(b),
            RespValue::SimpleString(s) => Self::StatusOk(s),
            RespValue::Error(e) => Self::StatusErr(e),
            RespValue::Bool(b) => Self::Bool(b),
            RespValue::Double(s) => Self::Str(s.into_bytes()),
            RespValue::Array(items) | RespValue::Set(items) | RespValue::Push(items) => {
                Self::Array(items.into_iter().map(Self::from_resp).collect())
            }
            RespValue::Map(pairs) => {
                let mut out = Vec::with_capacity(pairs.len() * 2);
                for (k, v) in pairs {
                    out.push(Self::from_resp(k));
                    out.push(Self::from_resp(v));
                }
                Self::Array(out)
            }
        }
    }

    pub fn into_resp(self) -> RespValue {
        match self {
            Self::Nil | Self::Bool(false) => RespValue::Null,
            Self::Bool(true) => RespValue::Integer(1), // Redis Lua->RESP convention
            Self::Int(n) => RespValue::Integer(n),
            Self::Str(b) => RespValue::BulkString(b),
            Self::StatusOk(s) => RespValue::SimpleString(s),
            Self::StatusErr(e) => RespValue::Error(e),
            Self::Array(items) => {
                RespValue::Array(items.into_iter().map(Self::into_resp).collect())
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    Ident(String),
    Int(i64),
    Str(Vec<u8>),
    Local,
    If,
    Then,
    ElseIf,
    Else,
    End,
    For,
    Do,
    While,
    Return,
    And,
    Or,
    Not,
    True,
    False,
    Nil,
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Semi,
    Dot,
    Concat,
    Hash,
    Assign,
    Eq,
    Neq,
    Lt,
    Le,
    Gt,
    Ge,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Eof,
}

fn lex_lua(src: &str) -> Result<Vec<Tok>, String> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Line comment `-- ...`
        if c == b'-' && i + 1 < b.len() && b[i + 1] == b'-' {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == b'\'' || c == b'"' {
            let quote = c;
            i += 1;
            let mut s = Vec::new();
            let mut closed = false;
            while i < b.len() {
                if b[i] == b'\\' && i + 1 < b.len() {
                    i += 1;
                    match b[i] {
                        b'n' => s.push(b'\n'),
                        b'r' => s.push(b'\r'),
                        b't' => s.push(b'\t'),
                        other => s.push(other),
                    }
                    i += 1;
                } else if b[i] == quote {
                    i += 1;
                    closed = true;
                    break;
                } else {
                    s.push(b[i]);
                    i += 1;
                }
            }
            if !closed {
                return Err(String::from("ERR Error compiling script: unterminated string"));
            }
            out.push(Tok::Str(s));
            continue;
        }
        if c.is_ascii_digit() {
            let start = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            let num = core::str::from_utf8(&b[start..i])
                .ok()
                .and_then(|s| s.parse::<i64>().ok())
                .ok_or_else(|| String::from("ERR Error compiling script: invalid integer"))?;
            out.push(Tok::Int(num));
            continue;
        }
        if c.is_ascii_alphabetic() || c == b'_' {
            let start = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            let word = core::str::from_utf8(&b[start..i]).unwrap_or("");
            let tok = match word {
                "local" => Tok::Local,
                "if" => Tok::If,
                "then" => Tok::Then,
                "elseif" => Tok::ElseIf,
                "else" => Tok::Else,
                "end" => Tok::End,
                "for" => Tok::For,
                "do" => Tok::Do,
                "while" => Tok::While,
                "return" => Tok::Return,
                "and" => Tok::And,
                "or" => Tok::Or,
                "not" => Tok::Not,
                "true" => Tok::True,
                "false" => Tok::False,
                "nil" => Tok::Nil,
                _ => Tok::Ident(String::from(word)),
            };
            out.push(tok);
            continue;
        }
        // Two-char punctuation
        if i + 1 < b.len() {
            let two = (c, b[i + 1]);
            let matched = match two {
                (b'=', b'=') => Some(Tok::Eq),
                (b'~', b'=') | (b'!', b'=') => Some(Tok::Neq),
                (b'<', b'=') => Some(Tok::Le),
                (b'>', b'=') => Some(Tok::Ge),
                (b'.', b'.') => Some(Tok::Concat),
                _ => None,
            };
            if let Some(t) = matched {
                out.push(t);
                i += 2;
                continue;
            }
        }
        let single = match c {
            b'(' => Tok::LParen,
            b')' => Tok::RParen,
            b'[' => Tok::LBracket,
            b']' => Tok::RBracket,
            b'{' => Tok::LBrace,
            b'}' => Tok::RBrace,
            b',' => Tok::Comma,
            b';' => Tok::Semi,
            b'.' => Tok::Dot,
            b'#' => Tok::Hash,
            b'=' => Tok::Assign,
            b'<' => Tok::Lt,
            b'>' => Tok::Gt,
            b'+' => Tok::Plus,
            b'-' => Tok::Minus,
            b'*' => Tok::Star,
            b'/' => Tok::Slash,
            b'%' => Tok::Percent,
            _ => {
                return Err(format!(
                    "ERR Error compiling script: unexpected char '{}'",
                    c as char
                ));
            }
        };
        out.push(single);
        i += 1;
    }
    out.push(Tok::Eof);
    Ok(out)
}

#[derive(Debug, Clone)]
enum Expr {
    Lit(LuaVal),
    Var(String),
    Index(alloc::boxed::Box<Expr>, alloc::boxed::Box<Expr>),
    Field(alloc::boxed::Box<Expr>, String),
    Table(Vec<(Option<String>, Expr)>),
    Call(alloc::boxed::Box<Expr>, Vec<Expr>),
    Unary(UnaryOp, alloc::boxed::Box<Expr>),
    Binary(BinaryOp, alloc::boxed::Box<Expr>, alloc::boxed::Box<Expr>),
}

#[derive(Debug, Clone, Copy)]
enum UnaryOp {
    Neg,
    Not,
    Len,
}

#[derive(Debug, Clone, Copy)]
enum BinaryOp {
    Or,
    And,
    Eq,
    Neq,
    Lt,
    Le,
    Gt,
    Ge,
    Concat,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
}

#[derive(Debug, Clone)]
enum Stmt {
    Assign(String, Expr),
    ExprStmt(Expr),
    Return(Option<Expr>),
    If {
        branches: Vec<(Expr, Vec<Stmt>)>,
        else_branch: Vec<Stmt>,
    },
    ForNum {
        var: String,
        start: Expr,
        end: Expr,
        step: Option<Expr>,
        body: Vec<Stmt>,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
    },
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> &Tok {
        self.toks.get(self.pos).unwrap_or(&Tok::Eof)
    }

    fn next(&mut self) -> Tok {
        let t = self.peek().clone();
        if self.pos < self.toks.len() {
            self.pos += 1;
        }
        t
    }

    fn expect(&mut self, expected: &Tok) -> Result<(), String> {
        if self.peek() == expected {
            self.next();
            Ok(())
        } else {
            Err(format!(
                "ERR Error compiling script: expected {expected:?}, got {:?}",
                self.peek()
            ))
        }
    }

    fn parse_block(&mut self, stops: &[Tok]) -> Result<Vec<Stmt>, String> {
        let mut stmts = Vec::new();
        while !stops.contains(self.peek()) && *self.peek() != Tok::Eof {
            while *self.peek() == Tok::Semi {
                self.next();
            }
            if stops.contains(self.peek()) || *self.peek() == Tok::Eof {
                break;
            }
            stmts.push(self.parse_stmt()?);
        }
        Ok(stmts)
    }

    fn parse_stmt(&mut self) -> Result<Stmt, String> {
        match self.peek().clone() {
            Tok::Local => {
                self.next();
                let name = match self.next() {
                    Tok::Ident(s) => s,
                    other => {
                        return Err(format!(
                            "ERR Error compiling script: expected identifier after local, got {other:?}"
                        ))
                    }
                };
                let expr = if *self.peek() == Tok::Assign {
                    self.next();
                    self.parse_expr()?
                } else {
                    Expr::Lit(LuaVal::Nil)
                };
                Ok(Stmt::Assign(name, expr))
            }
            Tok::Return => {
                self.next();
                let val = if matches!(
                    self.peek(),
                    Tok::Eof | Tok::End | Tok::Else | Tok::ElseIf | Tok::Semi
                ) {
                    None
                } else {
                    Some(self.parse_expr()?)
                };
                Ok(Stmt::Return(val))
            }
            Tok::If => {
                self.next();
                let mut branches = Vec::new();
                let cond = self.parse_expr()?;
                self.expect(&Tok::Then)?;
                let body = self.parse_block(&[Tok::ElseIf, Tok::Else, Tok::End])?;
                branches.push((cond, body));
                while *self.peek() == Tok::ElseIf {
                    self.next();
                    let c = self.parse_expr()?;
                    self.expect(&Tok::Then)?;
                    let b = self.parse_block(&[Tok::ElseIf, Tok::Else, Tok::End])?;
                    branches.push((c, b));
                }
                let else_branch = if *self.peek() == Tok::Else {
                    self.next();
                    self.parse_block(&[Tok::End])?
                } else {
                    Vec::new()
                };
                self.expect(&Tok::End)?;
                Ok(Stmt::If {
                    branches,
                    else_branch,
                })
            }
            Tok::For => {
                self.next();
                let var = match self.next() {
                    Tok::Ident(s) => s,
                    _ => return Err(String::from("ERR Error compiling script: expected loop var")),
                };
                self.expect(&Tok::Assign)?;
                let start = self.parse_expr()?;
                self.expect(&Tok::Comma)?;
                let end = self.parse_expr()?;
                let step = if *self.peek() == Tok::Comma {
                    self.next();
                    Some(self.parse_expr()?)
                } else {
                    None
                };
                self.expect(&Tok::Do)?;
                let body = self.parse_block(&[Tok::End])?;
                self.expect(&Tok::End)?;
                Ok(Stmt::ForNum {
                    var,
                    start,
                    end,
                    step,
                    body,
                })
            }
            Tok::While => {
                self.next();
                let cond = self.parse_expr()?;
                self.expect(&Tok::Do)?;
                let body = self.parse_block(&[Tok::End])?;
                self.expect(&Tok::End)?;
                Ok(Stmt::While { cond, body })
            }
            Tok::Ident(name) => {
                // Look ahead for simple `var = expr`
                if self.toks.get(self.pos + 1) == Some(&Tok::Assign) {
                    self.next();
                    self.next();
                    let expr = self.parse_expr()?;
                    Ok(Stmt::Assign(name, expr))
                } else {
                    let expr = self.parse_expr()?;
                    Ok(Stmt::ExprStmt(expr))
                }
            }
            _ => {
                let expr = self.parse_expr()?;
                Ok(Stmt::ExprStmt(expr))
            }
        }
    }

    fn parse_expr(&mut self) -> Result<Expr, String> {
        self.parse_or()
    }

    fn parse_or(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_and()?;
        while *self.peek() == Tok::Or {
            self.next();
            let right = self.parse_and()?;
            left = Expr::Binary(BinaryOp::Or, alloc::boxed::Box::new(left), alloc::boxed::Box::new(right));
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_cmp()?;
        while *self.peek() == Tok::And {
            self.next();
            let right = self.parse_cmp()?;
            left = Expr::Binary(BinaryOp::And, alloc::boxed::Box::new(left), alloc::boxed::Box::new(right));
        }
        Ok(left)
    }

    fn parse_cmp(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_concat()?;
        loop {
            let op = match self.peek() {
                Tok::Eq => BinaryOp::Eq,
                Tok::Neq => BinaryOp::Neq,
                Tok::Lt => BinaryOp::Lt,
                Tok::Le => BinaryOp::Le,
                Tok::Gt => BinaryOp::Gt,
                Tok::Ge => BinaryOp::Ge,
                _ => break,
            };
            self.next();
            let right = self.parse_concat()?;
            left = Expr::Binary(op, alloc::boxed::Box::new(left), alloc::boxed::Box::new(right));
        }
        Ok(left)
    }

    fn parse_concat(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_add()?;
        while *self.peek() == Tok::Concat {
            self.next();
            let right = self.parse_add()?;
            left = Expr::Binary(BinaryOp::Concat, alloc::boxed::Box::new(left), alloc::boxed::Box::new(right));
        }
        Ok(left)
    }

    fn parse_add(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_mul()?;
        loop {
            let op = match self.peek() {
                Tok::Plus => BinaryOp::Add,
                Tok::Minus => BinaryOp::Sub,
                _ => break,
            };
            self.next();
            let right = self.parse_mul()?;
            left = Expr::Binary(op, alloc::boxed::Box::new(left), alloc::boxed::Box::new(right));
        }
        Ok(left)
    }

    fn parse_mul(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_unary()?;
        loop {
            let op = match self.peek() {
                Tok::Star => BinaryOp::Mul,
                Tok::Slash => BinaryOp::Div,
                Tok::Percent => BinaryOp::Mod,
                _ => break,
            };
            self.next();
            let right = self.parse_unary()?;
            left = Expr::Binary(op, alloc::boxed::Box::new(left), alloc::boxed::Box::new(right));
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, String> {
        match self.peek() {
            Tok::Minus => {
                self.next();
                Ok(Expr::Unary(UnaryOp::Neg, alloc::boxed::Box::new(self.parse_unary()?)))
            }
            Tok::Not => {
                self.next();
                Ok(Expr::Unary(UnaryOp::Not, alloc::boxed::Box::new(self.parse_unary()?)))
            }
            Tok::Hash => {
                self.next();
                Ok(Expr::Unary(UnaryOp::Len, alloc::boxed::Box::new(self.parse_unary()?)))
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Result<Expr, String> {
        let mut expr = self.parse_primary()?;
        loop {
            match self.peek() {
                Tok::Dot => {
                    self.next();
                    let field = match self.next() {
                        Tok::Ident(s) => s,
                        _ => return Err(String::from("ERR Error compiling script: expected field name")),
                    };
                    expr = Expr::Field(alloc::boxed::Box::new(expr), field);
                }
                Tok::LBracket => {
                    self.next();
                    let idx = self.parse_expr()?;
                    self.expect(&Tok::RBracket)?;
                    expr = Expr::Index(alloc::boxed::Box::new(expr), alloc::boxed::Box::new(idx));
                }
                Tok::LParen => {
                    self.next();
                    let mut args = Vec::new();
                    if *self.peek() != Tok::RParen {
                        loop {
                            args.push(self.parse_expr()?);
                            if *self.peek() == Tok::Comma {
                                self.next();
                            } else {
                                break;
                            }
                        }
                    }
                    self.expect(&Tok::RParen)?;
                    expr = Expr::Call(alloc::boxed::Box::new(expr), args);
                }
                _ => break,
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr, String> {
        match self.next() {
            Tok::Int(n) => Ok(Expr::Lit(LuaVal::Int(n))),
            Tok::Str(b) => Ok(Expr::Lit(LuaVal::Str(b))),
            Tok::True => Ok(Expr::Lit(LuaVal::Bool(true))),
            Tok::False => Ok(Expr::Lit(LuaVal::Bool(false))),
            Tok::Nil => Ok(Expr::Lit(LuaVal::Nil)),
            Tok::Ident(s) => Ok(Expr::Var(s)),
            Tok::LParen => {
                let e = self.parse_expr()?;
                self.expect(&Tok::RParen)?;
                Ok(e)
            }
            Tok::LBrace => {
                let mut elems = Vec::new();
                while *self.peek() != Tok::RBrace && *self.peek() != Tok::Eof {
                    if let Tok::Ident(k) = self.peek().clone() {
                        if self.toks.get(self.pos + 1) == Some(&Tok::Assign) {
                            self.next();
                            self.next();
                            let v = self.parse_expr()?;
                            elems.push((Some(k), v));
                        } else {
                            let v = self.parse_expr()?;
                            elems.push((None, v));
                        }
                    } else {
                        let v = self.parse_expr()?;
                        elems.push((None, v));
                    }
                    if *self.peek() == Tok::Comma || *self.peek() == Tok::Semi {
                        self.next();
                    } else {
                        break;
                    }
                }
                self.expect(&Tok::RBrace)?;
                Ok(Expr::Table(elems))
            }
            other => Err(format!(
                "ERR Error compiling script: unexpected token {other:?}"
            )),
        }
    }
}

struct Env {
    vars: BTreeMap<String, LuaVal>,
    steps: usize,
}

impl Env {
    fn tick(&mut self) -> Result<(), String> {
        self.steps += 1;
        if self.steps > MAX_SCRIPT_STEPS {
            Err(String::from("ERR script exceeded maximum execution step budget"))
        } else {
            Ok(())
        }
    }
}

/// Execute a Redis-compatible Lua script with `KEYS`, `ARGV`, and a host callback for `redis.call`.
pub fn eval_lua_script<F>(
    src: &str,
    keys: &[Vec<u8>],
    argv: &[Vec<u8>],
    mut redis_exec: F,
) -> Result<RespValue, String>
where
    F: FnMut(Vec<Vec<u8>>) -> RespValue,
{
    let toks = lex_lua(src)?;
    let mut parser = Parser { toks, pos: 0 };
    let stmts = parser.parse_block(&[Tok::Eof])?;

    let mut env = Env {
        vars: BTreeMap::new(),
        steps: 0,
    };
    env.vars.insert(
        String::from("KEYS"),
        LuaVal::Array(keys.iter().cloned().map(LuaVal::Str).collect()),
    );
    env.vars.insert(
        String::from("ARGV"),
        LuaVal::Array(argv.iter().cloned().map(LuaVal::Str).collect()),
    );

    match exec_block(&stmts, &mut env, &mut redis_exec)? {
        Some(v) => Ok(v.into_resp()),
        None => Ok(RespValue::Null),
    }
}

fn exec_block<F>(
    stmts: &[Stmt],
    env: &mut Env,
    redis_exec: &mut F,
) -> Result<Option<LuaVal>, String>
where
    F: FnMut(Vec<Vec<u8>>) -> RespValue,
{
    for st in stmts {
        env.tick()?;
        match st {
            Stmt::Assign(name, expr) => {
                let v = eval_expr(expr, env, redis_exec)?;
                env.vars.insert(name.clone(), v);
            }
            Stmt::ExprStmt(expr) => {
                let _ = eval_expr(expr, env, redis_exec)?;
            }
            Stmt::Return(opt) => {
                let v = match opt {
                    Some(e) => eval_expr(e, env, redis_exec)?,
                    None => LuaVal::Nil,
                };
                return Ok(Some(v));
            }
            Stmt::If {
                branches,
                else_branch,
            } => {
                let mut ran = false;
                for (cond, body) in branches {
                    if eval_expr(cond, env, redis_exec)?.is_truthy() {
                        ran = true;
                        if let Some(ret) = exec_block(body, env, redis_exec)? {
                            return Ok(Some(ret));
                        }
                        break;
                    }
                }
                if !ran {
                    if let Some(ret) = exec_block(else_branch, env, redis_exec)? {
                        return Ok(Some(ret));
                    }
                }
            }
            Stmt::ForNum {
                var,
                start,
                end,
                step,
                body,
            } => {
                let s = eval_expr(start, env, redis_exec)?
                    .to_int()
                    .ok_or_else(|| String::from("ERR 'for' initial value must be a number"))?;
                let e = eval_expr(end, env, redis_exec)?
                    .to_int()
                    .ok_or_else(|| String::from("ERR 'for' limit must be a number"))?;
                let stp = match step {
                    Some(se) => eval_expr(se, env, redis_exec)?
                        .to_int()
                        .ok_or_else(|| String::from("ERR 'for' step must be a number"))?,
                    None => 1,
                };
                if stp == 0 {
                    return Err(String::from("ERR 'for' step cannot be 0"));
                }
                let mut cur = s;
                while (stp > 0 && cur <= e) || (stp < 0 && cur >= e) {
                    env.tick()?;
                    env.vars.insert(var.clone(), LuaVal::Int(cur));
                    if let Some(ret) = exec_block(body, env, redis_exec)? {
                        return Ok(Some(ret));
                    }
                    cur = cur.saturating_add(stp);
                }
            }
            Stmt::While { cond, body } => {
                while eval_expr(cond, env, redis_exec)?.is_truthy() {
                    env.tick()?;
                    if let Some(ret) = exec_block(body, env, redis_exec)? {
                        return Ok(Some(ret));
                    }
                }
            }
        }
    }
    Ok(None)
}

fn eval_expr<F>(expr: &Expr, env: &mut Env, redis_exec: &mut F) -> Result<LuaVal, String>
where
    F: FnMut(Vec<Vec<u8>>) -> RespValue,
{
    env.tick()?;
    match expr {
        Expr::Lit(v) => Ok(v.clone()),
        Expr::Var(name) => Ok(env.vars.get(name).cloned().unwrap_or(LuaVal::Nil)),
        Expr::Index(base, idx) => {
            let b = eval_expr(base, env, redis_exec)?;
            let i = eval_expr(idx, env, redis_exec)?;
            match (b, i) {
                (LuaVal::Array(arr), LuaVal::Int(n)) if n >= 1 => {
                    Ok(arr.get((n - 1) as usize).cloned().unwrap_or(LuaVal::Nil))
                }
                _ => Ok(LuaVal::Nil),
            }
        }
        Expr::Field(base, field) => {
            let b = eval_expr(base, env, redis_exec)?;
            match (b, field.as_str()) {
                (LuaVal::StatusOk(s), "ok") => Ok(LuaVal::Str(s.into_bytes())),
                (LuaVal::StatusErr(e), "err") => Ok(LuaVal::Str(e.into_bytes())),
                _ => Ok(LuaVal::Nil),
            }
        }
        Expr::Table(elems) => {
            // Check special Redis `{ok='...'}` or `{err='...'}` tables
            if elems.len() == 1 {
                if let (Some(ref k), ref val_expr) = elems[0] {
                    if k == "ok" {
                        let v = eval_expr(val_expr, env, redis_exec)?;
                        return Ok(LuaVal::StatusOk(
                            String::from_utf8_lossy(&v.to_bytes()).into_owned(),
                        ));
                    }
                    if k == "err" {
                        let v = eval_expr(val_expr, env, redis_exec)?;
                        return Ok(LuaVal::StatusErr(
                            String::from_utf8_lossy(&v.to_bytes()).into_owned(),
                        ));
                    }
                }
            }
            let mut arr = Vec::with_capacity(elems.len());
            for (_, e) in elems {
                arr.push(eval_expr(e, env, redis_exec)?);
            }
            Ok(LuaVal::Array(arr))
        }
        Expr::Unary(op, inner) => {
            let v = eval_expr(inner, env, redis_exec)?;
            match op {
                UnaryOp::Neg => Ok(LuaVal::Int(-v.to_int().unwrap_or(0))),
                UnaryOp::Not => Ok(LuaVal::Bool(!v.is_truthy())),
                UnaryOp::Len => match v {
                    LuaVal::Array(a) => Ok(LuaVal::Int(a.len() as i64)),
                    LuaVal::Str(b) => Ok(LuaVal::Int(b.len() as i64)),
                    _ => Ok(LuaVal::Int(0)),
                },
            }
        }
        Expr::Binary(op, lhs, rhs) => {
            match op {
                BinaryOp::And => {
                    let l = eval_expr(lhs, env, redis_exec)?;
                    return if l.is_truthy() {
                        eval_expr(rhs, env, redis_exec)
                    } else {
                        Ok(l)
                    };
                }
                BinaryOp::Or => {
                    let l = eval_expr(lhs, env, redis_exec)?;
                    return if l.is_truthy() {
                        Ok(l)
                    } else {
                        eval_expr(rhs, env, redis_exec)
                    };
                }
                _ => {}
            }
            let l = eval_expr(lhs, env, redis_exec)?;
            let r = eval_expr(rhs, env, redis_exec)?;
            match op {
                BinaryOp::Eq => Ok(LuaVal::Bool(lua_eq(&l, &r))),
                BinaryOp::Neq => Ok(LuaVal::Bool(!lua_eq(&l, &r))),
                BinaryOp::Lt => Ok(LuaVal::Bool(lua_cmp(&l, &r) < 0)),
                BinaryOp::Le => Ok(LuaVal::Bool(lua_cmp(&l, &r) <= 0)),
                BinaryOp::Gt => Ok(LuaVal::Bool(lua_cmp(&l, &r) > 0)),
                BinaryOp::Ge => Ok(LuaVal::Bool(lua_cmp(&l, &r) >= 0)),
                BinaryOp::Concat => {
                    let mut out = l.to_bytes();
                    out.extend_from_slice(&r.to_bytes());
                    Ok(LuaVal::Str(out))
                }
                BinaryOp::Add => Ok(LuaVal::Int(
                    l.to_int().unwrap_or(0).saturating_add(r.to_int().unwrap_or(0)),
                )),
                BinaryOp::Sub => Ok(LuaVal::Int(
                    l.to_int().unwrap_or(0).saturating_sub(r.to_int().unwrap_or(0)),
                )),
                BinaryOp::Mul => Ok(LuaVal::Int(
                    l.to_int().unwrap_or(0).saturating_mul(r.to_int().unwrap_or(0)),
                )),
                BinaryOp::Div => {
                    let d = r.to_int().unwrap_or(0);
                    if d == 0 {
                        Err(String::from("ERR script division by zero"))
                    } else {
                        Ok(LuaVal::Int(l.to_int().unwrap_or(0) / d))
                    }
                }
                BinaryOp::Mod => {
                    let d = r.to_int().unwrap_or(0);
                    if d == 0 {
                        Err(String::from("ERR script modulo by zero"))
                    } else {
                        Ok(LuaVal::Int(l.to_int().unwrap_or(0) % d))
                    }
                }
                BinaryOp::And | BinaryOp::Or => unreachable!(),
            }
        }
        Expr::Call(callee, arg_exprs) => {
            // Identify callee name (`redis.call`, `redis.pcall`, `tonumber`, `table.insert`, ...)
            let callee_name = match callee.as_ref() {
                Expr::Var(v) => v.clone(),
                Expr::Field(base, f) => {
                    if let Expr::Var(obj) = base.as_ref() {
                        format!("{obj}.{f}")
                    } else {
                        return Err(String::from("ERR unsupported script call target"));
                    }
                }
                _ => return Err(String::from("ERR unsupported script call target")),
            };

            // Special handling for `table.insert(var_name, val)` so it mutates the variable
            if callee_name == "table.insert" && arg_exprs.len() == 2 {
                if let Expr::Var(tbl_name) = &arg_exprs[0] {
                    let val = eval_expr(&arg_exprs[1], env, redis_exec)?;
                    let entry = env
                        .vars
                        .entry(tbl_name.clone())
                        .or_insert_with(|| LuaVal::Array(Vec::new()));
                    if let LuaVal::Array(ref mut arr) = entry {
                        arr.push(val);
                    }
                    return Ok(LuaVal::Nil);
                }
            }

            let mut args = Vec::with_capacity(arg_exprs.len());
            for ae in arg_exprs {
                args.push(eval_expr(ae, env, redis_exec)?);
            }

            match callee_name.as_str() {
                "redis.call" | "redis.pcall" => {
                    if args.is_empty() {
                        return Err(String::from("ERR Please specify at least one argument for redis.call()"));
                    }
                    let cmd_argv: Vec<Vec<u8>> = args.iter().map(LuaVal::to_bytes).collect();
                    let resp = redis_exec(cmd_argv);
                    if let RespValue::Error(ref e) = resp {
                        if callee_name == "redis.call" {
                            return Err(e.clone());
                        }
                    }
                    Ok(LuaVal::from_resp(resp))
                }
                "tonumber" => match args.first().and_then(LuaVal::to_int) {
                    Some(n) => Ok(LuaVal::Int(n)),
                    None => Ok(LuaVal::Nil),
                },
                "tostring" => match args.first() {
                    Some(LuaVal::Nil) | None => Ok(LuaVal::Str(b"nil".to_vec())),
                    Some(LuaVal::Bool(true)) => Ok(LuaVal::Str(b"true".to_vec())),
                    Some(LuaVal::Bool(false)) => Ok(LuaVal::Str(b"false".to_vec())),
                    Some(v) => Ok(LuaVal::Str(v.to_bytes())),
                },
                "type" => {
                    let t = match args.first() {
                        None | Some(LuaVal::Nil) => "nil",
                        Some(LuaVal::Bool(_)) => "boolean",
                        Some(LuaVal::Int(_)) => "number",
                        Some(LuaVal::Str(_)) => "string",
                        Some(LuaVal::Array(_))
                        | Some(LuaVal::StatusOk(_))
                        | Some(LuaVal::StatusErr(_)) => "table",
                    };
                    Ok(LuaVal::Str(t.as_bytes().to_vec()))
                }
                "math.floor" => Ok(LuaVal::Int(args.first().and_then(LuaVal::to_int).unwrap_or(0))),
                "math.abs" => Ok(LuaVal::Int(
                    args.first().and_then(LuaVal::to_int).unwrap_or(0).abs(),
                )),
                "math.min" => Ok(LuaVal::Int(
                    args.iter().filter_map(LuaVal::to_int).min().unwrap_or(0),
                )),
                "math.max" => Ok(LuaVal::Int(
                    args.iter().filter_map(LuaVal::to_int).max().unwrap_or(0),
                )),
                "string.len" => Ok(LuaVal::Int(
                    args.first().map(|v| v.to_bytes().len() as i64).unwrap_or(0),
                )),
                other => Err(format!("ERR Script attempted to call unknown function '{other}'")),
            }
        }
    }
}

fn lua_eq(a: &LuaVal, b: &LuaVal) -> bool {
    match (a, b) {
        (LuaVal::Nil, LuaVal::Nil) => true,
        (LuaVal::Bool(x), LuaVal::Bool(y)) => x == y,
        (LuaVal::Int(x), LuaVal::Int(y)) => x == y,
        (LuaVal::Str(x), LuaVal::Str(y)) => x == y,
        (LuaVal::StatusOk(x), LuaVal::StatusOk(y)) => x == y,
        (LuaVal::StatusOk(x), LuaVal::Str(y)) | (LuaVal::Str(y), LuaVal::StatusOk(x)) => {
            x.as_bytes() == y.as_slice()
        }
        _ => false,
    }
}

fn lua_cmp(a: &LuaVal, b: &LuaVal) -> i32 {
    if let (Some(x), Some(y)) = (a.to_int(), b.to_int()) {
        if x < y {
            -1
        } else if x > y {
            1
        } else {
            0
        }
    } else {
        match a.to_bytes().cmp(&b.to_bytes()) {
            core::cmp::Ordering::Less => -1,
            core::cmp::Ordering::Equal => 0,
            core::cmp::Ordering::Greater => 1,
        }
    }
}
