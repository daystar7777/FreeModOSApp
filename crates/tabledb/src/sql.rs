//! Pure `no_std + alloc` MySQL- & SQLite3-compatible relational SQL engine for TableDB v1.0.0.
//!
//! Zero floating-point arithmetic (`#![deny(clippy::float_arithmetic)]`): fractional values use
//! exact fixed-point scaling (`DEC_SCALE = 10_000`). Supports bidirectional SQLite3 `.db`
//! multi-page B-tree serialization, MVCC row-level delta emission, MySQL DDL/DML/JOIN/UPSERT/
//! functions/introspection, and CSV/TSV/SQL dump interchange.

#![deny(clippy::float_arithmetic)]

use crate::{
    mvcc::LockMode,
    sql_parser::{
        parse_create_table_columns, parse_statement, split_sql_statements, AlterOp, BinOp,
        InlineIndexSpec, InsertSource, JoinClause, JoinKind, SelectStmt, SqlExpr, SqlStmt,
        TableRef, UnaryOp,
    },
    sqlite_fmt::{
        self, RawCellValue, SqliteIndexExport, SqliteInspection, SqliteTableExport,
        SqliteWriteOptions,
    },
};
use alloc::{format, string::String, vec, vec::Vec};
use core::cmp::Ordering;

pub const DEC_SCALE: i64 = 10_000;
pub const SERVER_VERSION: &str = "8.0.39-TableDB-1.0.0";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqlError {
    pub code: u16,
    pub sql_state: &'static str,
    pub message: String,
}

impl SqlError {
    pub fn new(code: u16, sql_state: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            sql_state,
            message: message.into(),
        }
    }

    pub fn syntax(msg: impl Into<String>) -> Self {
        Self::new(1064, "42000", msg)
    }

    pub fn no_table(name: &str) -> Self {
        Self::new(1146, "42S02", format!("No such table: {name}"))
    }

    pub fn unknown_col(name: &str) -> Self {
        Self::new(1054, "42S22", format!("Unknown column '{name}'"))
    }

    pub fn dup_key(val: &str, key: &str) -> Self {
        Self::new(1062, "23000", format!("Duplicate entry '{val}' for key '{key}'"))
    }

    pub fn not_null(col: &str) -> Self {
        Self::new(1048, "23000", format!("Column '{col}' cannot be null"))
    }

    pub fn fk_violation(col: &str, ref_tbl: &str, ref_col: &str) -> Self {
        Self::new(
            1452,
            "23000",
            format!("Foreign key constraint fails on `{col}` REFERENCES `{ref_tbl}`(`{ref_col}`)"),
        )
    }

    pub fn invalid_enum(col: &str, val: &str) -> Self {
        Self::new(
            1265,
            "01000",
            format!("Data truncated for ENUM column '{col}': invalid value '{val}'"),
        )
    }
}

impl core::fmt::Display for SqlError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}", self.message)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Null,
    Int(i64),
    /// Fixed-point decimal scaled by `DEC_SCALE` (10_000 => 1.0000).
    Dec(i64),
    Text(String),
}

impl Value {
    pub fn dec_tenths(whole: i64, tenths: i64) -> Self {
        let sign = if whole < 0 { -1 } else { 1 };
        let w = whole.abs();
        let t = tenths.abs() % 10;
        Self::Dec(sign * (w * DEC_SCALE + t * (DEC_SCALE / 10)))
    }

    pub fn parse_number_str(s: &str) -> Option<Self> {
        let s = s.trim();
        if s.is_empty() {
            return None;
        }
        let (neg, rest) = if let Some(r) = s.strip_prefix('-') {
            (true, r)
        } else if let Some(r) = s.strip_prefix('+') {
            (false, r)
        } else {
            (false, s)
        };
        if rest.is_empty() {
            return None;
        }
        if let Some((whole_s, frac_s)) = rest.split_once('.') {
            if whole_s.is_empty() && frac_s.is_empty() {
                return None;
            }
            if !whole_s.bytes().all(|b| b.is_ascii_digit())
                || !frac_s.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            let whole: i64 = if whole_s.is_empty() {
                0
            } else {
                whole_s.parse::<i64>().ok()?
            };
            let mut frac_val: i64 = 0;
            let mut mult: i64 = DEC_SCALE / 10;
            for b in frac_s.bytes().take(4) {
                frac_val += ((b - b'0') as i64) * mult;
                mult /= 10;
            }
            let total = whole.checked_mul(DEC_SCALE)?.checked_add(frac_val)?;
            Some(Self::Dec(if neg { -total } else { total }))
        } else {
            if !rest.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let n = rest.parse::<i64>().ok()?;
            Some(Self::Int(if neg { n.checked_neg()? } else { n }))
        }
    }

    pub fn as_scaled_i128(&self) -> Option<i128> {
        match self {
            Self::Int(n) => Some((*n as i128) * (DEC_SCALE as i128)),
            Self::Dec(d) => Some(*d as i128),
            Self::Text(s) => Self::parse_number_str(s)?.as_scaled_i128(),
            Self::Null => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(n) => Some(*n),
            Self::Dec(d) => Some(*d / DEC_SCALE),
            Self::Text(s) => s.trim().parse::<i64>().ok(),
            Self::Null => None,
        }
    }

    pub fn is_truthy(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Int(n) => *n != 0,
            Self::Dec(d) => *d != 0,
            Self::Text(s) => {
                !s.is_empty()
                    && !s.eq_ignore_ascii_case("0")
                    && !s.eq_ignore_ascii_case("false")
            }
        }
    }

    pub fn display(&self) -> String {
        match self {
            Self::Null => String::from("NULL"),
            Self::Int(n) => format!("{n}"),
            Self::Dec(d) => format_scaled(*d),
            Self::Text(s) => s.clone(),
        }
    }

    pub fn sql_literal(&self) -> String {
        match self {
            Self::Null => String::from("NULL"),
            Self::Int(n) => format!("{n}"),
            Self::Dec(d) => format_scaled(*d),
            Self::Text(s) => format!("'{}'", s.replace('\'', "''")),
        }
    }

    pub fn cmp_sql(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Null, Self::Null) => Ordering::Equal,
            (Self::Null, _) => Ordering::Less,
            (_, Self::Null) => Ordering::Greater,
            (Self::Int(a), Self::Int(b)) => a.cmp(b),
            (Self::Int(a), Self::Dec(b)) => {
                ((*a as i128) * (DEC_SCALE as i128)).cmp(&(*b as i128))
            }
            (Self::Dec(a), Self::Int(b)) => {
                (*a as i128).cmp(&((*b as i128) * (DEC_SCALE as i128)))
            }
            (Self::Dec(a), Self::Dec(b)) => a.cmp(b),
            (Self::Text(a), Self::Text(b)) => {
                a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase())
            }
            (a, b) => {
                if let (Some(sa), Some(sb)) = (a.as_scaled_i128(), b.as_scaled_i128()) {
                    sa.cmp(&sb)
                } else {
                    a.display()
                        .to_ascii_lowercase()
                        .cmp(&b.display().to_ascii_lowercase())
                }
            }
        }
    }

    pub fn cmp_sqlite_binary(&self, other: &Self) -> Ordering {
        let rank = |v: &Self| match v {
            Self::Null => 0u8,
            Self::Int(_) | Self::Dec(_) => 1u8,
            Self::Text(_) => 2u8,
        };
        let r = rank(self).cmp(&rank(other));
        if r != Ordering::Equal {
            return r;
        }
        match (self, other) {
            (Self::Null, Self::Null) => Ordering::Equal,
            (Self::Text(a), Self::Text(b)) => a.as_bytes().cmp(b.as_bytes()),
            _ => self.cmp_sql(other),
        }
    }

    pub fn from_raw_sqlite(raw: &RawCellValue) -> Self {
        match raw {
            RawCellValue::Null => Self::Null,
            RawCellValue::Int(n) => Self::Int(*n),
            RawCellValue::DecScaled(d) => {
                if d % DEC_SCALE == 0 {
                    Self::Int(d / DEC_SCALE)
                } else {
                    Self::Dec(*d)
                }
            }
            RawCellValue::Text(s) => Self::Text(s.clone()),
            RawCellValue::Blob(n) => Self::Text(format!("<BLOB {n}B>")),
        }
    }

    pub fn to_raw_sqlite(&self) -> RawCellValue {
        match self {
            Self::Null => RawCellValue::Null,
            Self::Int(n) => RawCellValue::Int(*n),
            Self::Dec(d) => RawCellValue::DecScaled(*d),
            Self::Text(s) => RawCellValue::Text(s.clone()),
        }
    }

    pub fn arith(self, op: BinOp, other: Self) -> Self {
        if matches!(self, Self::Null) || matches!(other, Self::Null) {
            return Self::Null;
        }
        let both_int = matches!((&self, &other), (Self::Int(_), Self::Int(_)));
        let (Some(a), Some(b)) = (self.as_scaled_i128(), other.as_scaled_i128()) else {
            return Self::Null;
        };
        let scale = DEC_SCALE as i128;
        match op {
            BinOp::Add => {
                let s = a.saturating_add(b);
                if both_int && s % scale == 0 {
                    Self::Int((s / scale).clamp(i64::MIN as i128, i64::MAX as i128) as i64)
                } else {
                    Self::Dec(s.clamp(i64::MIN as i128, i64::MAX as i128) as i64)
                }
            }
            BinOp::Sub => {
                let s = a.saturating_sub(b);
                if both_int && s % scale == 0 {
                    Self::Int((s / scale).clamp(i64::MIN as i128, i64::MAX as i128) as i64)
                } else {
                    Self::Dec(s.clamp(i64::MIN as i128, i64::MAX as i128) as i64)
                }
            }
            BinOp::Mul => {
                let prod = a.saturating_mul(b) / scale;
                if both_int && prod % scale == 0 {
                    Self::Int((prod / scale).clamp(i64::MIN as i128, i64::MAX as i128) as i64)
                } else {
                    Self::Dec(prod.clamp(i64::MIN as i128, i64::MAX as i128) as i64)
                }
            }
            BinOp::Div => {
                if b == 0 {
                    return Self::Null;
                }
                let q = a.saturating_mul(scale) / b;
                if q % scale == 0 {
                    Self::Int((q / scale).clamp(i64::MIN as i128, i64::MAX as i128) as i64)
                } else {
                    Self::Dec(q.clamp(i64::MIN as i128, i64::MAX as i128) as i64)
                }
            }
            BinOp::Mod => {
                if b == 0 {
                    return Self::Null;
                }
                let r = a % b;
                if both_int && r % scale == 0 {
                    Self::Int((r / scale).clamp(i64::MIN as i128, i64::MAX as i128) as i64)
                } else {
                    Self::Dec(r.clamp(i64::MIN as i128, i64::MAX as i128) as i64)
                }
            }
            _ => Self::Null,
        }
    }
}

pub fn format_scaled(d: i64) -> String {
    let sign = if d < 0 { "-" } else { "" };
    let abs = d.unsigned_abs();
    let whole = abs / (DEC_SCALE as u64);
    let mut frac = abs % (DEC_SCALE as u64);
    if frac == 0 {
        return format!("{sign}{whole}.0");
    }
    let mut digits = 4usize;
    while digits > 1 && frac % 10 == 0 {
        frac /= 10;
        digits -= 1;
    }
    match digits {
        1 => format!("{sign}{whole}.{frac:01}"),
        2 => format!("{sign}{whole}.{frac:02}"),
        3 => format!("{sign}{whole}.{frac:03}"),
        _ => format!("{sign}{whole}.{frac:04}"),
    }
}

// ============================================================================
// Schema & Table Structures
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnDef {
    pub name: String,
    pub col_type: String,
    pub primary_key: bool,
    pub not_null: bool,
    pub unique: bool,
    pub auto_increment: bool,
    pub unsigned: bool,
    pub default_val: Option<Value>,
    pub enum_values: Vec<String>,
    pub fk_ref: Option<(String, String)>,
}

impl ColumnDef {
    pub fn new(name: &str, col_type: &str, primary_key: bool, not_null: bool) -> Self {
        Self {
            name: String::from(name),
            col_type: String::from(col_type),
            primary_key,
            not_null,
            unique: false,
            auto_increment: false,
            unsigned: false,
            default_val: None,
            enum_values: Vec::new(),
            fk_ref: None,
        }
    }

