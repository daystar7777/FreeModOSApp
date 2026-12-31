//! Pure `no_std + alloc` syntax tokenizer & highlighter for CodePad Editor.
//!
//! Supports Rust, C/C++, Python, JSON, Markdown, INI/TOML, and Plain text with
//! multi-line state tracking (nested Rust block comments, C block comments,
//! Python triple-quoted strings, and Markdown fenced code blocks).
//! Guaranteed UTF-8 char-boundary safe and zero-panic on arbitrary input.

use alloc::vec;
use alloc::vec::Vec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Rust,
    C,
    Python,
    Json,
    Markdown,
    Toml,
    Plain,
}

impl Language {
    #[cfg(test)]
    pub const ALL: [Language; 7] = [
        Language::Rust,
        Language::C,
        Language::Python,
        Language::Json,
        Language::Markdown,
        Language::Toml,
        Language::Plain,
    ];

    pub fn from_filename(name: &str) -> Self {
        let base = name.rsplit('/').next().unwrap_or(name);
        let ext = match base.rsplit_once('.') {
            Some((_, e)) => e,
            None => return Language::Plain,
        };
        if ext.eq_ignore_ascii_case("rs") {
            Language::Rust
        } else if ext.eq_ignore_ascii_case("c")
            || ext.eq_ignore_ascii_case("h")
            || ext.eq_ignore_ascii_case("cc")
            || ext.eq_ignore_ascii_case("cpp")
            || ext.eq_ignore_ascii_case("cxx")
            || ext.eq_ignore_ascii_case("hpp")
            || ext.eq_ignore_ascii_case("hh")
        {
            Language::C
        } else if ext.eq_ignore_ascii_case("py") || ext.eq_ignore_ascii_case("pyw") {
            Language::Python
        } else if ext.eq_ignore_ascii_case("json") {
            Language::Json
        } else if ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown") {
            Language::Markdown
        } else if ext.eq_ignore_ascii_case("toml")
            || ext.eq_ignore_ascii_case("ini")
            || ext.eq_ignore_ascii_case("cfg")
            || ext.eq_ignore_ascii_case("conf")
        {
            Language::Toml
        } else {
            Language::Plain
        }
    }

    pub fn next(self) -> Self {
        match self {
            Language::Rust => Language::C,
            Language::C => Language::Python,
            Language::Python => Language::Json,
            Language::Json => Language::Markdown,
            Language::Markdown => Language::Toml,
            Language::Toml => Language::Plain,
            Language::Plain => Language::Rust,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Language::Rust => Language::Plain,
            Language::C => Language::Rust,
            Language::Python => Language::C,
            Language::Json => Language::Python,
            Language::Markdown => Language::Json,
            Language::Toml => Language::Markdown,
            Language::Plain => Language::Toml,
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        let t = s.trim();
        if t.eq_ignore_ascii_case("rust") || t.eq_ignore_ascii_case("rs") {
            Some(Language::Rust)
        } else if t.eq_ignore_ascii_case("c")
            || t.eq_ignore_ascii_case("cpp")
            || t.eq_ignore_ascii_case("c++")
            || t.eq_ignore_ascii_case("c/c++")
        {
            Some(Language::C)
        } else if t.eq_ignore_ascii_case("python") || t.eq_ignore_ascii_case("py") {
            Some(Language::Python)
        } else if t.eq_ignore_ascii_case("json") {
            Some(Language::Json)
        } else if t.eq_ignore_ascii_case("markdown") || t.eq_ignore_ascii_case("md") {
            Some(Language::Markdown)
        } else if t.eq_ignore_ascii_case("toml") || t.eq_ignore_ascii_case("ini") {
            Some(Language::Toml)
        } else if t.eq_ignore_ascii_case("plain")
            || t.eq_ignore_ascii_case("text")
            || t.eq_ignore_ascii_case("txt")
        {
            Some(Language::Plain)
        } else {
            None
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Language::Rust => "Rust",
            Language::C => "C/C++",
            Language::Python => "Python",
            Language::Json => "JSON",
            Language::Markdown => "MD",
            Language::Toml => "TOML",
            Language::Plain => "Plain",
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Language::Rust => "RS",
            Language::C => "C",
            Language::Python => "PY",
            Language::Json => "JS",
            Language::Markdown => "MD",
            Language::Toml => "IN",
            Language::Plain => "TX",
        }
    }

    pub fn uses_brace_indent(self) -> bool {
        matches!(self, Language::Rust | Language::C | Language::Json)
    }

    pub fn uses_colon_indent(self) -> bool {
        matches!(self, Language::Python)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Normal,
    Keyword,
    Type,
    String,
    Number,
    Comment,
    Macro,
    Function,
    Punctuation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenSpan {
    pub start: usize,
    pub end: usize,
    pub kind: TokenKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineState {
    #[default]
    Normal,
    BlockComment(u8),
    PyTripleDouble,
    PyTripleSingle,
    MdCodeFence,
}

fn push_span(out: &mut Vec<TokenSpan>, start: usize, end: usize, kind: TokenKind) {
    if start >= end {
        return;
    }
    if let Some(last) = out.last_mut() {
        if last.kind == kind && last.end == start {
            last.end = end;
            return;
        }
    }
    out.push(TokenSpan { start, end, kind });
}

#[inline]
fn next_char_end(s: &str, i: usize) -> usize {
    if i >= s.len() {
        return s.len();
    }
    match s[i..].chars().next() {
        Some(ch) => i + ch.len_utf8(),
        None => s.len(),
    }
}

#[inline]
fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

#[inline]
fn is_ident_cont(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

#[inline]
fn is_punct(b: u8) -> bool {
    matches!(
        b,
        b'(' | b')'
            | b'{'
            | b'}'
            | b'['
            | b']'
            | b';'
            | b','
            | b'.'
            | b':'
            | b'+'
            | b'-'
            | b'*'
            | b'/'
            | b'%'
            | b'='
            | b'!'
            | b'<'
            | b'>'
            | b'&'
            | b'|'
            | b'^'
            | b'~'
            | b'?'
            | b'@'
    )
}

fn scan_quoted(line: &str, start: usize, quote: u8) -> usize {
    let bytes = line.as_bytes();
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 1;
            if i < bytes.len() {
                i = next_char_end(line, i);
            }
            continue;
        }
        if bytes[i] == quote {
            return i + 1;
        }
        i = next_char_end(line, i);
    }
    bytes.len()
}

fn scan_number(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    if i + 1 < bytes.len()
        && bytes[i] == b'0'
        && matches!(bytes[i + 1], b'x' | b'X' | b'b' | b'B' | b'o' | b'O')
    {
        i += 2;
        while i < bytes.len() && (bytes[i].is_ascii_hexdigit() || bytes[i] == b'_') {
            i += 1;
        }
    } else {
        while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
            i += 1;
        }
        if i + 1 < bytes.len() && bytes[i] == b'.' && bytes[i + 1].is_ascii_digit() {
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                i += 1;
            }
        }
        if i < bytes.len() && matches!(bytes[i], b'e' | b'E') {
            let mut j = i + 1;
            if j < bytes.len() && matches!(bytes[j], b'+' | b'-') {
                j += 1;
            }
            if j < bytes.len() && bytes[j].is_ascii_digit() {
                i = j;
                while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                    i += 1;
                }
            }
        }
    }
    // Optional numeric suffix (e.g. u32, usize, f64, UL)
    while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
        i += 1;
    }
    i
}

