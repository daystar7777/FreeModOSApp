//! Pure `no_std + alloc` MySQL- & SQLite-compatible SQL Lexer, Parser, and AST for TableDB v1.0.0.
//!
//! Supports:
//! - Backtick (`` `ident` ``), double-quoted, and bracketed identifiers; `--`, `#`, and `/* */` comments.
//! - Multi-statement `;` splitting, `@@sysvar` system variables, MySQL escapes (`\'`, `\\`, `\n`).
//! - Full DDL: `CREATE TABLE` (`AUTO_INCREMENT`, `UNIQUE`, `DEFAULT`, `ENUM(...)`, `UNSIGNED`,
//!   `FOREIGN KEY ... REFERENCES`, `ENGINE=InnoDB`, `CHARSET=...`), `DROP TABLE`, `TRUNCATE TABLE`,
//!   `ALTER TABLE` (`ADD`/`DROP`/`MODIFY`/`CHANGE`/`RENAME`), `CREATE/DROP [UNIQUE] INDEX`, `CREATE/DROP VIEW`.
//! - Full DML: `SELECT` (table-less, `INNER`/`LEFT`/`RIGHT`/`CROSS JOIN`, `WHERE`, `GROUP BY`, `HAVING`,
//!   `ORDER BY`, `LIMIT offset, count` & `LIMIT n OFFSET m`, `FOR UPDATE`, `LOCK IN SHARE MODE`,
//!   `CASE WHEN`, `IN`/`BETWEEN`/`IS NULL`/`LIKE`/`REGEXP`, subqueries, MySQL/SQLite scalar & aggregate fns),
//!   `INSERT [IGNORE] ... [ON DUPLICATE KEY UPDATE / ON CONFLICT]`, `REPLACE INTO`, `INSERT ... SELECT`,
//!   `UPDATE [JOIN]`, `DELETE [JOIN]`.
//! - Transactions & Locking: `BEGIN`/`START TRANSACTION`, `COMMIT`, `ROLLBACK`, `SAVEPOINT`,
//!   `ROLLBACK TO`, `RELEASE SAVEPOINT`, `LOCK TABLES`, `UNLOCK TABLES`, `SET ...`, `KILL`.
//! - Introspection: `SHOW DATABASES/TABLES/COLUMNS/CREATE TABLE/INDEX/VARIABLES/STATUS/PROCESSLIST/ENGINE LOCKS/WARNINGS`,
//!   `DESCRIBE`, `USE`, `PRAGMA`.

#![deny(clippy::float_arithmetic)]

