//! Recursive-descent mathematical expression parser & Q16.16 fixed-point evaluator.
//!
//! Supports `+`, `-`, `*`, `/`, `^`, unary `-`/`+`, implicit multiplication (`2x`, `2sin(x)`),
//! parentheses, constants `pi` / `e`, variables `x` / `t` / `a` / `b` / `c`, and functions
//! `sin`, `cos`, `tan`, `abs`, `sqrt`, `ln`, `exp`, `floor`.
//!
//! Stack-safe on 64 KiB bare-metal FreeModOS via flat index-based AST (`Vec<Node>`)
//! and explicit recursion depth / token count caps.

use alloc::{format, string::String, vec::Vec};

use crate::fixed::{
    parse_q16, q_abs, q_add, q_cos, q_div, q_exp, q_floor, q_ln, q_mul, q_neg, q_pow, q_sin,
    q_sqrt, q_sub, q_tan, E_CONST, PI, Q16,
};

const MAX_TOKENS: usize = 160;
const MAX_DEPTH: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EvalEnv {
    pub x: Q16,
    pub t: Q16,
    pub a: Q16,
    pub b: Q16,
    pub c: Q16,
}

impl EvalEnv {
    #[inline]
    pub const fn cartesian(x: Q16, a: Q16, b: Q16, c: Q16) -> Self {
        Self { x, t: x, a, b, c }
    }