fn is_rust_keyword(w: &str) -> bool {
    matches!(
        w,
        "as" | "async"
            | "await"
            | "break"
            | "const"
            | "continue"
            | "crate"
            | "dyn"
            | "else"
            | "enum"
            | "extern"
            | "false"
            | "fn"
            | "for"
            | "if"
            | "impl"
            | "in"
            | "let"
            | "loop"
            | "match"
            | "mod"
            | "move"
            | "mut"
            | "pub"
            | "ref"
            | "return"
            | "self"
            | "static"
            | "struct"
            | "super"
            | "trait"
            | "true"
            | "type"
            | "unsafe"
            | "use"
            | "where"
            | "while"
    )
}

fn is_rust_type(w: &str) -> bool {
    if matches!(
        w,
        "bool"
            | "char"
            | "str"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "u128"
            | "usize"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "i128"
            | "isize"
            | "f32"
            | "f64"
            | "Self"
            | "String"
            | "Vec"
            | "Option"
            | "Result"
            | "Box"
            | "Some"
            | "None"
            | "Ok"
            | "Err"
    ) {
        return true;
    }
    // PascalCase user types (starts uppercase, has at least one lowercase char)
    let b = w.as_bytes();
    b.len() >= 2 && b[0].is_ascii_uppercase() && b[1..].iter().any(|c| c.is_ascii_lowercase())
}

fn is_c_keyword(w: &str) -> bool {
    matches!(
        w,
        "auto"
            | "break"
            | "case"
            | "catch"
            | "class"
            | "const"
            | "constexpr"
            | "continue"
            | "default"
            | "delete"
            | "do"
            | "else"
            | "enum"
            | "extern"
            | "false"
            | "for"
            | "goto"
            | "if"
            | "inline"
            | "namespace"
            | "new"
            | "noexcept"
            | "nullptr"
            | "NULL"
            | "override"
            | "private"
            | "protected"
            | "public"
            | "register"
            | "return"
            | "sizeof"
            | "static"
            | "struct"
            | "switch"
            | "template"
            | "this"
            | "throw"
            | "true"
            | "try"
            | "typedef"
            | "typename"
            | "union"
            | "using"
            | "virtual"
            | "volatile"
            | "while"
    )
}

