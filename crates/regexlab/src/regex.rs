//! RegexLab — 100% original pure-Rust `no_std` regular expression parser,
//! bytecode compiler, ReDoS-safe bounded iterative VM (`MAX_STEPS = 50_000`),
//! AST human explanation generator, and `$0..$9` substitution engine.
//!
//! Strictly pure integer (`#![deny(clippy::float_arithmetic)]`) and zero recursion
//! during matching so it runs safely on FreeModOS's 64 KiB bare-metal stack.

use alloc::{boxed::Box, format, string::String, vec, vec::Vec};

/// Strict step guard cap to prevent catastrophic backtracking (ReDoS).
pub const MAX_STEPS: usize = 50_000;
/// Maximum parenthesized group nesting depth during parsing (stack safety).
pub const MAX_NESTING: usize = 32;
/// Maximum numeric quantifier expansion `{m,n}`.
pub const MAX_REPEAT_UNROLL: u32 = 128;
/// Maximum number of capture groups supported.
pub const MAX_GROUPS: usize = 32;
/// Maximum number of matches collected per execution pass.
pub const MAX_MATCHES: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegexFlags {
    pub global: bool,
    pub ignore_case: bool,
    pub multiline: bool,
    pub dot_all: bool,
}

impl Default for RegexFlags {
    fn default() -> Self {
        Self {
            global: true,
            ignore_case: false,
            multiline: true,
            dot_all: false,
        }
    }
}

impl RegexFlags {
    pub fn as_str(&self) -> String {
        let mut s = String::new();
        if self.global {
            s.push('g');
        }
        if self.ignore_case {
            s.push('i');
        }
        if self.multiline {
            s.push('m');
        }
        if self.dot_all {
            s.push('s');
        }
        s
    }