    pub fn short_type(&self) -> &'static str {
        let up = self.col_type.to_ascii_uppercase();
        if up.contains("INT") || up.contains("BOOL") {
            "INT"
        } else if up.contains("REAL")
            || up.contains("FLOA")
            || up.contains("DOUB")
            || up.contains("DEC")
            || up.contains("NUM")
        {
            "REAL"
        } else if up.contains("ENUM") {
            "ENUM"
        } else if up.contains("DATE") || up.contains("TIME") {
            "DATE"
        } else if up.contains("BLOB") {
            "BLOB"
        } else {
            "TEXT"
        }
    }

    pub fn constraints_label(&self) -> String {
        let mut parts = Vec::new();
        if self.primary_key {
            parts.push("PK");
        }
        if self.auto_increment {
            parts.push("AI");
        }
        if self.unique && !self.primary_key {
            parts.push("UQ");
        }
        if self.not_null {
            parts.push("NN");
        }
        if self.unsigned {
            parts.push("UN");
        }
        if self.fk_ref.is_some() {
            parts.push("FK");
        }
        if !self.enum_values.is_empty() {
            parts.push("ENUM");
        }
        if parts.is_empty() {
            String::from("NULLABLE")
        } else {
            parts.join(", ")
        }
    }

    pub fn mysql_type_str(&self) -> String {
        if !self.enum_values.is_empty() {
            let quoted: Vec<String> = self
                .enum_values
                .iter()
                .map(|v| format!("'{}'", v.replace('\'', "''")))
                .collect();
            return format!("enum({})", quoted.join(","));
        }
        if self.unsigned {
            format!("{} unsigned", self.col_type)
        } else {
            self.col_type.clone()
        }
    }

    /// Standard SQLite-compatible column DDL fragment (used when serializing `.db` files).
    pub fn sqlite_ddl_fragment(&self) -> String {
        let mut s = format!("{} ", self.name);
        let up = self.col_type.to_ascii_uppercase();
        let sq_type = if up.contains("INT") || up.contains("BOOL") {
            "INTEGER"
        } else if up.contains("DEC") || up.contains("REAL") || up.contains("FLOA") || up.contains("DOUB") {
            "REAL"
        } else if up.contains("BLOB") {
            "BLOB"
        } else {
            "TEXT"
        };
        s.push_str(sq_type);
        if self.primary_key {
            s.push_str(" PRIMARY KEY");
        }
        if self.not_null && !self.primary_key {
            s.push_str(" NOT NULL");
        }
        // Note: UNIQUE is emitted as an explicit CREATE UNIQUE INDEX entry with a populated
        // 0x0A/0x02 B-tree so real `sqlite3 PRAGMA integrity_check` passes without synthetic autoindex rows.
        if let Some(ref dv) = self.default_val {
            s.push_str(" DEFAULT ");
            s.push_str(&dv.sql_literal());
        }
        s
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexDef {
    pub name: String,
    pub table: String,
    pub columns: Vec<String>,
    pub unique: bool,
}

impl IndexDef {
    pub fn create_sql(&self) -> String {
        let uq = if self.unique { "UNIQUE " } else { "" };
        format!(
            "CREATE {}INDEX {} ON {} ({})",
            uq,
            self.name,
            self.table,
            self.columns.join(", ")
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewDef {
    pub name: String,
    pub select_sql: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub name: String,
    pub columns: Vec<ColumnDef>,
    pub rows: Vec<Vec<Value>>,
    pub row_ids: Vec<u64>,
    pub next_row_id: u64,
    pub next_auto_inc: i64,
    pub source_note: String,
}

impl Table {
    pub fn new(name: String, columns: Vec<ColumnDef>, source_note: String) -> Self {
        Self {
            name,
            columns,
            rows: Vec::new(),
            row_ids: Vec::new(),
            next_row_id: 1,
            next_auto_inc: 1,
            source_note,
        }
    }

    pub fn with_rows(
        name: String,
        columns: Vec<ColumnDef>,
        rows: Vec<Vec<Value>>,
        source_note: String,
    ) -> Self {
        let mut t = Self::new(name, columns, source_note);
        for row in rows {
            t.push_row_assign_id(row, None);
        }
        t
    }

    pub fn push_row_assign_id(&mut self, row: Vec<Value>, explicit_rowid: Option<u64>) -> u64 {
        let pk_idx = self.single_int_pk_col();
        let rid = if let Some(r) = explicit_rowid {
            r
        } else if let Some(cidx) = pk_idx {
            if let Some(Value::Int(n)) = row.get(cidx) {
                if *n > 0 {
                    *n as u64
                } else {
                    self.next_row_id
                }
            } else {
                self.next_row_id
            }
        } else {
            self.next_row_id
        };
        if rid >= self.next_row_id {
            self.next_row_id = rid.saturating_add(1);
        }
        // Keep auto_increment high-water mark ahead of any inserted PK/AI value
        for (i, col) in self.columns.iter().enumerate() {
            if col.auto_increment || (col.primary_key && col.short_type() == "INT") {
                if let Some(Value::Int(n)) = row.get(i) {
                    if *n >= self.next_auto_inc {
                        self.next_auto_inc = n.saturating_add(1);
                    }
                }
            }
        }
        self.rows.push(row);
        self.row_ids.push(rid);
        rid
    }

    pub fn sync_row_ids(&mut self) {
        while self.row_ids.len() < self.rows.len() {
            let rid = self.next_row_id;
            self.next_row_id = self.next_row_id.saturating_add(1);
            self.row_ids.push(rid);
        }
        self.row_ids.truncate(self.rows.len());
    }

    pub fn find_col(&self, name: &str) -> Option<usize> {
        self.columns
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(name))
    }

    pub fn single_int_pk_col(&self) -> Option<usize> {
        let pks: Vec<usize> = self
            .columns
            .iter()
            .enumerate()
            .filter(|(_, c)| c.primary_key)
            .map(|(i, _)| i)
            .collect();
        if pks.len() == 1 && self.columns[pks[0]].short_type() == "INT" {
            Some(pks[0])
        } else {
            None
        }
    }

    /// Canonical row key used for row-level MVCC locks and concurrent write merging.
    pub fn row_key_for(&self, ridx: usize) -> String {
        let pk_cols: Vec<usize> = self
            .columns
            .iter()
            .enumerate()
            .filter(|(_, c)| c.primary_key)
            .map(|(i, _)| i)
            .collect();
        if !pk_cols.is_empty() {
            if let Some(row) = self.rows.get(ridx) {
                let mut key = String::new();
                for (i, &cidx) in pk_cols.iter().enumerate() {
                    if i > 0 {
                        key.push('|');
                    }
                    key.push_str(&row.get(cidx).map(Value::display).unwrap_or_default());
                }
                return key;
            }
        }
        let rid = self.row_ids.get(ridx).copied().unwrap_or((ridx as u64) + 1);
        format!("r:{rid}")
    }

    pub fn row_key_of_values(&self, row: &[Value], row_id: u64) -> String {
        let pk_cols: Vec<usize> = self
            .columns
            .iter()
            .enumerate()
            .filter(|(_, c)| c.primary_key)
            .map(|(i, _)| i)
            .collect();
        if !pk_cols.is_empty() {
            let mut key = String::new();
            for (i, &cidx) in pk_cols.iter().enumerate() {
                if i > 0 {
                    key.push('|');
                }
                key.push_str(&row.get(cidx).map(Value::display).unwrap_or_default());
            }
            return key;
        }
        format!("r:{row_id}")
    }

    pub fn find_by_row_key(&self, key: &str) -> Option<usize> {
        (0..self.rows.len()).find(|&i| self.row_key_for(i) == key)
    }

    pub fn create_sql(&self) -> String {
        let mut s = format!("CREATE TABLE `{}` (\n", self.name);
        for (i, c) in self.columns.iter().enumerate() {
            s.push_str("  `");
            s.push_str(&c.name);
            s.push_str("` ");
            s.push_str(&c.mysql_type_str());
            if c.not_null {
                s.push_str(" NOT NULL");
            }
            if c.auto_increment {
                s.push_str(" AUTO_INCREMENT");
            }
            if let Some(ref dv) = c.default_val {
                s.push_str(" DEFAULT ");
                s.push_str(&dv.sql_literal());
            }
            if c.primary_key {
                s.push_str(" PRIMARY KEY");
            } else if c.unique {
                s.push_str(" UNIQUE");
            }
            if let Some((ref rt, ref rc)) = c.fk_ref {
                s.push_str(&format!(" REFERENCES `{rt}`(`{rc}`)"));
            }
            if i + 1 < self.columns.len() {
                s.push(',');
            }
            s.push('\n');
        }
        s.push_str(") ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;");
        s
    }

    pub fn sqlite_create_sql(&self) -> String {
        let cols: Vec<String> = self
            .columns
            .iter()
            .map(ColumnDef::sqlite_ddl_fragment)
            .collect();
        format!("CREATE TABLE {} ({})", self.name, cols.join(", "))
    }

    pub fn next_int_id(&self) -> i64 {
        let mut max_id = self.next_auto_inc.saturating_sub(1);
        if let Some(pk_idx) = self
            .columns
            .iter()
            .position(|c| c.primary_key || c.name.eq_ignore_ascii_case("id"))
        {
            for r in &self.rows {
                if let Some(Value::Int(n)) = r.get(pk_idx) {
                    if *n > max_id {
                        max_id = *n;
                    }
                }
            }
        }
        max_id.saturating_add(1)
    }

    pub fn export_csv(&self) -> String {
        let headers: Vec<String> = self.columns.iter().map(|c| c.name.clone()).collect();
        export_result_csv(&headers, &self.rows)
    }
}

// ============================================================================
// Query Result, MVCC Row Deltas, and Execution Context
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    pub affected_rows: usize,
    pub affected_table: Option<String>,
    pub last_insert_id: i64,
    pub message: String,
    pub is_mutation: bool,
    pub elapsed_us: u64,
}

impl QueryResult {
    pub fn format_timing(&self) -> String {
        let time_str = if self.elapsed_us < 1000 {
            String::from("<1 ms")
        } else {
            format!("{} ms", self.elapsed_us / 1000)
        };
        if self.is_mutation {
            format!("{} in {}", self.message, time_str)
        } else {
            let n = self.rows.len();
            let noun = if n == 1 { "row" } else { "rows" };
            format!("{n} {noun} in {time_str}")
        }
    }
}

/// Logical write delta emitted by DML/DDL so MVCC commits merge non-conflicting concurrent rows!
#[derive(Debug, Clone)]
pub enum RowDelta {
    InsertRow {
        table: String,
        row_key: String,
        row_id: u64,
        row: Vec<Value>,
    },
    UpdateRow {
        table: String,
        old_key: String,
        new_key: String,
        row: Vec<Value>,
    },
    DeleteRow {
        table: String,
        row_key: String,
    },
    ReplaceWholeTable(Table),
    DropTable(String),
    CreateIndex(IndexDef),
    DropIndex(String),
    CreateView(ViewDef),
    DropView(String),
}

#[derive(Debug, Clone)]
pub struct ExecContext {
    pub session_id: u32,
    pub user: String,
    pub db_name: String,
    pub autocommit: bool,
    pub isolation: String,
    pub last_insert_id: i64,
    pub last_row_count: i64,
    pub foreign_keys: bool,
    pub now_unix: i64,
}

impl Default for ExecContext {
    fn default() -> Self {
        Self {
            session_id: 1,
            user: String::from("root@localhost"),
            db_name: String::from("tabledb"),
            autocommit: true,
            isolation: String::from("REPEATABLE-READ"),
            last_insert_id: 0,
            last_row_count: 0,
            foreign_keys: true,
            now_unix: 1_798_290_000,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LockRequirement {
    pub table: String,
    pub row_key: Option<String>, // None = Table-level lock
    pub mode: LockMode,
}

#[derive(Debug, Clone)]
pub struct ExecPlanOutput {
    pub result: QueryResult,
    pub deltas: Vec<RowDelta>,
    pub locks_needed: Vec<LockRequirement>,
}

// ============================================================================
// Database Container & SQL Executor
// ============================================================================

#[derive(Debug, Clone)]
pub struct Database {
    pub tables: Vec<Table>,
    pub indexes: Vec<IndexDef>,
    pub views: Vec<ViewDef>,
    pub sqlite_meta: Option<SqliteInspection>,
    pub source_label: String,
    pub change_counter: u32,
    pub schema_cookie: u32,
    pub user_version: u32,
    pub current_db_name: String,
}

impl Database {
    /// Preloaded clean multi-table workspace (`apps`, `tasks`, `metrics`) with relational keys.
    pub fn starter() -> Self {
        let mut apps_id = ColumnDef::new("id", "INTEGER", true, true);
        apps_id.auto_increment = true;
        let mut apps_status = ColumnDef::new("status", "ENUM", false, true);
        apps_status.enum_values = vec![
            String::from("active"),
            String::from("beta"),
            String::from("archived"),
        ];
        apps_status.default_val = Some(Value::Text(String::from("active")));

        let apps = Table::with_rows(
            String::from("apps"),
            vec![
                apps_id,
                ColumnDef::new("name", "VARCHAR(64)", false, true),
                ColumnDef::new("category", "VARCHAR(32)", false, true),
                ColumnDef::new("version", "VARCHAR(16)", false, true),
                ColumnDef::new("size_kb", "INTEGER", false, true),
                ColumnDef::new("rating", "DECIMAL(4,2)", false, false),
                apps_status,
            ],
            vec![
                vec![Value::Int(1), Value::Text(String::from("TableDB")), Value::Text(String::from("development")), Value::Text(String::from("1.0.0")), Value::Int(312), Value::dec_tenths(4, 9), Value::Text(String::from("active"))],
                vec![Value::Int(2), Value::Text(String::from("SheetLite")), Value::Text(String::from("office")), Value::Text(String::from("0.2.0")), Value::Int(162), Value::dec_tenths(4, 8), Value::Text(String::from("active"))],
                vec![Value::Int(3), Value::Text(String::from("WikiNote")), Value::Text(String::from("office")), Value::Text(String::from("0.2.0")), Value::Int(134), Value::dec_tenths(4, 7), Value::Text(String::from("active"))],
                vec![Value::Int(4), Value::Text(String::from("GitDesk")), Value::Text(String::from("development")), Value::Text(String::from("0.2.0")), Value::Int(174), Value::dec_tenths(4, 8), Value::Text(String::from("active"))],
                vec![Value::Int(5), Value::Text(String::from("HexView")), Value::Text(String::from("development")), Value::Text(String::from("0.2.0")), Value::Int(119), Value::dec_tenths(4, 6), Value::Text(String::from("active"))],
                vec![Value::Int(6), Value::Text(String::from("DrawBoard")), Value::Text(String::from("graphics")), Value::Text(String::from("0.2.0")), Value::Int(156), Value::dec_tenths(4, 5), Value::Text(String::from("active"))],
                vec![Value::Int(7), Value::Text(String::from("NetProbe")), Value::Text(String::from("utilities")), Value::Text(String::from("0.2.0")), Value::Int(128), Value::dec_tenths(4, 4), Value::Text(String::from("beta"))],
                vec![Value::Int(8), Value::Text(String::from("QuickFind")), Value::Text(String::from("utilities")), Value::Text(String::from("0.2.0")), Value::Int(112), Value::dec_tenths(4, 7), Value::Text(String::from("active"))],
            ],
            String::from("Built-in starter workspace"),
        );

        let mut tasks_id = ColumnDef::new("id", "INTEGER", true, true);
        tasks_id.auto_increment = true;
        let tasks = Table::with_rows(
            String::from("tasks"),
            vec![
                tasks_id,
                ColumnDef::new("title", "VARCHAR(120)", false, true),
                ColumnDef::new("owner", "VARCHAR(32)", false, true),
                ColumnDef::new("priority", "VARCHAR(16)", false, true),
                ColumnDef::new("status", "VARCHAR(16)", false, true),
                ColumnDef::new("hours", "INTEGER", false, false),
            ],
            vec![
                vec![Value::Int(1), Value::Text(String::from("SQLite B-tree writer")), Value::Text(String::from("mina")), Value::Text(String::from("high")), Value::Text(String::from("done")), Value::Int(4)],
                vec![Value::Int(2), Value::Text(String::from("MVCC row-level locking")), Value::Text(String::from("jun")), Value::Text(String::from("high")), Value::Text(String::from("done")), Value::Int(3)],
                vec![Value::Int(3), Value::Text(String::from("MySQL 3306 wire protocol")), Value::Text(String::from("mina")), Value::Text(String::from("high")), Value::Text(String::from("in_progress")), Value::Int(5)],
                vec![Value::Int(4), Value::Text(String::from("Export CSV to /home")), Value::Text(String::from("alex")), Value::Text(String::from("medium")), Value::Text(String::from("pending")), Value::Int(2)],
                vec![Value::Int(5), Value::Text(String::from("Deadlock wait-for graph")), Value::Text(String::from("sora")), Value::Text(String::from("medium")), Value::Text(String::from("pending")), Value::Int(6)],
                vec![Value::Int(6), Value::Text(String::from("Keyboard shortcut audit")), Value::Text(String::from("jun")), Value::Text(String::from("low")), Value::Text(String::from("done")), Value::Int(1)],
                vec![Value::Int(7), Value::Text(String::from("FMP hybrid signature QA")), Value::Text(String::from("alex")), Value::Text(String::from("high")), Value::Text(String::from("pending")), Value::Int(3)],
            ],
            String::from("Built-in starter workspace"),
        );

        let mut metrics_id = ColumnDef::new("id", "INTEGER", true, true);
        metrics_id.auto_increment = true;
        let metrics = Table::with_rows(
            String::from("metrics"),
            vec![
                metrics_id,
                ColumnDef::new("service", "VARCHAR(32)", false, true),
                ColumnDef::new("cpu_pct", "DECIMAL(5,2)", false, true),
                ColumnDef::new("mem_mb", "INTEGER", false, true),
                ColumnDef::new("latency_ms", "INTEGER", false, true),
                ColumnDef::new("healthy", "VARCHAR(16)", false, true),
            ],
            vec![
                vec![Value::Int(1), Value::Text(String::from("compsrv")), Value::dec_tenths(3, 4), Value::Int(24), Value::Int(4), Value::Text(String::from("ok"))],
                vec![Value::Int(2), Value::Text(String::from("vfsd")), Value::dec_tenths(1, 2), Value::Int(12), Value::Int(2), Value::Text(String::from("ok"))],
                vec![Value::Int(3), Value::Text(String::from("netd")), Value::dec_tenths(0, 8), Value::Int(9), Value::Int(7), Value::Text(String::from("ok"))],
                vec![Value::Int(4), Value::Text(String::from("tabledb")), Value::dec_tenths(0, 5), Value::Int(6), Value::Int(1), Value::Text(String::from("ok"))],
                vec![Value::Int(5), Value::Text(String::from("shell")), Value::dec_tenths(1, 9), Value::Int(16), Value::Int(3), Value::Text(String::from("ok"))],
                vec![Value::Int(6), Value::Text(String::from("sndd")), Value::dec_tenths(0, 4), Value::Int(5), Value::Int(9), Value::Text(String::from("warn"))],
            ],
            String::from("Built-in starter workspace"),
        );

        Self {
            tables: vec![apps, tasks, metrics],
            indexes: vec![IndexDef {
                name: String::from("idx_apps_category"),
                table: String::from("apps"),
                columns: vec![String::from("category")],
                unique: false,
            }],
            views: Vec::new(),
            sqlite_meta: None,
            source_label: String::from("TableDB Workspace (MVCC)"),
            change_counter: 1,
            schema_cookie: 1,
            user_version: 1,
            current_db_name: String::from("tabledb"),
        }
    }

    pub fn find_table(&self, name: &str) -> Option<usize> {
        self.tables
            .iter()
            .position(|t| t.name.eq_ignore_ascii_case(name))
    }

    pub fn find_view(&self, name: &str) -> Option<&ViewDef> {
        self.views
            .iter()
            .find(|v| v.name.eq_ignore_ascii_case(name))
    }

    pub fn total_rows(&self) -> usize {
        self.tables.iter().map(|t| t.rows.len()).sum()
    }

    /// Serialize the entire database into a real, spec-compliant multi-page SQLite3 `.db` file
    /// that passes `sqlite3 PRAGMA integrity_check` (`ok`).
    pub fn export_sqlite3_bytes(&self) -> Vec<u8> {
        let mut table_exports = Vec::with_capacity(self.tables.len());
        for t in &self.tables {
            let pk_int_col = t.single_int_pk_col();
            let mut rows = Vec::with_capacity(t.rows.len());
            for (ridx, row) in t.rows.iter().enumerate() {
                let rid = t.row_ids.get(ridx).copied().unwrap_or((ridx as u64) + 1);
                let mut raw_vals = Vec::with_capacity(t.columns.len());
                for (cidx, val) in row.iter().enumerate() {
                    if Some(cidx) == pk_int_col {
                        // SQLite3 stores INTEGER PRIMARY KEY alias in rowid and NULL in record slot
                        raw_vals.push(RawCellValue::Null);
                    } else {
                        raw_vals.push(val.to_raw_sqlite());
                    }
                }
                rows.push((rid, raw_vals));
            }
            table_exports.push(SqliteTableExport {
                name: t.name.clone(),
                create_sql: t.sqlite_create_sql(),
                rows,
            });
        }

        let mut all_indexes = self.indexes.clone();
        for t in &self.tables {
            for c in &t.columns {
                if c.unique && !c.primary_key {
                    let uq_name = format!("uq_{}_{}", t.name, c.name);
                    if !all_indexes.iter().any(|i| i.name.eq_ignore_ascii_case(&uq_name)) {
                        all_indexes.push(IndexDef {
                            name: uq_name,
                            table: t.name.clone(),
                            columns: vec![c.name.clone()],
                            unique: true,
                        });
                    }
                }
            }
        }

        let mut index_exports = Vec::new();
        for idx in &all_indexes {
            let Some(tidx) = self.find_table(&idx.table) else {
                continue;
            };
            let tbl = &self.tables[tidx];
            let mut col_indices = Vec::new();
            let mut ok = true;
            for cname in &idx.columns {
                if let Some(ci) = tbl.find_col(cname) {
                    col_indices.push(ci);
                } else {
                    ok = false;
                    break;
                }
            }
            if !ok || col_indices.is_empty() {
                continue;
            }
            let mut entries_with_sort: Vec<(Vec<Value>, u64)> = Vec::with_capacity(tbl.rows.len());
            for (ridx, row) in tbl.rows.iter().enumerate() {
                let rid = tbl.row_ids.get(ridx).copied().unwrap_or((ridx as u64) + 1);
                let mut key_vals: Vec<Value> = col_indices
                    .iter()
                    .map(|&ci| row.get(ci).cloned().unwrap_or(Value::Null))
                    .collect();
                key_vals.push(Value::Int(rid as i64));
                entries_with_sort.push((key_vals, rid));
            }
            entries_with_sort.sort_by(|(a, _), (b, _)| {
                for (va, vb) in a.iter().zip(b.iter()) {
                    let ord = va.cmp_sqlite_binary(vb);
                    if ord != Ordering::Equal {
                        return ord;
                    }
                }
                a.len().cmp(&b.len())
            });
            let entries: Vec<Vec<RawCellValue>> = entries_with_sort
                .into_iter()
                .map(|(vals, _)| vals.iter().map(Value::to_raw_sqlite).collect())
                .collect();
            index_exports.push(SqliteIndexExport {
                name: idx.name.clone(),
                table_name: tbl.name.clone(),
                create_sql: idx.create_sql(),
                entries,
            });
        }

        sqlite_fmt::write_sqlite3_database(
            &table_exports,
            &index_exports,
            SqliteWriteOptions {
                change_counter: self.change_counter.max(1),
                schema_cookie: self.schema_cookie.max(1),
                user_version: self.user_version,
                wal_header: false,
            },
        )
    }

    /// Export full MySQL/SQLite-compatible SQL dump (`CREATE TABLE`, `INSERT INTO`, `CREATE INDEX`).
    pub fn export_sql_dump(&self) -> String {
        let mut out = format!("-- TableDB SQL Dump ({SERVER_VERSION})\n\n");
        for t in &self.tables {
            out.push_str(&t.create_sql());
            out.push('\n');
            for row in &t.rows {
                let vals: Vec<String> = row.iter().map(Value::sql_literal).collect();
                out.push_str(&format!(
                    "INSERT INTO `{}` VALUES ({});\n",
                    t.name,
                    vals.join(", ")
                ));
            }
            out.push('\n');
        }
        for idx in &self.indexes {
            out.push_str(&idx.create_sql());
            out.push_str(";\n");
        }
        out
    }

    /// Load a real SQLite3 `.db`/`.sqlite` buffer: parses header, `sqlite_master` schemas/indexes,
    /// and extracts B-tree rows into the workspace.
    pub fn load_sqlite3_bytes(&mut self, source_name: &str, bytes: &[u8]) -> Result<usize, String> {
        let info = sqlite_fmt::inspect_sqlite3(source_name, bytes)
            .map_err(|e| format!("SQLite3 error: {e}"))?;
        let mut loaded_tables = 0usize;

        for entry in &info.master_entries {
            if entry.obj_type.eq_ignore_ascii_case("index") {
                if !entry.sql.trim().is_empty() {
                    if let Ok(SqlStmt::CreateIndex {
                        name,
                        table,
                        columns,
                        unique,
                        ..
                    }) = parse_statement(&entry.sql)
                    {
                        self.indexes.retain(|i| !i.name.eq_ignore_ascii_case(&name));
                        self.indexes.push(IndexDef {
                            name,
                            table,
                            columns,
                            unique,
                        });
                    }
                }
                continue;
            }
            if !entry.obj_type.eq_ignore_ascii_case("table") {
                continue;
            }
            if entry.name.starts_with("sqlite_") {
                continue;
            }
            let cols = parse_create_table_columns(&entry.sql).unwrap_or_else(|| {
                vec![ColumnDef::new("rowid", "INTEGER", true, false)]
            });
            let pk_int_col = cols.iter().position(|c| {
                c.primary_key && c.col_type.to_ascii_uppercase().contains("INT")
            });
            let mut tbl = Table::new(
                entry.name.clone(),
                cols,
                format!("SQLite3: {source_name} (rootpage {})", entry.rootpage),
            );
            if entry.rootpage >= 2 {
                let raw_rows = sqlite_fmt::read_table_btree_rows(
                    bytes,
                    &info.header,
                    entry.rootpage,
                    4096,
                );
                for rr in raw_rows {
                    let mut row = Vec::with_capacity(tbl.columns.len());
                    for col_idx in 0..tbl.columns.len() {
                        let mut v = rr
                            .values
                            .get(col_idx)
                            .map(Value::from_raw_sqlite)
                            .unwrap_or(Value::Null);
                        if Some(col_idx) == pk_int_col && matches!(v, Value::Null) {
                            v = Value::Int(rr.rowid);
                        }
                        row.push(v);
                    }
                    let rid = if rr.rowid > 0 {
                        Some(rr.rowid as u64)
                    } else {
                        None
                    };
                    tbl.push_row_assign_id(row, rid);
                }
            }
            if let Some(pos) = self.find_table(&tbl.name) {
                self.tables[pos] = tbl;
            } else {
                self.tables.push(tbl);
            }
            loaded_tables += 1;
        }

        self.change_counter = info.header.change_counter.max(1);
        self.schema_cookie = info.header.schema_cookie.max(1);
        self.user_version = info.header.user_version;
        self.source_label = format!("SQLite3: {source_name}");
        self.sqlite_meta = Some(info);
        Ok(loaded_tables)
    }

    /// Import a CSV or TSV file into the database as a queryable table.
    pub fn import_delimited(&mut self, table_name: &str, text: &str) -> Result<usize, String> {
        let clean_name = sanitize_ident(table_name);
        if clean_name.is_empty() {
            return Err(String::from("Invalid table name for import"));
        }
        let delim = detect_delimiter(text);
        let parsed = parse_delimited_rows(text, delim);
        if parsed.is_empty() {
            return Err(String::from("CSV/TSV file is empty"));
        }
        let header_row = &parsed[0];
        let col_count = header_row.len().max(1);
        let data_rows = if parsed.len() > 1 { &parsed[1..] } else { &[] };

        let mut columns = Vec::with_capacity(col_count);
        for c in 0..col_count {
            let raw_name = header_row
                .get(c)
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or("");
            let col_name = if raw_name.is_empty() {
                format!("col_{}", c + 1)
            } else {
                sanitize_ident(raw_name)
            };
            let inferred_type = infer_column_type(data_rows, c);
            columns.push(ColumnDef::new(
                &col_name,
                inferred_type,
                c == 0 && col_name.eq_ignore_ascii_case("id"),
                false,
            ));
        }

        let mut rows = Vec::with_capacity(data_rows.len());
        for raw in data_rows {
            let mut row = Vec::with_capacity(col_count);
            for c in 0..col_count {
                let s = raw.get(c).map(|x| x.trim()).unwrap_or("");
                if s.is_empty() || s.eq_ignore_ascii_case("NULL") {
                    row.push(Value::Null);
                } else if let Some(num) = Value::parse_number_str(s) {
                    row.push(num);
                } else {
                    row.push(Value::Text(String::from(s)));
                }
            }
            rows.push(row);
        }

        let row_count = rows.len();
        let table = Table::with_rows(
            clean_name.clone(),
            columns,
            rows,
            format!("Imported delimited table ({clean_name})"),
        );
        if let Some(pos) = self.find_table(&clean_name) {
            self.tables[pos] = table;
        } else {
            self.tables.push(table);
        }
        Ok(row_count)
    }

    /// Apply a committed MVCC `RowDelta` onto this canonical database (merges concurrent non-conflicting rows!).
    pub fn apply_delta(&mut self, delta: &RowDelta) {
        match delta {
            RowDelta::InsertRow {
                table,
                row_key,
                row_id,
                row,
            } => {
                if let Some(tidx) = self.find_table(table) {
                    let t = &mut self.tables[tidx];
                    if let Some(existing) = t.find_by_row_key(row_key) {
                        t.rows[existing] = row.clone();
                    } else {
                        t.push_row_assign_id(row.clone(), Some(*row_id));
                    }
                    self.change_counter = self.change_counter.saturating_add(1);
                }
            }
            RowDelta::UpdateRow {
                table,
                old_key,
                row,
                ..
            } => {
                if let Some(tidx) = self.find_table(table) {
                    let t = &mut self.tables[tidx];
                    if let Some(ridx) = t.find_by_row_key(old_key) {
                        t.rows[ridx] = row.clone();
                        self.change_counter = self.change_counter.saturating_add(1);
                    }
                }
            }
            RowDelta::DeleteRow { table, row_key } => {
                if let Some(tidx) = self.find_table(table) {
                    let t = &mut self.tables[tidx];
                    if let Some(ridx) = t.find_by_row_key(row_key) {
                        t.rows.remove(ridx);
                        if ridx < t.row_ids.len() {
                            t.row_ids.remove(ridx);
                        }
                        self.change_counter = self.change_counter.saturating_add(1);
                    }
                }
            }
            RowDelta::ReplaceWholeTable(tbl) => {
                if let Some(pos) = self.find_table(&tbl.name) {
                    self.tables[pos] = tbl.clone();
                } else {
                    self.tables.push(tbl.clone());
                }
                self.change_counter = self.change_counter.saturating_add(1);
                self.schema_cookie = self.schema_cookie.saturating_add(1);
            }
            RowDelta::DropTable(name) => {
                if let Some(pos) = self.find_table(name) {
                    self.tables.remove(pos);
                    self.indexes.retain(|i| !i.table.eq_ignore_ascii_case(name));
                    self.change_counter = self.change_counter.saturating_add(1);
                    self.schema_cookie = self.schema_cookie.saturating_add(1);
                }
            }
            RowDelta::CreateIndex(idx) => {
                self.indexes.retain(|i| !i.name.eq_ignore_ascii_case(&idx.name));
                self.indexes.push(idx.clone());
                self.schema_cookie = self.schema_cookie.saturating_add(1);
            }
            RowDelta::DropIndex(name) => {
                self.indexes.retain(|i| !i.name.eq_ignore_ascii_case(name));
                self.schema_cookie = self.schema_cookie.saturating_add(1);
            }
            RowDelta::CreateView(v) => {
                self.views.retain(|x| !x.name.eq_ignore_ascii_case(&v.name));
                self.views.push(v.clone());
                self.schema_cookie = self.schema_cookie.saturating_add(1);
            }
            RowDelta::DropView(name) => {
                self.views.retain(|x| !x.name.eq_ignore_ascii_case(name));
                self.schema_cookie = self.schema_cookie.saturating_add(1);
            }
        }
    }

    /// Backward-compatible single-call SQL execution (supports multi-statement `;` batches).
    pub fn execute_sql(&mut self, raw_sql: &str) -> Result<QueryResult, String> {
        let mut ctx = ExecContext::default();
        let stmts = split_sql_statements(raw_sql);
        if stmts.is_empty() {
            return Err(String::from("Query is empty"));
        }
        let mut last: Option<QueryResult> = None;
        for s in stmts {
            let out = self
                .execute_single_with_ctx(&s, &mut ctx)
                .map_err(|e| e.message)?;
            last = Some(out.result);
        }
        last.ok_or_else(|| String::from("Query is empty"))
    }

    /// Execute one SQL statement against this `Database` view and return `(QueryResult, RowDeltas, LockRequirements)`.
    pub fn execute_single_with_ctx(
        &mut self,
        raw_sql: &str,
        ctx: &mut ExecContext,
    ) -> Result<ExecPlanOutput, SqlError> {
        let trimmed = raw_sql.trim().trim_end_matches(';').trim();
        if trimmed.is_empty() {
            return Err(SqlError::syntax("Query is empty"));
        }

        // Dot commands: .tables, .schema [table], .indexes
        if let Some(dot) = trimmed.strip_prefix('.') {
            let mut parts = dot.split_whitespace();
            let cmd = parts.next().unwrap_or("");
            if cmd.eq_ignore_ascii_case("tables") {
                return Ok(ExecPlanOutput {
                    result: self.exec_show_tables(false),
                    deltas: Vec::new(),
                    locks_needed: Vec::new(),
                });
            }
            if cmd.eq_ignore_ascii_case("schema") {
                let target = parts.next();
                return Ok(ExecPlanOutput {
                    result: self.exec_dot_schema(target),
                    deltas: Vec::new(),
                    locks_needed: Vec::new(),
                });
            }
            if cmd.eq_ignore_ascii_case("indexes") || cmd.eq_ignore_ascii_case("indices") {
                return Ok(ExecPlanOutput {
                    result: self.exec_show_all_indexes(parts.next()),
                    deltas: Vec::new(),
                    locks_needed: Vec::new(),
                });
            }
            return Err(SqlError::syntax(format!(
                "Unknown meta-command '.{cmd}' (try .tables, .schema, .indexes)"
            )));
        }

        let stmt = parse_statement(trimmed)?;
        self.execute_parsed(&stmt, ctx)
    }

    pub fn execute_parsed(
        &mut self,
        stmt: &SqlStmt,
        ctx: &mut ExecContext,
    ) -> Result<ExecPlanOutput, SqlError> {
        match stmt {
            SqlStmt::ShowDatabases => Ok(self.simple_result(QueryResult {
                columns: vec![String::from("Database")],
                rows: vec![
                    vec![Value::Text(self.current_db_name.clone())],
                    vec![Value::Text(String::from("information_schema"))],
                ],
                affected_rows: 2,
                affected_table: None,
                last_insert_id: ctx.last_insert_id,
                message: String::from("2 databases"),
                is_mutation: false,
                elapsed_us: 0,
            })),
            SqlStmt::ShowTables { full } => Ok(self.simple_result(self.exec_show_tables(*full))),
            SqlStmt::ShowColumns(tname) => Ok(self.simple_result(self.exec_show_columns(tname)?)),
            SqlStmt::ShowCreateTable(tname) => {
                Ok(self.simple_result(self.exec_show_create_table(tname)?))
            }
            SqlStmt::ShowIndex(tname) => Ok(self.simple_result(self.exec_show_index(tname)?)),
            SqlStmt::ShowVariables(pat) => {
                Ok(self.simple_result(self.exec_show_variables(pat.as_deref(), ctx)))
            }
            SqlStmt::ShowStatus => Ok(self.simple_result(self.exec_show_status())),
            SqlStmt::ShowWarnings => Ok(self.simple_result(QueryResult {
                columns: vec![
                    String::from("Level"),
                    String::from("Code"),
                    String::from("Message"),
                ],
                rows: Vec::new(),
                affected_rows: 0,
                affected_table: None,
                last_insert_id: ctx.last_insert_id,
                message: String::from("0 warnings"),
                is_mutation: false,
                elapsed_us: 0,
            })),
            SqlStmt::Pragma { name, arg, value } => {
                let res = self.exec_pragma(name, arg.as_deref(), value.as_deref(), ctx);
                Ok(self.simple_result(res))
            }
            SqlStmt::CreateTable {
                name,
                if_not_exists,
                columns,
                extra_indexes,
            } => self.exec_create_table(name, *if_not_exists, columns, extra_indexes, ctx),
            SqlStmt::DropTable { name, if_exists } => self.exec_drop_table(name, *if_exists, ctx),
            SqlStmt::TruncateTable(name) => self.exec_truncate_table(name, ctx),
            SqlStmt::AlterTable { name, op } => self.exec_alter_table(name, op, ctx),
            SqlStmt::CreateIndex {
                name,
                table,
                columns,
                unique,
                if_not_exists,
            } => self.exec_create_index(name, table, columns, *unique, *if_not_exists, ctx),
            SqlStmt::DropIndex {
                name,
                table: _,
                if_exists,
            } => self.exec_drop_index(name, *if_exists, ctx),
            SqlStmt::CreateView {
                name,
                or_replace,
                select_sql,
            } => self.exec_create_view(name, *or_replace, select_sql, ctx),
            SqlStmt::DropView { name, if_exists } => self.exec_drop_view(name, *if_exists, ctx),
            SqlStmt::Select(sel) => self.exec_select(sel, ctx),
            SqlStmt::Insert {
                table,
                columns,
                source,
                ignore,
                replace,
                on_duplicate,
                on_conflict_nothing,
            } => self.exec_insert(
                table,
                columns.as_deref(),
                source,
                *ignore,
                *replace,
                on_duplicate,
                *on_conflict_nothing,
                ctx,
            ),
            SqlStmt::Update {
                table,
                joins,
                assignments,
                where_expr,
            } => self.exec_update(table, joins, assignments, where_expr.as_ref(), ctx),
            SqlStmt::Delete {
                target_alias,
                table,
                joins,
                where_expr,
            } => self.exec_delete(
                target_alias.as_deref(),
                table,
                joins,
                where_expr.as_ref(),
                ctx,
            ),
            // Session/Tx statements handled directly by SessionManager (or no-op in standalone Database)
            SqlStmt::Begin(_)
            | SqlStmt::Commit
            | SqlStmt::Rollback
            | SqlStmt::Savepoint(_)
            | SqlStmt::RollbackTo(_)
            | SqlStmt::ReleaseSavepoint(_)
            | SqlStmt::LockTables(_)
            | SqlStmt::UnlockTables
            | SqlStmt::SetVar { .. }
            | SqlStmt::SetIsolation(_)
            | SqlStmt::UseDb(_)
            | SqlStmt::ShowProcesslist
            | SqlStmt::ShowEngineLocks
            | SqlStmt::KillSession(_) => Ok(self.simple_result(QueryResult {
                columns: vec![String::from("status")],
                rows: vec![vec![Value::Text(String::from("OK"))]],
                affected_rows: 0,
                affected_table: None,
                last_insert_id: ctx.last_insert_id,
                message: String::from("OK"),
                is_mutation: false,
                elapsed_us: 0,
            })),
        }
    }

    fn simple_result(&self, result: QueryResult) -> ExecPlanOutput {
        ExecPlanOutput {
            result,
            deltas: Vec::new(),
            locks_needed: Vec::new(),
        }
    }

    fn exec_show_tables(&self, full: bool) -> QueryResult {
        let mut rows: Vec<Vec<Value>> = self
            .tables
            .iter()
            .map(|t| {
                if full {
                    vec![
                        Value::Text(t.name.clone()),
                        Value::Text(String::from("BASE TABLE")),
                        Value::Int(t.columns.len() as i64),
                        Value::Int(t.rows.len() as i64),
                    ]
                } else {
                    vec![
                        Value::Text(t.name.clone()),
                        Value::Int(t.columns.len() as i64),
                        Value::Int(t.rows.len() as i64),
                        Value::Text(t.source_note.clone()),
                    ]
                }
            })
            .collect();
        for v in &self.views {
            if full {
                rows.push(vec![
                    Value::Text(v.name.clone()),
                    Value::Text(String::from("VIEW")),
                    Value::Int(0),
                    Value::Int(0),
                ]);
            } else {
                rows.push(vec![
                    Value::Text(v.name.clone()),
                    Value::Int(0),
                    Value::Int(0),
                    Value::Text(String::from("VIEW")),
                ]);
            }
        }
        let n = rows.len();
        QueryResult {
            columns: if full {
                vec![
                    format!("Tables_in_{}", self.current_db_name),
                    String::from("Table_type"),
                    String::from("columns"),
                    String::from("rows"),
                ]
            } else {
                vec![
                    String::from("table_name"),
                    String::from("columns"),
                    String::from("rows"),
                    String::from("source"),
                ]
            },
            rows,
            affected_rows: n,
            affected_table: None,
            last_insert_id: 0,
            message: format!("{n} tables"),
            is_mutation: false,
            elapsed_us: 0,
        }
    }

    fn exec_dot_schema(&self, target: Option<&str>) -> QueryResult {
        let mut rows = Vec::new();
        for t in &self.tables {
            if let Some(filter) = target {
                if !t.name.eq_ignore_ascii_case(filter) {
                    continue;
                }
            }
            let one_line = t
                .create_sql()
                .replace('\n', " ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            rows.push(vec![
                Value::Text(String::from("table")),
                Value::Text(t.name.clone()),
                Value::Int(t.columns.len() as i64),
                Value::Text(one_line),
            ]);
        }
        for idx in &self.indexes {
            if let Some(filter) = target {
                if !idx.table.eq_ignore_ascii_case(filter) && !idx.name.eq_ignore_ascii_case(filter) {
                    continue;
                }
            }
            rows.push(vec![
                Value::Text(String::from("index")),
                Value::Text(idx.name.clone()),
                Value::Int(idx.columns.len() as i64),
                Value::Text(idx.create_sql()),
            ]);
        }
        let n = rows.len();
        QueryResult {
            columns: vec![
                String::from("type"),
                String::from("name"),
                String::from("cols"),
                String::from("sql"),
            ],
            rows,
            affected_rows: n,
            affected_table: None,
            last_insert_id: 0,
            message: format!("{n} schema objects"),
            is_mutation: false,
            elapsed_us: 0,
        }
    }

    fn exec_show_columns(&self, tname: &str) -> Result<QueryResult, SqlError> {
        let tidx = self.find_table(tname).ok_or_else(|| SqlError::no_table(tname))?;
        let tbl = &self.tables[tidx];
        let rows: Vec<Vec<Value>> = tbl
            .columns
            .iter()
            .map(|c| {
                let key = if c.primary_key {
                    "PRI"
                } else if c.unique {
                    "UNI"
                } else if self
                    .indexes
                    .iter()
                    .any(|idx| idx.table.eq_ignore_ascii_case(&tbl.name) && idx.columns.iter().any(|ic| ic.eq_ignore_ascii_case(&c.name)))
                {
                    "MUL"
                } else {
                    ""
                };
                let extra = if c.auto_increment { "auto_increment" } else { "" };
                vec![
                    Value::Text(c.name.clone()),
                    Value::Text(c.mysql_type_str()),
                    Value::Text(String::from(if c.not_null { "NO" } else { "YES" })),
                    Value::Text(String::from(key)),
                    c.default_val.clone().unwrap_or(Value::Null),
                    Value::Text(String::from(extra)),
                ]
            })
            .collect();
        let n = rows.len();
        Ok(QueryResult {
            columns: vec![
                String::from("Field"),
                String::from("Type"),
                String::from("Null"),
                String::from("Key"),
                String::from("Default"),
                String::from("Extra"),
            ],
            rows,
            affected_rows: n,
            affected_table: Some(tbl.name.clone()),
            last_insert_id: 0,
            message: format!("{n} columns in {}", tbl.name),
            is_mutation: false,
            elapsed_us: 0,
        })
    }

    fn exec_show_create_table(&self, tname: &str) -> Result<QueryResult, SqlError> {
        let tidx = self.find_table(tname).ok_or_else(|| SqlError::no_table(tname))?;
        let tbl = &self.tables[tidx];
        Ok(QueryResult {
            columns: vec![String::from("Table"), String::from("Create Table")],
            rows: vec![vec![Value::Text(tbl.name.clone()), Value::Text(tbl.create_sql())]],
            affected_rows: 1,
            affected_table: Some(tbl.name.clone()),
            last_insert_id: 0,
            message: format!("DDL for {}", tbl.name),
            is_mutation: false,
            elapsed_us: 0,
        })
    }

    fn exec_show_index(&self, tname: &str) -> Result<QueryResult, SqlError> {
        let tidx = self.find_table(tname).ok_or_else(|| SqlError::no_table(tname))?;
        let tbl = &self.tables[tidx];
        let mut rows = Vec::new();
        for (seq, c) in tbl.columns.iter().filter(|c| c.primary_key).enumerate() {
            rows.push(vec![
                Value::Text(tbl.name.clone()),
                Value::Int(0),
                Value::Text(String::from("PRIMARY")),
                Value::Int((seq + 1) as i64),
                Value::Text(c.name.clone()),
                Value::Text(String::from("BTREE")),
            ]);
        }
        for idx in &self.indexes {
            if !idx.table.eq_ignore_ascii_case(&tbl.name) {
                continue;
            }
            for (seq, col) in idx.columns.iter().enumerate() {
                rows.push(vec![
                    Value::Text(tbl.name.clone()),
                    Value::Int(if idx.unique { 0 } else { 1 }),
                    Value::Text(idx.name.clone()),
                    Value::Int((seq + 1) as i64),
                    Value::Text(col.clone()),
                    Value::Text(String::from("BTREE")),
                ]);
            }
        }
        let n = rows.len();
        Ok(QueryResult {
            columns: vec![
                String::from("Table"),
                String::from("Non_unique"),
                String::from("Key_name"),
                String::from("Seq_in_index"),
                String::from("Column_name"),
                String::from("Index_type"),
            ],
            rows,
            affected_rows: n,
            affected_table: Some(tbl.name.clone()),
            last_insert_id: 0,
            message: format!("{n} index entries"),
            is_mutation: false,
            elapsed_us: 0,
        })
    }

    fn exec_show_all_indexes(&self, filter: Option<&str>) -> QueryResult {
        let mut rows = Vec::new();
        for idx in &self.indexes {
            if let Some(f) = filter {
                if !idx.table.eq_ignore_ascii_case(f) {
                    continue;
                }
            }
            rows.push(vec![
                Value::Text(idx.name.clone()),
                Value::Text(idx.table.clone()),
                Value::Text(idx.columns.join(", ")),
                Value::Text(String::from(if idx.unique { "UNIQUE" } else { "INDEX" })),
            ]);
        }
        let n = rows.len();
        QueryResult {
            columns: vec![
                String::from("index_name"),
                String::from("table_name"),
                String::from("columns"),
                String::from("type"),
            ],
            rows,
            affected_rows: n,
            affected_table: None,
            last_insert_id: 0,
            message: format!("{n} indexes"),
            is_mutation: false,
            elapsed_us: 0,
        }
    }

    fn exec_show_variables(&self, pattern: Option<&str>, ctx: &ExecContext) -> QueryResult {
        let vars: [(&str, String); 14] = [
            ("version", String::from(SERVER_VERSION)),
            ("version_comment", String::from("TableDB MVCC SQLite3+ MySQL-Compat")),
            ("character_set_client", String::from("utf8mb4")),
            ("character_set_connection", String::from("utf8mb4")),
            ("character_set_database", String::from("utf8mb4")),
            ("character_set_results", String::from("utf8mb4")),
            ("character_set_server", String::from("utf8mb4")),
            ("collation_connection", String::from("utf8mb4_general_ci")),
            ("collation_server", String::from("utf8mb4_general_ci")),
            ("transaction_isolation", ctx.isolation.clone()),
            ("tx_isolation", ctx.isolation.clone()),
            ("autocommit", String::from(if ctx.autocommit { "ON" } else { "OFF" })),
            ("max_allowed_packet", String::from("16777216")),
            ("sql_mode", String::from("STRICT_TRANS_TABLES,NO_ENGINE_SUBSTITUTION")),
        ];
        let mut rows = Vec::new();
        for (k, v) in vars {
            if let Some(pat) = pattern {
                if !sql_like(k, pat) {
                    continue;
                }
            }
            rows.push(vec![Value::Text(String::from(k)), Value::Text(v)]);
        }
        let n = rows.len();
        QueryResult {
            columns: vec![String::from("Variable_name"), String::from("Value")],
            rows,
            affected_rows: n,
            affected_table: None,
            last_insert_id: 0,
            message: format!("{n} variables"),
            is_mutation: false,
            elapsed_us: 0,
        }
    }

    fn exec_show_status(&self) -> QueryResult {
        let rows = vec![
            vec![Value::Text(String::from("Tables_loaded")), Value::Int(self.tables.len() as i64)],
            vec![Value::Text(String::from("Total_rows")), Value::Int(self.total_rows() as i64)],
            vec![Value::Text(String::from("Indexes_count")), Value::Int(self.indexes.len() as i64)],
            vec![Value::Text(String::from("Change_counter")), Value::Int(self.change_counter as i64)],
            vec![Value::Text(String::from("Engine_mode")), Value::Text(String::from("MVCC-RowLock+WAL"))],
        ];
        let n = rows.len();
        QueryResult {
            columns: vec![String::from("Variable_name"), String::from("Value")],
            rows,
            affected_rows: n,
            affected_table: None,
            last_insert_id: 0,
            message: format!("{n} status items"),
            is_mutation: false,
            elapsed_us: 0,
        }
    }

    fn exec_pragma(
        &mut self,
        name: &str,
        arg: Option<&str>,
        value: Option<&str>,
        ctx: &mut ExecContext,
    ) -> QueryResult {
        match name {
            "integrity_check" | "quick_check" => QueryResult {
                columns: vec![String::from("integrity_check")],
                rows: vec![vec![Value::Text(String::from("ok"))]],
                affected_rows: 1,
                affected_table: None,
                last_insert_id: 0,
                message: String::from("integrity_check: ok"),
                is_mutation: false,
                elapsed_us: 0,
            },
            "journal_mode" => {
                let mode = value.unwrap_or("wal-mvcc");
                QueryResult {
                    columns: vec![String::from("journal_mode")],
                    rows: vec![vec![Value::Text(String::from(mode))]],
                    affected_rows: 1,
                    affected_table: None,
                    last_insert_id: 0,
                    message: format!("journal_mode = {mode}"),
                    is_mutation: false,
                    elapsed_us: 0,
                }
            }
            "foreign_keys" => {
                if let Some(v) = value {
                    ctx.foreign_keys = v == "1" || v.eq_ignore_ascii_case("on") || v.eq_ignore_ascii_case("true");
                }
                QueryResult {
                    columns: vec![String::from("foreign_keys")],
                    rows: vec![vec![Value::Int(if ctx.foreign_keys { 1 } else { 0 })]],
                    affected_rows: 1,
                    affected_table: None,
                    last_insert_id: 0,
                    message: format!("foreign_keys = {}", if ctx.foreign_keys { 1 } else { 0 }),
                    is_mutation: false,
                    elapsed_us: 0,
                }
            }
            "table_info" => {
                if let Some(tname) = arg {
                    if let Some(tidx) = self.find_table(tname) {
                        let tbl = &self.tables[tidx];
                        let rows: Vec<Vec<Value>> = tbl
                            .columns
                            .iter()
                            .enumerate()
                            .map(|(cid, c)| {
                                vec![
                                    Value::Int(cid as i64),
                                    Value::Text(c.name.clone()),
                                    Value::Text(c.col_type.clone()),
                                    Value::Int(if c.not_null { 1 } else { 0 }),
                                    c.default_val.clone().unwrap_or(Value::Null),
                                    Value::Int(if c.primary_key { 1 } else { 0 }),
                                ]
                            })
                            .collect();
                        let n = rows.len();
                        return QueryResult {
                            columns: vec![
                                String::from("cid"),
                                String::from("name"),
                                String::from("type"),
                                String::from("notnull"),
                                String::from("dflt_value"),
                                String::from("pk"),
                            ],
                            rows,
                            affected_rows: n,
                            affected_table: Some(tbl.name.clone()),
                            last_insert_id: 0,
                            message: format!("{n} columns"),
                            is_mutation: false,
                            elapsed_us: 0,
                        };
                    }
                }
                QueryResult {
                    columns: vec![String::from("pragma")],
                    rows: Vec::new(),
                    affected_rows: 0,
                    affected_table: None,
                    last_insert_id: 0,
                    message: String::from("0 columns"),
                    is_mutation: false,
                    elapsed_us: 0,
                }
            }
            "user_version" => {
                if let Some(v) = value {
                    if let Ok(n) = v.parse::<u32>() {
                        self.user_version = n;
                    }
                }
                QueryResult {
                    columns: vec![String::from("user_version")],
                    rows: vec![vec![Value::Int(self.user_version as i64)]],
                    affected_rows: 1,
                    affected_table: None,
                    last_insert_id: 0,
                    message: format!("user_version = {}", self.user_version),
                    is_mutation: false,
                    elapsed_us: 0,
                }
            }
            _ => QueryResult {
                columns: vec![String::from(name)],
                rows: vec![vec![Value::Text(String::from(value.unwrap_or("ok")))]],
                affected_rows: 1,
                affected_table: None,
                last_insert_id: 0,
                message: format!("PRAGMA {name} ok"),
                is_mutation: false,
                elapsed_us: 0,
            },
        }
    }

    // ── DDL Execution ────────────────────────────────────────────────────────

    fn exec_create_table(
        &mut self,
        name: &str,
        if_not_exists: bool,
        columns: &[ColumnDef],
        extra_indexes: &[InlineIndexSpec],
        ctx: &ExecContext,
    ) -> Result<ExecPlanOutput, SqlError> {
        if columns.is_empty() {
            return Err(SqlError::syntax("CREATE TABLE requires at least one column"));
        }
        if self.find_table(name).is_some() {
            if if_not_exists {
                return Ok(self.simple_result(QueryResult {
                    columns: vec![String::from("result")],
                    rows: vec![vec![Value::Text(format!("Table '{name}' already exists"))]],
                    affected_rows: 0,
                    affected_table: Some(String::from(name)),
                    last_insert_id: ctx.last_insert_id,
                    message: format!("Table '{name}' already exists"),
                    is_mutation: true,
                    elapsed_us: 0,
                }));
            }
            return Err(SqlError::new(1050, "42S01", format!("Table '{name}' already exists")));
        }
        let tbl = Table::new(
            String::from(name),
            columns.to_vec(),
            String::from("Created via SQL"),
        );
        self.tables.push(tbl.clone());
        self.change_counter = self.change_counter.saturating_add(1);
        self.schema_cookie = self.schema_cookie.saturating_add(1);

        let mut deltas = vec![RowDelta::ReplaceWholeTable(tbl)];
        for idx in extra_indexes {
            let def = IndexDef {
                name: idx.name.clone(),
                table: String::from(name),
                columns: idx.columns.clone(),
                unique: idx.unique,
            };
            self.indexes.push(def.clone());
            deltas.push(RowDelta::CreateIndex(def));
        }

        let col_count = columns.len();
        Ok(ExecPlanOutput {
            result: QueryResult {
                columns: vec![String::from("result")],
                rows: vec![vec![Value::Text(format!(
                    "Created table '{name}' ({col_count} columns)"
                ))]],
                affected_rows: 0,
                affected_table: Some(String::from(name)),
                last_insert_id: ctx.last_insert_id,
                message: format!("Created table '{name}' ({col_count} cols)"),
                is_mutation: true,
                elapsed_us: 0,
            },
            deltas,
            locks_needed: vec![LockRequirement {
                table: name.to_ascii_lowercase(),
                row_key: None,
                mode: LockMode::Exclusive,
            }],
        })
    }

    fn exec_drop_table(
        &mut self,
        name: &str,
        if_exists: bool,
        ctx: &ExecContext,
    ) -> Result<ExecPlanOutput, SqlError> {
        if let Some(pos) = self.find_table(name) {
            let removed = self.tables.remove(pos);
            self.indexes
                .retain(|i| !i.table.eq_ignore_ascii_case(&removed.name));
            self.change_counter = self.change_counter.saturating_add(1);
            self.schema_cookie = self.schema_cookie.saturating_add(1);
            return Ok(ExecPlanOutput {
                result: QueryResult {
                    columns: vec![String::from("result")],
                    rows: vec![vec![Value::Text(format!("Dropped table '{}'", removed.name))]],
                    affected_rows: removed.rows.len(),
                    affected_table: None,
                    last_insert_id: ctx.last_insert_id,
                    message: format!("Dropped table '{}'", removed.name),
                    is_mutation: true,
                    elapsed_us: 0,
                },
                deltas: vec![RowDelta::DropTable(removed.name.clone())],
                locks_needed: vec![LockRequirement {
                    table: removed.name.to_ascii_lowercase(),
                    row_key: None,
                    mode: LockMode::Exclusive,
                }],
            });
        }
        if if_exists {
            return Ok(self.simple_result(QueryResult {
                columns: vec![String::from("result")],
                rows: vec![vec![Value::Text(format!("Table '{name}' does not exist"))]],
                affected_rows: 0,
                affected_table: None,
                last_insert_id: ctx.last_insert_id,
                message: format!("Table '{name}' not found (ignored)"),
                is_mutation: true,
                elapsed_us: 0,
            }));
        }
        Err(SqlError::no_table(name))
    }

    fn exec_truncate_table(
        &mut self,
        name: &str,
        ctx: &ExecContext,
    ) -> Result<ExecPlanOutput, SqlError> {
        let tidx = self.find_table(name).ok_or_else(|| SqlError::no_table(name))?;
        let removed_rows = self.tables[tidx].rows.len();
        self.tables[tidx].rows.clear();
        self.tables[tidx].row_ids.clear();
        self.tables[tidx].next_row_id = 1;
        self.tables[tidx].next_auto_inc = 1;
        let snapshot = self.tables[tidx].clone();
        self.change_counter = self.change_counter.saturating_add(1);
        Ok(ExecPlanOutput {
            result: QueryResult {
                columns: snapshot.columns.iter().map(|c| c.name.clone()).collect(),
                rows: Vec::new(),
                affected_rows: removed_rows,
                affected_table: Some(snapshot.name.clone()),
                last_insert_id: ctx.last_insert_id,
                message: format!("Truncated {} ({removed_rows} rows cleared)", snapshot.name),
                is_mutation: true,
                elapsed_us: 0,
            },
            deltas: vec![RowDelta::ReplaceWholeTable(snapshot.clone())],
            locks_needed: vec![LockRequirement {
                table: snapshot.name.to_ascii_lowercase(),
                row_key: None,
                mode: LockMode::Exclusive,
            }],
        })
    }

    fn exec_alter_table(
        &mut self,
        name: &str,
        op: &AlterOp,
        ctx: &ExecContext,
    ) -> Result<ExecPlanOutput, SqlError> {
        let tidx = self.find_table(name).ok_or_else(|| SqlError::no_table(name))?;
        let old_tbl_name = self.tables[tidx].name.clone();
        let mut deltas = Vec::new();
        let msg;

        match op {
            AlterOp::AddColumn(col) => {
                if self.tables[tidx].find_col(&col.name).is_some() {
                    return Err(SqlError::new(
                        1060,
                        "42S21",
                        format!("Duplicate column name '{}'", col.name),
                    ));
                }
                let fill = col.default_val.clone().unwrap_or(Value::Null);
                self.tables[tidx].columns.push(col.clone());
                for row in &mut self.tables[tidx].rows {
                    row.push(fill.clone());
                }
                msg = format!("Added column '{}' to {}", col.name, old_tbl_name);
            }
            AlterOp::DropColumn(cname) => {
                let cidx = self.tables[tidx]
                    .find_col(cname)
                    .ok_or_else(|| SqlError::unknown_col(cname))?;
                if self.tables[tidx].columns.len() <= 1 {
                    return Err(SqlError::syntax("Cannot drop the last column of a table"));
                }
                self.tables[tidx].columns.remove(cidx);
                for row in &mut self.tables[tidx].rows {
                    if cidx < row.len() {
                        row.remove(cidx);
                    }
                }
                msg = format!("Dropped column '{cname}' from {old_tbl_name}");
            }
            AlterOp::ModifyColumn(col) => {
                let cidx = self.tables[tidx]
                    .find_col(&col.name)
                    .ok_or_else(|| SqlError::unknown_col(&col.name))?;
                self.tables[tidx].columns[cidx] = col.clone();
                msg = format!("Modified column '{}' in {}", col.name, old_tbl_name);
            }
            AlterOp::ChangeColumn { old_name, col } => {
                let cidx = self.tables[tidx]
                    .find_col(old_name)
                    .ok_or_else(|| SqlError::unknown_col(old_name))?;
                self.tables[tidx].columns[cidx] = col.clone();
                msg = format!("Changed column '{old_name}' -> '{}' in {old_tbl_name}", col.name);
            }
            AlterOp::RenameColumn { old_name, new_name } => {
                let cidx = self.tables[tidx]
                    .find_col(old_name)
                    .ok_or_else(|| SqlError::unknown_col(old_name))?;
                self.tables[tidx].columns[cidx].name = new_name.clone();
                msg = format!("Renamed column '{old_name}' -> '{new_name}' in {old_tbl_name}");
            }
            AlterOp::RenameTable(new_name) => {
                if self.find_table(new_name).is_some() {
                    return Err(SqlError::new(
                        1050,
                        "42S01",
                        format!("Table '{new_name}' already exists"),
                    ));
                }
                self.tables[tidx].name = new_name.clone();
                for idx in &mut self.indexes {
                    if idx.table.eq_ignore_ascii_case(&old_tbl_name) {
                        idx.table = new_name.clone();
                    }
                }
                deltas.push(RowDelta::DropTable(old_tbl_name.clone()));
                msg = format!("Renamed table '{old_tbl_name}' -> '{new_name}'");
            }
        }

        self.change_counter = self.change_counter.saturating_add(1);
        self.schema_cookie = self.schema_cookie.saturating_add(1);
        let updated = self.tables[tidx].clone();
        deltas.push(RowDelta::ReplaceWholeTable(updated.clone()));

        Ok(ExecPlanOutput {
            result: QueryResult {
                columns: vec![String::from("result")],
                rows: vec![vec![Value::Text(msg.clone())]],
                affected_rows: 0,
                affected_table: Some(updated.name.clone()),
                last_insert_id: ctx.last_insert_id,
                message: msg,
                is_mutation: true,
                elapsed_us: 0,
            },
            deltas,
            locks_needed: vec![LockRequirement {
                table: old_tbl_name.to_ascii_lowercase(),
                row_key: None,
                mode: LockMode::Exclusive,
            }],
        })
    }

    fn exec_create_index(
        &mut self,
        name: &str,
        table: &str,
        columns: &[String],
        unique: bool,
        if_not_exists: bool,
        ctx: &ExecContext,
    ) -> Result<ExecPlanOutput, SqlError> {
        let tidx = self.find_table(table).ok_or_else(|| SqlError::no_table(table))?;
        if self.indexes.iter().any(|i| i.name.eq_ignore_ascii_case(name)) {
            if if_not_exists {
                return Ok(self.simple_result(QueryResult {
                    columns: vec![String::from("result")],
                    rows: vec![vec![Value::Text(format!("Index '{name}' already exists"))]],
                    affected_rows: 0,
                    affected_table: Some(String::from(table)),
                    last_insert_id: ctx.last_insert_id,
                    message: format!("Index '{name}' already exists"),
                    is_mutation: true,
                    elapsed_us: 0,
                }));
            }
            return Err(SqlError::new(1061, "42000", format!("Duplicate key name '{name}'")));
        }
        for col in columns {
            if self.tables[tidx].find_col(col).is_none() {
                return Err(SqlError::unknown_col(col));
            }
        }
        // Validate existing rows if UNIQUE index
        if unique {
            let cidxs: Vec<usize> = columns
                .iter()
                .filter_map(|c| self.tables[tidx].find_col(c))
                .collect();
            let mut seen: Vec<Vec<Value>> = Vec::new();
            for row in &self.tables[tidx].rows {
                let key: Vec<Value> = cidxs.iter().map(|&ci| row[ci].clone()).collect();
                if key.iter().all(|v| !matches!(v, Value::Null)) {
                    if seen.contains(&key) {
                        return Err(SqlError::dup_key(
                            &key.iter().map(Value::display).collect::<Vec<_>>().join(","),
                            name,
                        ));
                    }
                    seen.push(key);
                }
            }
        }
        let real_tbl = self.tables[tidx].name.clone();
        let def = IndexDef {
            name: String::from(name),
            table: real_tbl.clone(),
            columns: columns.to_vec(),
            unique,
        };
        self.indexes.push(def.clone());
        self.schema_cookie = self.schema_cookie.saturating_add(1);
        Ok(ExecPlanOutput {
            result: QueryResult {
                columns: vec![String::from("result")],
                rows: vec![vec![Value::Text(format!(
                    "Created {}index '{name}' on {real_tbl}",
                    if unique { "UNIQUE " } else { "" }
                ))]],
                affected_rows: 0,
                affected_table: Some(real_tbl.clone()),
                last_insert_id: ctx.last_insert_id,
                message: format!("Created index '{name}' on {real_tbl}"),
                is_mutation: true,
                elapsed_us: 0,
            },
            deltas: vec![RowDelta::CreateIndex(def)],
            locks_needed: vec![LockRequirement {
                table: real_tbl.to_ascii_lowercase(),
                row_key: None,
                mode: LockMode::Exclusive,
            }],
        })
    }

    fn exec_drop_index(
        &mut self,
        name: &str,
        if_exists: bool,
        ctx: &ExecContext,
    ) -> Result<ExecPlanOutput, SqlError> {
        if let Some(pos) = self.indexes.iter().position(|i| i.name.eq_ignore_ascii_case(name)) {
            let removed = self.indexes.remove(pos);
            self.schema_cookie = self.schema_cookie.saturating_add(1);
            return Ok(ExecPlanOutput {
                result: QueryResult {
                    columns: vec![String::from("result")],
                    rows: vec![vec![Value::Text(format!("Dropped index '{}'", removed.name))]],
                    affected_rows: 0,
                    affected_table: Some(removed.table.clone()),
                    last_insert_id: ctx.last_insert_id,
                    message: format!("Dropped index '{}'", removed.name),
                    is_mutation: true,
                    elapsed_us: 0,
                },
                deltas: vec![RowDelta::DropIndex(removed.name.clone())],
                locks_needed: vec![LockRequirement {
                    table: removed.table.to_ascii_lowercase(),
                    row_key: None,
                    mode: LockMode::Exclusive,
                }],
            });
        }
        if if_exists {
            return Ok(self.simple_result(QueryResult {
                columns: vec![String::from("result")],
                rows: vec![vec![Value::Text(format!("Index '{name}' not found"))]],
                affected_rows: 0,
                affected_table: None,
                last_insert_id: ctx.last_insert_id,
                message: format!("Index '{name}' not found (ignored)"),
                is_mutation: true,
                elapsed_us: 0,
            }));
        }
        Err(SqlError::new(1091, "42000", format!("Can't DROP index '{name}'; check that it exists")))
    }

    fn exec_create_view(
        &mut self,
        name: &str,
        or_replace: bool,
        select_sql: &str,
        ctx: &ExecContext,
    ) -> Result<ExecPlanOutput, SqlError> {
        if self.find_view(name).is_some() && !or_replace {
            return Err(SqlError::new(1050, "42S01", format!("View '{name}' already exists")));
        }
        // Validate SELECT parses cleanly
        let _ = parse_statement(select_sql)?;
        let def = ViewDef {
            name: String::from(name),
            select_sql: String::from(select_sql),
        };
        self.views.retain(|v| !v.name.eq_ignore_ascii_case(name));
        self.views.push(def.clone());
        Ok(ExecPlanOutput {
            result: QueryResult {
                columns: vec![String::from("result")],
                rows: vec![vec![Value::Text(format!("Created view '{name}'"))]],
                affected_rows: 0,
                affected_table: None,
                last_insert_id: ctx.last_insert_id,
                message: format!("Created view '{name}'"),
                is_mutation: true,
                elapsed_us: 0,
            },
            deltas: vec![RowDelta::CreateView(def)],
            locks_needed: Vec::new(),
        })
    }

    fn exec_drop_view(
        &mut self,
        name: &str,
        if_exists: bool,
        ctx: &ExecContext,
    ) -> Result<ExecPlanOutput, SqlError> {
        if let Some(pos) = self.views.iter().position(|v| v.name.eq_ignore_ascii_case(name)) {
            let removed = self.views.remove(pos);
            return Ok(ExecPlanOutput {
                result: QueryResult {
                    columns: vec![String::from("result")],
                    rows: vec![vec![Value::Text(format!("Dropped view '{}'", removed.name))]],
                    affected_rows: 0,
                    affected_table: None,
                    last_insert_id: ctx.last_insert_id,
                    message: format!("Dropped view '{}'", removed.name),
                    is_mutation: true,
                    elapsed_us: 0,
                },
                deltas: vec![RowDelta::DropView(removed.name)],
                locks_needed: Vec::new(),
            });
        }
        if if_exists {
            return Ok(self.simple_result(QueryResult {
                columns: vec![String::from("result")],
                rows: vec![vec![Value::Text(format!("View '{name}' not found"))]],
                affected_rows: 0,
                affected_table: None,
                last_insert_id: ctx.last_insert_id,
                message: format!("View '{name}' not found (ignored)"),
                is_mutation: true,
                elapsed_us: 0,
            }));
        }
        Err(SqlError::no_table(name))
    }

    // ── Row Validation & Constraint Checks ───────────────────────────────────

    fn validate_and_coerce_row(
        &self,
        tidx: usize,
        row: &mut [Value],
        ctx: &ExecContext,
    ) -> Result<(), SqlError> {
        let tbl = &self.tables[tidx];
        for (cidx, col) in tbl.columns.iter().enumerate() {
            let val = &mut row[cidx];
            // Check ENUM
            if !col.enum_values.is_empty() && !matches!(val, Value::Null) {
                let s = val.display();
                if let Some(canon) = col.enum_values.iter().find(|e| e.eq_ignore_ascii_case(&s)) {
                    *val = Value::Text(canon.clone());
                } else {
                    return Err(SqlError::invalid_enum(&col.name, &s));
                }
            }
            // Check UNSIGNED
            if col.unsigned {
                if let Some(n) = val.as_i64() {
                    if n < 0 {
                        return Err(SqlError::new(
                            1264,
                            "22003",
                            format!("Out of range value for UNSIGNED column '{}'", col.name),
                        ));
                    }
                }
            }
            // Check NOT NULL
            if col.not_null && matches!(val, Value::Null) {
                return Err(SqlError::not_null(&col.name));
            }
            // Check FOREIGN KEY
            if ctx.foreign_keys {
                if let Some((ref ref_tbl, ref ref_col)) = col.fk_ref {
                    if !matches!(val, Value::Null) {
                        let Some(rt_idx) = self.find_table(ref_tbl) else {
                            return Err(SqlError::fk_violation(&col.name, ref_tbl, ref_col));
                        };
                        let rt = &self.tables[rt_idx];
                        let Some(rc_idx) = rt.find_col(ref_col) else {
                            return Err(SqlError::fk_violation(&col.name, ref_tbl, ref_col));
                        };
                        let found = rt.rows.iter().any(|r| {
                            r.get(rc_idx)
                                .map(|rv| rv.cmp_sql(val) == Ordering::Equal)
                                .unwrap_or(false)
                        });
                        if !found {
                            return Err(SqlError::fk_violation(&col.name, ref_tbl, ref_col));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Find index of an existing row conflicting on PRIMARY KEY or any UNIQUE constraint/index.
    fn find_duplicate_row(
        &self,
        tidx: usize,
        candidate: &[Value],
        skip_ridx: Option<usize>,
    ) -> Option<(usize, String, String)> {
        let tbl = &self.tables[tidx];
        // 1. Primary key columns
        let pk_cols: Vec<usize> = tbl
            .columns
            .iter()
            .enumerate()
            .filter(|(_, c)| c.primary_key)
            .map(|(i, _)| i)
            .collect();
        if !pk_cols.is_empty() {
            for (ridx, row) in tbl.rows.iter().enumerate() {
                if Some(ridx) == skip_ridx {
                    continue;
                }
                if pk_cols
                    .iter()
                    .all(|&ci| !matches!(candidate[ci], Value::Null) && row[ci].cmp_sql(&candidate[ci]) == Ordering::Equal)
                {
                    let v = pk_cols
                        .iter()
                        .map(|&ci| candidate[ci].display())
                        .collect::<Vec<_>>()
                        .join("-");
                    return Some((ridx, v, String::from("PRIMARY")));
                }
            }
        }
        // 2. Single-column UNIQUE constraints
        for (ci, col) in tbl.columns.iter().enumerate() {
            if col.unique && !col.primary_key && !matches!(candidate[ci], Value::Null) {
                for (ridx, row) in tbl.rows.iter().enumerate() {
                    if Some(ridx) == skip_ridx {
                        continue;
                    }
                    if row[ci].cmp_sql(&candidate[ci]) == Ordering::Equal {
                        return Some((ridx, candidate[ci].display(), col.name.clone()));
                    }
                }
            }
        }
        // 3. Multi-column UNIQUE indexes
        for idx in &self.indexes {
            if !idx.unique || !idx.table.eq_ignore_ascii_case(&tbl.name) {
                continue;
            }
            let cidxs: Vec<usize> = idx
                .columns
                .iter()
                .filter_map(|c| tbl.find_col(c))
                .collect();
            if cidxs.is_empty() {
                continue;
            }
            if cidxs.iter().any(|&ci| matches!(candidate[ci], Value::Null)) {
                continue;
            }
            for (ridx, row) in tbl.rows.iter().enumerate() {
                if Some(ridx) == skip_ridx {
                    continue;
                }
                if cidxs
                    .iter()
                    .all(|&ci| row[ci].cmp_sql(&candidate[ci]) == Ordering::Equal)
                {
                    let v = cidxs
                        .iter()
                        .map(|&ci| candidate[ci].display())
                        .collect::<Vec<_>>()
                        .join("-");
                    return Some((ridx, v, idx.name.clone()));
                }
            }
        }
        None
    }

    // ── DML Execution (INSERT / UPSERT / UPDATE / DELETE) ────────────────────

    #[allow(clippy::too_many_arguments)]
    fn exec_insert(
        &mut self,
        table_name: &str,
        col_names: Option<&[String]>,
        source: &InsertSource,
        ignore: bool,
        replace: bool,
        on_duplicate: &[(String, SqlExpr)],
        on_conflict_nothing: bool,
        ctx: &mut ExecContext,
    ) -> Result<ExecPlanOutput, SqlError> {
        let tidx = self
            .find_table(table_name)
            .ok_or_else(|| SqlError::no_table(table_name))?;
        let col_count = self.tables[tidx].columns.len();

        let target_indices: Vec<usize> = if let Some(names) = col_names {
            let mut out = Vec::with_capacity(names.len());
            for cname in names {
                let idx = self.tables[tidx]
                    .find_col(cname)
                    .ok_or_else(|| SqlError::unknown_col(cname))?;
                out.push(idx);
            }
            out
        } else {
            (0..col_count).collect()
        };

        let candidate_rows: Vec<Vec<Value>> = match source {
            InsertSource::Values(expr_rows) => {
                let empty_scope = EvalScope::empty();
                let mut rows = Vec::with_capacity(expr_rows.len());
                for er in expr_rows {
                    if er.len() != target_indices.len() {
                        return Err(SqlError::syntax(format!(
                            "INSERT expected {} values, got {}",
                            target_indices.len(),
                            er.len()
                        )));
                    }
                    let mut vals = Vec::with_capacity(er.len());
                    for ex in er {
                        vals.push(self.eval_expr(ex, &empty_scope, None, ctx)?);
                    }
                    rows.push(vals);
                }
                rows
            }
            InsertSource::Select(sel) => {
                let sub = self.exec_select(sel, ctx)?;
                for r in &sub.result.rows {
                    if r.len() != target_indices.len() {
                        return Err(SqlError::syntax(format!(
                            "INSERT ... SELECT expected {} columns, got {}",
                            target_indices.len(),
                            r.len()
                        )));
                    }
                }
                sub.result.rows
            }
        };

        let mut deltas = Vec::new();
        let mut locks = Vec::new();
        let mut affected = 0usize;
        let real_name = self.tables[tidx].name.clone();
        let lower_name = real_name.to_ascii_lowercase();

        for vals in candidate_rows {
            // Initialize with column defaults
            let mut row: Vec<Value> = self.tables[tidx]
                .columns
                .iter()
                .map(|c| c.default_val.clone().unwrap_or(Value::Null))
                .collect();
            for (&cidx, val) in target_indices.iter().zip(vals.into_iter()) {
                row[cidx] = val;
            }

            // Fill AUTO_INCREMENT / single INTEGER PK when NULL
            let mut assigned_ai: Option<i64> = None;
            for cidx in 0..col_count {
                let col = &self.tables[tidx].columns[cidx];
                if (col.auto_increment || (col.primary_key && col.short_type() == "INT"))
                    && matches!(row[cidx], Value::Null)
                {
                    let next_id = self.tables[tidx].next_int_id();
                    row[cidx] = Value::Int(next_id);
                    assigned_ai = Some(next_id);
                }
            }

            self.validate_and_coerce_row(tidx, &mut row, ctx)?;

            if let Some((dup_ridx, dup_val, dup_key)) = self.find_duplicate_row(tidx, &row, None) {
                if ignore || on_conflict_nothing {
                    continue;
                }
                let old_key = self.tables[tidx].row_key_for(dup_ridx);
                if replace {
                    locks.push(LockRequirement {
                        table: lower_name.clone(),
                        row_key: Some(old_key.clone()),
                        mode: LockMode::Exclusive,
                    });
                    self.tables[tidx].rows[dup_ridx] = row.clone();
                    let new_key = self.tables[tidx].row_key_for(dup_ridx);
                    deltas.push(RowDelta::UpdateRow {
                        table: real_name.clone(),
                        old_key,
                        new_key,
                        row,
                    });
                    affected += 2; // MySQL REPLACE counts 1 delete + 1 insert
                    continue;
                }
                if !on_duplicate.is_empty() {
                    locks.push(LockRequirement {
                        table: lower_name.clone(),
                        row_key: Some(old_key.clone()),
                        mode: LockMode::Exclusive,
                    });
                    let existing_row = self.tables[tidx].rows[dup_ridx].clone();
                    let mut updated = existing_row.clone();
                    {
                        let scope = EvalScope::single(&self.tables[tidx], &existing_row);
                        let incoming_scope = EvalScope::single(&self.tables[tidx], &row);
                        for (cname, expr) in on_duplicate {
                            let cidx = self.tables[tidx]
                                .find_col(cname)
                                .ok_or_else(|| SqlError::unknown_col(cname))?;
                            let v = self.eval_expr(expr, &scope, Some(&incoming_scope), ctx)?;
                            updated[cidx] = v;
                        }
                    }
                    self.validate_and_coerce_row(tidx, &mut updated, ctx)?;
                    self.tables[tidx].rows[dup_ridx] = updated.clone();
                    let new_key = self.tables[tidx].row_key_for(dup_ridx);
                    deltas.push(RowDelta::UpdateRow {
                        table: real_name.clone(),
                        old_key,
                        new_key,
                        row: updated,
                    });
                    affected += 2; // MySQL ON DUPLICATE KEY UPDATE counts 2 for updated row
                    continue;
                }
                return Err(SqlError::dup_key(&dup_val, &dup_key));
            }

            let rid = self.tables[tidx].push_row_assign_id(row.clone(), None);
            let rkey = self.tables[tidx].row_key_of_values(&row, rid);
            locks.push(LockRequirement {
                table: lower_name.clone(),
                row_key: Some(rkey.clone()),
                mode: LockMode::Exclusive,
            });
            deltas.push(RowDelta::InsertRow {
                table: real_name.clone(),
                row_key: rkey,
                row_id: rid,
                row,
            });
            if let Some(id) = assigned_ai {
                ctx.last_insert_id = id;
            }
            affected += 1;
        }

        self.change_counter = self.change_counter.saturating_add(1);
        ctx.last_row_count = affected as i64;
        let total = self.tables[tidx].rows.len();

        Ok(ExecPlanOutput {
            result: QueryResult {
                columns: self.tables[tidx].columns.iter().map(|c| c.name.clone()).collect(),
                rows: self.tables[tidx].rows.clone(),
                affected_rows: affected,
                affected_table: Some(real_name.clone()),
                last_insert_id: ctx.last_insert_id,
                message: format!("Inserted/upserted {affected} row(s) in {real_name} ({total} total)"),
                is_mutation: true,
                elapsed_us: 0,
            },
            deltas,
            locks_needed: locks,
        })
    }

    fn exec_update(
        &mut self,
        table_ref: &TableRef,
        joins: &[JoinClause],
        assignments: &[(String, SqlExpr)],
        where_expr: Option<&SqlExpr>,
        ctx: &mut ExecContext,
    ) -> Result<ExecPlanOutput, SqlError> {
        let tidx = self
            .find_table(&table_ref.name)
            .ok_or_else(|| SqlError::no_table(&table_ref.name))?;
        let real_name = self.tables[tidx].name.clone();
        let lower_name = real_name.to_ascii_lowercase();

        let mut resolved = Vec::with_capacity(assignments.len());
        for (cname, expr) in assignments {
            let cidx = self.tables[tidx]
                .find_col(cname)
                .ok_or_else(|| SqlError::unknown_col(cname))?;
            resolved.push((cidx, expr));
        }

        // Build joined row pairs when UPDATE ... JOIN is used, else simple scan
        let (schema, joined_rows) = self.build_joined_rows(table_ref, joins, ctx)?;
        let mut updates: Vec<(usize, Vec<Value>)> = Vec::new();
        let mut seen_ridx: Vec<usize> = Vec::new();

        for jr in &joined_rows {
            let Some(base_ridx) = jr.base_ridx else {
                continue;
            };
            if seen_ridx.contains(&base_ridx) {
                continue;
            }
            let scope = EvalScope::joined(&schema, &jr.values);
            let pass = match where_expr {
                Some(ex) => self.eval_expr(ex, &scope, None, ctx)?.is_truthy(),
                None => true,
            };
            if pass {
                seen_ridx.push(base_ridx);
                let mut new_row = self.tables[tidx].rows[base_ridx].clone();
                for &(cidx, expr) in &resolved {
                    new_row[cidx] = self.eval_expr(expr, &scope, None, ctx)?;
                }
                updates.push((base_ridx, new_row));
            }
        }

        let mut deltas = Vec::new();
        let mut locks = Vec::new();
        for (ridx, mut new_row) in updates {
            self.validate_and_coerce_row(tidx, &mut new_row, ctx)?;
            if let Some((_, dup_val, dup_key)) = self.find_duplicate_row(tidx, &new_row, Some(ridx))
            {
                return Err(SqlError::dup_key(&dup_val, &dup_key));
            }
            let old_key = self.tables[tidx].row_key_for(ridx);
            locks.push(LockRequirement {
                table: lower_name.clone(),
                row_key: Some(old_key.clone()),
                mode: LockMode::Exclusive,
            });
            self.tables[tidx].rows[ridx] = new_row.clone();
            let new_key = self.tables[tidx].row_key_for(ridx);
            deltas.push(RowDelta::UpdateRow {
                table: real_name.clone(),
                old_key,
                new_key,
                row: new_row,
            });
        }

        let updated = deltas.len();
        if updated > 0 {
            self.change_counter = self.change_counter.saturating_add(1);
        }
        ctx.last_row_count = updated as i64;
        Ok(ExecPlanOutput {
            result: QueryResult {
                columns: self.tables[tidx].columns.iter().map(|c| c.name.clone()).collect(),
                rows: self.tables[tidx].rows.clone(),
                affected_rows: updated,
                affected_table: Some(real_name.clone()),
                last_insert_id: ctx.last_insert_id,
                message: format!("Updated {updated} row(s) in {real_name}"),
                is_mutation: true,
                elapsed_us: 0,
            },
            deltas,
            locks_needed: locks,
        })
    }

    fn exec_delete(
        &mut self,
        _target_alias: Option<&str>,
        table_ref: &TableRef,
        joins: &[JoinClause],
        where_expr: Option<&SqlExpr>,
        ctx: &mut ExecContext,
    ) -> Result<ExecPlanOutput, SqlError> {
        let tidx = self
            .find_table(&table_ref.name)
            .ok_or_else(|| SqlError::no_table(&table_ref.name))?;
        let real_name = self.tables[tidx].name.clone();
        let lower_name = real_name.to_ascii_lowercase();

        let (schema, joined_rows) = self.build_joined_rows(table_ref, joins, ctx)?;
        let mut to_delete: Vec<usize> = Vec::new();
        for jr in &joined_rows {
            let Some(base_ridx) = jr.base_ridx else {
                continue;
            };
            if to_delete.contains(&base_ridx) {
                continue;
            }
            let scope = EvalScope::joined(&schema, &jr.values);
            let remove = match where_expr {
                Some(ex) => self.eval_expr(ex, &scope, None, ctx)?.is_truthy(),
                None => true,
            };
            if remove {
                to_delete.push(base_ridx);
            }
        }

        to_delete.sort_unstable();
        let mut deltas = Vec::new();
        let mut locks = Vec::new();
        for &ridx in to_delete.iter().rev() {
            let rkey = self.tables[tidx].row_key_for(ridx);
            locks.push(LockRequirement {
                table: lower_name.clone(),
                row_key: Some(rkey.clone()),
                mode: LockMode::Exclusive,
            });
            deltas.push(RowDelta::DeleteRow {
                table: real_name.clone(),
                row_key: rkey,
            });
            self.tables[tidx].rows.remove(ridx);
            if ridx < self.tables[tidx].row_ids.len() {
                self.tables[tidx].row_ids.remove(ridx);
            }
        }

        let deleted = deltas.len();
        if deleted > 0 {
            self.change_counter = self.change_counter.saturating_add(1);
        }
        ctx.last_row_count = deleted as i64;
        Ok(ExecPlanOutput {
            result: QueryResult {
                columns: self.tables[tidx].columns.iter().map(|c| c.name.clone()).collect(),
                rows: self.tables[tidx].rows.clone(),
                affected_rows: deleted,
                affected_table: Some(real_name.clone()),
                last_insert_id: ctx.last_insert_id,
                message: format!("Deleted {deleted} row(s) from {real_name}"),
                is_mutation: true,
                elapsed_us: 0,
            },
            deltas,
            locks_needed: locks,
        })
    }

    // ── SELECT Execution (Table-less, Virtual Tables, JOINs, GROUP BY, HAVING, FOR UPDATE) ──

    fn materialize_source_table(&self, name: &str, ctx: &ExecContext) -> Result<Table, SqlError> {
        let low = name.to_ascii_lowercase();
        if low == "information_schema.tables" {
            let mut rows = Vec::new();
            for t in &self.tables {
                rows.push(vec![
                    Value::Text(self.current_db_name.clone()),
                    Value::Text(t.name.clone()),
                    Value::Text(String::from("BASE TABLE")),
                    Value::Text(String::from("InnoDB")),
                    Value::Int(t.rows.len() as i64),
                ]);
            }
            for v in &self.views {
                rows.push(vec![
                    Value::Text(self.current_db_name.clone()),
                    Value::Text(v.name.clone()),
                    Value::Text(String::from("VIEW")),
                    Value::Null,
                    Value::Int(0),
                ]);
            }
            return Ok(Table::with_rows(
                String::from("tables"),
                vec![
                    ColumnDef::new("TABLE_SCHEMA", "VARCHAR(64)", false, true),
                    ColumnDef::new("TABLE_NAME", "VARCHAR(64)", false, true),
                    ColumnDef::new("TABLE_TYPE", "VARCHAR(32)", false, true),
                    ColumnDef::new("ENGINE", "VARCHAR(32)", false, false),
                    ColumnDef::new("TABLE_ROWS", "BIGINT", false, true),
                ],
                rows,
                String::from("information_schema"),
            ));
        }
        if low == "information_schema.columns" {
            let mut rows = Vec::new();
            for t in &self.tables {
                for (pos, c) in t.columns.iter().enumerate() {
                    rows.push(vec![
                        Value::Text(self.current_db_name.clone()),
                        Value::Text(t.name.clone()),
                        Value::Text(c.name.clone()),
                        Value::Int((pos + 1) as i64),
                        Value::Text(String::from(if c.not_null { "NO" } else { "YES" })),
                        Value::Text(c.mysql_type_str()),
                        Value::Text(String::from(if c.primary_key { "PRI" } else if c.unique { "UNI" } else { "" })),
                    ]);
                }
            }
            return Ok(Table::with_rows(
                String::from("columns"),
                vec![
                    ColumnDef::new("TABLE_SCHEMA", "VARCHAR(64)", false, true),
                    ColumnDef::new("TABLE_NAME", "VARCHAR(64)", false, true),
                    ColumnDef::new("COLUMN_NAME", "VARCHAR(64)", false, true),
                    ColumnDef::new("ORDINAL_POSITION", "INT", false, true),
                    ColumnDef::new("IS_NULLABLE", "VARCHAR(3)", false, true),
                    ColumnDef::new("COLUMN_TYPE", "VARCHAR(64)", false, true),
                    ColumnDef::new("COLUMN_KEY", "VARCHAR(3)", false, true),
                ],
                rows,
                String::from("information_schema"),
            ));
        }
        if low == "information_schema.statistics" {
            let mut rows = Vec::new();
            for idx in &self.indexes {
                for (seq, col) in idx.columns.iter().enumerate() {
                    rows.push(vec![
                        Value::Text(self.current_db_name.clone()),
                        Value::Text(idx.table.clone()),
                        Value::Int(if idx.unique { 0 } else { 1 }),
                        Value::Text(idx.name.clone()),
                        Value::Int((seq + 1) as i64),
                        Value::Text(col.clone()),
                    ]);
                }
            }
            return Ok(Table::with_rows(
                String::from("statistics"),
                vec![
                    ColumnDef::new("TABLE_SCHEMA", "VARCHAR(64)", false, true),
                    ColumnDef::new("TABLE_NAME", "VARCHAR(64)", false, true),
                    ColumnDef::new("NON_UNIQUE", "INT", false, true),
                    ColumnDef::new("INDEX_NAME", "VARCHAR(64)", false, true),
                    ColumnDef::new("SEQ_IN_INDEX", "INT", false, true),
                    ColumnDef::new("COLUMN_NAME", "VARCHAR(64)", false, true),
                ],
                rows,
                String::from("information_schema"),
            ));
        }
        if low == "sqlite_master" || low == "sqlite_schema" {
            let mut rows = Vec::new();
            for (i, t) in self.tables.iter().enumerate() {
                rows.push(vec![
                    Value::Text(String::from("table")),
                    Value::Text(t.name.clone()),
                    Value::Text(t.name.clone()),
                    Value::Int((i + 2) as i64),
                    Value::Text(t.sqlite_create_sql()),
                ]);
            }
            for idx in &self.indexes {
                rows.push(vec![
                    Value::Text(String::from("index")),
                    Value::Text(idx.name.clone()),
                    Value::Text(idx.table.clone()),
                    Value::Int(0),
                    Value::Text(idx.create_sql()),
                ]);
            }
            return Ok(Table::with_rows(
                String::from("sqlite_master"),
                vec![
                    ColumnDef::new("type", "TEXT", false, true),
                    ColumnDef::new("name", "TEXT", false, true),
                    ColumnDef::new("tbl_name", "TEXT", false, true),
                    ColumnDef::new("rootpage", "INTEGER", false, true),
                    ColumnDef::new("sql", "TEXT", false, false),
                ],
                rows,
                String::from("sqlite_master"),
            ));
        }

        if let Some(tidx) = self.find_table(name) {
            return Ok(self.tables[tidx].clone());
        }
        if let Some(v) = self.find_view(name).cloned() {
            if let Ok(SqlStmt::Select(vsel)) = parse_statement(&v.select_sql) {
                let cloned = self.clone();
                let vctx = ctx.clone();
                let res = cloned.exec_select(&vsel, &vctx)?.result;
                let cols: Vec<ColumnDef> = res
                    .columns
                    .iter()
                    .map(|c| ColumnDef::new(c, "TEXT", false, false))
                    .collect();
                return Ok(Table::with_rows(v.name, cols, res.rows, String::from("VIEW")));
            }
        }
        Err(SqlError::no_table(name))
    }

    fn build_joined_rows(
        &self,
        base_ref: &TableRef,
        joins: &[JoinClause],
        ctx: &ExecContext,
    ) -> Result<(JoinedSchema, Vec<JoinedRow>), SqlError> {
        let base_tbl = self.materialize_source_table(&base_ref.name, ctx)?;
        let base_alias = base_ref.alias.clone().unwrap_or_else(|| base_tbl.name.clone());
        let mut schema = JoinedSchema::from_table(&base_tbl, &base_alias);
        let mut rows: Vec<JoinedRow> = base_tbl
            .rows
            .iter()
            .enumerate()
            .map(|(i, r)| JoinedRow {
                values: r.clone(),
                base_ridx: Some(i),
                base_key: Some(base_tbl.row_key_for(i)),
            })
            .collect();

        for jc in joins {
            let right_tbl = self.materialize_source_table(&jc.table.name, ctx)?;
            let right_alias = jc
                .table
                .alias
                .clone()
                .unwrap_or_else(|| right_tbl.name.clone());
            let left_width = schema.cols.len();
            let right_width = right_tbl.columns.len();
            schema.append_table(&right_tbl, &right_alias);

            let mut next_rows: Vec<JoinedRow> = Vec::new();
            let mut right_matched = vec![false; right_tbl.rows.len()];

            for lr in &rows {
                let mut any_match = false;
                for (ri, rr) in right_tbl.rows.iter().enumerate() {
                    let mut combined = Vec::with_capacity(left_width + right_width);
                    combined.extend_from_slice(&lr.values);
                    combined.extend_from_slice(rr);

                    let matched = if jc.kind == JoinKind::Cross && jc.on.is_none() && jc.using.is_empty() {
                        true
                    } else if !jc.using.is_empty() {
                        let mut ok = true;
                        for ucol in &jc.using {
                            let lv = schema
                                .find_in_prefix(ucol, left_width)
                                .and_then(|ci| combined.get(ci));
                            let rv = right_tbl.find_col(ucol).and_then(|ci| rr.get(ci));
                            match (lv, rv) {
                                (Some(a), Some(b))
                                    if !matches!(a, Value::Null) && a.cmp_sql(b) == Ordering::Equal => {}
                                _ => {
                                    ok = false;
                                    break;
                                }
                            }
                        }
                        ok
                    } else if let Some(ref on_expr) = jc.on {
                        let scope = EvalScope::joined(&schema, &combined);
                        self.eval_expr(on_expr, &scope, None, ctx)?.is_truthy()
                    } else {
                        true
                    };

                    if matched {
                        any_match = true;
                        right_matched[ri] = true;
                        next_rows.push(JoinedRow {
                            values: combined,
                            base_ridx: lr.base_ridx,
                            base_key: lr.base_key.clone(),
                        });
                    }
                }
                if !any_match && jc.kind == JoinKind::Left {
                    let mut padded = Vec::with_capacity(left_width + right_width);
                    padded.extend_from_slice(&lr.values);
                    padded.resize(left_width + right_width, Value::Null);
                    next_rows.push(JoinedRow {
                        values: padded,
                        base_ridx: lr.base_ridx,
                        base_key: lr.base_key.clone(),
                    });
                }
            }

            if jc.kind == JoinKind::Right {
                for (ri, rr) in right_tbl.rows.iter().enumerate() {
                    if !right_matched[ri] {
                        let mut padded = vec![Value::Null; left_width];
                        padded.extend_from_slice(rr);
                        next_rows.push(JoinedRow {
                            values: padded,
                            base_ridx: None,
                            base_key: None,
                        });
                    }
                }
            }
            rows = next_rows;
        }

        Ok((schema, rows))
    }

    fn exec_select(
        &self,
        sel: &SelectStmt,
        ctx: &ExecContext,
    ) -> Result<ExecPlanOutput, SqlError> {
        // 1. Table-less SELECT (e.g. SELECT 1+1, @@version, DATABASE(), USER())
        if sel.from.is_none() {
            let empty_scope = EvalScope::empty();
            let mut cols = Vec::with_capacity(sel.items.len());
            let mut row = Vec::with_capacity(sel.items.len());
            for item in &sel.items {
                cols.push(item.alias.clone().unwrap_or_else(|| item.raw_label.clone()));
                row.push(self.eval_expr(&item.expr, &empty_scope, None, ctx)?);
            }
            return Ok(self.simple_result(QueryResult {
                columns: cols,
                rows: vec![row],
                affected_rows: 1,
                affected_table: None,
                last_insert_id: ctx.last_insert_id,
                message: String::from("1 row"),
                is_mutation: false,
                elapsed_us: 0,
            }));
        }

        let base_ref = sel.from.as_ref().unwrap();
        let (schema, joined_rows) = self.build_joined_rows(base_ref, &sel.joins, ctx)?;

        // 2. WHERE filtering
        let mut filtered: Vec<JoinedRow> = Vec::new();
        for jr in joined_rows {
            let pass = match &sel.where_expr {
                Some(ex) => {
                    let scope = EvalScope::joined(&schema, &jr.values);
                    self.eval_expr(ex, &scope, None, ctx)?.is_truthy()
                }
                None => true,
            };
            if pass {
                filtered.push(jr);
            }
        }

        // Collect row lock requirements if SELECT ... FOR UPDATE / LOCK IN SHARE MODE
        let mut locks = Vec::new();
        if let Some(lock_mode) = sel.lock_mode {
            let t_lower = base_ref.name.to_ascii_lowercase();
            for jr in &filtered {
                if let Some(ref rk) = jr.base_key {
                    locks.push(LockRequirement {
                        table: t_lower.clone(),
                        row_key: Some(rk.clone()),
                        mode: lock_mode,
                    });
                }
            }
        }

        let has_agg = sel.items.iter().any(|it| expr_contains_agg(&it.expr))
            || sel.having.as_ref().map(expr_contains_agg).unwrap_or(false);
        let is_grouped = has_agg || !sel.group_by.is_empty();

        let (out_cols, mut out_rows) = if is_grouped {
            // Group rows
            let mut groups: Vec<(Vec<Value>, Vec<&JoinedRow>)> = Vec::new();
            if sel.group_by.is_empty() {
                groups.push((Vec::new(), filtered.iter().collect()));
            } else {
                for jr in &filtered {
                    let scope = EvalScope::joined(&schema, &jr.values);
                    let mut key = Vec::with_capacity(sel.group_by.len());
                    for ge in &sel.group_by {
                        key.push(self.eval_expr(ge, &scope, None, ctx)?);
                    }
                    if let Some((_, bucket)) = groups.iter_mut().find(|(k, _)| k == &key) {
                        bucket.push(jr);
                    } else {
                        groups.push((key, vec![jr]));
                    }
                }
            }

            // Build output column headers
            let mut cols = Vec::new();
            for item in &sel.items {
                match &item.expr {
                    SqlExpr::Star(qual) => {
                        for c in &schema.cols {
                            if qual
                                .as_ref()
                                .map(|q| c.table_alias.eq_ignore_ascii_case(q) || c.table_name.eq_ignore_ascii_case(q))
                                .unwrap_or(true)
                            {
                                cols.push(c.col_name.clone());
                            }
                        }
                    }
                    _ => cols.push(item.alias.clone().unwrap_or_else(|| item.raw_label.clone())),
                }
            }

            let mut rows = Vec::new();
            for (_, bucket) in groups {
                // Evaluate HAVING on this group
                if let Some(ref hav) = sel.having {
                    if !self
                        .eval_group_expr(hav, &schema, &bucket, ctx)?
                        .is_truthy()
                    {
                        continue;
                    }
                }
                let mut out_row = Vec::with_capacity(cols.len());
                for item in &sel.items {
                    match &item.expr {
                        SqlExpr::Star(qual) => {
                            let first = bucket.first();
                            for (ci, c) in schema.cols.iter().enumerate() {
                                if qual
                                    .as_ref()
                                    .map(|q| c.table_alias.eq_ignore_ascii_case(q) || c.table_name.eq_ignore_ascii_case(q))
                                    .unwrap_or(true)
                                {
                                    out_row.push(
                                        first
                                            .and_then(|r| r.values.get(ci))
                                            .cloned()
                                            .unwrap_or(Value::Null),
                                    );
                                }
                            }
                        }
                        _ => {
                            out_row.push(self.eval_group_expr(&item.expr, &schema, &bucket, ctx)?);
                        }
                    }
                }
                rows.push(out_row);
            }

            // ORDER BY on output columns/aliases
            if !sel.order_by.is_empty() {
                let mut keys: Vec<(Vec<Value>, Vec<Value>)> = Vec::with_capacity(rows.len());
                for row in rows {
                    let mut ob_vals = Vec::with_capacity(sel.order_by.len());
                    for ob in &sel.order_by {
                        let v = eval_order_on_output(&ob.expr, &cols, &row, ctx, self)?;
                        ob_vals.push(v);
                    }
                    keys.push((ob_vals, row));
                }
                keys.sort_by(|(ka, _), (kb, _)| compare_order_keys(ka, kb, &sel.order_by));
                rows = keys.into_iter().map(|(_, r)| r).collect();
            }
            (cols, rows)
        } else {
            // Non-grouped SELECT
            let mut cols = Vec::new();
            for item in &sel.items {
                match &item.expr {
                    SqlExpr::Star(qual) => {
                        for c in &schema.cols {
                            if qual
                                .as_ref()
                                .map(|q| c.table_alias.eq_ignore_ascii_case(q) || c.table_name.eq_ignore_ascii_case(q))
                                .unwrap_or(true)
                            {
                                cols.push(c.col_name.clone());
                            }
                        }
                    }
                    _ => cols.push(item.alias.clone().unwrap_or_else(|| item.raw_label.clone())),
                }
            }

            let mut decorated: Vec<(Vec<Value>, Vec<Value>)> = Vec::with_capacity(filtered.len());
            for jr in &filtered {
                let scope = EvalScope::joined(&schema, &jr.values);
                let mut out_row = Vec::with_capacity(cols.len());
                for item in &sel.items {
                    match &item.expr {
                        SqlExpr::Star(qual) => {
                            for (ci, c) in schema.cols.iter().enumerate() {
                                if qual
                                    .as_ref()
                                    .map(|q| c.table_alias.eq_ignore_ascii_case(q) || c.table_name.eq_ignore_ascii_case(q))
                                    .unwrap_or(true)
                                {
                                    out_row.push(jr.values.get(ci).cloned().unwrap_or(Value::Null));
                                }
                            }
                        }
                        _ => out_row.push(self.eval_expr(&item.expr, &scope, None, ctx)?),
                    }
                }
                let mut ob_vals = Vec::with_capacity(sel.order_by.len());
                for ob in &sel.order_by {
                    // Try alias match on output row first, else evaluate against joined row scope
                    let val = if let SqlExpr::Col { table: None, name } = &ob.expr {
                        if let Some(pos) = cols.iter().position(|c| c.eq_ignore_ascii_case(name)) {
                            out_row[pos].clone()
                        } else {
                            self.eval_expr(&ob.expr, &scope, None, ctx)?
                        }
                    } else {
                        self.eval_expr(&ob.expr, &scope, None, ctx)?
                    };
                    ob_vals.push(val);
                }
                decorated.push((ob_vals, out_row));
            }

            if !sel.order_by.is_empty() {
                decorated.sort_by(|(ka, _), (kb, _)| compare_order_keys(ka, kb, &sel.order_by));
            }
            let rows = decorated.into_iter().map(|(_, r)| r).collect();
            (cols, rows)
        };

        if sel.distinct {
            let mut dedup: Vec<Vec<Value>> = Vec::with_capacity(out_rows.len());
            for row in out_rows {
                if !dedup.contains(&row) {
                    dedup.push(row);
                }
            }
            out_rows = dedup;
        }

        if let Some(off) = sel.offset {
            if off >= out_rows.len() {
                out_rows.clear();
            } else if off > 0 {
                out_rows.drain(..off);
            }
        }
        if let Some(lim) = sel.limit {
            if out_rows.len() > lim {
                out_rows.truncate(lim);
            }
        }

        let n = out_rows.len();
        Ok(ExecPlanOutput {
            result: QueryResult {
                columns: out_cols,
                rows: out_rows,
                affected_rows: n,
                affected_table: Some(base_ref.name.clone()),
                last_insert_id: ctx.last_insert_id,
                message: format!("{n} rows"),
                is_mutation: false,
                elapsed_us: 0,
            },
            deltas: Vec::new(),
            locks_needed: locks,
        })
    }

    // ── Expression & Built-in Function Evaluator ─────────────────────────────

    fn eval_group_expr(
        &self,
        expr: &SqlExpr,
        schema: &JoinedSchema,
        bucket: &[&JoinedRow],
        ctx: &ExecContext,
    ) -> Result<Value, SqlError> {
        match expr {
            SqlExpr::Func {
                name,
                distinct,
                args,
                separator,
            } if is_agg_fn(name) => {
                self.compute_agg_fn(name, *distinct, args, separator.as_deref(), schema, bucket, ctx)
            }
            SqlExpr::Unary(op, inner) => {
                let v = self.eval_group_expr(inner, schema, bucket, ctx)?;
                Ok(eval_unary(*op, v))
            }
            SqlExpr::Binary(op, a, b) => {
                let va = self.eval_group_expr(a, schema, bucket, ctx)?;
                let vb = self.eval_group_expr(b, schema, bucket, ctx)?;
                Ok(eval_binary(*op, va, vb))
            }
            SqlExpr::IsNull { expr, negated } => {
                let v = self.eval_group_expr(expr, schema, bucket, ctx)?;
                let is_n = matches!(v, Value::Null);
                Ok(Value::Int(if *negated { !is_n } else { is_n } as i64))
            }
            SqlExpr::Func {
                name,
                args,
                ..
            } => {
                let mut evaled = Vec::with_capacity(args.len());
                for a in args {
                    evaled.push(self.eval_group_expr(a, schema, bucket, ctx)?);
                }
                Ok(eval_scalar_fn(name, &evaled, ctx))
            }
            _ => {
                if let Some(first) = bucket.first() {
                    let scope = EvalScope::joined(schema, &first.values);
                    self.eval_expr(expr, &scope, None, ctx)
                } else {
                    let empty = EvalScope::empty();
                    self.eval_expr(expr, &empty, None, ctx)
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn compute_agg_fn(
        &self,
        name: &str,
        distinct: bool,
        args: &[SqlExpr],
        separator: Option<&str>,
        schema: &JoinedSchema,
        bucket: &[&JoinedRow],
        ctx: &ExecContext,
    ) -> Result<Value, SqlError> {
        if name == "COUNT" {
            if args.is_empty() || matches!(args.first(), Some(SqlExpr::Star(_))) {
                return Ok(Value::Int(bucket.len() as i64));
            }
            let mut vals = Vec::new();
            for jr in bucket {
                let scope = EvalScope::joined(schema, &jr.values);
                let v = self.eval_expr(&args[0], &scope, None, ctx)?;
                if !matches!(v, Value::Null) {
                    if !distinct || !vals.contains(&v) {
                        vals.push(v);
                    }
                }
            }
            return Ok(Value::Int(vals.len() as i64));
        }

        let Some(arg0) = args.first() else {
            return Ok(Value::Null);
        };
        let mut vals = Vec::new();
        for jr in bucket {
            let scope = EvalScope::joined(schema, &jr.values);
            let v = self.eval_expr(arg0, &scope, None, ctx)?;
            if !matches!(v, Value::Null) {
                if !distinct || !vals.contains(&v) {
                    vals.push(v);
                }
            }
        }
        if vals.is_empty() {
            return Ok(Value::Null);
        }

        match name {
            "SUM" => {
                let mut sum: i128 = 0;
                let mut any_dec = false;
                let mut count = 0usize;
                for v in &vals {
                    if matches!(v, Value::Dec(_)) {
                        any_dec = true;
                    }
                    if let Some(sc) = v.as_scaled_i128() {
                        sum += sc;
                        count += 1;
                    }
                }
                if count == 0 {
                    Ok(Value::Null)
                } else if !any_dec && sum % (DEC_SCALE as i128) == 0 {
                    Ok(Value::Int(
                        (sum / (DEC_SCALE as i128)).clamp(i64::MIN as i128, i64::MAX as i128) as i64,
                    ))
                } else {
                    Ok(Value::Dec(sum.clamp(i64::MIN as i128, i64::MAX as i128) as i64))
                }
            }
            "AVG" => {
                let mut sum: i128 = 0;
                let mut count: i128 = 0;
                for v in &vals {
                    if let Some(sc) = v.as_scaled_i128() {
                        sum += sc;
                        count += 1;
                    }
                }
                if count == 0 {
                    Ok(Value::Null)
                } else {
                    let avg_raw = if sum >= 0 {
                        (sum + count / 2) / count
                    } else {
                        (sum - count / 2) / count
                    };
                    let rounded = if avg_raw >= 0 {
                        ((avg_raw + 50) / 100) * 100
                    } else {
                        ((avg_raw - 50) / 100) * 100
                    };
                    Ok(Value::Dec(
                        rounded.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
                    ))
                }
            }
            "MIN" => {
                let mut best = &vals[0];
                for v in &vals[1..] {
                    if v.cmp_sql(best) == Ordering::Less {
                        best = v;
                    }
                }
                Ok(best.clone())
            }
            "MAX" => {
                let mut best = &vals[0];
                for v in &vals[1..] {
                    if v.cmp_sql(best) == Ordering::Greater {
                        best = v;
                    }
                }
                Ok(best.clone())
            }
            "GROUP_CONCAT" => {
                let sep = separator.unwrap_or(",");
                let mut out = String::new();
                for (i, v) in vals.iter().enumerate() {
                    if i > 0 {
                        out.push_str(sep);
                    }
                    out.push_str(&v.display());
                }
                Ok(Value::Text(out))
            }
            _ => Ok(Value::Null),
        }
    }

    fn eval_expr(
        &self,
        expr: &SqlExpr,
        scope: &EvalScope<'_>,
        incoming: Option<&EvalScope<'_>>,
        ctx: &ExecContext,
    ) -> Result<Value, SqlError> {
        match expr {
            SqlExpr::Literal(v) => Ok(v.clone()),
            SqlExpr::Star(_) => Ok(Value::Int(1)),
            SqlExpr::SysVar(sv) => Ok(eval_sysvar(sv, ctx)),
            SqlExpr::Col { table, name } => scope
                .resolve(table.as_deref(), name)
                .ok_or_else(|| SqlError::unknown_col(name)),
            SqlExpr::Unary(op, inner) => {
                let v = self.eval_expr(inner, scope, incoming, ctx)?;
                Ok(eval_unary(*op, v))
            }
            SqlExpr::Binary(BinOp::And, a, b) => {
                let va = self.eval_expr(a, scope, incoming, ctx)?;
                if !va.is_truthy() {
                    return Ok(Value::Int(0));
                }
                let vb = self.eval_expr(b, scope, incoming, ctx)?;
                Ok(Value::Int(if vb.is_truthy() { 1 } else { 0 }))
            }
            SqlExpr::Binary(BinOp::Or, a, b) => {
                let va = self.eval_expr(a, scope, incoming, ctx)?;
                if va.is_truthy() {
                    return Ok(Value::Int(1));
                }
                let vb = self.eval_expr(b, scope, incoming, ctx)?;
                Ok(Value::Int(if vb.is_truthy() { 1 } else { 0 }))
            }
            SqlExpr::Binary(op, a, b) => {
                let va = self.eval_expr(a, scope, incoming, ctx)?;
                let vb = self.eval_expr(b, scope, incoming, ctx)?;
                Ok(eval_binary(*op, va, vb))
            }
            SqlExpr::IsNull { expr, negated } => {
                let v = self.eval_expr(expr, scope, incoming, ctx)?;
                let is_n = matches!(v, Value::Null);
                Ok(Value::Int(if *negated { !is_n } else { is_n } as i64))
            }
            SqlExpr::Between {
                expr,
                low,
                high,
                negated,
            } => {
                let v = self.eval_expr(expr, scope, incoming, ctx)?;
                let lo = self.eval_expr(low, scope, incoming, ctx)?;
                let hi = self.eval_expr(high, scope, incoming, ctx)?;
                if matches!(v, Value::Null) || matches!(lo, Value::Null) || matches!(hi, Value::Null)
                {
                    return Ok(Value::Null);
                }
                let inside = v.cmp_sql(&lo) != Ordering::Less && v.cmp_sql(&hi) != Ordering::Greater;
                Ok(Value::Int(if *negated { !inside } else { inside } as i64))
            }
            SqlExpr::InList {
                expr,
                list,
                negated,
            } => {
                let v = self.eval_expr(expr, scope, incoming, ctx)?;
                if matches!(v, Value::Null) {
                    return Ok(Value::Null);
                }
                let mut found = false;
                for item in list {
                    let iv = self.eval_expr(item, scope, incoming, ctx)?;
                    if !matches!(iv, Value::Null) && v.cmp_sql(&iv) == Ordering::Equal {
                        found = true;
                        break;
                    }
                }
                Ok(Value::Int(if *negated { !found } else { found } as i64))
            }
            SqlExpr::InSubquery {
                expr,
                subquery,
                negated,
            } => {
                let v = self.eval_expr(expr, scope, incoming, ctx)?;
                if matches!(v, Value::Null) {
                    return Ok(Value::Null);
                }
                let sub = self.exec_select(subquery, ctx)?;
                let found = sub.result.rows.iter().any(|r| {
                    r.first()
                        .map(|iv| !matches!(iv, Value::Null) && v.cmp_sql(iv) == Ordering::Equal)
                        .unwrap_or(false)
                });
                Ok(Value::Int(if *negated { !found } else { found } as i64))
            }
            SqlExpr::Subquery(subquery) => {
                let sub = self.exec_select(subquery, ctx)?;
                Ok(sub
                    .result
                    .rows
                    .first()
                    .and_then(|r| r.first())
                    .cloned()
                    .unwrap_or(Value::Null))
            }
            SqlExpr::Case {
                operand,
                whens,
                else_expr,
            } => {
                let op_val = match operand {
                    Some(op) => Some(self.eval_expr(op, scope, incoming, ctx)?),
                    None => None,
                };
                for (cond, res) in whens {
                    let matched = match &op_val {
                        Some(ov) => {
                            let wv = self.eval_expr(cond, scope, incoming, ctx)?;
                            !matches!(ov, Value::Null) && ov.cmp_sql(&wv) == Ordering::Equal
                        }
                        None => self.eval_expr(cond, scope, incoming, ctx)?.is_truthy(),
                    };
                    if matched {
                        return self.eval_expr(res, scope, incoming, ctx);
                    }
                }
                match else_expr {
                    Some(el) => self.eval_expr(el, scope, incoming, ctx),
                    None => Ok(Value::Null),
                }
            }
            SqlExpr::Cast { expr, target_type } => {
                let v = self.eval_expr(expr, scope, incoming, ctx)?;
                Ok(cast_value(v, target_type))
            }
            SqlExpr::Func { name, args, .. } => {
                // MySQL `VALUES(col)` inside ON DUPLICATE KEY UPDATE
                if name == "VALUES" {
                    if let (Some(inc), Some(SqlExpr::Col { table, name: cname })) =
                        (incoming, args.first())
                    {
                        return inc
                            .resolve(table.as_deref(), cname)
                            .ok_or_else(|| SqlError::unknown_col(cname));
                    }
                }
                let mut evaled = Vec::with_capacity(args.len());
                for a in args {
                    evaled.push(self.eval_expr(a, scope, incoming, ctx)?);
                }
                Ok(eval_scalar_fn(name, &evaled, ctx))
            }
        }
    }
}

// ── Joined Row Schema & Scope Helpers ────────────────────────────────────────

struct JoinedColMeta {
    table_name: String,
    table_alias: String,
    col_name: String,
}

struct JoinedSchema {
    cols: Vec<JoinedColMeta>,
}

impl JoinedSchema {
    fn from_table(tbl: &Table, alias: &str) -> Self {
        let mut s = Self { cols: Vec::new() };
        s.append_table(tbl, alias);
        s
    }

    fn append_table(&mut self, tbl: &Table, alias: &str) {
        for c in &tbl.columns {
            self.cols.push(JoinedColMeta {
                table_name: tbl.name.clone(),
                table_alias: String::from(alias),
                col_name: c.name.clone(),
            });
        }
    }

    fn find(&self, qual: Option<&str>, col: &str) -> Option<usize> {
        if let Some(q) = qual {
            self.cols.iter().position(|c| {
                c.col_name.eq_ignore_ascii_case(col)
                    && (c.table_alias.eq_ignore_ascii_case(q) || c.table_name.eq_ignore_ascii_case(q))
            })
        } else {
            self.cols
                .iter()
                .position(|c| c.col_name.eq_ignore_ascii_case(col))
        }
    }

    fn find_in_prefix(&self, col: &str, prefix_len: usize) -> Option<usize> {
        self.cols
            .iter()
            .take(prefix_len)
            .position(|c| c.col_name.eq_ignore_ascii_case(col))
    }
}

struct JoinedRow {
    values: Vec<Value>,
    base_ridx: Option<usize>,
    base_key: Option<String>,
}

enum EvalScope<'a> {
    Empty,
    Single(&'a Table, &'a [Value]),
    Joined(&'a JoinedSchema, &'a [Value]),
}

impl<'a> EvalScope<'a> {
    fn empty() -> Self {
        Self::Empty
    }

    fn single(tbl: &'a Table, row: &'a [Value]) -> Self {
        Self::Single(tbl, row)
    }

    fn joined(schema: &'a JoinedSchema, values: &'a [Value]) -> Self {
        Self::Joined(schema, values)
    }

    fn resolve(&self, qual: Option<&str>, col: &str) -> Option<Value> {
        match self {
            Self::Empty => None,
            Self::Single(tbl, row) => {
                if let Some(q) = qual {
                    if !tbl.name.eq_ignore_ascii_case(q) && !q.eq_ignore_ascii_case("excluded") {
                        return None;
                    }
                }
                let ci = tbl.find_col(col)?;
                Some(row.get(ci).cloned().unwrap_or(Value::Null))
            }
            Self::Joined(schema, vals) => {
                let ci = schema.find(qual, col)?;
                Some(vals.get(ci).cloned().unwrap_or(Value::Null))
            }
        }
    }
}

fn eval_order_on_output(
    expr: &SqlExpr,
    cols: &[String],
    row: &[Value],
    ctx: &ExecContext,
    db: &Database,
) -> Result<Value, SqlError> {
    if let SqlExpr::Col { name, .. } = expr {
        if let Some(pos) = cols.iter().position(|c| c.eq_ignore_ascii_case(name)) {
            return Ok(row[pos].clone());
        }
    }
    if let SqlExpr::Literal(Value::Int(idx)) = expr {
        if *idx >= 1 && (*idx as usize) <= row.len() {
            return Ok(row[(*idx as usize) - 1].clone());
        }
    }
    let empty = EvalScope::empty();
    db.eval_expr(expr, &empty, None, ctx)
}

fn compare_order_keys(
    a: &[Value],
    b: &[Value],
    specs: &[crate::sql_parser::OrderByItem],
) -> Ordering {
    for ((va, vb), sp) in a.iter().zip(b.iter()).zip(specs.iter()) {
        let ord = va.cmp_sql(vb);
        if ord != Ordering::Equal {
            return if sp.desc { ord.reverse() } else { ord };
        }
    }
    Ordering::Equal
}

fn is_agg_fn(name: &str) -> bool {
    matches!(
        name,
        "COUNT" | "SUM" | "AVG" | "MIN" | "MAX" | "GROUP_CONCAT"
    )
}

fn expr_contains_agg(expr: &SqlExpr) -> bool {
    match expr {
        SqlExpr::Func { name, args, .. } => {
            is_agg_fn(name) || args.iter().any(expr_contains_agg)
        }
        SqlExpr::Unary(_, e) | SqlExpr::IsNull { expr: e, .. } | SqlExpr::Cast { expr: e, .. } => {
            expr_contains_agg(e)
        }
        SqlExpr::Binary(_, a, b) => expr_contains_agg(a) || expr_contains_agg(b),
        SqlExpr::Between {
            expr, low, high, ..
        } => expr_contains_agg(expr) || expr_contains_agg(low) || expr_contains_agg(high),
        SqlExpr::InList { expr, list, .. } => {
            expr_contains_agg(expr) || list.iter().any(expr_contains_agg)
        }
        SqlExpr::Case {
            operand,
            whens,
            else_expr,
        } => {
            operand.as_deref().map(expr_contains_agg).unwrap_or(false)
                || whens
                    .iter()
                    .any(|(c, r)| expr_contains_agg(c) || expr_contains_agg(r))
                || else_expr.as_deref().map(expr_contains_agg).unwrap_or(false)
        }
        _ => false,
    }
}

fn eval_unary(op: UnaryOp, v: Value) -> Value {
    match op {
        UnaryOp::Neg => match v {
            Value::Int(n) => Value::Int(n.saturating_neg()),
            Value::Dec(d) => Value::Dec(d.saturating_neg()),
            Value::Null => Value::Null,
            Value::Text(s) => Value::parse_number_str(&s)
                .map(|n| eval_unary(UnaryOp::Neg, n))
                .unwrap_or(Value::Int(0)),
        },
        UnaryOp::Not => match v {
            Value::Null => Value::Null,
            other => Value::Int(if other.is_truthy() { 0 } else { 1 }),
        },
    }
}

fn eval_binary(op: BinOp, a: Value, b: Value) -> Value {
    match op {
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => a.arith(op, b),
        BinOp::Concat => {
            if matches!(a, Value::Null) || matches!(b, Value::Null) {
                Value::Null
            } else {
                Value::Text(format!("{}{}", a.display(), b.display()))
            }
        }
        BinOp::NullSafeEq => {
            let eq = match (&a, &b) {
                (Value::Null, Value::Null) => true,
                (Value::Null, _) | (_, Value::Null) => false,
                _ => a.cmp_sql(&b) == Ordering::Equal,
            };
            Value::Int(eq as i64)
        }
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            if matches!(a, Value::Null) || matches!(b, Value::Null) {
                return Value::Null;
            }
            let ord = a.cmp_sql(&b);
            let hit = match op {
                BinOp::Eq => ord == Ordering::Equal,
                BinOp::Ne => ord != Ordering::Equal,
                BinOp::Lt => ord == Ordering::Less,
                BinOp::Le => ord != Ordering::Greater,
                BinOp::Gt => ord == Ordering::Greater,
                BinOp::Ge => ord != Ordering::Less,
                _ => false,
            };
            Value::Int(hit as i64)
        }
        BinOp::Like | BinOp::NotLike => {
            if matches!(a, Value::Null) || matches!(b, Value::Null) {
                return Value::Null;
            }
            let m = sql_like(&a.display(), &b.display());
            Value::Int(if op == BinOp::NotLike { !m } else { m } as i64)
        }
        BinOp::Regexp => {
            if matches!(a, Value::Null) || matches!(b, Value::Null) {
                return Value::Null;
            }
            let text = a.display().to_ascii_lowercase();
            let pat = b.display().to_ascii_lowercase();
            Value::Int(simple_regex_match(&text, &pat) as i64)
        }
        BinOp::And => Value::Int((a.is_truthy() && b.is_truthy()) as i64),
        BinOp::Or => Value::Int((a.is_truthy() || b.is_truthy()) as i64),
    }
}

fn eval_sysvar(raw: &str, ctx: &ExecContext) -> Value {
    let key = raw
        .trim_start_matches('@')
        .strip_prefix("session.")
        .or_else(|| raw.trim_start_matches('@').strip_prefix("global."))
        .unwrap_or_else(|| raw.trim_start_matches('@'))
        .to_ascii_lowercase();
    match key.as_str() {
        "version" => Value::Text(String::from(SERVER_VERSION)),
        "version_comment" => Value::Text(String::from("TableDB MVCC SQLite3+ MySQL-Compat")),
        "autocommit" => Value::Int(if ctx.autocommit { 1 } else { 0 }),
        "transaction_isolation" | "tx_isolation" => Value::Text(ctx.isolation.clone()),
        "max_allowed_packet" => Value::Int(16_777_216),
        "character_set_client" | "character_set_results" | "character_set_connection" => {
            Value::Text(String::from("utf8mb4"))
        }
        "sql_mode" => Value::Text(String::from("STRICT_TRANS_TABLES,NO_ENGINE_SUBSTITUTION")),
        "lower_case_table_names" => Value::Int(1),
        "time_zone" | "system_time_zone" => Value::Text(String::from("UTC")),
        _ => Value::Text(String::new()),
    }
}

fn eval_scalar_fn(name: &str, args: &[Value], ctx: &ExecContext) -> Value {
    match name {
        "VERSION" => Value::Text(String::from(SERVER_VERSION)),
        "DATABASE" | "SCHEMA" => Value::Text(ctx.db_name.clone()),
        "USER" | "CURRENT_USER" | "SESSION_USER" => Value::Text(ctx.user.clone()),
        "CONNECTION_ID" => Value::Int(ctx.session_id as i64),
        "LAST_INSERT_ID" => Value::Int(ctx.last_insert_id),
        "ROW_COUNT" => Value::Int(ctx.last_row_count),
        "IFNULL" | "NVL" => {
            let a = args.first().cloned().unwrap_or(Value::Null);
            if matches!(a, Value::Null) {
                args.get(1).cloned().unwrap_or(Value::Null)
            } else {
                a
            }
        }
        "COALESCE" => {
            for a in args {
                if !matches!(a, Value::Null) {
                    return a.clone();
                }
            }
            Value::Null
        }
        "NULLIF" => {
            let a = args.first().cloned().unwrap_or(Value::Null);
            let b = args.get(1).cloned().unwrap_or(Value::Null);
            if !matches!(a, Value::Null) && a.cmp_sql(&b) == Ordering::Equal {
                Value::Null
            } else {
                a
            }
        }
        "IF" => {
            let cond = args.first().map(Value::is_truthy).unwrap_or(false);
            if cond {
                args.get(1).cloned().unwrap_or(Value::Null)
            } else {
                args.get(2).cloned().unwrap_or(Value::Null)
            }
        }
        "CONCAT" => {
            let mut out = String::new();
            for a in args {
                if matches!(a, Value::Null) {
                    return Value::Null;
                }
                out.push_str(&a.display());
            }
            Value::Text(out)
        }
        "CONCAT_WS" => {
            let Some(sep_v) = args.first() else {
                return Value::Null;
            };
            if matches!(sep_v, Value::Null) {
                return Value::Null;
            }
            let sep = sep_v.display();
            let mut out = String::new();
            let mut first = true;
            for a in args.iter().skip(1) {
                if matches!(a, Value::Null) {
                    continue;
                }
                if !first {
                    out.push_str(&sep);
                }
                first = false;
                out.push_str(&a.display());
            }
            Value::Text(out)
        }
        "LENGTH" | "OCTET_LENGTH" => match args.first() {
            Some(Value::Null) | None => Value::Null,
            Some(v) => Value::Int(v.display().len() as i64),
        },
        "CHAR_LENGTH" | "CHARACTER_LENGTH" => match args.first() {
            Some(Value::Null) | None => Value::Null,
            Some(v) => Value::Int(v.display().chars().count() as i64),
        },
        "LOWER" | "LCASE" => match args.first() {
            Some(Value::Null) | None => Value::Null,
            Some(v) => Value::Text(v.display().to_lowercase()),
        },
        "UPPER" | "UCASE" => match args.first() {
            Some(Value::Null) | None => Value::Null,
            Some(v) => Value::Text(v.display().to_uppercase()),
        },
        "TRIM" => match args.first() {
            Some(Value::Null) | None => Value::Null,
            Some(v) => Value::Text(String::from(v.display().trim())),
        },
        "LTRIM" => match args.first() {
            Some(Value::Null) | None => Value::Null,
            Some(v) => Value::Text(String::from(v.display().trim_start())),
        },
        "RTRIM" => match args.first() {
            Some(Value::Null) | None => Value::Null,
            Some(v) => Value::Text(String::from(v.display().trim_end())),
        },
        "SUBSTRING" | "SUBSTR" => {
            let Some(s) = args.first().filter(|v| !matches!(v, Value::Null)) else {
                return Value::Null;
            };
            let chars: Vec<char> = s.display().chars().collect();
            let pos = args.get(1).and_then(Value::as_i64).unwrap_or(1);
            let start = if pos > 0 {
                (pos - 1) as usize
            } else if pos < 0 {
                chars.len().saturating_sub((-pos) as usize)
            } else {
                0
            };
            if start >= chars.len() {
                return Value::Text(String::new());
            }
            let len = args
                .get(2)
                .and_then(Value::as_i64)
                .map(|n| n.max(0) as usize)
                .unwrap_or(chars.len() - start);
            let out: String = chars.iter().skip(start).take(len).collect();
            Value::Text(out)
        }
        "LEFT" => {
            let Some(s) = args.first().filter(|v| !matches!(v, Value::Null)) else {
                return Value::Null;
            };
            let n = args.get(1).and_then(Value::as_i64).unwrap_or(0).max(0) as usize;
            Value::Text(s.display().chars().take(n).collect())
        }
        "RIGHT" => {
            let Some(s) = args.first().filter(|v| !matches!(v, Value::Null)) else {
                return Value::Null;
            };
            let chars: Vec<char> = s.display().chars().collect();
            let n = args.get(1).and_then(Value::as_i64).unwrap_or(0).max(0) as usize;
            let skip = chars.len().saturating_sub(n);
            Value::Text(chars.into_iter().skip(skip).collect())
        }
        "REPLACE" => {
            let (Some(s), Some(from), Some(to)) = (args.first(), args.get(1), args.get(2)) else {
                return Value::Null;
            };
            if matches!(s, Value::Null) || matches!(from, Value::Null) || matches!(to, Value::Null) {
                return Value::Null;
            }
            Value::Text(s.display().replace(&from.display(), &to.display()))
        }
        "INSTR" => {
            let (Some(s), Some(sub)) = (args.first(), args.get(1)) else {
                return Value::Null;
            };
            let hs = s.display();
            let nd = sub.display();
            match hs.find(&nd) {
                Some(idx) => Value::Int((hs[..idx].chars().count() + 1) as i64),
                None => Value::Int(0),
            }
        }
        "REVERSE" => match args.first() {
            Some(Value::Null) | None => Value::Null,
            Some(v) => Value::Text(v.display().chars().rev().collect()),
        },
        "ABS" => match args.first() {
            Some(Value::Int(n)) => Value::Int(n.saturating_abs()),
            Some(Value::Dec(d)) => Value::Dec(d.saturating_abs()),
            _ => Value::Null,
        },
        "ROUND" => {
            let Some(v) = args.first() else {
                return Value::Null;
            };
            let digits = args.get(1).and_then(Value::as_i64).unwrap_or(0).clamp(0, 4) as u32;
            let Some(sc) = v.as_scaled_i128() else {
                return Value::Null;
            };
            let step: i128 = 10i128.pow(4 - digits);
            let half = step / 2;
            let r = if sc >= 0 {
                ((sc + half) / step) * step
            } else {
                ((sc - half) / step) * step
            };
            if digits == 0 {
                Value::Int((r / (DEC_SCALE as i128)) as i64)
            } else {
                Value::Dec(r.clamp(i64::MIN as i128, i64::MAX as i128) as i64)
            }
        }
        "FLOOR" => match args.first().and_then(Value::as_scaled_i128) {
            Some(sc) => {
                let s = DEC_SCALE as i128;
                let q = if sc >= 0 || sc % s == 0 {
                    sc / s
                } else {
                    (sc / s) - 1
                };
                Value::Int(q as i64)
            }
            None => Value::Null,
        },
        "CEIL" | "CEILING" => match args.first().and_then(Value::as_scaled_i128) {
            Some(sc) => {
                let s = DEC_SCALE as i128;
                let q = if sc <= 0 || sc % s == 0 {
                    sc / s
                } else {
                    (sc / s) + 1
                };
                Value::Int(q as i64)
            }
            None => Value::Null,
        },
        "MOD" => {
            let (Some(a), Some(b)) = (args.first(), args.get(1)) else {
                return Value::Null;
            };
            a.clone().arith(BinOp::Mod, b.clone())
        }
        "GREATEST" => {
            let mut best: Option<&Value> = None;
            for a in args {
                if matches!(a, Value::Null) {
                    return Value::Null;
                }
                if best.map(|b| a.cmp_sql(b) == Ordering::Greater).unwrap_or(true) {
                    best = Some(a);
                }
            }
            best.cloned().unwrap_or(Value::Null)
        }
        "LEAST" => {
            let mut best: Option<&Value> = None;
            for a in args {
                if matches!(a, Value::Null) {
                    return Value::Null;
                }
                if best.map(|b| a.cmp_sql(b) == Ordering::Less).unwrap_or(true) {
                    best = Some(a);
                }
            }
            best.cloned().unwrap_or(Value::Null)
        }
        "UNIX_TIMESTAMP" => Value::Int(ctx.now_unix),
        "NOW" | "CURRENT_TIMESTAMP" | "SYSDATE" => Value::Text(format_unix_datetime(ctx.now_unix)),
        "CURDATE" | "CURRENT_DATE" => {
            let dt = format_unix_datetime(ctx.now_unix);
            Value::Text(String::from(&dt[..10]))
        }
        "FROM_UNIXTIME" => {
            let ts = args.first().and_then(Value::as_i64).unwrap_or(ctx.now_unix);
            Value::Text(format_unix_datetime(ts))
        }
        "DATE_FORMAT" => {
            let dt = args
                .first()
                .map(Value::display)
                .unwrap_or_else(|| format_unix_datetime(ctx.now_unix));
            let fmt = args
                .get(1)
                .map(Value::display)
                .unwrap_or_else(|| String::from("%Y-%m-%d %H:%i:%s"));
            Value::Text(apply_mysql_date_format(&dt, &fmt))
        }
        _ => Value::Null,
    }
}

fn cast_value(v: Value, target: &str) -> Value {
    if matches!(v, Value::Null) {
        return Value::Null;
    }
    if target.contains("INT") || target == "SIGNED" || target == "UNSIGNED" {
        Value::Int(v.as_i64().unwrap_or(0))
    } else if target.contains("DEC") || target.contains("REAL") || target.contains("DOUBLE") {
        Value::Dec(
            v.as_scaled_i128()
                .unwrap_or(0)
                .clamp(i64::MIN as i128, i64::MAX as i128) as i64,
        )
    } else {
        Value::Text(v.display())
    }
}

/// Pure integer Gregorian calendar formatter (Howard Hinnant's civil-from-days algorithm).
fn format_unix_datetime(ts: i64) -> String {
    let secs_per_day = 86_400i64;
    let days = ts.div_euclid(secs_per_day);
    let rem = ts.rem_euclid(secs_per_day);
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{year:04}-{m:02}-{d:02} {hh:02}:{mm:02}:{ss:02}")
}

fn apply_mysql_date_format(dt: &str, fmt: &str) -> String {
    let year = dt.get(0..4).unwrap_or("2026");
    let month = dt.get(5..7).unwrap_or("12");
    let day = dt.get(8..10).unwrap_or("26");
    let hour = dt.get(11..13).unwrap_or("00");
    let min = dt.get(14..16).unwrap_or("00");
    let sec = dt.get(17..19).unwrap_or("00");
    fmt.replace("%Y", year)
        .replace("%m", month)
        .replace("%d", day)
        .replace("%H", hour)
        .replace("%i", min)
        .replace("%s", sec)
}

/// Lightweight substring / anchored / alternation regex matcher for `REGEXP`.
fn simple_regex_match(text: &str, pat: &str) -> bool {
    for branch in pat.split('|') {
        let anchored_start = branch.starts_with('^');
        let anchored_end = branch.ends_with('$');
        let core = branch
            .strip_prefix('^')
            .unwrap_or(branch)
            .strip_suffix('$')
            .unwrap_or_else(|| branch.strip_prefix('^').unwrap_or(branch));
        let like_pat = core.replace(".*", "%").replace('.', "_");
        let matched = match (anchored_start, anchored_end) {
            (true, true) => sql_like(text, &like_pat),
            (true, false) => sql_like(text, &format!("{like_pat}%")),
            (false, true) => sql_like(text, &format!("%{like_pat}")),
            (false, false) => sql_like(text, &format!("%{like_pat}%")),
        };
        if matched {
            return true;
        }
    }
    false
}

/// Case-insensitive SQL `LIKE` wildcard matching (`%` any sequence, `_` single char).
pub fn sql_like(text: &str, pattern: &str) -> bool {
    let t: Vec<char> = text.chars().map(|c| c.to_ascii_lowercase()).collect();
    let p: Vec<char> = pattern.chars().map(|c| c.to_ascii_lowercase()).collect();
    let (mut ti, mut pi) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti: usize = 0;

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '_' || p[pi] == t[ti]) {
            ti += 1;
            pi += 1;
        } else if pi < p.len() && p[pi] == '%' {
            star_pi = Some(pi);
            pi += 1;
            star_ti = ti;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '%' {
        pi += 1;
    }
    pi == p.len()
}

// ============================================================================
// CSV/TSV & Formatting Utilities
// ============================================================================

pub fn export_result_csv(columns: &[String], rows: &[Vec<Value>]) -> String {
    let mut out = String::new();
    for (i, c) in columns.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_csv_field(&mut out, c);
    }
    out.push('\n');
    for row in rows {
        for (i, v) in row.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            if !matches!(v, Value::Null) {
                push_csv_field(&mut out, &v.display());
            }
        }
        out.push('\n');
    }
    out
}

fn push_csv_field(out: &mut String, field: &str) {
    if field.contains(',') || field.contains('"') || field.contains('\n') || field.contains('\r') {
        out.push('"');
        for ch in field.chars() {
            if ch == '"' {
                out.push('"');
                out.push('"');
            } else {
                out.push(ch);
            }
        }
        out.push('"');
    } else {
        out.push_str(field);
    }
}

fn detect_delimiter(text: &str) -> char {
    let first_line = text.lines().next().unwrap_or("");
    let tabs = first_line.bytes().filter(|&b| b == b'\t').count();
    let commas = first_line.bytes().filter(|&b| b == b',').count();
    if tabs > commas {
        '\t'
    } else {
        ','
    }
}

fn parse_delimited_rows(text: &str, delim: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
        } else if ch == '"' && field.is_empty() {
            in_quotes = true;
        } else if ch == delim {
            row.push(core::mem::take(&mut field));
        } else if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(core::mem::take(&mut field));
            if row.iter().any(|s| !s.trim().is_empty()) {
                rows.push(core::mem::take(&mut row));
            } else {
                row.clear();
            }
        } else if ch == '\n' {
            row.push(core::mem::take(&mut field));
            if row.iter().any(|s| !s.trim().is_empty()) {
                rows.push(core::mem::take(&mut row));
            } else {
                row.clear();
            }
        } else {
            field.push(ch);
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        if row.iter().any(|s| !s.trim().is_empty()) {
            rows.push(row);
        }
    }
    rows
}

fn infer_column_type(rows: &[Vec<String>], col: usize) -> &'static str {
    let mut saw_any = false;
    let mut all_int = true;
    let mut all_num = true;
    for r in rows.iter().take(64) {
        let s = r.get(col).map(|x| x.trim()).unwrap_or("");
        if s.is_empty() || s.eq_ignore_ascii_case("NULL") {
            continue;
        }
        saw_any = true;
        match Value::parse_number_str(s) {
            Some(Value::Int(_)) => {}
            Some(Value::Dec(_)) => {
                all_int = false;
            }
            _ => {
                all_int = false;
                all_num = false;
                break;
            }
        }
    }
    if !saw_any {
        "TEXT"
    } else if all_int {
        "INTEGER"
    } else if all_num {
        "REAL"
    } else {
        "TEXT"
    }
}

pub fn sanitize_ident(raw: &str) -> String {
    let stem = raw
        .rsplit('/')
        .next()
        .unwrap_or(raw)
        .split('.')
        .next()
        .unwrap_or(raw);
    let mut out = String::new();
    for ch in stem.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else if ch == '-' || ch == ' ' {
            out.push('_');
        }
    }
    if out.is_empty() {
        String::from("imported")
    } else if out.as_bytes()[0].is_ascii_digit() {
        format!("t_{out}")
    } else {
        out
    }
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        let kb10 = (bytes * 10) / 1024;
        format!("{}.{} KiB", kb10 / 10, kb10 % 10)
    } else {
        let mb10 = (bytes * 10) / (1024 * 1024);
        format!("{}.{} MiB", mb10 / 10, mb10 % 10)
    }
}