fn is_c_type(w: &str) -> bool {
    matches!(
        w,
        "void"
            | "bool"
            | "char"
            | "short"
            | "int"
            | "long"
            | "float"
            | "double"
            | "signed"
            | "unsigned"
            | "size_t"
            | "ssize_t"
            | "ptrdiff_t"
            | "intptr_t"
            | "uintptr_t"
            | "int8_t"
            | "int16_t"
            | "int32_t"
            | "int64_t"
            | "uint8_t"
            | "uint16_t"
            | "uint32_t"
            | "uint64_t"
            | "FILE"
            | "std"
            | "string"
            | "vector"
    ) || (w.len() > 2 && w.ends_with("_t"))
}

fn is_python_keyword(w: &str) -> bool {
    matches!(
        w,
        "False"
            | "None"
            | "True"
            | "and"
            | "as"
            | "assert"
            | "async"
            | "await"
            | "break"
            | "case"
            | "class"
            | "continue"
            | "def"
            | "del"
            | "elif"
            | "else"
            | "except"
            | "finally"
            | "for"
            | "from"
            | "global"
            | "if"
            | "import"
            | "in"
            | "is"
            | "lambda"
            | "match"
            | "nonlocal"
            | "not"
            | "or"
            | "pass"
            | "raise"
            | "return"
            | "try"
            | "while"
            | "with"
            | "yield"
    )
}

fn is_python_type(w: &str) -> bool {
    matches!(
        w,
        "int"
            | "float"
            | "str"
            | "bool"
            | "bytes"
            | "list"
            | "dict"
            | "set"
            | "tuple"
            | "object"
            | "self"
            | "cls"
            | "Exception"
            | "ValueError"
            | "TypeError"
            | "KeyError"
            | "Optional"
            | "List"
            | "Dict"
            | "Tuple"
            | "Any"
            | "Path"
    )
}