    #[inline]
    pub const fn polar(t: Q16, a: Q16, b: Q16, c: Q16) -> Self {
        Self { x: t, t, a, b, c }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub msg: String,
}

impl ParseError {
    fn new(msg: impl Into<String>) -> Self {
        Self { msg: msg.into() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarKind {
    X,
    T,
    A,
    B,
    C,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FuncKind {
    Sin,
    Cos,
    Tan,
    Abs,
    Sqrt,
    Ln,
    Exp,
    Floor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Num(Q16),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    LParen,
    RParen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Node {
    Num(Q16),
    Var(VarKind),
    Neg(usize),
    Bin { op: BinOp, lhs: usize, rhs: usize },
    Call { func: FuncKind, arg: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledExpr {
    nodes: Vec<Node>,
    root: usize,
}

impl CompiledExpr {
    /// Evaluate this compiled AST in Q16.16 fixed-point.
    /// Returns `None` cleanly on division-by-zero, vertical asymptotes, negative `sqrt`,
    /// non-positive `ln`, or arithmetic overflow (never panics).
    pub fn eval(&self, env: EvalEnv) -> Option<Q16> {
        self.eval_node(self.root, env)
    }

    fn eval_node(&self, idx: usize, env: EvalEnv) -> Option<Q16> {
        match *self.nodes.get(idx)? {
            Node::Num(v) => Some(v),
            Node::Var(v) => Some(match v {
                VarKind::X => env.x,
                VarKind::T => env.t,
                VarKind::A => env.a,
                VarKind::B => env.b,
                VarKind::C => env.c,
            }),
            Node::Neg(child) => q_neg(self.eval_node(child, env)?),
            Node::Bin { op, lhs, rhs } => {
                let l = self.eval_node(lhs, env)?;
                let r = self.eval_node(rhs, env)?;
                match op {
                    BinOp::Add => q_add(l, r),
                    BinOp::Sub => q_sub(l, r),
                    BinOp::Mul => q_mul(l, r),
                    BinOp::Div => q_div(l, r),
                    BinOp::Pow => q_pow(l, r),
                }
            }
            Node::Call { func, arg } => {
                let v = self.eval_node(arg, env)?;
                match func {
                    FuncKind::Sin => Some(q_sin(v)),
                    FuncKind::Cos => Some(q_cos(v)),
                    FuncKind::Tan => q_tan(v),
                    FuncKind::Abs => Some(q_abs(v)),
                    FuncKind::Sqrt => q_sqrt(v),
                    FuncKind::Ln => q_ln(v),
                    FuncKind::Exp => q_exp(v),
                    FuncKind::Floor => Some(q_floor(v)),
                }
            }
        }
    }
}

fn tokenize(input: &str) -> Result<Vec<Token>, ParseError> {
    let bytes = input.as_bytes();
    let mut i = 0usize;
    let mut tokens = Vec::new();
    while i < bytes.len() {
        let ch = bytes[i];
        if ch.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if tokens.len() >= MAX_TOKENS {
            return Err(ParseError::new("Expression too long"));
        }
        if ch.is_ascii_digit() || ch == b'.' {
            let start = i;
            let mut dots = 0usize;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                if bytes[i] == b'.' {
                    dots += 1;
                }
                i += 1;
            }
            if dots > 1 {
                return Err(ParseError::new("Invalid number"));
            }
            let slice = &input[start..i];
            let val = parse_q16(slice).ok_or_else(|| ParseError::new("Number out of range"))?;
            tokens.push(Token::Num(val));
            continue;
        }
        if ch.is_ascii_alphabetic() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                i += 1;
            }
            let ident = input[start..i].to_ascii_lowercase();
            tokens.push(Token::Ident(ident));
            continue;
        }
        let tok = match ch {
            b'+' => Token::Plus,
            b'-' => Token::Minus,
            b'*' => Token::Star,
            b'/' => Token::Slash,
            b'^' => Token::Caret,
            b'(' => Token::LParen,
            b')' => Token::RParen,
            _ => return Err(ParseError::new(format!("Unknown char '{}'", ch as char))),
        };
        tokens.push(tok);
        i += 1;
    }
    Ok(tokens)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    nodes: Vec<Node>,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<Token> {
        if self.pos < self.tokens.len() {
            let tok = self.tokens[self.pos].clone();
            self.pos += 1;
            Some(tok)
        } else {
            None
        }
    }

    fn push(&mut self, node: Node) -> usize {
        let idx = self.nodes.len();
        self.nodes.push(node);
        idx
    }

    /// `add := mul (('+' | '-') mul)*`
    fn parse_add(&mut self, depth: usize) -> Result<usize, ParseError> {
        if depth > MAX_DEPTH {
            return Err(ParseError::new("Nesting too deep"));
        }
        let mut lhs = self.parse_mul(depth + 1)?;
        while let Some(tok) = self.peek() {
            let op = match tok {
                Token::Plus => BinOp::Add,
                Token::Minus => BinOp::Sub,
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_mul(depth + 1)?;
            lhs = self.push(Node::Bin { op, lhs, rhs });
        }
        Ok(lhs)
    }

    /// `mul := unary (('*' | '/' | implicit) unary)*`
    fn parse_mul(&mut self, depth: usize) -> Result<usize, ParseError> {
        if depth > MAX_DEPTH {
            return Err(ParseError::new("Nesting too deep"));
        }
        let mut lhs = self.parse_unary(depth + 1)?;
        while let Some(tok) = self.peek() {
            match tok {
                Token::Star => {
                    self.pos += 1;
                    let rhs = self.parse_unary(depth + 1)?;
                    lhs = self.push(Node::Bin {
                        op: BinOp::Mul,
                        lhs,
                        rhs,
                    });
                }
                Token::Slash => {
                    self.pos += 1;
                    let rhs = self.parse_unary(depth + 1)?;
                    lhs = self.push(Node::Bin {
                        op: BinOp::Div,
                        lhs,
                        rhs,
                    });
                }
                // Implicit multiplication: e.g. `2x`, `2sin(x)`, `(x+1)(x-1)`, `a(x)`
                Token::Ident(_) | Token::LParen | Token::Num(_) => {
                    let rhs = self.parse_pow(depth + 1)?;
                    lhs = self.push(Node::Bin {
                        op: BinOp::Mul,
                        lhs,
                        rhs,
                    });
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    /// `unary := ('+' | '-') unary | pow`
    /// Note: `-x^2` binds as `-(x^2)` per standard mathematical convention.
    fn parse_unary(&mut self, depth: usize) -> Result<usize, ParseError> {
        if depth > MAX_DEPTH {
            return Err(ParseError::new("Nesting too deep"));
        }
        match self.peek() {
            Some(Token::Plus) => {
                self.pos += 1;
                self.parse_unary(depth + 1)
            }
            Some(Token::Minus) => {
                self.pos += 1;
                let inner = self.parse_unary(depth + 1)?;
                Ok(self.push(Node::Neg(inner)))
            }
            _ => self.parse_pow(depth + 1),
        }
    }

    /// `pow := primary ('^' unary)?` (right-associative: `2^3^2 = 2^(3^2)`, `2^-3 = 2^(-3)`).
    fn parse_pow(&mut self, depth: usize) -> Result<usize, ParseError> {
        if depth > MAX_DEPTH {
            return Err(ParseError::new("Nesting too deep"));
        }
        let lhs = self.parse_primary(depth + 1)?;
        if matches!(self.peek(), Some(Token::Caret)) {
            self.pos += 1;
            let rhs = self.parse_unary(depth + 1)?;
            Ok(self.push(Node::Bin {
                op: BinOp::Pow,
                lhs,
                rhs,
            }))
        } else {
            Ok(lhs)
        }
    }

    fn parse_primary(&mut self, depth: usize) -> Result<usize, ParseError> {
        if depth > MAX_DEPTH {
            return Err(ParseError::new("Nesting too deep"));
        }
        match self.next() {
            Some(Token::Num(v)) => Ok(self.push(Node::Num(v))),
            Some(Token::LParen) => {
                let expr = self.parse_add(depth + 1)?;
                match self.next() {
                    Some(Token::RParen) => Ok(expr),
                    _ => Err(ParseError::new("Unmatched '('")),
                }
            }
            Some(Token::Ident(name)) => {
                if let Some(func) = parse_func_name(&name) {
                    if !matches!(self.next(), Some(Token::LParen)) {
                        return Err(ParseError::new(format!("Expected '(' after {name}")));
                    }
                    let arg = self.parse_add(depth + 1)?;
                    if !matches!(self.next(), Some(Token::RParen)) {
                        return Err(ParseError::new(format!("Unmatched '(' in {name}()")));
                    }
                    return Ok(self.push(Node::Call { func, arg }));
                }
                match name.as_str() {
                    "pi" => Ok(self.push(Node::Num(PI))),
                    "e" => Ok(self.push(Node::Num(E_CONST))),
                    "x" => Ok(self.push(Node::Var(VarKind::X))),
                    "t" => Ok(self.push(Node::Var(VarKind::T))),
                    "a" => Ok(self.push(Node::Var(VarKind::A))),
                    "b" => Ok(self.push(Node::Var(VarKind::B))),
                    "c" => Ok(self.push(Node::Var(VarKind::C))),
                    _ => Err(ParseError::new(format!("Unknown symbol '{name}'"))),
                }
            }
            Some(Token::RParen) => Err(ParseError::new("Unexpected ')'")),
            Some(_) => Err(ParseError::new("Unexpected operator")),
            None => Err(ParseError::new("Unexpected end of expr")),
        }
    }
}

fn parse_func_name(name: &str) -> Option<FuncKind> {
    match name {
        "sin" => Some(FuncKind::Sin),
        "cos" => Some(FuncKind::Cos),
        "tan" => Some(FuncKind::Tan),
        "abs" => Some(FuncKind::Abs),
        "sqrt" => Some(FuncKind::Sqrt),
        "ln" => Some(FuncKind::Ln),
        "exp" => Some(FuncKind::Exp),
        "floor" => Some(FuncKind::Floor),
        _ => None,
    }
}

/// Parse an expression string into a compiled AST.
/// Leading `y=`, `f(x)=`, or `r=` prefixes are gracefully stripped if typed by the user.
pub fn parse_expr(raw: &str) -> Result<CompiledExpr, ParseError> {
    let trimmed = raw.trim();
    let body = if let Some(eq_idx) = trimmed.find('=') {
        trimmed[eq_idx + 1..].trim()
    } else {
        trimmed
    };
    if body.is_empty() {
        return Err(ParseError::new("Empty expression"));
    }
    let tokens = tokenize(body)?;
    if tokens.is_empty() {
        return Err(ParseError::new("Empty expression"));
    }
    let mut parser = Parser {
        tokens,
        pos: 0,
        nodes: Vec::with_capacity(16),
    };
    let root = parser.parse_add(0)?;
    if parser.pos < parser.tokens.len() {
        return Err(ParseError::new("Unexpected trailing token"));
    }
    Ok(CompiledExpr {
        nodes: parser.nodes,
        root,
    })
}