    pub fn from_str(s: &str) -> Self {
        let mut f = Self {
            global: false,
            ignore_case: false,
            multiline: false,
            dot_all: false,
        };
        for ch in s.chars() {
            match ch {
                'g' | 'G' => f.global = true,
                'i' | 'I' => f.ignore_case = true,
                'm' | 'M' => f.multiline = true,
                's' | 'S' => f.dot_all = true,
                _ => {}
            }
        }
        f
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegexError {
    pub offset: usize,
    pub message: String,
}

impl RegexError {
    fn new(offset: usize, msg: impl Into<String>) -> Self {
        Self {
            offset,
            message: msg.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shorthand {
    Digit,
    NonDigit,
    Word,
    NonWord,
    Space,
    NonSpace,
}

impl Shorthand {
    #[inline]
    pub fn matches(self, c: char) -> bool {
        match self {
            Self::Digit => c.is_ascii_digit(),
            Self::NonDigit => !c.is_ascii_digit(),
            Self::Word => is_word_char(c),
            Self::NonWord => !is_word_char(c),
            Self::Space => is_space_char(c),
            Self::NonSpace => !is_space_char(c),
        }
    }

    pub fn token(self) -> &'static str {
        match self {
            Self::Digit => "\\d",
            Self::NonDigit => "\\D",
            Self::Word => "\\w",
            Self::NonWord => "\\W",
            Self::Space => "\\s",
            Self::NonSpace => "\\S",
        }
    }

    pub fn desc(self) -> &'static str {
        match self {
            Self::Digit => "Digit (0-9)",
            Self::NonDigit => "Non-digit (anything except 0-9)",
            Self::Word => "Word character (a-z, A-Z, 0-9, _)",
            Self::NonWord => "Non-word character",
            Self::Space => "Whitespace (space, tab, newline)",
            Self::NonSpace => "Non-whitespace character",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    Start,
    End,
    WordBoundary,
    NonWordBoundary,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClassItem {
    Char(char),
    Range(char, char),
    Shorthand(Shorthand),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharClass {
    pub negated: bool,
    pub items: Vec<ClassItem>,
    pub raw: String,
}

impl CharClass {
    #[inline]
    pub fn matches(&self, c: char, ignore_case: bool) -> bool {
        let mut hit = false;
        for item in &self.items {
            match *item {
                ClassItem::Char(ch) => {
                    if chars_eq(c, ch, ignore_case) {
                        hit = true;
                        break;
                    }
                }
                ClassItem::Range(lo, hi) => {
                    if char_in_range(c, lo, hi, ignore_case) {
                        hit = true;
                        break;
                    }
                }
                ClassItem::Shorthand(sh) => {
                    if sh.matches(c) {
                        hit = true;
                        break;
                    }
                }
            }
        }
        if self.negated { !hit } else { hit }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ast {
    Empty,
    Literal { ch: char, escaped: bool },
    Dot,
    Shorthand(Shorthand),
    Anchor(Anchor),
    Class(CharClass),
    Seq(Vec<Ast>),
    Alt(Vec<Ast>),
    Group {
        index: Option<usize>, // Some(1..) capturing, None (?:...)
        body: Box<Ast>,
    },
    Repeat {
        body: Box<Ast>,
        min: u32,
        max: Option<u32>,
        greedy: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplainStep {
    pub depth: u8,
    pub token: String,
    pub summary: String,
    pub group_idx: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureSpan {
    pub char_start: usize,
    pub char_end: usize,
    pub byte_start: usize,
    pub byte_end: usize,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchRecord {
    pub index: usize, // 0-based match index
    pub line: usize,  // 1-based line number
    pub col: usize,   // 1-based char column
    pub char_start: usize,
    pub char_end: usize,
    pub byte_start: usize,
    pub byte_end: usize,
    /// `groups[0]` is `$0` (full match); `groups[1..=group_count]` are `$1..$N`.
    pub groups: Vec<Option<CaptureSpan>>,
}

impl MatchRecord {
    pub fn full_text(&self) -> &str {
        self.groups
            .first()
            .and_then(|g| g.as_ref())
            .map(|g| g.text.as_str())
            .unwrap_or("")
    }

    pub fn group_text(&self, idx: usize) -> Option<&str> {
        self.groups
            .get(idx)
            .and_then(|g| g.as_ref())
            .map(|g| g.text.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStatus {
    Ok,
    StepLimitExceeded,
    MatchCapReached,
}

#[derive(Debug, Clone)]
pub struct MatchOutput {
    pub matches: Vec<MatchRecord>,
    pub steps: usize,
    pub status: RunStatus,
}

#[derive(Debug, Clone)]
enum Inst {
    Char(char),
    AnyChar,
    Class(CharClass),
    Shorthand(Shorthand),
    Anchor(Anchor),
    Save(usize),
    Jmp(usize),
    Split(usize, usize),
    ZeroGuardBegin(usize),
    ZeroGuardCheck(usize),
    Match,
}

#[derive(Debug, Clone)]
pub struct CompiledRegex {
    pub flags: RegexFlags,
    pub ast: Ast,
    pub group_count: usize,
    guard_count: usize,
    code: Vec<Inst>,
}

#[inline]
pub fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

#[inline]
pub fn is_space_char(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0B' | '\x0C')
}

#[inline]
fn chars_eq(a: char, b: char, ignore_case: bool) -> bool {
    if ignore_case {
        a.to_ascii_lowercase() == b.to_ascii_lowercase()
    } else {
        a == b
    }
}

#[inline]
fn char_in_range(c: char, lo: char, hi: char, ignore_case: bool) -> bool {
    if c >= lo && c <= hi {
        return true;
    }
    if ignore_case && c.is_ascii_alphabetic() {
        let low = c.to_ascii_lowercase();
        let up = c.to_ascii_uppercase();
        if (low >= lo && low <= hi) || (up >= lo && up <= hi) {
            return true;
        }
    }
    false
}

// ============================================================================
// Recursive-Descent Regex Parser (depth-guarded for 64 KiB stack safety)
// ============================================================================

struct Parser {
    chars: Vec<char>,
    pos: usize,
    group_count: usize,
    depth: usize,
}

impl Parser {
    fn new(pattern: &str) -> Self {
        Self {
            chars: pattern.chars().collect(),
            pos: 0,
            group_count: 0,
            depth: 0,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.chars.get(self.pos + offset).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += 1;
        Some(ch)
    }

    fn parse_alt(&mut self) -> Result<Ast, RegexError> {
        let mut branches = Vec::new();
        branches.push(self.parse_seq()?);
        while self.peek() == Some('|') {
            self.bump();
            branches.push(self.parse_seq()?);
        }
        if branches.len() == 1 {
            Ok(branches.pop().unwrap_or(Ast::Empty))
        } else {
            Ok(Ast::Alt(branches))
        }
    }

    fn parse_seq(&mut self) -> Result<Ast, RegexError> {
        let mut items = Vec::new();
        while let Some(ch) = self.peek() {
            if ch == ')' || ch == '|' {
                break;
            }
            let atom_start = self.pos;
            let atom = self.parse_atom()?;
            let quantified = self.parse_optional_quantifier(atom, atom_start)?;
            items.push(quantified);
        }
        match items.len() {
            0 => Ok(Ast::Empty),
            1 => Ok(items.pop().unwrap_or(Ast::Empty)),
            _ => Ok(Ast::Seq(items)),
        }
    }

    fn parse_atom(&mut self) -> Result<Ast, RegexError> {
        let start = self.pos;
        let ch = self
            .bump()
            .ok_or_else(|| RegexError::new(start, "Unexpected end of pattern"))?;
        match ch {
            '.' => Ok(Ast::Dot),
            '^' => Ok(Ast::Anchor(Anchor::Start)),
            '$' => Ok(Ast::Anchor(Anchor::End)),
            '[' => self.parse_char_class(start),
            '(' => self.parse_group(start),
            '\\' => self.parse_escape(start),
            '*' | '+' | '?' => Err(RegexError::new(
                start,
                format!("Nothing to repeat before '{ch}'"),
            )),
            ')' => Err(RegexError::new(start, "Unmatched closing ')'")),
            other => Ok(Ast::Literal {
                ch: other,
                escaped: false,
            }),
        }
    }

    fn parse_group(&mut self, open_pos: usize) -> Result<Ast, RegexError> {
        if self.depth >= MAX_NESTING {
            return Err(RegexError::new(
                open_pos,
                format!("Maximum group nesting depth ({MAX_NESTING}) exceeded"),
            ));
        }
        self.depth += 1;
        let index = if self.peek() == Some('?') {
            if self.peek_at(1) == Some(':') {
                self.pos += 2;
                None
            } else {
                self.depth -= 1;
                return Err(RegexError::new(
                    self.pos,
                    "Unsupported group modifier (use '(?:...)' for non-capturing)",
                ));
            }
        } else {
            if self.group_count >= MAX_GROUPS {
                self.depth -= 1;
                return Err(RegexError::new(
                    open_pos,
                    format!("Maximum capture group count ({MAX_GROUPS}) exceeded"),
                ));
            }
            self.group_count += 1;
            Some(self.group_count)
        };

        let body = self.parse_alt()?;
        if self.bump() != Some(')') {
            self.depth -= 1;
            return Err(RegexError::new(open_pos, "Unclosed group '('"));
        }
        self.depth -= 1;
        Ok(Ast::Group {
            index,
            body: Box::new(body),
        })
    }

    fn parse_escape(&mut self, slash_pos: usize) -> Result<Ast, RegexError> {
        let esc = self
            .bump()
            .ok_or_else(|| RegexError::new(slash_pos, "Trailing backslash '\\'"))?;
        match esc {
            'd' => Ok(Ast::Shorthand(Shorthand::Digit)),
            'D' => Ok(Ast::Shorthand(Shorthand::NonDigit)),
            'w' => Ok(Ast::Shorthand(Shorthand::Word)),
            'W' => Ok(Ast::Shorthand(Shorthand::NonWord)),
            's' => Ok(Ast::Shorthand(Shorthand::Space)),
            'S' => Ok(Ast::Shorthand(Shorthand::NonSpace)),
            'b' => Ok(Ast::Anchor(Anchor::WordBoundary)),
            'B' => Ok(Ast::Anchor(Anchor::NonWordBoundary)),
            'n' => Ok(Ast::Literal {
                ch: '\n',
                escaped: true,
            }),
            'r' => Ok(Ast::Literal {
                ch: '\r',
                escaped: true,
            }),
            't' => Ok(Ast::Literal {
                ch: '\t',
                escaped: true,
            }),
            'x' => {
                let h1 = self.peek().and_then(|c| c.to_digit(16));
                let h2 = self.peek_at(1).and_then(|c| c.to_digit(16));
                if let (Some(a), Some(b)) = (h1, h2) {
                    self.pos += 2;
                    let val = ((a << 4) | b) as u8 as char;
                    Ok(Ast::Literal {
                        ch: val,
                        escaped: true,
                    })
                } else {
                    Err(RegexError::new(slash_pos, "Invalid hex escape \\xHH"))
                }
            }
            other => Ok(Ast::Literal {
                ch: other,
                escaped: true,
            }),
        }
    }

    fn parse_class_atom(&mut self) -> Result<ClassItem, RegexError> {
        let start = self.pos;
        let ch = self
            .bump()
            .ok_or_else(|| RegexError::new(start, "Unclosed character class '['"))?;
        if ch != '\\' {
            return Ok(ClassItem::Char(ch));
        }
        let esc = self
            .bump()
            .ok_or_else(|| RegexError::new(start, "Trailing backslash inside '[...]'"))?;
        match esc {
            'd' => Ok(ClassItem::Shorthand(Shorthand::Digit)),
            'D' => Ok(ClassItem::Shorthand(Shorthand::NonDigit)),
            'w' => Ok(ClassItem::Shorthand(Shorthand::Word)),
            'W' => Ok(ClassItem::Shorthand(Shorthand::NonWord)),
            's' => Ok(ClassItem::Shorthand(Shorthand::Space)),
            'S' => Ok(ClassItem::Shorthand(Shorthand::NonSpace)),
            'n' => Ok(ClassItem::Char('\n')),
            'r' => Ok(ClassItem::Char('\r')),
            't' => Ok(ClassItem::Char('\t')),
            other => Ok(ClassItem::Char(other)),
        }
    }

    fn parse_char_class(&mut self, open_pos: usize) -> Result<Ast, RegexError> {
        let negated = if self.peek() == Some('^') {
            self.bump();
            true
        } else {
            false
        };
        let mut items = Vec::new();
        let mut first = true;
        while let Some(ch) = self.peek() {
            if ch == ']' && !first {
                self.bump();
                let raw: String = self.chars[open_pos..self.pos].iter().collect();
                return Ok(Ast::Class(CharClass {
                    negated,
                    items,
                    raw,
                }));
            }
            first = false;
            let item_pos = self.pos;
            let atom = self.parse_class_atom()?;
            if let ClassItem::Char(lo) = atom {
                if self.peek() == Some('-') && self.peek_at(1).is_some() && self.peek_at(1) != Some(']') {
                    self.bump(); // consume '-'
                    let rhs_pos = self.pos;
                    let rhs = self.parse_class_atom()?;
                    if let ClassItem::Char(hi) = rhs {
                        if lo > hi {
                            return Err(RegexError::new(
                                item_pos,
                                format!("Invalid range '{lo}-{hi}': start exceeds end"),
                            ));
                        }
                        items.push(ClassItem::Range(lo, hi));
                        continue;
                    } else {
                        return Err(RegexError::new(
                            rhs_pos,
                            "Character range end cannot be a shorthand class",
                        ));
                    }
                }
            }
            items.push(atom);
        }
        Err(RegexError::new(open_pos, "Unclosed character class '['"))
    }

    fn parse_optional_quantifier(
        &mut self,
        atom: Ast,
        atom_start: usize,
    ) -> Result<Ast, RegexError> {
        let q_pos = self.pos;
        let (min, max) = match self.peek() {
            Some('*') => {
                self.bump();
                (0u32, None)
            }
            Some('+') => {
                self.bump();
                (1u32, None)
            }
            Some('?') => {
                self.bump();
                (0u32, Some(1u32))
            }
            Some('{') => match self.try_parse_brace_quantifier()? {
                Some(bounds) => bounds,
                None => return Ok(atom),
            },
            _ => return Ok(atom),
        };

        if matches!(atom, Ast::Anchor(_)) {
            return Err(RegexError::new(
                atom_start,
                "Cannot apply quantifier to zero-width anchor",
            ));
        }

        let greedy = if self.peek() == Some('?') {
            self.bump();
            false
        } else {
            true
        };

        // Guard stacked ungrouped quantifiers like `a**` or `a++`
        if matches!(self.peek(), Some('*') | Some('+')) {
            return Err(RegexError::new(
                q_pos + 1,
                "Multiple ungrouped quantifiers in sequence",
            ));
        }

        Ok(Ast::Repeat {
            body: Box::new(atom),
            min,
            max,
            greedy,
        })
    }

    fn try_parse_brace_quantifier(&mut self) -> Result<Option<(u32, Option<u32>)>, RegexError> {
        let save = self.pos;
        if self.bump() != Some('{') {
            return Ok(None);
        }
        let mut min_val: u32 = 0;
        let mut has_min = false;
        while let Some(c) = self.peek() {
            if let Some(d) = c.to_digit(10) {
                has_min = true;
                min_val = min_val.saturating_mul(10).saturating_add(d);
                self.bump();
            } else {
                break;
            }
        }
        if !has_min {
            self.pos = save;
            return Ok(None);
        }
        match self.peek() {
            Some('}') => {
                self.bump();
                if min_val > MAX_REPEAT_UNROLL {
                    return Err(RegexError::new(
                        save,
                        format!("Quantifier {{{min_val}}} exceeds max ({MAX_REPEAT_UNROLL})"),
                    ));
                }
                Ok(Some((min_val, Some(min_val))))
            }
            Some(',') => {
                self.bump();
                if self.peek() == Some('}') {
                    self.bump();
                    if min_val > MAX_REPEAT_UNROLL {
                        return Err(RegexError::new(
                            save,
                            format!("Quantifier {{{min_val},}} exceeds max ({MAX_REPEAT_UNROLL})"),
                        ));
                    }
                    return Ok(Some((min_val, None)));
                }
                let mut max_val: u32 = 0;
                let mut has_max = false;
                while let Some(c) = self.peek() {
                    if let Some(d) = c.to_digit(10) {
                        has_max = true;
                        max_val = max_val.saturating_mul(10).saturating_add(d);
                        self.bump();
                    } else {
                        break;
                    }
                }
                if has_max && self.peek() == Some('}') {
                    self.bump();
                    if max_val < min_val {
                        return Err(RegexError::new(
                            save,
                            format!("Invalid quantifier {{{min_val},{max_val}}}: min > max"),
                        ));
                    }
                    if max_val > MAX_REPEAT_UNROLL {
                        return Err(RegexError::new(
                            save,
                            format!(
                                "Quantifier {{{min_val},{max_val}}} exceeds max ({MAX_REPEAT_UNROLL})"
                            ),
                        ));
                    }
                    Ok(Some((min_val, Some(max_val))))
                } else {
                    self.pos = save;
                    Ok(None)
                }
            }
            _ => {
                self.pos = save;
                Ok(None)
            }
        }
    }
}

// ============================================================================
// Bytecode Compiler
// ============================================================================

struct Compiler {
    code: Vec<Inst>,
    guard_count: usize,
}

impl Compiler {
    fn new() -> Self {
        Self {
            code: Vec::new(),
            guard_count: 0,
        }
    }

    fn emit(&mut self, inst: Inst) -> usize {
        let idx = self.code.len();
        self.code.push(inst);
        idx
    }

    fn compile_ast(&mut self, ast: &Ast) {
        match ast {
            Ast::Empty => {}
            Ast::Literal { ch, .. } => {
                self.emit(Inst::Char(*ch));
            }
            Ast::Dot => {
                self.emit(Inst::AnyChar);
            }
            Ast::Shorthand(sh) => {
                self.emit(Inst::Shorthand(*sh));
            }
            Ast::Anchor(a) => {
                self.emit(Inst::Anchor(*a));
            }
            Ast::Class(cc) => {
                self.emit(Inst::Class(cc.clone()));
            }
            Ast::Seq(items) => {
                for item in items {
                    self.compile_ast(item);
                }
            }
            Ast::Alt(branches) => {
                if branches.is_empty() {
                    return;
                }
                let mut end_jmps = Vec::with_capacity(branches.len());
                for (i, branch) in branches.iter().enumerate() {
                    let is_last = i + 1 == branches.len();
                    if !is_last {
                        let split_idx = self.emit(Inst::Split(0, 0));
                        let b_start = self.code.len();
                        self.compile_ast(branch);
                        let jmp_idx = self.emit(Inst::Jmp(0));
                        end_jmps.push(jmp_idx);
                        let next_branch = self.code.len();
                        self.code[split_idx] = Inst::Split(b_start, next_branch);
                    } else {
                        self.compile_ast(branch);
                    }
                }
                let end_pc = self.code.len();
                for j in end_jmps {
                    self.code[j] = Inst::Jmp(end_pc);
                }
            }
            Ast::Group { index, body } => {
                if let Some(g) = *index {
                    self.emit(Inst::Save(g * 2));
                    self.compile_ast(body);
                    self.emit(Inst::Save(g * 2 + 1));
                } else {
                    self.compile_ast(body);
                }
            }
            Ast::Repeat {
                body,
                min,
                max,
                greedy,
            } => {
                for _ in 0..*min {
                    self.compile_ast(body);
                }
                match *max {
                    Some(hi) => {
                        let opt = hi.saturating_sub(*min);
                        for _ in 0..opt {
                            let split_idx = self.emit(Inst::Split(0, 0));
                            let b_start = self.code.len();
                            self.compile_ast(body);
                            let after = self.code.len();
                            self.code[split_idx] = if *greedy {
                                Inst::Split(b_start, after)
                            } else {
                                Inst::Split(after, b_start)
                            };
                        }
                    }
                    None => {
                        let guard = self.guard_count;
                        self.guard_count += 1;
                        let loop_pc = self.emit(Inst::Split(0, 0));
                        let b_start = self.code.len();
                        self.emit(Inst::ZeroGuardBegin(guard));
                        self.compile_ast(body);
                        self.emit(Inst::ZeroGuardCheck(guard));
                        self.emit(Inst::Jmp(loop_pc));
                        let after = self.code.len();
                        self.code[loop_pc] = if *greedy {
                            Inst::Split(b_start, after)
                        } else {
                            Inst::Split(after, b_start)
                        };
                    }
                }
            }
        }
    }
}

// ============================================================================
// Iterative Trail-Based Backtracking VM (Zero Recursion, Bounded Steps)
// ============================================================================

enum StackFrame {
    Branch { pc: usize, pos: usize },
    RestoreCap { slot: usize, prev: Option<usize> },
    RestoreGuard { slot: usize, prev: Option<usize> },
}

enum AnchorExecResult {
    Matched(Vec<Option<usize>>),
    NoMatch,
    StepLimit,
}

impl CompiledRegex {
    pub fn compile(pattern: &str, flags: RegexFlags) -> Result<Self, RegexError> {
        let mut parser = Parser::new(pattern);
        let ast = parser.parse_alt()?;
        if parser.pos < parser.chars.len() {
            let bad = parser.chars[parser.pos];
            return Err(RegexError::new(
                parser.pos,
                format!("Unexpected token '{bad}'"),
            ));
        }

        let mut compiler = Compiler::new();
        compiler.emit(Inst::Save(0));
        compiler.compile_ast(&ast);
        compiler.emit(Inst::Save(1));
        compiler.emit(Inst::Match);

        Ok(Self {
            flags,
            ast,
            group_count: parser.group_count,
            guard_count: compiler.guard_count,
            code: compiler.code,
        })
    }

    pub fn opcode_count(&self) -> usize {
        self.code.len()
    }

    /// Execute compiled regex against `text` with strict `MAX_STEPS` ReDoS guard.
    pub fn execute(&self, text: &str) -> MatchOutput {
        self.execute_with_limit(text, MAX_STEPS)
    }

    pub fn execute_with_limit(&self, text: &str, step_limit: usize) -> MatchOutput {
        let chars: Vec<char> = text.chars().collect();
        let mut char_to_byte: Vec<usize> = Vec::with_capacity(chars.len() + 1);
        for (bidx, _) in text.char_indices() {
            char_to_byte.push(bidx);
        }
        char_to_byte.push(text.len());

        // Precompute line starts for fast (line, col) reporting
        let mut line_starts: Vec<usize> = vec![0];
        for (i, &ch) in chars.iter().enumerate() {
            if ch == '\n' {
                line_starts.push(i + 1);
            }
        }

        let mut matches = Vec::new();
        let mut total_steps: usize = 0;
        let mut status = RunStatus::Ok;
        let mut search_pos: usize = 0;

        while search_pos <= chars.len() {
            if total_steps >= step_limit {
                status = RunStatus::StepLimitExceeded;
                break;
            }
            let budget = step_limit - total_steps;
            let (res, used) = self.run_at(&chars, search_pos, budget);
            total_steps = total_steps.saturating_add(used);

            match res {
                AnchorExecResult::StepLimit => {
                    status = RunStatus::StepLimitExceeded;
                    break;
                }
                AnchorExecResult::NoMatch => {
                    search_pos += 1;
                }
                AnchorExecResult::Matched(caps) => {
                    let c_start = caps[0].unwrap_or(search_pos);
                    let c_end = caps[1].unwrap_or(c_start);
                    let b_start = char_to_byte[c_start];
                    let b_end = char_to_byte[c_end];
                    let (line, col) = char_pos_to_line_col(&line_starts, c_start);

                    let mut groups = Vec::with_capacity(self.group_count + 1);
                    for g in 0..=self.group_count {
                        let gs = caps[g * 2];
                        let ge = caps[g * 2 + 1];
                        if let (Some(s), Some(e)) = (gs, ge) {
                            if e >= s && e <= chars.len() {
                                let bs = char_to_byte[s];
                                let be = char_to_byte[e];
                                groups.push(Some(CaptureSpan {
                                    char_start: s,
                                    char_end: e,
                                    byte_start: bs,
                                    byte_end: be,
                                    text: String::from(&text[bs..be]),
                                }));
                            } else {
                                groups.push(None);
                            }
                        } else {
                            groups.push(None);
                        }
                    }

                    matches.push(MatchRecord {
                        index: matches.len(),
                        line,
                        col,
                        char_start: c_start,
                        char_end: c_end,
                        byte_start: b_start,
                        byte_end: b_end,
                        groups,
                    });

                    if !self.flags.global {
                        break;
                    }
                    if matches.len() >= MAX_MATCHES {
                        status = RunStatus::MatchCapReached;
                        break;
                    }
                    if c_end > search_pos {
                        search_pos = c_end;
                    } else {
                        search_pos += 1;
                    }
                }
            }
        }

        MatchOutput {
            matches,
            steps: total_steps,
            status,
        }
    }

    /// Test whether this regex finds at least one match in `text` (bounded).
    pub fn is_match(&self, text: &str) -> (bool, RunStatus, usize) {
        let mut single = self.clone();
        single.flags.global = false;
        let out = single.execute(text);
        (!out.matches.is_empty(), out.status, out.steps)
    }

    fn run_at(
        &self,
        chars: &[char],
        start_pos: usize,
        step_budget: usize,
    ) -> (AnchorExecResult, usize) {
        let slot_count = (self.group_count + 1) * 2;
        let mut caps: Vec<Option<usize>> = vec![None; slot_count];
        let mut guards: Vec<Option<usize>> = vec![None; self.guard_count];
        let mut stack: Vec<StackFrame> = Vec::with_capacity(64);

        let mut pc: usize = 0;
        let mut pos: usize = start_pos;
        let mut steps: usize = 0;

        loop {
            if steps >= step_budget {
                return (AnchorExecResult::StepLimit, steps);
            }
            steps += 1;

            let failed = match &self.code[pc] {
                Inst::Char(expected) => {
                    if let Some(&actual) = chars.get(pos) {
                        if chars_eq(actual, *expected, self.flags.ignore_case) {
                            pos += 1;
                            pc += 1;
                            false
                        } else {
                            true
                        }
                    } else {
                        true
                    }
                }
                Inst::AnyChar => {
                    if let Some(&actual) = chars.get(pos) {
                        if self.flags.dot_all || actual != '\n' {
                            pos += 1;
                            pc += 1;
                            false
                        } else {
                            true
                        }
                    } else {
                        true
                    }
                }
                Inst::Class(cc) => {
                    if let Some(&actual) = chars.get(pos) {
                        if cc.matches(actual, self.flags.ignore_case) {
                            pos += 1;
                            pc += 1;
                            false
                        } else {
                            true
                        }
                    } else {
                        true
                    }
                }
                Inst::Shorthand(sh) => {
                    if let Some(&actual) = chars.get(pos) {
                        if sh.matches(actual) {
                            pos += 1;
                            pc += 1;
                            false
                        } else {
                            true
                        }
                    } else {
                        true
                    }
                }
                Inst::Anchor(anchor) => {
                    let ok = match anchor {
                        Anchor::Start => {
                            pos == 0 || (self.flags.multiline && pos > 0 && chars[pos - 1] == '\n')
                        }
                        Anchor::End => {
                            pos == chars.len()
                                || (self.flags.multiline && pos < chars.len() && chars[pos] == '\n')
                        }
                        Anchor::WordBoundary => {
                            let prev_w = pos > 0 && is_word_char(chars[pos - 1]);
                            let curr_w = pos < chars.len() && is_word_char(chars[pos]);
                            prev_w != curr_w
                        }
                        Anchor::NonWordBoundary => {
                            let prev_w = pos > 0 && is_word_char(chars[pos - 1]);
                            let curr_w = pos < chars.len() && is_word_char(chars[pos]);
                            prev_w == curr_w
                        }
                    };
                    if ok {
                        pc += 1;
                        false
                    } else {
                        true
                    }
                }
                Inst::Save(slot) => {
                    let s = *slot;
                    let prev = caps[s];
                    stack.push(StackFrame::RestoreCap { slot: s, prev });
                    caps[s] = Some(pos);
                    pc += 1;
                    false
                }
                Inst::Jmp(target) => {
                    pc = *target;
                    false
                }
                Inst::Split(first, second) => {
                    stack.push(StackFrame::Branch {
                        pc: *second,
                        pos,
                    });
                    pc = *first;
                    false
                }
                Inst::ZeroGuardBegin(g) => {
                    let slot = *g;
                    let prev = guards[slot];
                    stack.push(StackFrame::RestoreGuard { slot, prev });
                    guards[slot] = Some(pos);
                    pc += 1;
                    false
                }
                Inst::ZeroGuardCheck(g) => {
                    if guards[*g] == Some(pos) {
                        true
                    } else {
                        pc += 1;
                        false
                    }
                }
                Inst::Match => {
                    return (AnchorExecResult::Matched(caps), steps);
                }
            };

            if failed {
                let mut resumed = false;
                while let Some(frame) = stack.pop() {
                    match frame {
                        StackFrame::RestoreCap { slot, prev } => {
                            caps[slot] = prev;
                        }
                        StackFrame::RestoreGuard { slot, prev } => {
                            guards[slot] = prev;
                        }
                        StackFrame::Branch {
                            pc: next_pc,
                            pos: next_pos,
                        } => {
                            pc = next_pc;
                            pos = next_pos;
                            resumed = true;
                            break;
                        }
                    }
                }
                if !resumed {
                    return (AnchorExecResult::NoMatch, steps);
                }
            }
        }
    }

    /// Generate human-readable token-by-token explanation from the compiled AST.
    pub fn explain(&self) -> Vec<ExplainStep> {
        let mut out = Vec::new();
        explain_ast(&self.ast, 0, self.flags, &mut out);
        if out.is_empty() {
            out.push(ExplainStep {
                depth: 0,
                token: String::from("(empty)"),
                summary: String::from("Matches empty string at every position"),
                group_idx: None,
            });
        }
        out
    }
}

fn char_pos_to_line_col(line_starts: &[usize], char_pos: usize) -> (usize, usize) {
    let idx = match line_starts.binary_search(&char_pos) {
        Ok(i) => i,
        Err(i) => i.saturating_sub(1),
    };
    let line = idx + 1;
    let col = char_pos.saturating_sub(line_starts[idx]) + 1;
    (line, col)
}

// ============================================================================
// AST Human Explanation Generator
// ============================================================================

fn quantifier_suffix(min: u32, max: Option<u32>, greedy: bool) -> String {
    let base = match (min, max) {
        (0, None) => String::from("*"),
        (1, None) => String::from("+"),
        (0, Some(1)) => String::from("?"),
        (m, Some(n)) if m == n => format!("{{{m}}}"),
        (m, None) => format!("{{{m},}}"),
        (m, Some(n)) => format!("{{{m},{n}}}"),
    };
    if greedy {
        base
    } else {
        format!("{base}?")
    }
}

fn quantifier_desc(min: u32, max: Option<u32>, greedy: bool) -> String {
    let mode = if greedy { "greedy" } else { "lazy" };
    match (min, max) {
        (0, None) => format!("0 or more times ({mode})"),
        (1, None) => format!("1 or more times ({mode})"),
        (0, Some(1)) => format!("optional 0 or 1 time ({mode})"),
        (m, Some(n)) if m == n => format!("exactly {m} times"),
        (m, None) => format!("{m} or more times ({mode})"),
        (m, Some(n)) => format!("between {m} and {n} times ({mode})"),
    }
}

fn format_char_display(ch: char) -> String {
    match ch {
        '\n' => String::from("\\n"),
        '\r' => String::from("\\r"),
        '\t' => String::from("\\t"),
        ' ' => String::from("space"),
        c => format!("'{c}'"),
    }
}

fn ast_short_token(ast: &Ast) -> String {
    match ast {
        Ast::Empty => String::new(),
        Ast::Literal { ch, escaped } => {
            if *escaped {
                match ch {
                    '\n' => String::from("\\n"),
                    '\r' => String::from("\\r"),
                    '\t' => String::from("\\t"),
                    c => format!("\\{c}"),
                }
            } else {
                format!("{ch}")
            }
        }
        Ast::Dot => String::from("."),
        Ast::Shorthand(sh) => String::from(sh.token()),
        Ast::Anchor(a) => String::from(match a {
            Anchor::Start => "^",
            Anchor::End => "$",
            Anchor::WordBoundary => "\\b",
            Anchor::NonWordBoundary => "\\B",
        }),
        Ast::Class(cc) => cc.raw.clone(),
        Ast::Group { index, body } => {
            let inner = ast_short_token(body);
            if index.is_some() {
                format!("({inner})")
            } else {
                format!("(?:{inner})")
            }
        }
        Ast::Seq(items) => {
            let mut s = String::new();
            for it in items {
                s.push_str(&ast_short_token(it));
                if s.len() > 28 {
                    s.truncate(25);
                    s.push_str("...");
                    break;
                }
            }
            s
        }
        Ast::Alt(branches) => {
            let mut s = String::new();
            for (i, b) in branches.iter().enumerate() {
                if i > 0 {
                    s.push('|');
                }
                s.push_str(&ast_short_token(b));
                if s.len() > 28 {
                    s.truncate(25);
                    s.push_str("...");
                    break;
                }
            }
            s
        }
        Ast::Repeat {
            body,
            min,
            max,
            greedy,
        } => {
            format!(
                "{}{}",
                ast_short_token(body),
                quantifier_suffix(*min, *max, *greedy)
            )
        }
    }
}

fn describe_class(cc: &CharClass) -> String {
    let prefix = if cc.negated {
        "Any char NOT in "
    } else {
        "Any char in "
    };
    let mut parts = Vec::new();
    for it in &cc.items {
        match *it {
            ClassItem::Char(c) => parts.push(format_char_display(c)),
            ClassItem::Range(a, b) => parts.push(format!("{a}-{b}")),
            ClassItem::Shorthand(sh) => parts.push(String::from(sh.token())),
        }
    }
    format!("{prefix}[{}]", parts.join(", "))
}

fn explain_ast(ast: &Ast, depth: u8, flags: RegexFlags, out: &mut Vec<ExplainStep>) {
    if out.len() >= 96 {
        return;
    }
    match ast {
        Ast::Empty => {}
        Ast::Literal { ch, escaped } => {
            let tok = if *escaped {
                ast_short_token(ast)
            } else {
                format!("{ch}")
            };
            let ci = if flags.ignore_case && ch.is_ascii_alphabetic() {
                " (case-insensitive)"
            } else {
                ""
            };
            out.push(ExplainStep {
                depth,
                token: tok,
                summary: format!("Literal {}{ci}", format_char_display(*ch)),
                group_idx: None,
            });
        }
        Ast::Dot => {
            let summary = if flags.dot_all {
                "Any character including newline (DotAll /s)"
            } else {
                "Any character except newline"
            };
            out.push(ExplainStep {
                depth,
                token: String::from("."),
                summary: String::from(summary),
                group_idx: None,
            });
        }
        Ast::Shorthand(sh) => {
            out.push(ExplainStep {
                depth,
                token: String::from(sh.token()),
                summary: String::from(sh.desc()),
                group_idx: None,
            });
        }
        Ast::Anchor(a) => {
            let (tok, desc) = match a {
                Anchor::Start => (
                    "^",
                    if flags.multiline {
                        "Start of line or string (Multiline /m)"
                    } else {
                        "Start of string"
                    },
                ),
                Anchor::End => (
                    "$",
                    if flags.multiline {
                        "End of line or string (Multiline /m)"
                    } else {
                        "End of string"
                    },
                ),
                Anchor::WordBoundary => ("\\b", "Word boundary (between \\w and \\W/edge)"),
                Anchor::NonWordBoundary => ("\\B", "Non-word boundary"),
            };
            out.push(ExplainStep {
                depth,
                token: String::from(tok),
                summary: String::from(desc),
                group_idx: None,
            });
        }
        Ast::Class(cc) => {
            out.push(ExplainStep {
                depth,
                token: cc.raw.clone(),
                summary: describe_class(cc),
                group_idx: None,
            });
        }
        Ast::Seq(items) => {
            // Coalesce consecutive plain literals for clean, concise explanations
            let mut lit_buf = String::new();
            for item in items {
                if let Ast::Literal { ch, escaped: false } = item {
                    lit_buf.push(*ch);
                } else {
                    if !lit_buf.is_empty() {
                        out.push(ExplainStep {
                            depth,
                            token: lit_buf.clone(),
                            summary: format!("Literal string \"{}\"", lit_buf),
                            group_idx: None,
                        });
                        lit_buf.clear();
                    }
                    explain_ast(item, depth, flags, out);
                }
            }
            if !lit_buf.is_empty() {
                out.push(ExplainStep {
                    depth,
                    token: lit_buf.clone(),
                    summary: format!("Literal string \"{}\"", lit_buf),
                    group_idx: None,
                });
            }
        }
        Ast::Alt(branches) => {
            out.push(ExplainStep {
                depth,
                token: ast_short_token(ast),
                summary: format!("Alternation: match any of {} branches", branches.len()),
                group_idx: None,
            });
            for (i, b) in branches.iter().enumerate() {
                out.push(ExplainStep {
                    depth: depth.saturating_add(1),
                    token: format!("| #{}", i + 1),
                    summary: format!("Alternative branch #{}", i + 1),
                    group_idx: None,
                });
                explain_ast(b, depth.saturating_add(2), flags, out);
            }
        }
        Ast::Group { index, body } => {
            let tok = ast_short_token(ast);
            let summary = match index {
                Some(g) => format!("Group #{g} (${g}): captures matched subpattern"),
                None => String::from("Non-capturing group (?:...)"),
            };
            out.push(ExplainStep {
                depth,
                token: tok,
                summary,
                group_idx: *index,
            });
            explain_ast(body, depth.saturating_add(1), flags, out);
        }
        Ast::Repeat {
            body,
            min,
            max,
            greedy,
        } => {
            let qd = quantifier_desc(*min, *max, *greedy);
            let tok = ast_short_token(ast);
            match body.as_ref() {
                Ast::Shorthand(sh) => {
                    out.push(ExplainStep {
                        depth,
                        token: tok,
                        summary: format!("{}, {qd}", sh.desc()),
                        group_idx: None,
                    });
                }
                Ast::Dot => {
                    let dot_d = if flags.dot_all {
                        "Any char (incl. newline)"
                    } else {
                        "Any char except newline"
                    };
                    out.push(ExplainStep {
                        depth,
                        token: tok,
                        summary: format!("{dot_d}, {qd}"),
                        group_idx: None,
                    });
                }
                Ast::Class(cc) => {
                    out.push(ExplainStep {
                        depth,
                        token: tok,
                        summary: format!("{}, {qd}", describe_class(cc)),
                        group_idx: None,
                    });
                }
                Ast::Literal { ch, .. } => {
                    out.push(ExplainStep {
                        depth,
                        token: tok,
                        summary: format!("Literal {}, {qd}", format_char_display(*ch)),
                        group_idx: None,
                    });
                }
                _ => {
                    out.push(ExplainStep {
                        depth,
                        token: tok,
                        summary: format!("Repeat subpattern {qd}"),
                        group_idx: None,
                    });
                    explain_ast(body, depth.saturating_add(1), flags, out);
                }
            }
        }
    }
}

// ============================================================================
// Substitution Engine ($0..$9, $&, $$)
// ============================================================================

/// Expand replacement template for a single match.
pub fn expand_template(template: &str, m: &MatchRecord) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut chars = template.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '$' {
            match chars.peek().copied() {
                Some('$') => {
                    chars.next();
                    out.push('$');
                }
                Some('&') => {
                    chars.next();
                    out.push_str(m.full_text());
                }
                Some(d) if d.is_ascii_digit() => {
                    chars.next();
                    let idx = (d as u8 - b'0') as usize;
                    if let Some(val) = m.group_text(idx) {
                        out.push_str(val);
                    }
                }
                _ => out.push('$'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplaceResult {
    pub output: String,
    pub per_match: Vec<String>,
    /// Byte spans in `output` corresponding to each substituted match (for UI highlighting).
    pub replaced_spans: Vec<(usize, usize)>,
}

/// Apply template substitution across all matches in `text`.
pub fn apply_replacement(text: &str, matches: &[MatchRecord], template: &str) -> ReplaceResult {
    let mut out = String::with_capacity(text.len() + 32);
    let mut per_match = Vec::with_capacity(matches.len());
    let mut replaced_spans = Vec::with_capacity(matches.len());
    let mut cursor = 0usize;

    for m in matches {
        if m.byte_start >= cursor && m.byte_end <= text.len() {
            out.push_str(&text[cursor..m.byte_start]);
            let expanded = expand_template(template, m);
            let span_start = out.len();
            out.push_str(&expanded);
            let span_end = out.len();
            replaced_spans.push((span_start, span_end));
            per_match.push(expanded);
            cursor = m.byte_end;
        }
    }
    if cursor <= text.len() {
        out.push_str(&text[cursor..]);
    }
    ReplaceResult {
        output: out,
        per_match,
        replaced_spans,
    }
}