fn tokenize_rust_or_c(
    line: &str,
    mut state: LineState,
    is_rust: bool,
) -> (Vec<TokenSpan>, LineState) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = Vec::new();
    let mut i = 0usize;

    // C/C++ preprocessor directive lines starting with optional whitespace + '#'
    if !is_rust && matches!(state, LineState::Normal) {
        let mut ws = 0;
        while ws < len && matches!(bytes[ws], b' ' | b'\t') {
            ws += 1;
        }
        if ws < len && bytes[ws] == b'#' {
            if ws > 0 {
                push_span(&mut out, 0, ws, TokenKind::Normal);
            }
            // Highlight directive word as Macro, rest parsed for <header> / "header" / // comment
            let mut j = ws + 1;
            while j < len && matches!(bytes[j], b' ' | b'\t') {
                j += 1;
            }
            while j < len && is_ident_cont(bytes[j]) {
                j += 1;
            }
            push_span(&mut out, ws, j, TokenKind::Macro);
            i = j;
            while i < len {
                if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
                    push_span(&mut out, i, len, TokenKind::Comment);
                    return (out, LineState::Normal);
                }
                if bytes[i] == b'"' {
                    let end = scan_quoted(line, i, b'"');
                    push_span(&mut out, i, end, TokenKind::String);
                    i = end;
                } else if bytes[i] == b'<' {
                    if let Some(rel) = line[i..].find('>') {
                        push_span(&mut out, i, i + rel + 1, TokenKind::String);
                        i = i + rel + 1;
                    } else {
                        push_span(&mut out, i, i + 1, TokenKind::Punctuation);
                        i += 1;
                    }
                } else {
                    let next = next_char_end(line, i);
                    push_span(&mut out, i, next, TokenKind::Macro);
                    i = next;
                }
            }
            return (out, LineState::Normal);
        }
    }

    while i < len {
        // Inside block comment
        if let LineState::BlockComment(mut depth) = state {
            let start = i;
            while i < len {
                if is_rust && i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                    depth = depth.saturating_add(1);
                    i += 2;
                } else if i + 1 < len && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    i += 2;
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        state = LineState::Normal;
                        break;
                    }
                } else {
                    i = next_char_end(line, i);
                }
            }
            if depth > 0 {
                state = LineState::BlockComment(depth);
            }
            push_span(&mut out, start, i, TokenKind::Comment);
            continue;
        }

        let b = bytes[i];
        if b == b' ' || b == b'\t' {
            let start = i;
            while i < len && matches!(bytes[i], b' ' | b'\t') {
                i += 1;
            }
            push_span(&mut out, start, i, TokenKind::Normal);
            continue;
        }

        // Line comment
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            push_span(&mut out, i, len, TokenKind::Comment);
            break;
        }

        // Block comment start
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            state = LineState::BlockComment(1);
            let start = i;
            i += 2;
            push_span(&mut out, start, i, TokenKind::Comment);
            continue;
        }

        // Rust attribute #[...] or #![...]
        if is_rust && b == b'#' {
            let mut j = i + 1;
            if j < len && bytes[j] == b'!' {
                j += 1;
            }
            if j < len && bytes[j] == b'[' {
                let mut depth = 0i32;
                while j < len {
                    if bytes[j] == b'[' {
                        depth += 1;
                    } else if bytes[j] == b']' {
                        depth -= 1;
                        if depth == 0 {
                            j += 1;
                            break;
                        }
                    }
                    j = next_char_end(line, j);
                }
                push_span(&mut out, i, j, TokenKind::Macro);
                i = j;
                continue;
            }
            push_span(&mut out, i, i + 1, TokenKind::Punctuation);
            i += 1;
            continue;
        }

        // Rust raw string r#"..."# or r"..."
        if is_rust && b == b'r' {
            let mut j = i + 1;
            let mut hashes = 0usize;
            while j < len && bytes[j] == b'#' {
                hashes += 1;
                j += 1;
            }
            if j < len && bytes[j] == b'"' {
                j += 1;
                let mut closed = false;
                while j < len {
                    if bytes[j] == b'"' {
                        let mut k = j + 1;
                        let mut matched = 0usize;
                        while k < len && matched < hashes && bytes[k] == b'#' {
                            matched += 1;
                            k += 1;
                        }
                        if matched == hashes {
                            j = k;
                            closed = true;
                            break;
                        }
                    }
                    j = next_char_end(line, j);
                }
                let end = if closed { j } else { len };
                push_span(&mut out, i, end, TokenKind::String);
                i = end;
                continue;
            }
        }

        // Byte string b"..." or b'...'
        if is_rust && b == b'b' && i + 1 < len && matches!(bytes[i + 1], b'"' | b'\'') {
            let end = scan_quoted(line, i + 1, bytes[i + 1]);
            push_span(&mut out, i, end, TokenKind::String);
            i = end;
            continue;
        }

        // String literal
        if b == b'"' {
            let end = scan_quoted(line, i, b'"');
            push_span(&mut out, i, end, TokenKind::String);
            i = end;
            continue;
        }

        // Char literal or Rust lifetime
        if b == b'\'' {
            if is_rust {
                // Check char literal like 'a' or '\n' or '\x7f'
                let mut is_char = false;
                if i + 2 < len && bytes[i + 1] != b'\\' && bytes[i + 2] == b'\'' {
                    is_char = true;
                } else if i + 1 < len && bytes[i + 1] == b'\\' {
                    // Escaped char literal
                    is_char = true;
                } else if let Some(ch) = line[i + 1..].chars().next() {
                    let after = i + 1 + ch.len_utf8();
                    if after < len && bytes[after] == b'\'' {
                        is_char = true;
                    }
                }
                if is_char {
                    let end = scan_quoted(line, i, b'\'');
                    push_span(&mut out, i, end, TokenKind::String);
                    i = end;
                } else {
                    // Lifetime 'a, 'static, '_
                    let mut j = i + 1;
                    while j < len && is_ident_cont(bytes[j]) {
                        j += 1;
                    }
                    push_span(&mut out, i, j, TokenKind::Macro);
                    i = j;
                }
                continue;
            } else {
                let end = scan_quoted(line, i, b'\'');
                push_span(&mut out, i, end, TokenKind::String);
                i = end;
                continue;
            }
        }

        // Numbers
        if b.is_ascii_digit() {
            let end = scan_number(bytes, i);
            push_span(&mut out, i, end, TokenKind::Number);
            i = end;
            continue;
        }

        // Identifiers, keywords, types, macros, functions
        if is_ident_start(b) {
            let start = i;
            i += 1;
            while i < len && is_ident_cont(bytes[i]) {
                i += 1;
            }
            let word = &line[start..i];
            if is_rust && i < len && bytes[i] == b'!' {
                i += 1;
                push_span(&mut out, start, i, TokenKind::Macro);
            } else {
                let kind = if is_rust {
                    if is_rust_keyword(word) {
                        TokenKind::Keyword
                    } else if is_rust_type(word) {
                        TokenKind::Type
                    } else if i < len && bytes[i] == b'(' {
                        TokenKind::Function
                    } else {
                        TokenKind::Normal
                    }
                } else if is_c_keyword(word) {
                    TokenKind::Keyword
                } else if is_c_type(word) {
                    TokenKind::Type
                } else if i < len && bytes[i] == b'(' {
                    TokenKind::Function
                } else {
                    TokenKind::Normal
                };
                push_span(&mut out, start, i, kind);
            }
            continue;
        }

        // Punctuation
        if is_punct(b) {
            push_span(&mut out, i, i + 1, TokenKind::Punctuation);
            i += 1;
            continue;
        }

        let next = next_char_end(line, i);
        push_span(&mut out, i, next, TokenKind::Normal);
        i = next;
    }

    (out, state)
}