use crate::{
    mvcc::LockMode,
    sql::{ColumnDef, SqlError, Value},
};
use alloc::{boxed::Box, format, string::String, vec, vec::Vec};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TxStartMode {
    Deferred,
    Immediate,
    Concurrent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinKind {
    Inner,
    Left,
    Right,
    Cross,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Concat,
    Eq,
    NullSafeEq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    Like,
    NotLike,
    Regexp,
}

#[derive(Debug, Clone)]
pub enum SqlExpr {
    Literal(Value),
    Col {
        table: Option<String>,
        name: String,
    },
    SysVar(String),
    Star(Option<String>),
    Unary(UnaryOp, Box<SqlExpr>),
    Binary(BinOp, Box<SqlExpr>, Box<SqlExpr>),
    IsNull {
        expr: Box<SqlExpr>,
        negated: bool,
    },
    Between {
        expr: Box<SqlExpr>,
        low: Box<SqlExpr>,
        high: Box<SqlExpr>,
        negated: bool,
    },
    InList {
        expr: Box<SqlExpr>,
        list: Vec<SqlExpr>,
        negated: bool,
    },
    InSubquery {
        expr: Box<SqlExpr>,
        subquery: Box<SelectStmt>,
        negated: bool,
    },
    Subquery(Box<SelectStmt>),
    Case {
        operand: Option<Box<SqlExpr>>,
        whens: Vec<(SqlExpr, SqlExpr)>,
        else_expr: Option<Box<SqlExpr>>,
    },
    Func {
        name: String,
        distinct: bool,
        args: Vec<SqlExpr>,
        separator: Option<String>,
    },
    Cast {
        expr: Box<SqlExpr>,
        target_type: String,
    },
}

#[derive(Debug, Clone)]
pub struct SelectItem {
    pub expr: SqlExpr,
    pub alias: Option<String>,
    pub raw_label: String,
}

#[derive(Debug, Clone)]
pub struct TableRef {
    pub name: String,
    pub alias: Option<String>,
}

#[derive(Debug, Clone)]
pub struct JoinClause {
    pub kind: JoinKind,
    pub table: TableRef,
    pub on: Option<SqlExpr>,
    pub using: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct OrderByItem {
    pub expr: SqlExpr,
    pub desc: bool,
}

#[derive(Debug, Clone)]
pub struct SelectStmt {
    pub distinct: bool,
    pub items: Vec<SelectItem>,
    pub from: Option<TableRef>,
    pub joins: Vec<JoinClause>,
    pub where_expr: Option<SqlExpr>,
    pub group_by: Vec<SqlExpr>,
    pub having: Option<SqlExpr>,
    pub order_by: Vec<OrderByItem>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
    pub lock_mode: Option<LockMode>,
}

#[derive(Debug, Clone)]
pub struct InlineIndexSpec {
    pub name: String,
    pub columns: Vec<String>,
    pub unique: bool,
}

#[derive(Debug, Clone)]
pub enum AlterOp {
    AddColumn(ColumnDef),
    DropColumn(String),
    ModifyColumn(ColumnDef),
    ChangeColumn { old_name: String, col: ColumnDef },
    RenameColumn { old_name: String, new_name: String },
    RenameTable(String),
}

#[derive(Debug, Clone)]
pub enum InsertSource {
    Values(Vec<Vec<SqlExpr>>),
    Select(Box<SelectStmt>),
}

#[derive(Debug, Clone)]
pub enum SqlStmt {
    // Session / Transaction / Lock Control
    Begin(TxStartMode),
    Commit,
    Rollback,
    Savepoint(String),
    RollbackTo(String),
    ReleaseSavepoint(String),
    LockTables(Vec<(String, LockMode)>),
    UnlockTables,
    SetVar {
        name: String,
        value: String,
    },
    SetIsolation(String),
    UseDb(String),
    KillSession(u32),

    // Introspection / Meta
    ShowDatabases,
    ShowTables {
        full: bool,
    },
    ShowColumns(String),
    ShowCreateTable(String),
    ShowIndex(String),
    ShowVariables(Option<String>),
    ShowStatus,
    ShowProcesslist,
    ShowEngineLocks,
    ShowWarnings,
    Pragma {
        name: String,
        arg: Option<String>,
        value: Option<String>,
    },

    // DDL
    CreateTable {
        name: String,
        if_not_exists: bool,
        columns: Vec<ColumnDef>,
        extra_indexes: Vec<InlineIndexSpec>,
    },
    DropTable {
        name: String,
        if_exists: bool,
    },
    TruncateTable(String),
    AlterTable {
        name: String,
        op: AlterOp,
    },
    CreateIndex {
        name: String,
        table: String,
        columns: Vec<String>,
        unique: bool,
        if_not_exists: bool,
    },
    DropIndex {
        name: String,
        table: Option<String>,
        if_exists: bool,
    },
    CreateView {
        name: String,
        or_replace: bool,
        select_sql: String,
    },
    DropView {
        name: String,
        if_exists: bool,
    },

    // DML & Query
    Select(SelectStmt),
    Insert {
        table: String,
        columns: Option<Vec<String>>,
        source: InsertSource,
        ignore: bool,
        replace: bool,
        on_duplicate: Vec<(String, SqlExpr)>,
        on_conflict_nothing: bool,
    },
    Update {
        table: TableRef,
        joins: Vec<JoinClause>,
        assignments: Vec<(String, SqlExpr)>,
        where_expr: Option<SqlExpr>,
    },
    Delete {
        target_alias: Option<String>,
        table: TableRef,
        joins: Vec<JoinClause>,
        where_expr: Option<SqlExpr>,
    },
}

/// Split a multi-statement SQL script on `;` outside quotes and comments.
pub fn split_sql_statements(input: &str) -> Vec<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    let mut in_sq = false;
    let mut in_dq = false;
    let mut in_bt = false;

    while i < bytes.len() {
        let b = bytes[i];
        if in_sq {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == b'\'' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                    i += 2;
                    continue;
                }
                in_sq = false;
            }
            i += 1;
            continue;
        }
        if in_dq {
            if b == b'"' {
                in_dq = false;
            }
            i += 1;
            continue;
        }
        if in_bt {
            if b == b'`' {
                in_bt = false;
            }
            i += 1;
            continue;
        }
        // Skip comments
        if b == b'-' && i + 1 < bytes.len() && bytes[i + 1] == b'-' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'#' {
            i += 1;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        match b {
            b'\'' => in_sq = true,
            b'"' => in_dq = true,
            b'`' => in_bt = true,
            b';' => {
                let seg = input[start..i].trim();
                if !seg.is_empty() {
                    out.push(String::from(seg));
                }
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    let tail = input[start..].trim();
    if !tail.is_empty() {
        out.push(String::from(tail));
    }
    out
}

// ============================================================================
// Lexer
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Token {
    Ident(String),
    QuotedIdent(String),
    SysVar(String),
    Str(String),
    Number(String),
    Star,
    Plus,
    Minus,
    Slash,
    Percent,
    PipePipe,
    Dot,
    Comma,
    LParen,
    RParen,
    Semicolon,
    Eq,
    NullSafeEq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Token {
    fn ident_text(&self) -> Option<&str> {
        match self {
            Self::Ident(s) | Self::QuotedIdent(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn is_kw(&self, kw: &str) -> bool {
        matches!(self, Self::Ident(s) if s.eq_ignore_ascii_case(kw))
    }
}

pub fn tokenize(input: &str) -> Result<Vec<Token>, SqlError> {
    let bytes = input.as_bytes();
    let mut i = 0usize;
    let mut tokens = Vec::new();

    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // -- comment
        if b == b'-' && i + 1 < bytes.len() && bytes[i + 1] == b'-' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        // # MySQL line comment
        if b == b'#' {
            i += 1;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        // /* block comment */ (including MySQL /*!40101 ... */ conditional comments -> skip cleanly)
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }

        match b {
            b'*' => {
                tokens.push(Token::Star);
                i += 1;
            }
            b'+' => {
                tokens.push(Token::Plus);
                i += 1;
            }
            b'-' => {
                tokens.push(Token::Minus);
                i += 1;
            }
            b'/' => {
                tokens.push(Token::Slash);
                i += 1;
            }
            b'%' => {
                tokens.push(Token::Percent);
                i += 1;
            }
            b'|' if i + 1 < bytes.len() && bytes[i + 1] == b'|' => {
                tokens.push(Token::PipePipe);
                i += 2;
            }
            b'.' => {
                tokens.push(Token::Dot);
                i += 1;
            }
            b',' => {
                tokens.push(Token::Comma);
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
            b';' => {
                tokens.push(Token::Semicolon);
                i += 1;
            }
            b'=' => {
                tokens.push(Token::Eq);
                i += 1;
            }
            b'!' if i + 1 < bytes.len() && bytes[i + 1] == b'=' => {
                tokens.push(Token::Ne);
                i += 2;
            }
            b'<' => {
                if i + 2 < bytes.len() && bytes[i + 1] == b'=' && bytes[i + 2] == b'>' {
                    tokens.push(Token::NullSafeEq);
                    i += 3;
                } else if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                    tokens.push(Token::Le);
                    i += 2;
                } else if i + 1 < bytes.len() && bytes[i + 1] == b'>' {
                    tokens.push(Token::Ne);
                    i += 2;
                } else {
                    tokens.push(Token::Lt);
                    i += 1;
                }
            }
            b'>' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                    tokens.push(Token::Ge);
                    i += 2;
                } else {
                    tokens.push(Token::Gt);
                    i += 1;
                }
            }
            b'@' => {
                let start = i;
                i += 1;
                if i < bytes.len() && bytes[i] == b'@' {
                    i += 1;
                }
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
                {
                    i += 1;
                }
                let raw = &input[start..i];
                tokens.push(Token::SysVar(String::from(raw)));
            }
            b'\'' => {
                i += 1;
                let mut s = String::new();
                let mut closed = false;
                while i < bytes.len() {
                    let c = bytes[i];
                    if c == b'\\' && i + 1 < bytes.len() {
                        let next = bytes[i + 1];
                        match next {
                            b'\'' => s.push('\''),
                            b'"' => s.push('"'),
                            b'\\' => s.push('\\'),
                            b'n' => s.push('\n'),
                            b'r' => s.push('\r'),
                            b't' => s.push('\t'),
                            b'0' => s.push('\0'),
                            other => s.push(other as char),
                        }
                        i += 2;
                        continue;
                    }
                    if c == b'\'' {
                        if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                            s.push('\'');
                            i += 2;
                        } else {
                            i += 1;
                            closed = true;
                            break;
                        }
                    } else {
                        let ch_start = i;
                        i += 1;
                        while i < bytes.len() && (bytes[i] & 0xC0) == 0x80 {
                            i += 1;
                        }
                        if let Ok(ch_s) = core::str::from_utf8(&bytes[ch_start..i]) {
                            s.push_str(ch_s);
                        }
                    }
                }
                if !closed {
                    return Err(SqlError::syntax("Unterminated string literal"));
                }
                tokens.push(Token::Str(s));
            }
            b'"' | b'`' => {
                let quote = b;
                i += 1;
                let start = i;
                let mut closed = false;
                while i < bytes.len() {
                    if bytes[i] == quote {
                        closed = true;
                        break;
                    }
                    i += 1;
                }
                if !closed {
                    return Err(SqlError::syntax("Unterminated quoted identifier"));
                }
                let text = String::from(&input[start..i]);
                i += 1;
                tokens.push(Token::QuotedIdent(text));
            }
            b'[' => {
                i += 1;
                let start = i;
                while i < bytes.len() && bytes[i] != b']' {
                    i += 1;
                }
                if i >= bytes.len() {
                    return Err(SqlError::syntax("Unterminated [identifier]"));
                }
                tokens.push(Token::QuotedIdent(String::from(&input[start..i])));
                i += 1;
            }
            b'0'..=b'9' => {
                let start = i;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                if i + 1 < bytes.len() && bytes[i] == b'.' && bytes[i + 1].is_ascii_digit() {
                    i += 1;
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                tokens.push(Token::Number(String::from(&input[start..i])));
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'$')
                {
                    i += 1;
                }
                tokens.push(Token::Ident(String::from(&input[start..i])));
            }
            _ => {
                return Err(SqlError::syntax(format!(
                    "Unexpected character '{}' in SQL",
                    b as char
                )));
            }
        }
    }

    Ok(tokens)
}

// ============================================================================
// Recursive-Descent SQL Parser (MySQL + SQLite Dialect)
// ============================================================================

pub fn parse_statement(raw_sql: &str) -> Result<SqlStmt, SqlError> {
    let tokens = tokenize(raw_sql)?;
    if tokens.is_empty() {
        return Err(SqlError::syntax("Query is empty"));
    }
    let mut p = Parser {
        tokens: &tokens,
        pos: 0,
        raw_sql,
    };
    let stmt = p.parse_stmt()?;
    while matches!(p.peek(), Some(Token::Semicolon)) {
        p.pos += 1;
    }
    Ok(stmt)
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
    raw_sql: &'a str,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&'a Token> {
        self.tokens.get(self.pos)
    }

    fn peek_at(&self, off: usize) -> Option<&'a Token> {
        self.tokens.get(self.pos + off)
    }

    fn next(&mut self) -> Option<&'a Token> {
        let t = self.tokens.get(self.pos)?;
        self.pos += 1;
        Some(t)
    }

    fn is_kw(&self, kw: &str) -> bool {
        self.peek().map(|t| t.is_kw(kw)).unwrap_or(false)
    }

    fn eat_kw(&mut self, kw: &str) -> bool {
        if self.is_kw(kw) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect_kw(&mut self, kw: &str) -> Result<(), SqlError> {
        if self.eat_kw(kw) {
            Ok(())
        } else {
            Err(SqlError::syntax(format!("Expected keyword '{kw}'")))
        }
    }

    fn expect_ident(&mut self) -> Result<String, SqlError> {
        match self.next() {
            Some(Token::Ident(s)) | Some(Token::QuotedIdent(s)) => Ok(s.clone()),
            _ => Err(SqlError::syntax("Expected identifier")),
        }
    }

    /// Consume optional `db.table` qualifier and return the table name (or full `information_schema.X`).
    fn expect_table_name(&mut self) -> Result<String, SqlError> {
        let first = self.expect_ident()?;
        if matches!(self.peek(), Some(Token::Dot)) {
            self.pos += 1;
            let second = self.expect_ident()?;
            if first.eq_ignore_ascii_case("information_schema") {
                return Ok(format!("information_schema.{}", second.to_ascii_lowercase()));
            }
            return Ok(second);
        }
        Ok(first)
    }

    fn expect_tok(&mut self, expected: Token, msg: &str) -> Result<(), SqlError> {
        if self.peek() == Some(&expected) {
            self.pos += 1;
            Ok(())
        } else {
            Err(SqlError::syntax(msg))
        }
    }

    fn parse_stmt(&mut self) -> Result<SqlStmt, SqlError> {
        if self.eat_kw("SELECT") {
            return Ok(SqlStmt::Select(self.parse_select_body()?));
        }
        if self.eat_kw("BEGIN") {
            let mode = if self.eat_kw("IMMEDIATE") || self.eat_kw("EXCLUSIVE") {
                TxStartMode::Immediate
            } else if self.eat_kw("CONCURRENT") {
                TxStartMode::Concurrent
            } else {
                let _ = self.eat_kw("DEFERRED") || self.eat_kw("WORK") || self.eat_kw("TRANSACTION");
                TxStartMode::Deferred
            };
            return Ok(SqlStmt::Begin(mode));
        }
        if self.eat_kw("START") {
            self.expect_kw("TRANSACTION")?;
            let _ = self.eat_kw("WITH") && self.eat_kw("CONSISTENT") && self.eat_kw("SNAPSHOT");
            return Ok(SqlStmt::Begin(TxStartMode::Deferred));
        }
        if self.eat_kw("COMMIT") {
            let _ = self.eat_kw("WORK") || self.eat_kw("TRANSACTION");
            return Ok(SqlStmt::Commit);
        }
        if self.eat_kw("ROLLBACK") {
            if self.eat_kw("TO") {
                let _ = self.eat_kw("SAVEPOINT");
                let name = self.expect_ident()?;
                return Ok(SqlStmt::RollbackTo(name));
            }
            let _ = self.eat_kw("WORK") || self.eat_kw("TRANSACTION");
            return Ok(SqlStmt::Rollback);
        }
        if self.eat_kw("SAVEPOINT") {
            let name = self.expect_ident()?;
            return Ok(SqlStmt::Savepoint(name));
        }
        if self.eat_kw("RELEASE") {
            let _ = self.eat_kw("SAVEPOINT");
            let name = self.expect_ident()?;
            return Ok(SqlStmt::ReleaseSavepoint(name));
        }
        if self.eat_kw("LOCK") {
            let _ = self.eat_kw("TABLES") || self.eat_kw("TABLE");
            let mut specs = Vec::new();
            loop {
                let tname = self.expect_table_name()?;
                let mode = if self.eat_kw("WRITE") || self.eat_kw("LOW_PRIORITY") {
                    let _ = self.eat_kw("WRITE");
                    LockMode::Exclusive
                } else {
                    let _ = self.eat_kw("READ");
                    let _ = self.eat_kw("LOCAL");
                    LockMode::Shared
                };
                specs.push((tname, mode));
                if matches!(self.peek(), Some(Token::Comma)) {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            return Ok(SqlStmt::LockTables(specs));
        }
        if self.eat_kw("UNLOCK") {
            let _ = self.eat_kw("TABLES") || self.eat_kw("TABLE");
            return Ok(SqlStmt::UnlockTables);
        }
        if self.eat_kw("USE") {
            let db = self.expect_ident()?;
            return Ok(SqlStmt::UseDb(db));
        }
        if self.eat_kw("KILL") {
            let _ = self.eat_kw("CONNECTION") || self.eat_kw("QUERY");
            let id = self.parse_usize()? as u32;
            return Ok(SqlStmt::KillSession(id));
        }
        if self.eat_kw("SET") {
            return self.parse_set();
        }
        if self.eat_kw("SHOW") {
            return self.parse_show();
        }
        if self.eat_kw("DESCRIBE") || self.eat_kw("DESC") {
            let tname = self.expect_table_name()?;
            return Ok(SqlStmt::ShowColumns(tname));
        }
        if self.eat_kw("PRAGMA") {
            return self.parse_pragma();
        }
        if self.eat_kw("CREATE") {
            return self.parse_create();
        }
        if self.eat_kw("DROP") {
            return self.parse_drop();
        }
        if self.eat_kw("TRUNCATE") {
            let _ = self.eat_kw("TABLE");
            let name = self.expect_table_name()?;
            return Ok(SqlStmt::TruncateTable(name));
        }
        if self.eat_kw("ALTER") {
            return self.parse_alter();
        }
        if self.eat_kw("INSERT") {
            return self.parse_insert(false);
        }
        if self.eat_kw("REPLACE") {
            return self.parse_insert(true);
        }
        if self.eat_kw("UPDATE") {
            return self.parse_update();
        }
        if self.eat_kw("DELETE") {
            return self.parse_delete();
        }

        Err(SqlError::syntax(
            "Unsupported statement (try SELECT, INSERT, UPDATE, DELETE, CREATE, ALTER, BEGIN, SHOW, DESCRIBE, PRAGMA)",
        ))
    }

    fn parse_set(&mut self) -> Result<SqlStmt, SqlError> {
        let _ = self.eat_kw("SESSION") || self.eat_kw("GLOBAL") || self.eat_kw("LOCAL");
        if self.eat_kw("TRANSACTION") {
            self.expect_kw("ISOLATION")?;
            self.expect_kw("LEVEL")?;
            let mut lvl = String::new();
            while let Some(tok) = self.peek() {
                if matches!(tok, Token::Semicolon) {
                    break;
                }
                if let Some(s) = tok.ident_text() {
                    if !lvl.is_empty() {
                        lvl.push(' ');
                    }
                    lvl.push_str(s);
                }
                self.pos += 1;
            }
            return Ok(SqlStmt::SetIsolation(lvl));
        }
        if self.eat_kw("NAMES") {
            let cs = match self.next() {
                Some(Token::Ident(s)) | Some(Token::Str(s)) => s.clone(),
                _ => String::from("utf8mb4"),
            };
            // Skip optional COLLATE ...
            if self.eat_kw("COLLATE") {
                let _ = self.next();
            }
            return Ok(SqlStmt::SetVar {
                name: String::from("names"),
                value: cs,
            });
        }
        let name = match self.next() {
            Some(Token::Ident(s)) | Some(Token::QuotedIdent(s)) | Some(Token::SysVar(s)) => {
                s.trim_start_matches('@').to_ascii_lowercase()
            }
            _ => return Err(SqlError::syntax("Expected variable name after SET")),
        };
        let _ = matches!(self.peek(), Some(Token::Eq)) && {
            self.pos += 1;
            true
        };
        let value = match self.next() {
            Some(Token::Number(s)) | Some(Token::Str(s)) | Some(Token::Ident(s)) => s.clone(),
            _ => String::from("1"),
        };
        Ok(SqlStmt::SetVar { name, value })
    }

    fn parse_show(&mut self) -> Result<SqlStmt, SqlError> {
        let full = self.eat_kw("FULL");
        if self.eat_kw("DATABASES") || self.eat_kw("SCHEMAS") {
            return Ok(SqlStmt::ShowDatabases);
        }
        if self.eat_kw("TABLES") {
            // Optional FROM db / LIKE pat ignored gracefully
            while let Some(t) = self.peek() {
                if matches!(t, Token::Semicolon) {
                    break;
                }
                self.pos += 1;
            }
            return Ok(SqlStmt::ShowTables { full });
        }
        if self.eat_kw("COLUMNS") || self.eat_kw("FIELDS") {
            let _ = self.eat_kw("FROM") || self.eat_kw("IN");
            let tname = self.expect_table_name()?;
            return Ok(SqlStmt::ShowColumns(tname));
        }
        if self.eat_kw("CREATE") {
            self.expect_kw("TABLE")?;
            let tname = self.expect_table_name()?;
            return Ok(SqlStmt::ShowCreateTable(tname));
        }
        if self.eat_kw("INDEX") || self.eat_kw("INDEXES") || self.eat_kw("KEYS") {
            let _ = self.eat_kw("FROM") || self.eat_kw("IN");
            let tname = self.expect_table_name()?;
            return Ok(SqlStmt::ShowIndex(tname));
        }
        if self.eat_kw("PROCESSLIST") {
            return Ok(SqlStmt::ShowProcesslist);
        }
        if self.eat_kw("ENGINE") {
            while let Some(t) = self.peek() {
                if matches!(t, Token::Semicolon) {
                    break;
                }
                self.pos += 1;
            }
            return Ok(SqlStmt::ShowEngineLocks);
        }
        if self.eat_kw("LOCKS") {
            return Ok(SqlStmt::ShowEngineLocks);
        }
        if self.eat_kw("VARIABLES") {
            let pat = if self.eat_kw("LIKE") {
                match self.next() {
                    Some(Token::Str(s)) => Some(s.clone()),
                    _ => None,
                }
            } else {
                None
            };
            return Ok(SqlStmt::ShowVariables(pat));
        }
        if self.eat_kw("GLOBAL") || self.eat_kw("SESSION") {
            if self.eat_kw("VARIABLES") {
                let pat = if self.eat_kw("LIKE") {
                    match self.next() {
                        Some(Token::Str(s)) => Some(s.clone()),
                        _ => None,
                    }
                } else {
                    None
                };
                return Ok(SqlStmt::ShowVariables(pat));
            }
            if self.eat_kw("STATUS") {
                return Ok(SqlStmt::ShowStatus);
            }
        }
        if self.eat_kw("STATUS") {
            return Ok(SqlStmt::ShowStatus);
        }
        if self.eat_kw("WARNINGS") || self.eat_kw("ERRORS") {
            return Ok(SqlStmt::ShowWarnings);
        }
        if self.eat_kw("COLLATION") || self.eat_kw("CHARSET") || self.eat_kw("CHARACTER") {
            while let Some(t) = self.peek() {
                if matches!(t, Token::Semicolon) {
                    break;
                }
                self.pos += 1;
            }
            return Ok(SqlStmt::ShowVariables(Some(String::from("%char%"))));
        }
        Err(SqlError::syntax(
            "Unsupported SHOW clause (try TABLES, COLUMNS, CREATE TABLE, INDEX, PROCESSLIST, ENGINE LOCKS, VARIABLES)",
        ))
    }

    fn parse_pragma(&mut self) -> Result<SqlStmt, SqlError> {
        let name = self.expect_ident()?.to_ascii_lowercase();
        let mut arg = None;
        let mut value = None;
        if matches!(self.peek(), Some(Token::LParen)) {
            self.pos += 1;
            if let Some(tok) = self.next() {
                arg = match tok {
                    Token::Ident(s) | Token::QuotedIdent(s) | Token::Str(s) | Token::Number(s) => {
                        Some(s.clone())
                    }
                    _ => None,
                };
            }
            let _ = self.expect_tok(Token::RParen, "Expected ')' in PRAGMA");
        } else if matches!(self.peek(), Some(Token::Eq)) {
            self.pos += 1;
            if let Some(tok) = self.next() {
                value = match tok {
                    Token::Ident(s) | Token::QuotedIdent(s) | Token::Str(s) | Token::Number(s) => {
                        Some(s.clone())
                    }
                    _ => None,
                };
            }
        }
        Ok(SqlStmt::Pragma { name, arg, value })
    }

    fn parse_create(&mut self) -> Result<SqlStmt, SqlError> {
        let or_replace = self.eat_kw("OR") && self.eat_kw("REPLACE");
        let unique = self.eat_kw("UNIQUE");
        if self.eat_kw("INDEX") {
            let if_not_exists = self.eat_kw("IF") && self.eat_kw("NOT") && self.eat_kw("EXISTS");
            let name = self.expect_ident()?;
            self.expect_kw("ON")?;
            let table = self.expect_table_name()?;
            self.expect_tok(Token::LParen, "Expected '(' in CREATE INDEX")?;
            let mut cols = Vec::new();
            loop {
                cols.push(self.expect_ident()?);
                // Ignore optional (len) or ASC/DESC
                if matches!(self.peek(), Some(Token::LParen)) {
                    self.skip_balanced_parens();
                }
                let _ = self.eat_kw("ASC") || self.eat_kw("DESC");
                if matches!(self.peek(), Some(Token::Comma)) {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            self.expect_tok(Token::RParen, "Expected ')' in CREATE INDEX")?;
            return Ok(SqlStmt::CreateIndex {
                name,
                table,
                columns: cols,
                unique,
                if_not_exists,
            });
        }

        if self.eat_kw("VIEW") {
            let _ = self.eat_kw("IF") && self.eat_kw("NOT") && self.eat_kw("EXISTS");
            let name = self.expect_table_name()?;
            self.expect_kw("AS")?;
            // Capture original SELECT text after "AS"
            let up = self.raw_sql.to_ascii_uppercase();
            let select_sql = if let Some(idx) = up.find(" AS ") {
                String::from(self.raw_sql[idx + 4..].trim().trim_end_matches(';'))
            } else {
                String::from("SELECT 1")
            };
            // Consume remaining tokens cleanly
            self.pos = self.tokens.len();
            return Ok(SqlStmt::CreateView {
                name,
                or_replace,
                select_sql,
            });
        }

        let _ = self.eat_kw("TEMPORARY") || self.eat_kw("TEMP");
        self.expect_kw("TABLE")?;
        let if_not_exists = self.eat_kw("IF") && self.eat_kw("NOT") && self.eat_kw("EXISTS");
        let name = self.expect_table_name()?;
        self.expect_tok(Token::LParen, "Expected '(' in CREATE TABLE")?;

        let mut columns: Vec<ColumnDef> = Vec::new();
        let mut extra_indexes: Vec<InlineIndexSpec> = Vec::new();
        let mut table_pks: Vec<String> = Vec::new();
        let mut table_fks: Vec<(String, String, String)> = Vec::new();

        while !matches!(self.peek(), None | Some(Token::RParen)) {
            // Optional CONSTRAINT name
            let constraint_name = if self.eat_kw("CONSTRAINT") {
                Some(self.expect_ident()?)
            } else {
                None
            };

            if self.eat_kw("PRIMARY") {
                self.expect_kw("KEY")?;
                let pk_cols = self.parse_ident_paren_list()?;
                table_pks.extend(pk_cols);
            } else if self.eat_kw("UNIQUE") {
                let _ = self.eat_kw("KEY") || self.eat_kw("INDEX");
                let idx_name = if !matches!(self.peek(), Some(Token::LParen)) {
                    self.expect_ident()?
                } else {
                    constraint_name
                        .clone()
                        .unwrap_or_else(|| format!("uq_{}_{}", name, extra_indexes.len() + 1))
                };
                let cols = self.parse_ident_paren_list()?;
                extra_indexes.push(InlineIndexSpec {
                    name: idx_name,
                    columns: cols,
                    unique: true,
                });
            } else if self.eat_kw("KEY") || self.eat_kw("INDEX") {
                let idx_name = if !matches!(self.peek(), Some(Token::LParen)) {
                    self.expect_ident()?
                } else {
                    format!("idx_{}_{}", name, extra_indexes.len() + 1)
                };
                let cols = self.parse_ident_paren_list()?;
                extra_indexes.push(InlineIndexSpec {
                    name: idx_name,
                    columns: cols,
                    unique: false,
                });
            } else if self.eat_kw("FOREIGN") {
                self.expect_kw("KEY")?;
                let fk_cols = self.parse_ident_paren_list()?;
                self.expect_kw("REFERENCES")?;
                let ref_tbl = self.expect_table_name()?;
                let ref_cols = self.parse_ident_paren_list()?;
                if let (Some(c), Some(rc)) = (fk_cols.first(), ref_cols.first()) {
                    table_fks.push((c.clone(), ref_tbl, rc.clone()));
                }
                // Consume optional ON DELETE / ON UPDATE actions
                while self.eat_kw("ON") {
                    let _ = self.eat_kw("DELETE") || self.eat_kw("UPDATE");
                    if self.eat_kw("SET") || self.eat_kw("NO") {
                        let _ = self.next();
                    } else {
                        let _ = self.next();
                    }
                }
            } else if self.eat_kw("CHECK") {
                if matches!(self.peek(), Some(Token::LParen)) {
                    self.skip_balanced_parens();
                }
            } else {
                let col = self.parse_column_def()?;
                columns.push(col);
            }

            if matches!(self.peek(), Some(Token::Comma)) {
                self.pos += 1;
            } else {
                break;
            }
        }
        self.expect_tok(Token::RParen, "Expected ')' after CREATE TABLE columns")?;

        // Apply table-level PRIMARY KEY and FOREIGN KEY constraints
        for pk in &table_pks {
            if let Some(c) = columns.iter_mut().find(|c| c.name.eq_ignore_ascii_case(pk)) {
                c.primary_key = true;
                c.not_null = true;
            }
        }
        for (col_name, ref_tbl, ref_col) in table_fks {
            if let Some(c) = columns.iter_mut().find(|c| c.name.eq_ignore_ascii_case(&col_name)) {
                c.fk_ref = Some((ref_tbl, ref_col));
            }
        }
        // Single-column UNIQUE constraints inside column defs also become enforceable
        // Consume MySQL trailing table options: ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=... COMMENT='...' AUTO_INCREMENT=...
        while let Some(tok) = self.peek() {
            if matches!(tok, Token::Semicolon) {
                break;
            }
            self.pos += 1;
        }

        Ok(SqlStmt::CreateTable {
            name,
            if_not_exists,
            columns,
            extra_indexes,
        })
    }

    fn parse_column_def(&mut self) -> Result<ColumnDef, SqlError> {
        let col_name = self.expect_ident()?;
        let mut col_type = String::from("TEXT");
        let mut enum_values: Vec<String> = Vec::new();
        let mut unsigned = false;

        // Parse data type if present (anything not a constraint keyword or comma/rparen)
        if let Some(Token::Ident(t)) = self.peek() {
            if !is_col_constraint_kw(t) {
                let raw_t = t.to_ascii_uppercase();
                self.pos += 1;
                if raw_t == "ENUM" || raw_t == "SET" {
                    col_type = raw_t;
                    if matches!(self.peek(), Some(Token::LParen)) {
                        self.pos += 1;
                        while !matches!(self.peek(), None | Some(Token::RParen)) {
                            if let Some(Token::Str(s)) = self.next() {
                                enum_values.push(s.clone());
                            }
                            if matches!(self.peek(), Some(Token::Comma)) {
                                self.pos += 1;
                            } else {
                                break;
                            }
                        }
                        let _ = self.expect_tok(Token::RParen, "Expected ')' after ENUM");
                    }
                } else {
                    // Handle compound type names like DOUBLE PRECISION
                    if raw_t == "DOUBLE" && self.eat_kw("PRECISION") {
                        col_type = String::from("DOUBLE");
                    } else if raw_t == "CHARACTER" && self.eat_kw("VARYING") {
                        col_type = String::from("VARCHAR");
                    } else {
                        col_type = raw_t;
                    }
                    // Capture optional (len) or (p,s)
                    if matches!(self.peek(), Some(Token::LParen)) {
                        self.pos += 1;
                        col_type.push('(');
                        let mut first = true;
                        while !matches!(self.peek(), None | Some(Token::RParen)) {
                            if !first {
                                col_type.push(',');
                            }
                            first = false;
                            match self.next() {
                                Some(Token::Number(n)) | Some(Token::Ident(n)) => col_type.push_str(n),
                                _ => {}
                            }
                            if matches!(self.peek(), Some(Token::Comma)) {
                                self.pos += 1;
                            } else {
                                break;
                            }
                        }
                        col_type.push(')');
                        let _ = self.expect_tok(Token::RParen, "Expected ')' after type length");
                    }
                }
            }
        }

        let mut primary_key = false;
        let mut not_null = false;
        let mut unique = false;
        let mut auto_increment = false;
        let mut default_val: Option<Value> = None;
        let mut fk_ref: Option<(String, String)> = None;

        while !matches!(self.peek(), None | Some(Token::Comma) | Some(Token::RParen)) {
            if self.eat_kw("UNSIGNED") {
                unsigned = true;
            } else if self.eat_kw("SIGNED") || self.eat_kw("ZEROFILL") {
                // accepted MySQL qualifier
            } else if self.eat_kw("PRIMARY") {
                let _ = self.eat_kw("KEY");
                primary_key = true;
                not_null = true;
            } else if self.eat_kw("NOT") {
                let _ = self.eat_kw("NULL");
                not_null = true;
            } else if self.eat_kw("NULL") {
                not_null = false;
            } else if self.eat_kw("UNIQUE") {
                let _ = self.eat_kw("KEY");
                unique = true;
            } else if self.eat_kw("AUTO_INCREMENT") || self.eat_kw("AUTOINCREMENT") {
                auto_increment = true;
            } else if self.eat_kw("DEFAULT") {
                default_val = Some(self.parse_default_value()?);
            } else if self.eat_kw("REFERENCES") {
                let ref_tbl = self.expect_table_name()?;
                let ref_cols = if matches!(self.peek(), Some(Token::LParen)) {
                    self.parse_ident_paren_list()?
                } else {
                    vec![String::from("id")]
                };
                if let Some(rc) = ref_cols.first() {
                    fk_ref = Some((ref_tbl, rc.clone()));
                }
            } else if self.eat_kw("ON") {
                // ON UPDATE CURRENT_TIMESTAMP / ON DELETE CASCADE
                let _ = self.next();
                let _ = self.next();
                if self.is_kw("NULL") || self.is_kw("ACTION") {
                    let _ = self.next();
                }
            } else if self.eat_kw("COLLATE") || self.eat_kw("CHARSET") || self.eat_kw("COMMENT") {
                let _ = self.next();
            } else if self.eat_kw("CHARACTER") {
                let _ = self.eat_kw("SET");
                let _ = self.next();
            } else if self.eat_kw("CHECK") {
                if matches!(self.peek(), Some(Token::LParen)) {
                    self.skip_balanced_parens();
                }
            } else {
                // Unknown trailing attribute -> advance safely
                self.pos += 1;
            }
        }

        let mut col = ColumnDef::new(&col_name, &col_type, primary_key, not_null);
        col.unique = unique;
        col.auto_increment = auto_increment;
        col.unsigned = unsigned;
        col.default_val = default_val;
        col.enum_values = enum_values;
        col.fk_ref = fk_ref;
        Ok(col)
    }

    fn parse_default_value(&mut self) -> Result<Value, SqlError> {
        let neg = matches!(self.peek(), Some(Token::Minus));
        if neg {
            self.pos += 1;
        }
        match self.next() {
            Some(Token::Str(s)) => Ok(Value::Text(s.clone())),
            Some(Token::Number(n)) => {
                let raw = if neg { format!("-{n}") } else { n.clone() };
                Value::parse_number_str(&raw)
                    .ok_or_else(|| SqlError::syntax(format!("Invalid default number '{raw}'")))
            }
            Some(Token::Ident(s)) => {
                if s.eq_ignore_ascii_case("NULL") {
                    Ok(Value::Null)
                } else if s.eq_ignore_ascii_case("TRUE") {
                    Ok(Value::Int(1))
                } else if s.eq_ignore_ascii_case("FALSE") {
                    Ok(Value::Int(0))
                } else if s.eq_ignore_ascii_case("CURRENT_TIMESTAMP")
                    || s.eq_ignore_ascii_case("NOW")
                {
                    if matches!(self.peek(), Some(Token::LParen)) {
                        self.skip_balanced_parens();
                    }
                    Ok(Value::Text(String::from("2026-12-26 00:00:00")))
                } else {
                    Ok(Value::Text(s.clone()))
                }
            }
            _ => Err(SqlError::syntax("Expected DEFAULT value")),
        }
    }

    fn parse_drop(&mut self) -> Result<SqlStmt, SqlError> {
        if self.eat_kw("INDEX") {
            let if_exists = self.eat_kw("IF") && self.eat_kw("EXISTS");
            let name = self.expect_ident()?;
            let table = if self.eat_kw("ON") {
                Some(self.expect_table_name()?)
            } else {
                None
            };
            return Ok(SqlStmt::DropIndex {
                name,
                table,
                if_exists,
            });
        }
        if self.eat_kw("VIEW") {
            let if_exists = self.eat_kw("IF") && self.eat_kw("EXISTS");
            let name = self.expect_table_name()?;
            return Ok(SqlStmt::DropView { name, if_exists });
        }
        self.expect_kw("TABLE")?;
        let if_exists = self.eat_kw("IF") && self.eat_kw("EXISTS");
        let name = self.expect_table_name()?;
        Ok(SqlStmt::DropTable { name, if_exists })
    }

    fn parse_alter(&mut self) -> Result<SqlStmt, SqlError> {
        self.expect_kw("TABLE")?;
        let name = self.expect_table_name()?;
        if self.eat_kw("ADD") {
            let _ = self.eat_kw("COLUMN");
            let col = self.parse_column_def()?;
            // Optional AFTER col / FIRST
            if self.eat_kw("AFTER") {
                let _ = self.expect_ident();
            } else {
                let _ = self.eat_kw("FIRST");
            }
            return Ok(SqlStmt::AlterTable {
                name,
                op: AlterOp::AddColumn(col),
            });
        }
        if self.eat_kw("DROP") {
            let _ = self.eat_kw("COLUMN");
            let col = self.expect_ident()?;
            return Ok(SqlStmt::AlterTable {
                name,
                op: AlterOp::DropColumn(col),
            });
        }
        if self.eat_kw("MODIFY") {
            let _ = self.eat_kw("COLUMN");
            let col = self.parse_column_def()?;
            return Ok(SqlStmt::AlterTable {
                name,
                op: AlterOp::ModifyColumn(col),
            });
        }
        if self.eat_kw("CHANGE") {
            let _ = self.eat_kw("COLUMN");
            let old_name = self.expect_ident()?;
            let col = self.parse_column_def()?;
            return Ok(SqlStmt::AlterTable {
                name,
                op: AlterOp::ChangeColumn { old_name, col },
            });
        }
        if self.eat_kw("RENAME") {
            if self.eat_kw("COLUMN") {
                let old_name = self.expect_ident()?;
                self.expect_kw("TO")?;
                let new_name = self.expect_ident()?;
                return Ok(SqlStmt::AlterTable {
                    name,
                    op: AlterOp::RenameColumn { old_name, new_name },
                });
            }
            let _ = self.eat_kw("TO") || self.eat_kw("AS");
            let new_t = self.expect_table_name()?;
            return Ok(SqlStmt::AlterTable {
                name,
                op: AlterOp::RenameTable(new_t),
            });
        }
        Err(SqlError::syntax(
            "Unsupported ALTER TABLE action (use ADD, DROP, MODIFY, CHANGE, or RENAME)",
        ))
    }

    fn parse_insert(&mut self, replace: bool) -> Result<SqlStmt, SqlError> {
        let ignore = self.eat_kw("IGNORE");
        let _ = self.eat_kw("INTO");
        let table = self.expect_table_name()?;

        let columns = if matches!(self.peek(), Some(Token::LParen)) {
            Some(self.parse_ident_paren_list()?)
        } else {
            None
        };

        let source = if self.eat_kw("SELECT") {
            InsertSource::Select(Box::new(self.parse_select_body()?))
        } else {
            self.expect_kw("VALUES")?;
            let mut rows = Vec::new();
            loop {
                self.expect_tok(Token::LParen, "Expected '(' for VALUES row")?;
                let mut vals = Vec::new();
                while !matches!(self.peek(), None | Some(Token::RParen)) {
                    vals.push(self.parse_expr()?);
                    if matches!(self.peek(), Some(Token::Comma)) {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                self.expect_tok(Token::RParen, "Expected ')' after VALUES row")?;
                rows.push(vals);
                if matches!(self.peek(), Some(Token::Comma)) {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            InsertSource::Values(rows)
        };

        let mut on_duplicate = Vec::new();
        let mut on_conflict_nothing = false;

        // MySQL: ON DUPLICATE KEY UPDATE col = expr, ...
        if self.eat_kw("ON") {
            if self.eat_kw("DUPLICATE") {
                self.expect_kw("KEY")?;
                self.expect_kw("UPDATE")?;
                loop {
                    let col = self.expect_ident()?;
                    self.expect_tok(Token::Eq, "Expected '=' in ON DUPLICATE KEY UPDATE")?;
                    let expr = self.parse_expr()?;
                    on_duplicate.push((col, expr));
                    if matches!(self.peek(), Some(Token::Comma)) {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
            } else if self.eat_kw("CONFLICT") {
                // SQLite: ON CONFLICT [(cols)] DO NOTHING | DO UPDATE SET col = expr
                if matches!(self.peek(), Some(Token::LParen)) {
                    let _ = self.parse_ident_paren_list()?;
                }
                self.expect_kw("DO")?;
                if self.eat_kw("NOTHING") {
                    on_conflict_nothing = true;
                } else {
                    self.expect_kw("UPDATE")?;
                    self.expect_kw("SET")?;
                    loop {
                        let col = self.expect_ident()?;
                        self.expect_tok(Token::Eq, "Expected '=' in ON CONFLICT DO UPDATE")?;
                        let expr = self.parse_expr()?;
                        on_duplicate.push((col, expr));
                        if matches!(self.peek(), Some(Token::Comma)) {
                            self.pos += 1;
                        } else {
                            break;
                        }
                    }
                }
            }
        }

        Ok(SqlStmt::Insert {
            table,
            columns,
            source,
            ignore,
            replace,
            on_duplicate,
            on_conflict_nothing,
        })
    }

    fn parse_update(&mut self) -> Result<SqlStmt, SqlError> {
        let table = self.parse_table_ref()?;
        let joins = self.parse_joins()?;
        self.expect_kw("SET")?;
        let mut assignments = Vec::new();
        loop {
            let mut col = self.expect_ident()?;
            if matches!(self.peek(), Some(Token::Dot)) {
                self.pos += 1;
                col = self.expect_ident()?;
            }
            self.expect_tok(Token::Eq, "Expected '=' in UPDATE SET")?;
            let expr = self.parse_expr()?;
            assignments.push((col, expr));
            if matches!(self.peek(), Some(Token::Comma)) {
                self.pos += 1;
            } else {
                break;
            }
        }
        let where_expr = if self.eat_kw("WHERE") {
            Some(self.parse_expr()?)
        } else {
            None
        };
        Ok(SqlStmt::Update {
            table,
            joins,
            assignments,
            where_expr,
        })
    }

    fn parse_delete(&mut self) -> Result<SqlStmt, SqlError> {
        let mut target_alias = None;
        if !self.is_kw("FROM") {
            // MySQL multi-table syntax: DELETE t1 FROM t1 JOIN t2 ON ...
            target_alias = Some(self.expect_ident()?);
        }
        self.expect_kw("FROM")?;
        let table = self.parse_table_ref()?;
        let joins = self.parse_joins()?;
        let where_expr = if self.eat_kw("WHERE") {
            Some(self.parse_expr()?)
        } else {
            None
        };
        Ok(SqlStmt::Delete {
            target_alias,
            table,
            joins,
            where_expr,
        })
    }

    fn parse_table_ref(&mut self) -> Result<TableRef, SqlError> {
        let name = self.expect_table_name()?;
        let alias = if self.eat_kw("AS") {
            Some(self.expect_ident()?)
        } else if let Some(tok) = self.peek() {
            if let Some(s) = tok.ident_text() {
                if matches!(tok, Token::QuotedIdent(_)) || !is_clause_or_join_kw(s) {
                    let a = String::from(s);
                    self.pos += 1;
                    Some(a)
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };
        Ok(TableRef { name, alias })
    }

    fn parse_joins(&mut self) -> Result<Vec<JoinClause>, SqlError> {
        let mut joins = Vec::new();
        loop {
            let kind = if self.eat_kw("INNER") {
                self.expect_kw("JOIN")?;
                JoinKind::Inner
            } else if self.eat_kw("LEFT") {
                let _ = self.eat_kw("OUTER");
                self.expect_kw("JOIN")?;
                JoinKind::Left
            } else if self.eat_kw("RIGHT") {
                let _ = self.eat_kw("OUTER");
                self.expect_kw("JOIN")?;
                JoinKind::Right
            } else if self.eat_kw("CROSS") {
                self.expect_kw("JOIN")?;
                JoinKind::Cross
            } else if self.eat_kw("JOIN") {
                JoinKind::Inner
            } else {
                break;
            };
            let table = self.parse_table_ref()?;
            let mut on = None;
            let mut using = Vec::new();
            if self.eat_kw("ON") {
                on = Some(self.parse_expr()?);
            } else if self.eat_kw("USING") {
                using = self.parse_ident_paren_list()?;
            }
            joins.push(JoinClause {
                kind,
                table,
                on,
                using,
            });
        }
        Ok(joins)
    }

    fn parse_select_body(&mut self) -> Result<SelectStmt, SqlError> {
        let distinct = self.eat_kw("DISTINCT");
        let _ = self.eat_kw("ALL");

        let mut items = Vec::new();
        loop {
            let expr = self.parse_expr()?;
            let raw_label = expr_default_label(&expr);
            let alias = if self.eat_kw("AS") {
                match self.next() {
                    Some(Token::Ident(s)) | Some(Token::QuotedIdent(s)) | Some(Token::Str(s)) => {
                        Some(s.clone())
                    }
                    _ => return Err(SqlError::syntax("Expected alias after AS")),
                }
            } else if let Some(tok) = self.peek() {
                if let Some(s) = tok.ident_text() {
                    if matches!(tok, Token::QuotedIdent(_)) || !is_select_end_kw(s) {
                        let a = String::from(s);
                        self.pos += 1;
                        Some(a)
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };
            items.push(SelectItem {
                expr,
                alias,
                raw_label,
            });
            if matches!(self.peek(), Some(Token::Comma)) {
                self.pos += 1;
            } else {
                break;
            }
        }

        let (from, joins) = if self.eat_kw("FROM") {
            let t = self.parse_table_ref()?;
            // Support legacy comma-join (`FROM a, b`) as CROSS JOIN
            let mut js = self.parse_joins()?;
            while matches!(self.peek(), Some(Token::Comma)) {
                self.pos += 1;
                let t2 = self.parse_table_ref()?;
                js.push(JoinClause {
                    kind: JoinKind::Cross,
                    table: t2,
                    on: None,
                    using: Vec::new(),
                });
            }
            (Some(t), js)
        } else {
            (None, Vec::new())
        };

        let where_expr = if self.eat_kw("WHERE") {
            Some(self.parse_expr()?)
        } else {
            None
        };

        let mut group_by = Vec::new();
        if self.eat_kw("GROUP") {
            self.expect_kw("BY")?;
            loop {
                group_by.push(self.parse_expr()?);
                if matches!(self.peek(), Some(Token::Comma)) {
                    self.pos += 1;
                } else {
                    break;
                }
            }
        }

        let having = if self.eat_kw("HAVING") {
            Some(self.parse_expr()?)
        } else {
            None
        };

        let mut order_by = Vec::new();
        if self.eat_kw("ORDER") {
            self.expect_kw("BY")?;
            loop {
                let expr = self.parse_expr()?;
                let desc = if self.eat_kw("DESC") {
                    true
                } else {
                    let _ = self.eat_kw("ASC");
                    false
                };
                order_by.push(OrderByItem { expr, desc });
                if matches!(self.peek(), Some(Token::Comma)) {
                    self.pos += 1;
                } else {
                    break;
                }
            }
        }

        let mut limit = None;
        let mut offset = None;
        if self.eat_kw("LIMIT") {
            let first = self.parse_usize()?;
            if matches!(self.peek(), Some(Token::Comma)) {
                // MySQL syntax: LIMIT offset, count
                self.pos += 1;
                let count = self.parse_usize()?;
                offset = Some(first);
                limit = Some(count);
            } else {
                limit = Some(first);
                if self.eat_kw("OFFSET") {
                    offset = Some(self.parse_usize()?);
                }
            }
        }

        // Row locking clauses: FOR UPDATE / FOR SHARE / LOCK IN SHARE MODE
        let mut lock_mode = None;
        if self.eat_kw("FOR") {
            if self.eat_kw("UPDATE") {
                lock_mode = Some(LockMode::Exclusive);
            } else if self.eat_kw("SHARE") {
                lock_mode = Some(LockMode::Shared);
            }
            let _ = self.eat_kw("NOWAIT") || (self.eat_kw("SKIP") && self.eat_kw("LOCKED"));
        } else if self.eat_kw("LOCK") {
            self.expect_kw("IN")?;
            self.expect_kw("SHARE")?;
            self.expect_kw("MODE")?;
            lock_mode = Some(LockMode::Shared);
        }

        Ok(SelectStmt {
            distinct,
            items,
            from,
            joins,
            where_expr,
            group_by,
            having,
            order_by,
            limit,
            offset,
            lock_mode,
        })
    }

    // ── Expression Grammar (Standard SQL Precedence) ─────────────────────────

    fn parse_expr(&mut self) -> Result<SqlExpr, SqlError> {
        self.parse_or()
    }

    fn parse_or(&mut self) -> Result<SqlExpr, SqlError> {
        let mut left = self.parse_and()?;
        while self.eat_kw("OR") {
            let right = self.parse_and()?;
            left = SqlExpr::Binary(BinOp::Or, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<SqlExpr, SqlError> {
        let mut left = self.parse_not()?;
        while self.eat_kw("AND") {
            let right = self.parse_not()?;
            left = SqlExpr::Binary(BinOp::And, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_not(&mut self) -> Result<SqlExpr, SqlError> {
        if self.eat_kw("NOT") {
            let inner = self.parse_not()?;
            return Ok(SqlExpr::Unary(UnaryOp::Not, Box::new(inner)));
        }
        self.parse_cmp()
    }

    fn parse_cmp(&mut self) -> Result<SqlExpr, SqlError> {
        let mut left = self.parse_add()?;

        loop {
            if self.eat_kw("IS") {
                let negated = self.eat_kw("NOT");
                if self.eat_kw("NULL") {
                    left = SqlExpr::IsNull {
                        expr: Box::new(left),
                        negated,
                    };
                    continue;
                }
                if self.eat_kw("TRUE") {
                    let cmp = SqlExpr::Binary(
                        if negated { BinOp::Ne } else { BinOp::Eq },
                        Box::new(left),
                        Box::new(SqlExpr::Literal(Value::Int(1))),
                    );
                    left = cmp;
                    continue;
                }
                if self.eat_kw("FALSE") {
                    let cmp = SqlExpr::Binary(
                        if negated { BinOp::Ne } else { BinOp::Eq },
                        Box::new(left),
                        Box::new(SqlExpr::Literal(Value::Int(0))),
                    );
                    left = cmp;
                    continue;
                }
                return Err(SqlError::syntax("Expected NULL/TRUE/FALSE after IS"));
            }

            let negated = if self.is_kw("NOT")
                && matches!(
                    self.peek_at(1),
                    Some(Token::Ident(s))
                        if s.eq_ignore_ascii_case("IN")
                            || s.eq_ignore_ascii_case("BETWEEN")
                            || s.eq_ignore_ascii_case("LIKE")
                            || s.eq_ignore_ascii_case("REGEXP")
                ) {
                self.pos += 1;
                true
            } else {
                false
            };

            if self.eat_kw("BETWEEN") {
                let low = self.parse_add()?;
                self.expect_kw("AND")?;
                let high = self.parse_add()?;
                left = SqlExpr::Between {
                    expr: Box::new(left),
                    low: Box::new(low),
                    high: Box::new(high),
                    negated,
                };
                continue;
            }

            if self.eat_kw("IN") {
                self.expect_tok(Token::LParen, "Expected '(' after IN")?;
                if self.eat_kw("SELECT") {
                    let sub = self.parse_select_body()?;
                    self.expect_tok(Token::RParen, "Expected ')' after IN subquery")?;
                    left = SqlExpr::InSubquery {
                        expr: Box::new(left),
                        subquery: Box::new(sub),
                        negated,
                    };
                } else {
                    let mut list = Vec::new();
                    while !matches!(self.peek(), None | Some(Token::RParen)) {
                        list.push(self.parse_expr()?);
                        if matches!(self.peek(), Some(Token::Comma)) {
                            self.pos += 1;
                        } else {
                            break;
                        }
                    }
                    self.expect_tok(Token::RParen, "Expected ')' after IN list")?;
                    left = SqlExpr::InList {
                        expr: Box::new(left),
                        list,
                        negated,
                    };
                }
                continue;
            }

            if self.eat_kw("LIKE") {
                let pat = self.parse_add()?;
                left = SqlExpr::Binary(
                    if negated { BinOp::NotLike } else { BinOp::Like },
                    Box::new(left),
                    Box::new(pat),
                );
                continue;
            }

            if self.eat_kw("REGEXP") || self.eat_kw("RLIKE") {
                let pat = self.parse_add()?;
                let r = SqlExpr::Binary(BinOp::Regexp, Box::new(left), Box::new(pat));
                left = if negated {
                    SqlExpr::Unary(UnaryOp::Not, Box::new(r))
                } else {
                    r
                };
                continue;
            }

            let op = match self.peek() {
                Some(Token::Eq) => Some(BinOp::Eq),
                Some(Token::NullSafeEq) => Some(BinOp::NullSafeEq),
                Some(Token::Ne) => Some(BinOp::Ne),
                Some(Token::Lt) => Some(BinOp::Lt),
                Some(Token::Le) => Some(BinOp::Le),
                Some(Token::Gt) => Some(BinOp::Gt),
                Some(Token::Ge) => Some(BinOp::Ge),
                _ => None,
            };
            if let Some(bop) = op {
                self.pos += 1;
                let right = self.parse_add()?;
                left = SqlExpr::Binary(bop, Box::new(left), Box::new(right));
                continue;
            }
            break;
        }
        Ok(left)
    }

    fn parse_add(&mut self) -> Result<SqlExpr, SqlError> {
        let mut left = self.parse_mul()?;
        loop {
            let op = match self.peek() {
                Some(Token::Plus) => Some(BinOp::Add),
                Some(Token::Minus) => Some(BinOp::Sub),
                Some(Token::PipePipe) => Some(BinOp::Concat),
                _ => None,
            };
            if let Some(bop) = op {
                self.pos += 1;
                let right = self.parse_mul()?;
                left = SqlExpr::Binary(bop, Box::new(left), Box::new(right));
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_mul(&mut self) -> Result<SqlExpr, SqlError> {
        let mut left = self.parse_unary()?;
        loop {
            let op = match self.peek() {
                Some(Token::Star) => Some(BinOp::Mul),
                Some(Token::Slash) => Some(BinOp::Div),
                Some(Token::Percent) => Some(BinOp::Mod),
                _ => None,
            };
            if let Some(bop) = op {
                self.pos += 1;
                let right = self.parse_unary()?;
                left = SqlExpr::Binary(bop, Box::new(left), Box::new(right));
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<SqlExpr, SqlError> {
        if matches!(self.peek(), Some(Token::Minus)) {
            self.pos += 1;
            let inner = self.parse_unary()?;
            return Ok(SqlExpr::Unary(UnaryOp::Neg, Box::new(inner)));
        }
        if matches!(self.peek(), Some(Token::Plus)) {
            self.pos += 1;
            return self.parse_unary();
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<SqlExpr, SqlError> {
        if matches!(self.peek(), Some(Token::Star)) {
            self.pos += 1;
            return Ok(SqlExpr::Star(None));
        }

        if matches!(self.peek(), Some(Token::LParen)) {
            self.pos += 1;
            if self.eat_kw("SELECT") {
                let sub = self.parse_select_body()?;
                self.expect_tok(Token::RParen, "Expected ')' after scalar subquery")?;
                return Ok(SqlExpr::Subquery(Box::new(sub)));
            }
            let e = self.parse_expr()?;
            self.expect_tok(Token::RParen, "Expected ')' after parenthesized expression")?;
            return Ok(e);
        }

        if self.eat_kw("CASE") {
            let operand = if !self.is_kw("WHEN") {
                Some(Box::new(self.parse_expr()?))
            } else {
                None
            };
            let mut whens = Vec::new();
            while self.eat_kw("WHEN") {
                let cond = self.parse_expr()?;
                self.expect_kw("THEN")?;
                let val = self.parse_expr()?;
                whens.push((cond, val));
            }
            let else_expr = if self.eat_kw("ELSE") {
                Some(Box::new(self.parse_expr()?))
            } else {
                None
            };
            self.expect_kw("END")?;
            return Ok(SqlExpr::Case {
                operand,
                whens,
                else_expr,
            });
        }

        if self.eat_kw("CAST") {
            self.expect_tok(Token::LParen, "Expected '(' after CAST")?;
            let expr = self.parse_expr()?;
            self.expect_kw("AS")?;
            let target_type = self.expect_ident()?.to_ascii_uppercase();
            if matches!(self.peek(), Some(Token::LParen)) {
                self.skip_balanced_parens();
            }
            let _ = self.eat_kw("UNSIGNED") || self.eat_kw("SIGNED");
            self.expect_tok(Token::RParen, "Expected ')' after CAST")?;
            return Ok(SqlExpr::Cast {
                expr: Box::new(expr),
                target_type,
            });
        }

        if self.eat_kw("NULL") {
            return Ok(SqlExpr::Literal(Value::Null));
        }
        if self.eat_kw("TRUE") {
            return Ok(SqlExpr::Literal(Value::Int(1)));
        }
        if self.eat_kw("FALSE") {
            return Ok(SqlExpr::Literal(Value::Int(0)));
        }
        if self.eat_kw("CURRENT_TIMESTAMP") || self.eat_kw("LOCALTIMESTAMP") {
            if matches!(self.peek(), Some(Token::LParen)) {
                self.skip_balanced_parens();
            }
            return Ok(SqlExpr::Func {
                name: String::from("NOW"),
                distinct: false,
                args: Vec::new(),
                separator: None,
            });
        }
        if self.eat_kw("CURRENT_DATE") {
            return Ok(SqlExpr::Func {
                name: String::from("CURDATE"),
                distinct: false,
                args: Vec::new(),
                separator: None,
            });
        }
        if self.eat_kw("CURRENT_USER") {
            if matches!(self.peek(), Some(Token::LParen)) {
                self.skip_balanced_parens();
            }
            return Ok(SqlExpr::Func {
                name: String::from("USER"),
                distinct: false,
                args: Vec::new(),
                separator: None,
            });
        }

        match self.next() {
            Some(Token::Str(s)) => Ok(SqlExpr::Literal(Value::Text(s.clone()))),
            Some(Token::Number(n)) => {
                let v = Value::parse_number_str(n)
                    .ok_or_else(|| SqlError::syntax(format!("Invalid number '{n}'")))?;
                Ok(SqlExpr::Literal(v))
            }
            Some(Token::SysVar(sv)) => Ok(SqlExpr::SysVar(sv.clone())),
            Some(Token::Ident(name)) => {
                // Function call: fn(...)
                if matches!(self.peek(), Some(Token::LParen)) {
                    self.pos += 1;
                    let distinct = self.eat_kw("DISTINCT");
                    let mut args = Vec::new();
                    let mut separator = None;
                    if !matches!(self.peek(), Some(Token::RParen)) {
                        loop {
                            args.push(self.parse_expr()?);
                            if self.eat_kw("SEPARATOR") {
                                if let Some(Token::Str(sep)) = self.next() {
                                    separator = Some(sep.clone());
                                }
                            }
                            if matches!(self.peek(), Some(Token::Comma)) {
                                self.pos += 1;
                            } else {
                                break;
                            }
                        }
                    }
                    self.expect_tok(Token::RParen, "Expected ')' after function arguments")?;
                    return Ok(SqlExpr::Func {
                        name: name.to_ascii_uppercase(),
                        distinct,
                        args,
                        separator,
                    });
                }
                // Qualified column or table.*
                if matches!(self.peek(), Some(Token::Dot)) {
                    self.pos += 1;
                    if matches!(self.peek(), Some(Token::Star)) {
                        self.pos += 1;
                        return Ok(SqlExpr::Star(Some(name.clone())));
                    }
                    let col = self.expect_ident()?;
                    return Ok(SqlExpr::Col {
                        table: Some(name.clone()),
                        name: col,
                    });
                }
                Ok(SqlExpr::Col {
                    table: None,
                    name: name.clone(),
                })
            }
            Some(Token::QuotedIdent(name)) => {
                if matches!(self.peek(), Some(Token::Dot)) {
                    self.pos += 1;
                    if matches!(self.peek(), Some(Token::Star)) {
                        self.pos += 1;
                        return Ok(SqlExpr::Star(Some(name.clone())));
                    }
                    let col = self.expect_ident()?;
                    return Ok(SqlExpr::Col {
                        table: Some(name.clone()),
                        name: col,
                    });
                }
                Ok(SqlExpr::Col {
                    table: None,
                    name: name.clone(),
                })
            }
            _ => Err(SqlError::syntax("Expected expression")),
        }
    }

    fn parse_ident_paren_list(&mut self) -> Result<Vec<String>, SqlError> {
        self.expect_tok(Token::LParen, "Expected '('")?;
        let mut out = Vec::new();
        while !matches!(self.peek(), None | Some(Token::RParen)) {
            out.push(self.expect_ident()?);
            if matches!(self.peek(), Some(Token::LParen)) {
                self.skip_balanced_parens();
            }
            if matches!(self.peek(), Some(Token::Comma)) {
                self.pos += 1;
            } else {
                break;
            }
        }
        self.expect_tok(Token::RParen, "Expected ')'")?;
        Ok(out)
    }

    fn parse_usize(&mut self) -> Result<usize, SqlError> {
        match self.next() {
            Some(Token::Number(n)) => n
                .parse::<usize>()
                .map_err(|_| SqlError::syntax(format!("Expected non-negative integer, got '{n}'"))),
            _ => Err(SqlError::syntax("Expected integer")),
        }
    }

    fn skip_balanced_parens(&mut self) {
        if !matches!(self.peek(), Some(Token::LParen)) {
            return;
        }
        let mut depth = 0usize;
        while let Some(tok) = self.next() {
            match tok {
                Token::LParen => depth += 1,
                Token::RParen => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
        }
    }
}

fn is_col_constraint_kw(s: &str) -> bool {
    let up = s.to_ascii_uppercase();
    matches!(
        up.as_str(),
        "PRIMARY" | "NOT" | "NULL" | "UNIQUE" | "DEFAULT" | "CHECK" | "REFERENCES" | "AUTO_INCREMENT" | "AUTOINCREMENT"
    )
}

fn is_clause_or_join_kw(s: &str) -> bool {
    let up = s.to_ascii_uppercase();
    matches!(
        up.as_str(),
        "WHERE"
            | "GROUP"
            | "HAVING"
            | "ORDER"
            | "LIMIT"
            | "OFFSET"
            | "SET"
            | "JOIN"
            | "INNER"
            | "LEFT"
            | "RIGHT"
            | "CROSS"
            | "OUTER"
            | "ON"
            | "USING"
            | "FOR"
            | "LOCK"
            | "VALUES"
    )
}

fn is_select_end_kw(s: &str) -> bool {
    let up = s.to_ascii_uppercase();
    matches!(
        up.as_str(),
        "FROM" | "WHERE" | "GROUP" | "HAVING" | "ORDER" | "LIMIT" | "OFFSET" | "FOR" | "LOCK" | "UNION"
    )
}

fn expr_default_label(expr: &SqlExpr) -> String {
    match expr {
        SqlExpr::Col { name, .. } => name.clone(),
        SqlExpr::SysVar(v) => v.clone(),
        SqlExpr::Literal(v) => v.display(),
        SqlExpr::Star(_) => String::from("*"),
        SqlExpr::Func { name, args, .. } => {
            if args.is_empty() {
                format!("{name}()")
            } else {
                let a0 = expr_default_label(&args[0]);
                format!("{name}({a0})")
            }
        }
        _ => String::from("expr"),
    }
}

/// Extract column definitions from a raw `CREATE TABLE` DDL string (used when loading SQLite3 `.db` files).
pub fn parse_create_table_columns(sql: &str) -> Option<Vec<ColumnDef>> {
    match parse_statement(sql) {
        Ok(SqlStmt::CreateTable { columns, .. }) if !columns.is_empty() => Some(columns),
        _ => None,
    }
}
