//! Pure `no_std + alloc` step-bounded Regex compiler and matcher for DevKit Toolbox.
//! Supports literals, `.`, `^`, `$`, `\d \D \w \W \s \S`, char classes `[a-z]`/`[^...]`,
//! quantifiers `* + ? *? +? ?? {n} {n,} {n,m}`, alternation `|`, capture groups `(...)`,
//! and flags `i` (ignore case), `m` (multiline), `g` (global).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

const MAX_GROUPS: usize = 10; // group 0 (whole match) + 1..=9
const MAX_STEPS_PER_START: usize = 60_000;
const MAX_MATCHES: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegexFlags {
    pub ignore_case: bool,
    pub multiline: bool,
    pub global: bool,
}

impl Default for RegexFlags {
    fn default() -> Self {
        Self {
            ignore_case: false,
            multiline: true,
            global: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegexMatch {
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub groups: Vec<Option<String>>,
}

#[derive(Clone, Debug)]
enum CharMatcher {
    Literal(char),
    Any, // '.' (any non-newline)
    Digit,
    NotDigit,
    Word,
    NotWord,
    Space,
    NotSpace,
    Class { negated: bool, items: Vec<ClassItem> },
}

#[derive(Clone, Debug)]
enum ClassItem {
    Single(char),
    Range(char, char),
    Digit,
    NotDigit,
    Word,
    NotWord,
    Space,
    NotSpace,
}

#[derive(Clone, Debug)]
enum Expr {
    Empty,
    Seq(Vec<Expr>),
    Alt(Vec<Expr>),
    Atom(CharMatcher),
    AnchorStart,
    AnchorEnd,
    WordBoundary(bool), // true = \b, false = \B
    Group { index: usize, inner: alloc::boxed::Box<Expr> },
    Repeat {
        inner: alloc::boxed::Box<Expr>,
        min: usize,
        max: Option<usize>,
        lazy: bool,
    },
}

// Bytecode VM (Thompson/Pike-style backtracking with strict step budget)
#[derive(Clone, Debug)]
enum Inst {
    Char(CharMatcher),
    AnchorStart,
    AnchorEnd,
    WordBoundary(bool),
    Split(usize, usize), // try first, then second
    Jump(usize),
    Save(usize), // slot = group*2 or group*2 + 1
    Match,
}

struct Parser<'a> {
    chars: Vec<char>,
    pos: usize,
    next_group: usize,
    _marker: core::marker::PhantomData<&'a ()>,
}

impl<'a> Parser<'a> {
    fn new(pattern: &'a str) -> Self {
        Self {
            chars: pattern.chars().collect(),
            pos: 0,
            next_group: 1,
            _marker: core::marker::PhantomData,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn parse_alt(&mut self) -> Result<Expr, String> {
        let mut branches = vec![self.parse_seq()?];
        while self.peek() == Some('|') {
            self.bump();
            branches.push(self.parse_seq()?);
        }
        if branches.len() == 1 {
            Ok(branches.remove(0))
        } else {
            Ok(Expr::Alt(branches))
        }
    }

    fn parse_seq(&mut self) -> Result<Expr, String> {
        let mut parts = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            parts.push(self.parse_quantified()?);
        }
        if parts.is_empty() {
            Ok(Expr::Empty)
        } else if parts.len() == 1 {
            Ok(parts.remove(0))
        } else {
            Ok(Expr::Seq(parts))
        }
    }

    fn parse_quantified(&mut self) -> Result<Expr, String> {
        let atom = self.parse_atom()?;
        let (min, max) = match self.peek() {
            Some('*') => {
                self.bump();
                (0, None)
            }
            Some('+') => {
                self.bump();
                (1, None)
            }
            Some('?') => {
                self.bump();
                (0, Some(1))
            }
            Some('{') => {
                if let Some((lo, hi)) = self.try_parse_braces()? {
                    (lo, hi)
                } else {
                    return Ok(atom);
                }
            }
            _ => return Ok(atom),
        };
        let lazy = if self.peek() == Some('?') {
            self.bump();
            true
        } else {
            false
        };
        Ok(Expr::Repeat {
            inner: alloc::boxed::Box::new(atom),
            min,
            max,
            lazy,
        })
    }

    fn try_parse_braces(&mut self) -> Result<Option<(usize, Option<usize>)>, String> {
        let saved = self.pos;
        self.bump(); // '{'
        let Some(min) = self.parse_uint() else {
            self.pos = saved;
            return Ok(None);
        };
        if min > 128 {
            return Err(String::from("Quantifier bound exceeds max 128"));
        }
        match self.peek() {
            Some('}') => {
                self.bump();
                Ok(Some((min, Some(min))))
            }
            Some(',') => {
                self.bump();
                if self.peek() == Some('}') {
                    self.bump();
                    Ok(Some((min, None)))
                } else if let Some(max) = self.parse_uint() {
                    if self.peek() != Some('}') {
                        self.pos = saved;
                        return Ok(None);
                    }
                    self.bump();
                    if max > 128 {
                        return Err(String::from("Quantifier bound exceeds max 128"));
                    }
                    if max < min {
                        return Err(format!("Invalid quantifier {{{min},{max}}}: max < min"));
                    }
                    Ok(Some((min, Some(max))))
                } else {
                    self.pos = saved;
                    Ok(None)
                }
            }
            _ => {
                self.pos = saved;
                Ok(None)
            }
        }
    }

    fn parse_uint(&mut self) -> Option<usize> {
        let start = self.pos;
        let mut n = 0usize;
        while let Some(c) = self.peek() {
            if let Some(d) = c.to_digit(10) {
                self.bump();
                n = n.saturating_mul(10).saturating_add(d as usize);
            } else {
                break;
            }
        }
        if self.pos > start { Some(n) } else { None }
    }

    fn parse_atom(&mut self) -> Result<Expr, String> {
        let Some(c) = self.bump() else {
            return Err(String::from("Unexpected end of pattern"));
        };
        match c {
            '.' => Ok(Expr::Atom(CharMatcher::Any)),
            '^' => Ok(Expr::AnchorStart),
            '$' => Ok(Expr::AnchorEnd),
            '*' | '+' | '?' => Err(format!("Nothing to repeat before '{c}'")),
            '(' => {
                let non_capturing = if self.peek() == Some('?')
                    && self.chars.get(self.pos + 1) == Some(&':')
                {
                    self.bump();
                    self.bump();
                    true
                } else {
                    false
                };
                let group_idx = if non_capturing {
                    None
                } else {
                    let idx = self.next_group;
                    if self.next_group < MAX_GROUPS {
                        self.next_group += 1;
                    }
                    Some(idx)
                };
                let inner = self.parse_alt()?;
                if self.bump() != Some(')') {
                    return Err(String::from("Unclosed '(' group"));
                }
                if let Some(idx) = group_idx {
                    if idx < MAX_GROUPS {
                        return Ok(Expr::Group {
                            index: idx,
                            inner: alloc::boxed::Box::new(inner),
                        });
                    }
                }
                Ok(inner)
            }
            '[' => self.parse_class(),
            '\\' => self.parse_escape(),
            other => Ok(Expr::Atom(CharMatcher::Literal(other))),
        }
    }

    fn parse_escape(&mut self) -> Result<Expr, String> {
        let Some(c) = self.bump() else {
            return Err(String::from("Trailing backslash in pattern"));
        };
        match c {
            'd' => Ok(Expr::Atom(CharMatcher::Digit)),
            'D' => Ok(Expr::Atom(CharMatcher::NotDigit)),
            'w' => Ok(Expr::Atom(CharMatcher::Word)),
            'W' => Ok(Expr::Atom(CharMatcher::NotWord)),
            's' => Ok(Expr::Atom(CharMatcher::Space)),
            'S' => Ok(Expr::Atom(CharMatcher::NotSpace)),
            'b' => Ok(Expr::WordBoundary(true)),
            'B' => Ok(Expr::WordBoundary(false)),
            'n' => Ok(Expr::Atom(CharMatcher::Literal('\n'))),
            'r' => Ok(Expr::Atom(CharMatcher::Literal('\r'))),
            't' => Ok(Expr::Atom(CharMatcher::Literal('\t'))),
            other => Ok(Expr::Atom(CharMatcher::Literal(other))),
        }
    }

    fn parse_class(&mut self) -> Result<Expr, String> {
        let negated = if self.peek() == Some('^') {
            self.bump();
            true
        } else {
            false
        };
        let mut items = Vec::new();
        let mut first = true;
        while let Some(c) = self.bump() {
            if c == ']' && !first {
                return Ok(Expr::Atom(CharMatcher::Class { negated, items }));
            }
            first = false;
            if c == '\\' {
                let Some(esc) = self.bump() else {
                    return Err(String::from("Unterminated escape inside [...]"));
                };
                match esc {
                    'd' => items.push(ClassItem::Digit),
                    'D' => items.push(ClassItem::NotDigit),
                    'w' => items.push(ClassItem::Word),
                    'W' => items.push(ClassItem::NotWord),
                    's' => items.push(ClassItem::Space),
                    'S' => items.push(ClassItem::NotSpace),
                    'n' => items.push(ClassItem::Single('\n')),
                    'r' => items.push(ClassItem::Single('\r')),
                    't' => items.push(ClassItem::Single('\t')),
                    ch => items.push(ClassItem::Single(ch)),
                }
            } else if self.peek() == Some('-')
                && self.chars.get(self.pos + 1).is_some_and(|&n| n != ']')
            {
                self.bump(); // '-'
                let Some(end) = self.bump() else {
                    return Err(String::from("Unterminated range in [...]"));
                };
                let end_ch = if end == '\\' {
                    self.bump().ok_or_else(|| String::from("Unterminated escape in range"))?
                } else {
                    end
                };
                if end_ch < c {
                    return Err(format!("Invalid char range '{c}-{end_ch}' in [...]"));
                }
                items.push(ClassItem::Range(c, end_ch));
            } else {
                items.push(ClassItem::Single(c));
            }
        }
        Err(String::from("Unclosed '[' character class"))
    }
}

fn compile_expr(expr: &Expr, prog: &mut Vec<Inst>) {
    match expr {
        Expr::Empty => {}
        Expr::Seq(parts) => {
            for p in parts {
                compile_expr(p, prog);
            }
        }
        Expr::Atom(m) => prog.push(Inst::Char(m.clone())),
        Expr::AnchorStart => prog.push(Inst::AnchorStart),
        Expr::AnchorEnd => prog.push(Inst::AnchorEnd),
        Expr::WordBoundary(is_b) => prog.push(Inst::WordBoundary(*is_b)),
        Expr::Group { index, inner } => {
            prog.push(Inst::Save(index * 2));
            compile_expr(inner, prog);
            prog.push(Inst::Save(index * 2 + 1));
        }
        Expr::Alt(branches) => {
            let mut jump_ends = Vec::new();
            for (i, b) in branches.iter().enumerate() {
                if i + 1 < branches.len() {
                    let split_pc = prog.len();
                    prog.push(Inst::Split(split_pc + 1, 0));
                    compile_expr(b, prog);
                    let jmp_pc = prog.len();
                    prog.push(Inst::Jump(0));
                    jump_ends.push(jmp_pc);
                    let next_pc = prog.len();
                    if let Inst::Split(_, ref mut rhs) = prog[split_pc] {
                        *rhs = next_pc;
                    }
                } else {
                    compile_expr(b, prog);
                }
            }
            let end_pc = prog.len();
            for j in jump_ends {
                prog[j] = Inst::Jump(end_pc);
            }
        }
        Expr::Repeat { inner, min, max, lazy } => {
            for _ in 0..*min {
                compile_expr(inner, prog);
            }
            match max {
                Some(hi) => {
                    let opt = hi.saturating_sub(*min);
                    for _ in 0..opt {
                        let split_pc = prog.len();
                        prog.push(Inst::Split(0, 0));
                        let body_pc = prog.len();
                        compile_expr(inner, prog);
                        let after_pc = prog.len();
                        prog[split_pc] = if *lazy {
                            Inst::Split(after_pc, body_pc)
                        } else {
                            Inst::Split(body_pc, after_pc)
                        };
                    }
                }
                None => {
                    let loop_pc = prog.len();
                    prog.push(Inst::Split(0, 0));
                    let body_pc = prog.len();
                    compile_expr(inner, prog);
                    prog.push(Inst::Jump(loop_pc));
                    let after_pc = prog.len();
                    prog[loop_pc] = if *lazy {
                        Inst::Split(after_pc, body_pc)
                    } else {
                        Inst::Split(body_pc, after_pc)
                    };
                }
            }
        }
    }
}

fn eq_char(a: char, b: char, ignore_case: bool) -> bool {
    if ignore_case {
        a.to_ascii_lowercase() == b.to_ascii_lowercase()
    } else {
        a == b
    }
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn char_matches(m: &CharMatcher, c: char, ignore_case: bool) -> bool {
    match m {
        CharMatcher::Literal(target) => eq_char(c, *target, ignore_case),
        CharMatcher::Any => c != '\n' && c != '\r',
        CharMatcher::Digit => c.is_ascii_digit(),
        CharMatcher::NotDigit => !c.is_ascii_digit(),
        CharMatcher::Word => is_word_char(c),
        CharMatcher::NotWord => !is_word_char(c),
        CharMatcher::Space => c.is_ascii_whitespace(),
        CharMatcher::NotSpace => !c.is_ascii_whitespace(),
        CharMatcher::Class { negated, items } => {
            let mut hit = false;
            for item in items {
                let matched = match item {
                    ClassItem::Single(t) => eq_char(c, *t, ignore_case),
                    ClassItem::Range(lo, hi) => {
                        if ignore_case {
                            let lc = c.to_ascii_lowercase();
                            lc >= lo.to_ascii_lowercase() && lc <= hi.to_ascii_lowercase()
                        } else {
                            c >= *lo && c <= *hi
                        }
                    }
                    ClassItem::Digit => c.is_ascii_digit(),
                    ClassItem::NotDigit => !c.is_ascii_digit(),
                    ClassItem::Word => is_word_char(c),
                    ClassItem::NotWord => !is_word_char(c),
                    ClassItem::Space => c.is_ascii_whitespace(),
                    ClassItem::NotSpace => !c.is_ascii_whitespace(),
                };
                if matched {
                    hit = true;
                    break;
                }
            }
            if *negated { !hit } else { hit }
        }
    }
}

pub struct CompiledRegex {
    prog: Vec<Inst>,
    group_count: usize,
    flags: RegexFlags,
}

impl CompiledRegex {
    pub fn compile(pattern: &str, flags: RegexFlags) -> Result<Self, String> {
        let mut parser = Parser::new(pattern);
        let ast = parser.parse_alt()?;
        if parser.pos < parser.chars.len() {
            return Err(format!(
                "Unexpected '{}' at position {}",
                parser.chars[parser.pos],
                parser.pos + 1
            ));
        }
        let mut prog = Vec::new();
        prog.push(Inst::Save(0));
        compile_expr(&ast, &mut prog);
        prog.push(Inst::Save(1));
        prog.push(Inst::Match);
        Ok(Self {
            prog,
            group_count: parser.next_group.min(MAX_GROUPS),
            flags,
        })
    }

    pub fn find_all(&self, text: &str) -> Vec<RegexMatch> {
        // Build char table with byte offsets for clean UTF-8 indexing
        let mut chars: Vec<(usize, char)> = text.char_indices().collect();
        let end_byte = text.len();
        let mut matches = Vec::new();
        let mut pos_idx = 0usize;

        while pos_idx <= chars.len() && matches.len() < MAX_MATCHES {
            if let Some(saved) = self.run_at(&chars, pos_idx) {
                let s_idx = saved[0].unwrap_or(pos_idx);
                let e_idx = saved[1].unwrap_or(s_idx);
                let s_byte = chars.get(s_idx).map(|x| x.0).unwrap_or(end_byte);
                let e_byte = chars.get(e_idx).map(|x| x.0).unwrap_or(end_byte);
                let mut groups = Vec::new();
                for g in 1..self.group_count {
                    match (saved[g * 2], saved[g * 2 + 1]) {
                        (Some(gs), Some(ge)) if gs <= ge => {
                            let gb0 = chars.get(gs).map(|x| x.0).unwrap_or(end_byte);
                            let gb1 = chars.get(ge).map(|x| x.0).unwrap_or(end_byte);
                            groups.push(Some(String::from(&text[gb0..gb1])));
                        }
                        _ => groups.push(None),
                    }
                }
                matches.push(RegexMatch {
                    start: s_byte,
                    end: e_byte,
                    text: String::from(&text[s_byte..e_byte]),
                    groups,
                });
                if !self.flags.global {
                    break;
                }
                if e_idx > pos_idx {
                    pos_idx = e_idx;
                } else {
                    pos_idx += 1;
                }
            } else {
                pos_idx += 1;
            }
        }
        chars.clear();
        matches
    }

    fn run_at(&self, chars: &[(usize, char)], start_idx: usize) -> Option<[Option<usize>; MAX_GROUPS * 2]> {
        let mut stack: Vec<(usize, usize, [Option<usize>; MAX_GROUPS * 2])> = Vec::with_capacity(64);
        stack.push((0, start_idx, [None; MAX_GROUPS * 2]));
        let mut steps = 0usize;

        while let Some((mut pc, mut idx, mut saved)) = stack.pop() {
            loop {
                steps += 1;
                if steps > MAX_STEPS_PER_START {
                    return None;
                }
                match &self.prog[pc] {
                    Inst::Match => return Some(saved),
                    Inst::Char(m) => {
                        if let Some(&(_, ch)) = chars.get(idx) {
                            if char_matches(m, ch, self.flags.ignore_case) {
                                idx += 1;
                                pc += 1;
                                continue;
                            }
                        }
                        break;
                    }
                    Inst::AnchorStart => {
                        let ok = idx == 0
                            || (self.flags.multiline
                                && idx > 0
                                && chars.get(idx - 1).is_some_and(|&(_, c)| c == '\n'));
                        if ok {
                            pc += 1;
                            continue;
                        }
                        break;
                    }
                    Inst::AnchorEnd => {
                        let ok = idx == chars.len()
                            || (self.flags.multiline
                                && chars.get(idx).is_some_and(|&(_, c)| c == '\n' || c == '\r'));
                        if ok {
                            pc += 1;
                            continue;
                        }
                        break;
                    }
                    Inst::WordBoundary(want_boundary) => {
                        let prev_w = idx > 0 && chars.get(idx - 1).is_some_and(|&(_, c)| is_word_char(c));
                        let next_w = chars.get(idx).is_some_and(|&(_, c)| is_word_char(c));
                        if (prev_w != next_w) == *want_boundary {
                            pc += 1;
                            continue;
                        }
                        break;
                    }
                    Inst::Jump(target) => {
                        pc = *target;
                    }
                    Inst::Split(first, second) => {
                        if stack.len() < 4096 {
                            stack.push((*second, idx, saved));
                        }
                        pc = *first;
                    }
                    Inst::Save(slot) => {
                        if *slot < saved.len() {
                            saved[*slot] = Some(idx);
                        }
                        pc += 1;
                    }
                }
            }
        }
        None
    }
}