fn tokenize_python(line: &str, mut state: LineState) -> (Vec<TokenSpan>, LineState) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = Vec::new();
    let mut i = 0usize;

    while i < len {
        if matches!(state, LineState::PyTripleDouble | LineState::PyTripleSingle) {
            let q = if state == LineState::PyTripleDouble { b'"' } else { b'\'' };
            let start = i;
            while i < len {
                if bytes[i] == b'\\' {
                    i += 1;
                    if i < len {
                        i = next_char_end(line, i);
                    }
                    continue;
                }
                if i + 2 < len && bytes[i] == q && bytes[i + 1] == q && bytes[i + 2] == q {
                    i += 3;
                    state = LineState::Normal;
                    break;
                }
                i = next_char_end(line, i);
            }
            push_span(&mut out, start, i, TokenKind::String);
            continue;
        }

        let b = bytes[i];
        if b == b' ' || b == b'\t' {
            let start = i;
            while i < len && matches!(bytes[i], b' ' | b'\t') {
                i += 1;
            }
            push_span(&mut out, start, i, TokenKind::Normal);
            continue;
        }

        if b == b'#' {
            push_span(&mut out, i, len, TokenKind::Comment);
            break;
        }

        if b == b'@' {
            let start = i;
            i += 1;
            while i < len && (is_ident_cont(bytes[i]) || bytes[i] == b'.') {
                i += 1;
            }
            push_span(&mut out, start, i, TokenKind::Macro);
            continue;
        }

        // String prefixes f, r, b, u (or combinations like fr/rb)
        if matches!(b, b'f' | b'F' | b'r' | b'R' | b'b' | b'B' | b'u' | b'U') {
            let mut j = i + 1;
            if j < len && matches!(bytes[j], b'f' | b'F' | b'r' | b'R' | b'b' | b'B') {
                j += 1;
            }
            if j < len && matches!(bytes[j], b'"' | b'\'') {
                let q = bytes[j];
                if j + 2 < len && bytes[j + 1] == q && bytes[j + 2] == q {
                    state = if q == b'"' {
                        LineState::PyTripleDouble
                    } else {
                        LineState::PyTripleSingle
                    };
                    push_span(&mut out, i, j + 3, TokenKind::String);
                    i = j + 3;
                    continue;
                } else {
                    let end = scan_quoted(line, j, q);
                    push_span(&mut out, i, end, TokenKind::String);
                    i = end;
                    continue;
                }
            }
        }

        if b == b'"' || b == b'\'' {
            if i + 2 < len && bytes[i + 1] == b && bytes[i + 2] == b {
                state = if b == b'"' {
                    LineState::PyTripleDouble
                } else {
                    LineState::PyTripleSingle
                };
                push_span(&mut out, i, i + 3, TokenKind::String);
                i += 3;
                continue;
            }
            let end = scan_quoted(line, i, b);
            push_span(&mut out, i, end, TokenKind::String);
            i = end;
            continue;
        }

        if b.is_ascii_digit() {
            let end = scan_number(bytes, i);
            push_span(&mut out, i, end, TokenKind::Number);
            i = end;
            continue;
        }

        if is_ident_start(b) {
            let start = i;
            i += 1;
            while i < len && is_ident_cont(bytes[i]) {
                i += 1;
            }
            let word = &line[start..i];
            let kind = if is_python_keyword(word) {
                TokenKind::Keyword
            } else if is_python_type(word) {
                TokenKind::Type
            } else if i < len && bytes[i] == b'(' {
                TokenKind::Function
            } else {
                TokenKind::Normal
            };
            push_span(&mut out, start, i, kind);
            continue;
        }

        if is_punct(b) {
            push_span(&mut out, i, i + 1, TokenKind::Punctuation);
            i += 1;
            continue;
        }

        let next = next_char_end(line, i);
        push_span(&mut out, i, next, TokenKind::Normal);
        i = next;
    }

    (out, state)
}

fn tokenize_json(line: &str) -> (Vec<TokenSpan>, LineState) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = Vec::new();
    let mut i = 0usize;

    while i < len {
        let b = bytes[i];
        if b == b' ' || b == b'\t' {
            let start = i;
            while i < len && matches!(bytes[i], b' ' | b'\t') {
                i += 1;
            }
            push_span(&mut out, start, i, TokenKind::Normal);
            continue;
        }

        if b == b'"' {
            let end = scan_quoted(line, i, b'"');
            // Peek ahead past spaces for ':' to distinguish object keys from string values
            let mut k = end;
            while k < len && matches!(bytes[k], b' ' | b'\t') {
                k += 1;
            }
            let kind = if k < len && bytes[k] == b':' {
                TokenKind::Macro
            } else {
                TokenKind::String
            };
            push_span(&mut out, i, end, kind);
            i = end;
            continue;
        }

        if b.is_ascii_digit() || (b == b'-' && i + 1 < len && bytes[i + 1].is_ascii_digit()) {
            let start = i;
            if b == b'-' {
                i += 1;
            }
            let end = scan_number(bytes, i);
            push_span(&mut out, start, end, TokenKind::Number);
            i = end;
            continue;
        }

        if is_ident_start(b) {
            let start = i;
            while i < len && is_ident_cont(bytes[i]) {
                i += 1;
            }
            let word = &line[start..i];
            let kind = if matches!(word, "true" | "false" | "null") {
                TokenKind::Keyword
            } else {
                TokenKind::Normal
            };
            push_span(&mut out, start, i, kind);
            continue;
        }

        if matches!(b, b'{' | b'}' | b'[' | b']' | b':' | b',') {
            push_span(&mut out, i, i + 1, TokenKind::Punctuation);
            i += 1;
            continue;
        }

        let next = next_char_end(line, i);
        push_span(&mut out, i, next, TokenKind::Normal);
        i = next;
    }

    (out, LineState::Normal)
}

fn tokenize_markdown(line: &str, state: LineState) -> (Vec<TokenSpan>, LineState) {
    let trimmed = line.trim_start();
    if trimmed.starts_with("```") {
        let next = if state == LineState::MdCodeFence {
            LineState::Normal
        } else {
            LineState::MdCodeFence
        };
        return (
            vec![TokenSpan {
                start: 0,
                end: line.len(),
                kind: TokenKind::Macro,
            }],
            next,
        );
    }

    if state == LineState::MdCodeFence {
        if line.is_empty() {
            return (Vec::new(), state);
        }
        return (
            vec![TokenSpan {
                start: 0,
                end: line.len(),
                kind: TokenKind::String,
            }],
            state,
        );
    }

    if trimmed.starts_with('#') {
        return (
            vec![TokenSpan {
                start: 0,
                end: line.len(),
                kind: TokenKind::Macro,
            }],
            LineState::Normal,
        );
    }

    if trimmed.starts_with('>') {
        return (
            vec![TokenSpan {
                start: 0,
                end: line.len(),
                kind: TokenKind::Comment,
            }],
            LineState::Normal,
        );
    }

    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = Vec::new();
    let mut i = 0usize;

    // Leading list bullet or numbered marker
    while i < len && matches!(bytes[i], b' ' | b'\t') {
        i += 1;
    }
    if i > 0 {
        push_span(&mut out, 0, i, TokenKind::Normal);
    }
    if i + 1 < len && matches!(bytes[i], b'-' | b'*' | b'+') && bytes[i + 1] == b' ' {
        push_span(&mut out, i, i + 1, TokenKind::Keyword);
        i += 1;
    } else if i < len && bytes[i].is_ascii_digit() {
        let mut j = i;
        while j < len && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j + 1 < len && bytes[j] == b'.' && bytes[j + 1] == b' ' {
            push_span(&mut out, i, j + 1, TokenKind::Number);
            i = j + 1;
        }
    }

    while i < len {
        let b = bytes[i];
        // Inline code `...`
        if b == b'`' {
            let start = i;
            i += 1;
            while i < len && bytes[i] != b'`' {
                i = next_char_end(line, i);
            }
            if i < len {
                i += 1;
            }
            push_span(&mut out, start, i, TokenKind::String);
            continue;
        }
        // Bold **...**
        if b == b'*' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'*') {
                i = next_char_end(line, i);
            }
            if i + 1 < len && bytes[i] == b'*' && bytes[i + 1] == b'*' {
                i += 2;
            } else {
                i = len;
            }
            push_span(&mut out, start, i, TokenKind::Type);
            continue;
        }
        // Link [label](url)
        if b == b'[' {
            let start = i;
            if let Some(close_br) = line[i..].find(']') {
                let br_end = i + close_br + 1;
                push_span(&mut out, start, br_end, TokenKind::Function);
                i = br_end;
                if i < len && bytes[i] == b'(' {
                    if let Some(close_p) = line[i..].find(')') {
                        let p_end = i + close_p + 1;
                        push_span(&mut out, i, p_end, TokenKind::Comment);
                        i = p_end;
                    }
                }
                continue;
            }
        }
        let next = next_char_end(line, i);
        push_span(&mut out, i, next, TokenKind::Normal);
        i = next;
    }

    (out, LineState::Normal)
}

fn tokenize_toml(line: &str) -> (Vec<TokenSpan>, LineState) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = Vec::new();
    let mut i = 0usize;

    while i < len && matches!(bytes[i], b' ' | b'\t') {
        i += 1;
    }
    if i > 0 {
        push_span(&mut out, 0, i, TokenKind::Normal);
    }
    if i >= len {
        return (out, LineState::Normal);
    }

    // Comment line
    if bytes[i] == b'#' || bytes[i] == b';' {
        push_span(&mut out, i, len, TokenKind::Comment);
        return (out, LineState::Normal);
    }

    // Section header [section] or [[array]]
    if bytes[i] == b'[' {
        let start = i;
        while i < len && bytes[i] != b'#' && bytes[i] != b';' {
            i = next_char_end(line, i);
        }
        push_span(&mut out, start, i, TokenKind::Macro);
        if i < len {
            push_span(&mut out, i, len, TokenKind::Comment);
        }
        return (out, LineState::Normal);
    }

    // Key = value
    let mut seen_eq = false;
    while i < len {
        let b = bytes[i];
        if b == b' ' || b == b'\t' {
            let start = i;
            while i < len && matches!(bytes[i], b' ' | b'\t') {
                i += 1;
            }
            push_span(&mut out, start, i, TokenKind::Normal);
            continue;
        }
        if b == b'#' || b == b';' {
            push_span(&mut out, i, len, TokenKind::Comment);
            break;
        }
        if b == b'=' && !seen_eq {
            push_span(&mut out, i, i + 1, TokenKind::Punctuation);
            seen_eq = true;
            i += 1;
            continue;
        }
        if !seen_eq {
            let start = i;
            while i < len && !matches!(bytes[i], b'=' | b' ' | b'\t' | b'#' | b';') {
                i = next_char_end(line, i);
            }
            push_span(&mut out, start, i, TokenKind::Type);
            continue;
        }
        if b == b'"' || b == b'\'' {
            let end = scan_quoted(line, i, b);
            push_span(&mut out, i, end, TokenKind::String);
            i = end;
            continue;
        }
        if b.is_ascii_digit() || (b == b'-' && i + 1 < len && bytes[i + 1].is_ascii_digit()) {
            let start = i;
            if b == b'-' {
                i += 1;
            }
            let end = scan_number(bytes, i);
            push_span(&mut out, start, end, TokenKind::Number);
            i = end;
            continue;
        }
        if is_ident_start(b) {
            let start = i;
            while i < len && is_ident_cont(bytes[i]) {
                i += 1;
            }
            let word = &line[start..i];
            let kind = if matches!(word, "true" | "false") {
                TokenKind::Keyword
            } else {
                TokenKind::Normal
            };
            push_span(&mut out, start, i, kind);
            continue;
        }
        if is_punct(b) {
            push_span(&mut out, i, i + 1, TokenKind::Punctuation);
            i += 1;
            continue;
        }
        let next = next_char_end(line, i);
        push_span(&mut out, i, next, TokenKind::Normal);
        i = next;
    }

    (out, LineState::Normal)
}

/// Tokenize one logical line without trailing `\n`, carrying multi-line state.
pub fn tokenize_line(lang: Language, line: &str, state: LineState) -> (Vec<TokenSpan>, LineState) {
    if line.is_empty() {
        return (Vec::new(), state);
    }
    match lang {
        Language::Rust => tokenize_rust_or_c(line, state, true),
        Language::C => tokenize_rust_or_c(line, state, false),
        Language::Python => tokenize_python(line, state),
        Language::Json => tokenize_json(line),
        Language::Markdown => tokenize_markdown(line, state),
        Language::Toml => tokenize_toml(line),
        Language::Plain => (
            vec![TokenSpan {
                start: 0,
                end: line.len(),
                kind: TokenKind::Normal,
            }],
            LineState::Normal,
        ),
    }
}

/// Pre-compute the entering `LineState` for every logical line in `text`.
pub fn compute_line_states(lang: Language, text: &str) -> Vec<LineState> {
    let mut states = Vec::new();
    let mut cur = LineState::Normal;
    for line in text.split('\n') {
        states.push(cur);
        if matches!(
            lang,
            Language::Rust | Language::C | Language::Python | Language::Markdown
        ) {
            let (_, next) = tokenize_line(lang, line, cur);
            cur = next;
        }
    }
    if states.is_empty() {
        states.push(LineState::Normal);
    }
    states
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_spans_cover(line: &str, spans: &[TokenSpan]) {
        if line.is_empty() {
            assert!(spans.is_empty());
            return;
        }
        let mut pos = 0;
        for sp in spans {
            assert_eq!(sp.start, pos, "gap/overlap in spans for {line:?}");
            assert!(sp.end > sp.start && sp.end <= line.len());
            assert!(line.is_char_boundary(sp.start));
            assert!(line.is_char_boundary(sp.end));
            pos = sp.end;
        }
        assert_eq!(pos, line.len());
    }

    #[test]
    fn language_detection_and_cycle() {
        assert_eq!(Language::from_filename("welcome.rs"), Language::Rust);
        assert_eq!(Language::from_filename("/home/main.cpp"), Language::C);
        assert_eq!(Language::from_filename("script.PY"), Language::Python);
        assert_eq!(Language::from_filename("data.json"), Language::Json);
        assert_eq!(Language::from_filename("notes.md"), Language::Markdown);
        assert_eq!(Language::from_filename("config.toml"), Language::Toml);
        assert_eq!(Language::from_filename("prefs.ini"), Language::Toml);
        assert_eq!(Language::from_filename("sample.txt"), Language::Plain);

        let mut cur = Language::Rust;
        for _ in 0..Language::ALL.len() {
            cur = cur.next();
        }
        assert_eq!(cur, Language::Rust);
    }

    #[test]
    fn rust_tokenizer_classifies_all_kinds_and_multiline_comments() {
        let line = "pub fn calc(n: usize) -> String { println!(\"hi {}\", 0x2A); // ok";
        let (spans, st) = tokenize_line(Language::Rust, line, LineState::Normal);
        assert_eq!(st, LineState::Normal);
        assert_spans_cover(line, &spans);
        assert!(spans.iter().any(|s| s.kind == TokenKind::Keyword && &line[s.start..s.end] == "pub"));
        assert!(spans.iter().any(|s| s.kind == TokenKind::Function && &line[s.start..s.end] == "calc"));
        assert!(spans.iter().any(|s| s.kind == TokenKind::Type && &line[s.start..s.end] == "usize"));
        assert!(spans.iter().any(|s| s.kind == TokenKind::Macro && &line[s.start..s.end] == "println!"));
        assert!(spans.iter().any(|s| s.kind == TokenKind::String && &line[s.start..s.end] == "\"hi {}\""));
        assert!(spans.iter().any(|s| s.kind == TokenKind::Number && &line[s.start..s.end] == "0x2A"));
        assert!(spans.iter().any(|s| s.kind == TokenKind::Comment && &line[s.start..s.end] == "// ok"));

        let (s1, st1) = tokenize_line(Language::Rust, "let a = /* nested /* inner", LineState::Normal);
        assert_spans_cover("let a = /* nested /* inner", &s1);
        assert_eq!(st1, LineState::BlockComment(2));
        let (_, st2) = tokenize_line(Language::Rust, "still */ comment */ 7;", st1);
        assert_eq!(st2, LineState::Normal);
    }

    #[test]
    fn c_python_json_markdown_toml_tokenizers_work_and_never_panic_on_utf8() {
        let c_line = "#include <stdio.h> // 한글";
        let (cs, _) = tokenize_line(Language::C, c_line, LineState::Normal);
        assert_spans_cover(c_line, &cs);
        assert!(cs.iter().any(|s| s.kind == TokenKind::Macro));
        assert!(cs.iter().any(|s| s.kind == TokenKind::String));
        assert!(cs.iter().any(|s| s.kind == TokenKind::Comment));

        let py_line = "@cache\ndef fib(n: int) -> int: return f\"val={n}\" # ok";
        for l in py_line.split('\n') {
            let (ps, _) = tokenize_line(Language::Python, l, LineState::Normal);
            assert_spans_cover(l, &ps);
        }

        let json_line = "  \"name\": \"CodePad\", \"tabs\": 3, \"wrap\": true";
        let (js, _) = tokenize_line(Language::Json, json_line, LineState::Normal);
        assert_spans_cover(json_line, &js);
        assert!(js.iter().any(|s| s.kind == TokenKind::Macro && &json_line[s.start..s.end] == "\"name\""));
        assert!(js.iter().any(|s| s.kind == TokenKind::String && &json_line[s.start..s.end] == "\"CodePad\""));
        assert!(js.iter().any(|s| s.kind == TokenKind::Number && &json_line[s.start..s.end] == "3"));
        assert!(js.iter().any(|s| s.kind == TokenKind::Keyword && &json_line[s.start..s.end] == "true"));

        let md_h = "## Heading with **bold** and `code`";
        let (ms, _) = tokenize_line(Language::Markdown, md_h, LineState::Normal);
        assert_spans_cover(md_h, &ms);
        assert_eq!(ms[0].kind, TokenKind::Macro);

        let toml_s = "[editor] # cfg";
        let (ts, _) = tokenize_line(Language::Toml, toml_s, LineState::Normal);
        assert_spans_cover(toml_s, &ts);
        assert!(ts.iter().any(|s| s.kind == TokenKind::Macro));
        assert!(ts.iter().any(|s| s.kind == TokenKind::Comment));

        let toml_kv = "word_wrap = true";
        let (tkv, _) = tokenize_line(Language::Toml, toml_kv, LineState::Normal);
        assert_spans_cover(toml_kv, &tkv);
        assert!(tkv.iter().any(|s| s.kind == TokenKind::Type && &toml_kv[s.start..s.end] == "word_wrap"));
        assert!(tkv.iter().any(|s| s.kind == TokenKind::Keyword && &toml_kv[s.start..s.end] == "true"));
    }
}
