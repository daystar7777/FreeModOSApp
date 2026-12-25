//! Pure `no_std + alloc` relational SQL database engine & CSV/TSV serializer for TableDB.
//!
//! Zero floating-point arithmetic: fractional values use exact fixed-point scaling (`DEC_SCALE = 10_000`)
//! so sorting, filtering, `SUM`, `AVG`, and display formatting are deterministic and safe on bare metal.
//!
//! Supported SQL subset:
//! - `CREATE TABLE [IF NOT EXISTS] name (col [TYPE] [PRIMARY KEY] [NOT NULL], ...)`
//! - `DROP TABLE [IF EXISTS] name`
//! - `INSERT INTO name [(cols...)] VALUES (vals...), (...)`
//! - `SELECT [DISTINCT] cols|*|COUNT(*)|COUNT(col)|SUM(col)|AVG(col)|MIN(col)|MAX(col)
//!    FROM table [WHERE expr] [GROUP BY col] [ORDER BY col [ASC|DESC], ...] [LIMIT n [OFFSET m]]`
//! - `UPDATE table SET col = val [, ...] [WHERE expr]`
//! - `DELETE FROM table [WHERE expr]`
//! - `SHOW TABLES` / `.tables` / `.schema [table]`

use crate::sqlite_fmt::{self, RawCellValue, SqliteInspection};
use alloc::{format, string::String, vec, vec::Vec};
use core::cmp::Ordering;

pub const DEC_SCALE: i64 = 10_000;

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

    pub fn display(&self) -> String {
        match self {
            Self::Null => String::from("NULL"),
            Self::Int(n) => format!("{n}"),
            Self::Dec(d) => format_scaled(*d),
            Self::Text(s) => s.clone(),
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
            (a, b) => a
                .display()
                .to_ascii_lowercase()
                .cmp(&b.display().to_ascii_lowercase()),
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnDef {
    pub name: String,
    pub col_type: String,
    pub primary_key: bool,
    pub not_null: bool,
}

impl ColumnDef {
    pub fn new(name: &str, col_type: &str, primary_key: bool, not_null: bool) -> Self {
        Self {
            name: String::from(name),
            col_type: String::from(col_type),
            primary_key,
            not_null,
        }
    }

    pub fn short_type(&self) -> &'static str {
        let up = self.col_type.to_ascii_uppercase();
        if up.contains("INT") {
            "INT"
        } else if up.contains("REAL") || up.contains("FLOA") || up.contains("DOUB") || up.contains("DEC") {
            "REAL"
        } else if up.contains("BLOB") {
            "BLOB"
        } else {
            "TEXT"
        }
    }

    pub fn constraints_label(&self) -> String {
        match (self.primary_key, self.not_null) {
            (true, true) => String::from("PK, NOT NULL"),
            (true, false) => String::from("PRIMARY KEY"),
            (false, true) => String::from("NOT NULL"),
            (false, false) => String::from("NULLABLE"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub name: String,
    pub columns: Vec<ColumnDef>,
    pub rows: Vec<Vec<Value>>,
    pub source_note: String,
}

impl Table {
    pub fn find_col(&self, name: &str) -> Option<usize> {
        self.columns
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(name))
    }

    pub fn create_sql(&self) -> String {
        let mut s = format!("CREATE TABLE {} (\n", self.name);
        for (i, c) in self.columns.iter().enumerate() {
            s.push_str("  ");
            s.push_str(&c.name);
            s.push(' ');
            s.push_str(&c.col_type);
            if c.primary_key {
                s.push_str(" PRIMARY KEY");
            }
            if c.not_null && !c.primary_key {
                s.push_str(" NOT NULL");
            }
            if i + 1 < self.columns.len() {
                s.push(',');
            }
            s.push('\n');
        }
        s.push_str(");");
        s
    }

    pub fn next_int_id(&self) -> i64 {
        let Some(pk_idx) = self
            .columns
            .iter()
            .position(|c| c.primary_key || c.name.eq_ignore_ascii_case("id"))
        else {
            return (self.rows.len() as i64) + 1;
        };
        let mut max_id = 0i64;
        for r in &self.rows {
            if let Some(Value::Int(n)) = r.get(pk_idx) {
                if *n > max_id {
                    max_id = *n;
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    pub affected_rows: usize,
    pub affected_table: Option<String>,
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

#[derive(Debug, Clone)]
pub struct Database {
    pub tables: Vec<Table>,
    pub sqlite_meta: Option<SqliteInspection>,
    pub source_label: String,
}

impl Database {
    /// Preloaded clean multi-table workspace (`apps`, `tasks`, `metrics`).
    pub fn starter() -> Self {
        let apps = Table {
            name: String::from("apps"),
            columns: vec![
                ColumnDef::new("id", "INTEGER", true, true),
                ColumnDef::new("name", "TEXT", false, true),
                ColumnDef::new("category", "TEXT", false, true),
                ColumnDef::new("version", "TEXT", false, true),
                ColumnDef::new("size_kb", "INTEGER", false, true),
                ColumnDef::new("rating", "REAL", false, false),
                ColumnDef::new("status", "TEXT", false, true),
            ],
            rows: vec![
                vec![Value::Int(1), Value::Text(String::from("TableDB")), Value::Text(String::from("development")), Value::Text(String::from("0.1.0")), Value::Int(148), Value::dec_tenths(4, 9), Value::Text(String::from("active"))],
                vec![Value::Int(2), Value::Text(String::from("SheetLite")), Value::Text(String::from("office")), Value::Text(String::from("0.1.0")), Value::Int(162), Value::dec_tenths(4, 8), Value::Text(String::from("active"))],
                vec![Value::Int(3), Value::Text(String::from("WikiNote")), Value::Text(String::from("office")), Value::Text(String::from("0.1.0")), Value::Int(134), Value::dec_tenths(4, 7), Value::Text(String::from("active"))],
                vec![Value::Int(4), Value::Text(String::from("GitDesk")), Value::Text(String::from("development")), Value::Text(String::from("0.1.0")), Value::Int(174), Value::dec_tenths(4, 8), Value::Text(String::from("active"))],
                vec![Value::Int(5), Value::Text(String::from("HexView")), Value::Text(String::from("development")), Value::Text(String::from("0.1.0")), Value::Int(119), Value::dec_tenths(4, 6), Value::Text(String::from("active"))],
                vec![Value::Int(6), Value::Text(String::from("DrawBoard")), Value::Text(String::from("graphics")), Value::Text(String::from("0.1.0")), Value::Int(156), Value::dec_tenths(4, 5), Value::Text(String::from("active"))],
                vec![Value::Int(7), Value::Text(String::from("NetProbe")), Value::Text(String::from("utilities")), Value::Text(String::from("0.1.0")), Value::Int(128), Value::dec_tenths(4, 4), Value::Text(String::from("beta"))],
                vec![Value::Int(8), Value::Text(String::from("QuickFind")), Value::Text(String::from("utilities")), Value::Text(String::from("0.1.0")), Value::Int(112), Value::dec_tenths(4, 7), Value::Text(String::from("active"))],
            ],
            source_note: String::from("Built-in starter workspace"),
        };

        let tasks = Table {
            name: String::from("tasks"),
            columns: vec![
                ColumnDef::new("id", "INTEGER", true, true),
                ColumnDef::new("title", "TEXT", false, true),
                ColumnDef::new("owner", "TEXT", false, true),
                ColumnDef::new("priority", "TEXT", false, true),
                ColumnDef::new("status", "TEXT", false, true),
                ColumnDef::new("hours", "INTEGER", false, false),
            ],
            rows: vec![
                vec![Value::Int(1), Value::Text(String::from("SQLite page-1 parser")), Value::Text(String::from("mina")), Value::Text(String::from("high")), Value::Text(String::from("done")), Value::Int(4)],
                vec![Value::Int(2), Value::Text(String::from("Semantic UI tree export")), Value::Text(String::from("jun")), Value::Text(String::from("high")), Value::Text(String::from("done")), Value::Int(3)],
                vec![Value::Int(3), Value::Text(String::from("Add GROUP BY aggregates")), Value::Text(String::from("mina")), Value::Text(String::from("high")), Value::Text(String::from("in_progress")), Value::Int(5)],
                vec![Value::Int(4), Value::Text(String::from("Export CSV to /home")), Value::Text(String::from("alex")), Value::Text(String::from("medium")), Value::Text(String::from("pending")), Value::Int(2)],
                vec![Value::Int(5), Value::Text(String::from("Index B-tree inspector")), Value::Text(String::from("sora")), Value::Text(String::from("medium")), Value::Text(String::from("pending")), Value::Int(6)],
                vec![Value::Int(6), Value::Text(String::from("Keyboard shortcut audit")), Value::Text(String::from("jun")), Value::Text(String::from("low")), Value::Text(String::from("done")), Value::Int(1)],
                vec![Value::Int(7), Value::Text(String::from("FMP hybrid signature QA")), Value::Text(String::from("alex")), Value::Text(String::from("high")), Value::Text(String::from("pending")), Value::Int(3)],
            ],
            source_note: String::from("Built-in starter workspace"),
        };

        let metrics = Table {
            name: String::from("metrics"),
            columns: vec![
                ColumnDef::new("id", "INTEGER", true, true),
                ColumnDef::new("service", "TEXT", false, true),
                ColumnDef::new("cpu_pct", "REAL", false, true),
                ColumnDef::new("mem_mb", "INTEGER", false, true),
                ColumnDef::new("latency_ms", "INTEGER", false, true),
                ColumnDef::new("healthy", "TEXT", false, true),
            ],
            rows: vec![
                vec![Value::Int(1), Value::Text(String::from("compsrv")), Value::dec_tenths(3, 4), Value::Int(24), Value::Int(4), Value::Text(String::from("ok"))],
                vec![Value::Int(2), Value::Text(String::from("vfsd")), Value::dec_tenths(1, 2), Value::Int(12), Value::Int(2), Value::Text(String::from("ok"))],
                vec![Value::Int(3), Value::Text(String::from("netd")), Value::dec_tenths(0, 8), Value::Int(9), Value::Int(7), Value::Text(String::from("ok"))],
                vec![Value::Int(4), Value::Text(String::from("tabledb")), Value::dec_tenths(0, 5), Value::Int(6), Value::Int(1), Value::Text(String::from("ok"))],
                vec![Value::Int(5), Value::Text(String::from("shell")), Value::dec_tenths(1, 9), Value::Int(16), Value::Int(3), Value::Text(String::from("ok"))],
                vec![Value::Int(6), Value::Text(String::from("sndd")), Value::dec_tenths(0, 4), Value::Int(5), Value::Int(9), Value::Text(String::from("warn"))],
            ],
            source_note: String::from("Built-in starter workspace"),
        };

        Self {
            tables: vec![apps, tasks, metrics],
            sqlite_meta: None,
            source_label: String::from("In-Memory Workspace"),
        }
    }

    pub fn find_table(&self, name: &str) -> Option<usize> {
        self.tables
            .iter()
            .position(|t| t.name.eq_ignore_ascii_case(name))
    }

    pub fn total_rows(&self) -> usize {
        self.tables.iter().map(|t| t.rows.len()).sum()
    }

    /// Load a real SQLite3 `.db`/`.sqlite` buffer: parses header, `sqlite_master` schemas,
    /// and extracts B-tree rows for discovered tables into the workspace.
    pub fn load_sqlite3_bytes(&mut self, source_name: &str, bytes: &[u8]) -> Result<usize, String> {
        let info = sqlite_fmt::inspect_sqlite3(source_name, bytes)
            .map_err(|e| format!("SQLite3 error: {e}"))?;
        let mut loaded_tables = 0usize;

        for entry in &info.master_entries {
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
            let mut rows = Vec::new();
            if entry.rootpage >= 2 {
                let raw_rows = sqlite_fmt::read_table_btree_rows(
                    bytes,
                    &info.header,
                    entry.rootpage,
                    256,
                );
                for rr in raw_rows {
                    let mut row = Vec::with_capacity(cols.len());
                    for col_idx in 0..cols.len() {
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
                    rows.push(row);
                }
            }
            let table = Table {
                name: entry.name.clone(),
                columns: cols,
                rows,
                source_note: format!("SQLite3: {source_name} (rootpage {})", entry.rootpage),
            };
            if let Some(pos) = self.find_table(&table.name) {
                self.tables[pos] = table;
            } else {
                self.tables.push(table);
            }
            loaded_tables += 1;
        }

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
        let table = Table {
            name: clean_name.clone(),
            columns,
            rows,
            source_note: format!("Imported delimited table ({clean_name})"),
        };
        if let Some(pos) = self.find_table(&clean_name) {
            self.tables[pos] = table;
        } else {
            self.tables.push(table);
        }
        Ok(row_count)
    }

    /// Execute a SQL statement or meta-command (`SHOW TABLES`, `.schema`, `.tables`).
    pub fn execute_sql(&mut self, raw_sql: &str) -> Result<QueryResult, String> {
        let trimmed = raw_sql.trim().trim_end_matches(';').trim();
        if trimmed.is_empty() {
            return Err(String::from("Query is empty"));
        }

        // Dot commands: .tables, .schema [table]
        if let Some(dot) = trimmed.strip_prefix('.') {
            let mut parts = dot.split_whitespace();
            let cmd = parts.next().unwrap_or("");
            if cmd.eq_ignore_ascii_case("tables") {
                return Ok(self.exec_show_tables());
            }
            if cmd.eq_ignore_ascii_case("schema") {
                let target = parts.next();
                return Ok(self.exec_schema(target));
            }
            return Err(format!("Unknown meta-command '.{cmd}' (try .tables or .schema)"));
        }

        let tokens = tokenize(trimmed)?;
        if tokens.is_empty() {
            return Err(String::from("Query contains only comments/whitespace"));
        }

        let mut parser = Parser::new(&tokens);
        let stmt = parser.parse_statement()?;
        match stmt {
            Statement::ShowTables => Ok(self.exec_show_tables()),
            Statement::CreateTable {
                name,
                if_not_exists,
                columns,
            } => self.exec_create_table(name, if_not_exists, columns),
            Statement::DropTable { name, if_exists } => self.exec_drop_table(&name, if_exists),
            Statement::Insert {
                table,
                columns,
                rows,
            } => self.exec_insert(&table, columns, rows),
            Statement::Select(sel) => self.exec_select(&sel),
            Statement::Update {
                table,
                assignments,
                where_expr,
            } => self.exec_update(&table, &assignments, where_expr.as_ref()),
            Statement::Delete { table, where_expr } => {
                self.exec_delete(&table, where_expr.as_ref())
            }
        }
    }

    fn exec_show_tables(&self) -> QueryResult {
        let rows: Vec<Vec<Value>> = self
            .tables
            .iter()
            .map(|t| {
                vec![
                    Value::Text(t.name.clone()),
                    Value::Int(t.columns.len() as i64),
                    Value::Int(t.rows.len() as i64),
                    Value::Text(t.source_note.clone()),
                ]
            })
            .collect();
        let n = rows.len();
        QueryResult {
            columns: vec![
                String::from("table_name"),
                String::from("columns"),
                String::from("rows"),
                String::from("source"),
            ],
            rows,
            affected_rows: n,
            affected_table: None,
            message: format!("{n} tables"),
            is_mutation: false,
            elapsed_us: 0,
        }
    }

    fn exec_schema(&self, target: Option<&str>) -> QueryResult {
        let mut rows = Vec::new();
        for t in &self.tables {
            if let Some(filter) = target {
                if !t.name.eq_ignore_ascii_case(filter) {
                    continue;
                }
            }
            let one_line_ddl = t
                .create_sql()
                .replace('\n', " ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            rows.push(vec![
                Value::Text(String::from("table")),
                Value::Text(t.name.clone()),
                Value::Int(t.columns.len() as i64),
                Value::Text(one_line_ddl),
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
            message: format!("{n} schema objects"),
            is_mutation: false,
            elapsed_us: 0,
        }
    }

    fn exec_create_table(
        &mut self,
        name: String,
        if_not_exists: bool,
        columns: Vec<ColumnDef>,
    ) -> Result<QueryResult, String> {
        if columns.is_empty() {
            return Err(String::from("CREATE TABLE requires at least one column"));
        }
        if self.find_table(&name).is_some() {
            if if_not_exists {
                return Ok(QueryResult {
                    columns: vec![String::from("result")],
                    rows: vec![vec![Value::Text(format!("Table '{name}' already exists"))]],
                    affected_rows: 0,
                    affected_table: Some(name.clone()),
                    message: format!("Table '{name}' already exists"),
                    is_mutation: true,
                    elapsed_us: 0,
                });
            }
            return Err(format!("Table '{name}' already exists"));
        }
        let col_count = columns.len();
        self.tables.push(Table {
            name: name.clone(),
            columns,
            rows: Vec::new(),
            source_note: String::from("Created via SQL"),
        });
        Ok(QueryResult {
            columns: vec![String::from("result")],
            rows: vec![vec![Value::Text(format!(
                "Created table '{name}' ({col_count} columns)"
            ))]],
            affected_rows: 0,
            affected_table: Some(name.clone()),
            message: format!("Created table '{name}' ({col_count} cols)"),
            is_mutation: true,
            elapsed_us: 0,
        })
    }

    fn exec_drop_table(&mut self, name: &str, if_exists: bool) -> Result<QueryResult, String> {
        if let Some(pos) = self.find_table(name) {
            let removed = self.tables.remove(pos);
            Ok(QueryResult {
                columns: vec![String::from("result")],
                rows: vec![vec![Value::Text(format!("Dropped table '{}'", removed.name))]],
                affected_rows: removed.rows.len(),
                affected_table: None,
                message: format!("Dropped table '{}'", removed.name),
                is_mutation: true,
                elapsed_us: 0,
            })
        } else if if_exists {
            Ok(QueryResult {
                columns: vec![String::from("result")],
                rows: vec![vec![Value::Text(format!("Table '{name}' does not exist"))]],
                affected_rows: 0,
                affected_table: None,
                message: format!("Table '{name}' not found (ignored)"),
                is_mutation: true,
                elapsed_us: 0,
            })
        } else {
            Err(format!("No such table: {name}"))
        }
    }

    fn exec_insert(
        &mut self,
        table_name: &str,
        col_names: Option<Vec<String>>,
        value_rows: Vec<Vec<Value>>,
    ) -> Result<QueryResult, String> {
        let tidx = self
            .find_table(table_name)
            .ok_or_else(|| format!("No such table: {table_name}"))?;
        let col_count = self.tables[tidx].columns.len();

        let target_indices: Vec<usize> = if let Some(ref names) = col_names {
            let mut out = Vec::with_capacity(names.len());
            for cname in names {
                let idx = self.tables[tidx]
                    .find_col(cname)
                    .ok_or_else(|| format!("Unknown column '{cname}' in table '{table_name}'"))?;
                out.push(idx);
            }
            out
        } else {
            (0..col_count).collect()
        };

        let mut inserted = 0usize;
        for vals in value_rows {
            if vals.len() != target_indices.len() {
                return Err(format!(
                    "INSERT expected {} values, got {}",
                    target_indices.len(),
                    vals.len()
                ));
            }
            let mut row = vec![Value::Null; col_count];
            for (&cidx, val) in target_indices.iter().zip(vals.into_iter()) {
                row[cidx] = val;
            }
            self.tables[tidx].rows.push(row);
            inserted += 1;
        }
        let real_name = self.tables[tidx].name.clone();
        let total = self.tables[tidx].rows.len();
        Ok(QueryResult {
            columns: self.tables[tidx].columns.iter().map(|c| c.name.clone()).collect(),
            rows: self.tables[tidx].rows.clone(),
            affected_rows: inserted,
            affected_table: Some(real_name.clone()),
            message: format!("Inserted {inserted} row(s) into {real_name} ({total} total)"),
            is_mutation: true,
            elapsed_us: 0,
        })
    }

    fn exec_update(
        &mut self,
        table_name: &str,
        assignments: &[(String, Value)],
        where_expr: Option<&Expr>,
    ) -> Result<QueryResult, String> {
        let tidx = self
            .find_table(table_name)
            .ok_or_else(|| format!("No such table: {table_name}"))?;

        let mut resolved = Vec::with_capacity(assignments.len());
        for (cname, val) in assignments {
            let cidx = self.tables[tidx]
                .find_col(cname)
                .ok_or_else(|| format!("Unknown column '{cname}' in table '{table_name}'"))?;
            resolved.push((cidx, val.clone()));
        }

        let mut matched_indices = Vec::new();
        for (ridx, row) in self.tables[tidx].rows.iter().enumerate() {
            let pass = match where_expr {
                Some(expr) => eval_expr(expr, &self.tables[tidx], row)?,
                None => true,
            };
            if pass {
                matched_indices.push(ridx);
            }
        }

        let updated = matched_indices.len();
        for ridx in matched_indices {
            for (cidx, val) in &resolved {
                self.tables[tidx].rows[ridx][*cidx] = val.clone();
            }
        }
        let real_name = self.tables[tidx].name.clone();
        Ok(QueryResult {
            columns: self.tables[tidx].columns.iter().map(|c| c.name.clone()).collect(),
            rows: self.tables[tidx].rows.clone(),
            affected_rows: updated,
            affected_table: Some(real_name.clone()),
            message: format!("Updated {updated} row(s) in {real_name}"),
            is_mutation: true,
            elapsed_us: 0,
        })
    }

    fn exec_delete(
        &mut self,
        table_name: &str,
        where_expr: Option<&Expr>,
    ) -> Result<QueryResult, String> {
        let tidx = self
            .find_table(table_name)
            .ok_or_else(|| format!("No such table: {table_name}"))?;
        let mut kept = Vec::with_capacity(self.tables[tidx].rows.len());
        let mut deleted = 0usize;
        for row in &self.tables[tidx].rows {
            let remove = match where_expr {
                Some(expr) => eval_expr(expr, &self.tables[tidx], row)?,
                None => true,
            };
            if remove {
                deleted += 1;
            } else {
                kept.push(row.clone());
            }
        }
        self.tables[tidx].rows = kept;
        let real_name = self.tables[tidx].name.clone();
        Ok(QueryResult {
            columns: self.tables[tidx].columns.iter().map(|c| c.name.clone()).collect(),
            rows: self.tables[tidx].rows.clone(),
            affected_rows: deleted,
            affected_table: Some(real_name.clone()),
            message: format!("Deleted {deleted} row(s) from {real_name}"),
            is_mutation: true,
            elapsed_us: 0,
        })
    }

    fn exec_select(&self, sel: &SelectStmt) -> Result<QueryResult, String> {
        let tidx = self
            .find_table(&sel.from)
            .ok_or_else(|| format!("No such table: {}", sel.from))?;
        let table = &self.tables[tidx];

        // 1. Filter rows via WHERE
        let mut filtered: Vec<&Vec<Value>> = Vec::new();
        for row in &table.rows {
            let pass = match &sel.where_expr {
                Some(expr) => eval_expr(expr, table, row)?,
                None => true,
            };
            if pass {
                filtered.push(row);
            }
        }

        let has_agg = sel.items.iter().any(|it| matches!(it.kind, SelectKind::Agg(_, _)));

        let (out_cols, mut out_rows) = if has_agg || sel.group_by.is_some() {
            // Group rows
            let mut groups: Vec<(Option<Value>, Vec<&Vec<Value>>)> = Vec::new();
            if let Some(ref gcol) = sel.group_by {
                let gidx = table
                    .find_col(gcol)
                    .ok_or_else(|| format!("Unknown GROUP BY column '{gcol}'"))?;
                for row in filtered {
                    let key = row.get(gidx).cloned().unwrap_or(Value::Null);
                    if let Some((_, bucket)) = groups.iter_mut().find(|(k, _)| k.as_ref() == Some(&key)) {
                        bucket.push(row);
                    } else {
                        groups.push((Some(key), vec![row]));
                    }
                }
            } else {
                groups.push((None, filtered));
            }

            let mut cols = Vec::new();
            for item in &sel.items {
                match &item.kind {
                    SelectKind::Star => {
                        for c in &table.columns {
                            cols.push(c.name.clone());
                        }
                    }
                    SelectKind::Col(cname) => {
                        let _ = table
                            .find_col(cname)
                            .ok_or_else(|| format!("Unknown column '{cname}'"))?;
                        cols.push(item.alias.clone().unwrap_or_else(|| cname.clone()));
                    }
                    SelectKind::Agg(func, target) => {
                        if let Some(ref c) = target {
                            let _ = table
                                .find_col(c)
                                .ok_or_else(|| format!("Unknown column '{c}'"))?;
                        }
                        cols.push(item.alias.clone().unwrap_or_else(|| {
                            format!(
                                "{}({})",
                                func.label(),
                                target.as_deref().unwrap_or("*")
                            )
                        }));
                    }
                }
            }

            let mut rows = Vec::with_capacity(groups.len());
            for (_key, bucket) in groups {
                let mut out_row = Vec::with_capacity(cols.len());
                for item in &sel.items {
                    match &item.kind {
                        SelectKind::Star => {
                            if let Some(first) = bucket.first() {
                                out_row.extend(first.iter().cloned());
                            } else {
                                out_row.resize(out_row.len() + table.columns.len(), Value::Null);
                            }
                        }
                        SelectKind::Col(cname) => {
                            let cidx = table.find_col(cname).unwrap_or(0);
                            let val = bucket
                                .first()
                                .and_then(|r| r.get(cidx))
                                .cloned()
                                .unwrap_or(Value::Null);
                            out_row.push(val);
                        }
                        SelectKind::Agg(func, target) => {
                            out_row.push(compute_aggregate(*func, target.as_deref(), table, &bucket));
                        }
                    }
                }
                rows.push(out_row);
            }
            (cols, rows)
        } else {
            // Non-aggregate projection
            // Apply ORDER BY before projection if referencing non-projected table columns,
            // or handle both projected aliases and table columns cleanly.
            let mut order_specs: Vec<(usize, bool, bool)> = Vec::new(); // (idx, desc, from_table)
            for ob in &sel.order_by {
                if let Some(cidx) = table.find_col(&ob.col) {
                    order_specs.push((cidx, ob.desc, true));
                } else {
                    return Err(format!("Unknown ORDER BY column '{}'", ob.col));
                }
            }
            if !order_specs.is_empty() {
                filtered.sort_by(|a, b| {
                    for &(cidx, desc, _) in &order_specs {
                        let va = a.get(cidx).unwrap_or(&Value::Null);
                        let vb = b.get(cidx).unwrap_or(&Value::Null);
                        let ord = va.cmp_sql(vb);
                        if ord != Ordering::Equal {
                            return if desc { ord.reverse() } else { ord };
                        }
                    }
                    Ordering::Equal
                });
            }

            let mut cols = Vec::new();
            let mut proj_indices: Vec<usize> = Vec::new();
            for item in &sel.items {
                match &item.kind {
                    SelectKind::Star => {
                        for (i, c) in table.columns.iter().enumerate() {
                            cols.push(c.name.clone());
                            proj_indices.push(i);
                        }
                    }
                    SelectKind::Col(cname) => {
                        let cidx = table
                            .find_col(cname)
                            .ok_or_else(|| format!("Unknown column '{cname}'"))?;
                        cols.push(item.alias.clone().unwrap_or_else(|| table.columns[cidx].name.clone()));
                        proj_indices.push(cidx);
                    }
                    SelectKind::Agg(_, _) => {}
                }
            }

            let mut rows = Vec::with_capacity(filtered.len());
            for r in filtered {
                let mut row = Vec::with_capacity(proj_indices.len());
                for &cidx in &proj_indices {
                    row.push(r.get(cidx).cloned().unwrap_or(Value::Null));
                }
                rows.push(row);
            }
            (cols, rows)
        };

        // For aggregate/grouped queries, apply ORDER BY on output columns/aliases
        if (has_agg || sel.group_by.is_some()) && !sel.order_by.is_empty() {
            let mut order_specs = Vec::new();
            for ob in &sel.order_by {
                let pos = out_cols
                    .iter()
                    .position(|c| c.eq_ignore_ascii_case(&ob.col))
                    .ok_or_else(|| format!("Unknown ORDER BY column '{}'", ob.col))?;
                order_specs.push((pos, ob.desc));
            }
            out_rows.sort_by(|a, b| {
                for &(cidx, desc) in &order_specs {
                    let va = a.get(cidx).unwrap_or(&Value::Null);
                    let vb = b.get(cidx).unwrap_or(&Value::Null);
                    let ord = va.cmp_sql(vb);
                    if ord != Ordering::Equal {
                        return if desc { ord.reverse() } else { ord };
                    }
                }
                Ordering::Equal
            });
        }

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
        Ok(QueryResult {
            columns: out_cols,
            rows: out_rows,
            affected_rows: n,
            affected_table: Some(table.name.clone()),
            message: format!("{n} rows"),
            is_mutation: false,
            elapsed_us: 0,
        })
    }
}

fn compute_aggregate(
    func: AggFunc,
    col: Option<&str>,
    table: &Table,
    rows: &[&Vec<Value>],
) -> Value {
    match func {
        AggFunc::Count => {
            if let Some(cname) = col {
                let Some(cidx) = table.find_col(cname) else {
                    return Value::Int(0);
                };
                let c = rows
                    .iter()
                    .filter(|r| !matches!(r.get(cidx), None | Some(Value::Null)))
                    .count();
                Value::Int(c as i64)
            } else {
                Value::Int(rows.len() as i64)
            }
        }
        AggFunc::Sum => {
            let Some(cidx) = col.and_then(|c| table.find_col(c)) else {
                return Value::Null;
            };
            let mut sum: i128 = 0;
            let mut count = 0usize;
            let mut any_dec = false;
            for r in rows {
                if let Some(v) = r.get(cidx) {
                    if matches!(v, Value::Dec(_)) {
                        any_dec = true;
                    }
                    if let Some(sc) = v.as_scaled_i128() {
                        sum += sc;
                        count += 1;
                    }
                }
            }
            if count == 0 {
                Value::Null
            } else if !any_dec && sum % (DEC_SCALE as i128) == 0 {
                Value::Int((sum / (DEC_SCALE as i128)).clamp(i64::MIN as i128, i64::MAX as i128) as i64)
            } else {
                Value::Dec(sum.clamp(i64::MIN as i128, i64::MAX as i128) as i64)
            }
        }
        AggFunc::Avg => {
            let Some(cidx) = col.and_then(|c| table.find_col(c)) else {
                return Value::Null;
            };
            let mut sum: i128 = 0;
            let mut count: i128 = 0;
            for r in rows {
                if let Some(v) = r.get(cidx) {
                    if let Some(sc) = v.as_scaled_i128() {
                        sum += sc;
                        count += 1;
                    }
                }
            }
            if count == 0 {
                Value::Null
            } else {
                // Round to nearest 0.01 (100 in 10_000-scaled units) for clean display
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
                Value::Dec(rounded.clamp(i64::MIN as i128, i64::MAX as i128) as i64)
            }
        }
        AggFunc::Min | AggFunc::Max => {
            let Some(cidx) = col.and_then(|c| table.find_col(c)) else {
                return Value::Null;
            };
            let mut best: Option<&Value> = None;
            for r in rows {
                if let Some(v) = r.get(cidx) {
                    if matches!(v, Value::Null) {
                        continue;
                    }
                    best = match best {
                        None => Some(v),
                        Some(cur) => {
                            let ord = v.cmp_sql(cur);
                            let take = if func == AggFunc::Min {
                                ord == Ordering::Less
                            } else {
                                ord == Ordering::Greater
                            };
                            if take { Some(v) } else { Some(cur) }
                        }
                    };
                }
            }
            best.cloned().unwrap_or(Value::Null)
        }
    }
}

// ── SQL AST & Evaluator ──────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AggFunc {
    Count,
    Sum,
    Avg,
    Min,
    Max,
}

impl AggFunc {
    fn label(self) -> &'static str {
        match self {
            Self::Count => "COUNT",
            Self::Sum => "SUM",
            Self::Avg => "AVG",
            Self::Min => "MIN",
            Self::Max => "MAX",
        }
    }
}

#[derive(Debug, Clone)]
enum SelectKind {
    Star,
    Col(String),
    Agg(AggFunc, Option<String>),
}

#[derive(Debug, Clone)]
struct SelectItem {
    kind: SelectKind,
    alias: Option<String>,
}

#[derive(Debug, Clone)]
struct OrderBy {
    col: String,
    desc: bool,
}

#[derive(Debug, Clone)]
struct SelectStmt {
    distinct: bool,
    items: Vec<SelectItem>,
    from: String,
    where_expr: Option<Expr>,
    group_by: Option<String>,
    order_by: Vec<OrderBy>,
    limit: Option<usize>,
    offset: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Like,
}

#[derive(Debug, Clone)]
enum Expr {
    Cmp { col: String, op: CmpOp, val: Value },
    IsNull { col: String, negated: bool },
    And(alloc::boxed::Box<Expr>, alloc::boxed::Box<Expr>),
    Or(alloc::boxed::Box<Expr>, alloc::boxed::Box<Expr>),
    Not(alloc::boxed::Box<Expr>),
}

#[derive(Debug, Clone)]
enum Statement {
    ShowTables,
    CreateTable {
        name: String,
        if_not_exists: bool,
        columns: Vec<ColumnDef>,
    },
    DropTable {
        name: String,
        if_exists: bool,
    },
    Insert {
        table: String,
        columns: Option<Vec<String>>,
        rows: Vec<Vec<Value>>,
    },
    Select(SelectStmt),
    Update {
        table: String,
        assignments: Vec<(String, Value)>,
        where_expr: Option<Expr>,
    },
    Delete {
        table: String,
        where_expr: Option<Expr>,
    },
}

fn eval_expr(expr: &Expr, table: &Table, row: &[Value]) -> Result<bool, String> {
    match expr {
        Expr::And(a, b) => Ok(eval_expr(a, table, row)? && eval_expr(b, table, row)?),
        Expr::Or(a, b) => Ok(eval_expr(a, table, row)? || eval_expr(b, table, row)?),
        Expr::Not(a) => Ok(!eval_expr(a, table, row)?),
        Expr::IsNull { col, negated } => {
            let cidx = table
                .find_col(col)
                .ok_or_else(|| format!("Unknown column '{col}' in WHERE"))?;
            let is_null = matches!(row.get(cidx), None | Some(Value::Null));
            Ok(if *negated { !is_null } else { is_null })
        }
        Expr::Cmp { col, op, val } => {
            let cidx = table
                .find_col(col)
                .ok_or_else(|| format!("Unknown column '{col}' in WHERE"))?;
            let cell = row.get(cidx).unwrap_or(&Value::Null);
            if matches!(cell, Value::Null) || matches!(val, Value::Null) {
                return Ok(false);
            }
            if *op == CmpOp::Like {
                return Ok(sql_like(&cell.display(), &val.display()));
            }
            let ord = cell.cmp_sql(val);
            Ok(match op {
                CmpOp::Eq => ord == Ordering::Equal,
                CmpOp::Ne => ord != Ordering::Equal,
                CmpOp::Lt => ord == Ordering::Less,
                CmpOp::Le => ord != Ordering::Greater,
                CmpOp::Gt => ord == Ordering::Greater,
                CmpOp::Ge => ord != Ordering::Less,
                CmpOp::Like => unreachable!(),
            })
        }
    }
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

// ── SQL Lexer ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Ident(String),
    Str(String),
    Number(String),
    Star,
    Comma,
    LParen,
    RParen,
    Semicolon,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

fn tokenize(input: &str) -> Result<Vec<Token>, String> {
    let bytes = input.as_bytes();
    let mut i = 0usize;
    let mut tokens = Vec::new();

    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Line comment --
        if b == b'-' && i + 1 < bytes.len() && bytes[i + 1] == b'-' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        match b {
            b'*' => { tokens.push(Token::Star); i += 1; }
            b',' => { tokens.push(Token::Comma); i += 1; }
            b'(' => { tokens.push(Token::LParen); i += 1; }
            b')' => { tokens.push(Token::RParen); i += 1; }
            b';' => { tokens.push(Token::Semicolon); i += 1; }
            b'=' => { tokens.push(Token::Eq); i += 1; }
            b'!' if i + 1 < bytes.len() && bytes[i + 1] == b'=' => {
                tokens.push(Token::Ne);
                i += 2;
            }
            b'<' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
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
            b'\'' => {
                i += 1;
                let mut s = String::new();
                let mut closed = false;
                while i < bytes.len() {
                    if bytes[i] == b'\'' {
                        if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                            s.push('\'');
                            i += 2;
                        } else {
                            i += 1;
                            closed = true;
                            break;
                        }
                    } else {
                        let ch = input[i..].chars().next().unwrap_or(' ');
                        s.push(ch);
                        i += ch.len_utf8();
                    }
                }
                if !closed {
                    return Err(String::from("Unterminated string literal"));
                }
                tokens.push(Token::Str(s));
            }
            b'"' | b'`' | b'[' => {
                let end_b = if b == b'[' { b']' } else { b };
                i += 1;
                let start = i;
                while i < bytes.len() && bytes[i] != end_b {
                    i += 1;
                }
                if i >= bytes.len() {
                    return Err(String::from("Unterminated quoted identifier"));
                }
                tokens.push(Token::Ident(String::from(&input[start..i])));
                i += 1;
            }
            b'-' if i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() => {
                let start = i;
                i += 1;
                while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                    i += 1;
                }
                tokens.push(Token::Number(String::from(&input[start..i])));
            }
            b'0'..=b'9' => {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                    i += 1;
                }
                tokens.push(Token::Number(String::from(&input[start..i])));
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
                {
                    i += 1;
                }
                tokens.push(Token::Ident(String::from(&input[start..i])));
            }
            _ => {
                return Err(format!("Unexpected character '{}' in SQL", b as char));
            }
        }
    }

    Ok(tokens)
}

// ── SQL Recursive-Descent Parser ─────────────────────────────────────────────

struct Parser<'a> {
    toks: &'a [Token],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(toks: &'a [Token]) -> Self {
        Self { toks, pos: 0 }
    }

    fn peek(&self) -> Option<&'a Token> {
        self.toks.get(self.pos)
    }

    fn next(&mut self) -> Option<&'a Token> {
        let t = self.toks.get(self.pos)?;
        self.pos += 1;
        Some(t)
    }

    fn peek_kw(&self, kw: &str) -> bool {
        matches!(self.peek(), Some(Token::Ident(s)) if s.eq_ignore_ascii_case(kw))
    }

    fn eat_kw(&mut self, kw: &str) -> bool {
        if self.peek_kw(kw) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect_kw(&mut self, kw: &str) -> Result<(), String> {
        if self.eat_kw(kw) {
            Ok(())
        } else {
            Err(format!("Expected keyword '{kw}'"))
        }
    }

    fn expect_tok(&mut self, want: &Token, desc: &str) -> Result<(), String> {
        if self.peek() == Some(want) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("Expected {desc}"))
        }
    }

    fn expect_ident(&mut self, what: &str) -> Result<String, String> {
        match self.next() {
            Some(Token::Ident(s)) => Ok(s.clone()),
            _ => Err(format!("Expected {what}")),
        }
    }

    fn parse_value(&mut self) -> Result<Value, String> {
        match self.next() {
            Some(Token::Str(s)) => Ok(Value::Text(s.clone())),
            Some(Token::Number(n)) => Value::parse_number_str(n)
                .ok_or_else(|| format!("Invalid numeric literal '{n}'")),
            Some(Token::Ident(s)) if s.eq_ignore_ascii_case("NULL") => Ok(Value::Null),
            Some(Token::Ident(s)) if s.eq_ignore_ascii_case("TRUE") => Ok(Value::Int(1)),
            Some(Token::Ident(s)) if s.eq_ignore_ascii_case("FALSE") => Ok(Value::Int(0)),
            Some(Token::Ident(s)) => Ok(Value::Text(s.clone())),
            _ => Err(String::from("Expected literal value")),
        }
    }

    fn parse_statement(&mut self) -> Result<Statement, String> {
        if self.eat_kw("SELECT") {
            self.parse_select().map(Statement::Select)
        } else if self.eat_kw("INSERT") {
            self.parse_insert()
        } else if self.eat_kw("UPDATE") {
            self.parse_update()
        } else if self.eat_kw("DELETE") {
            self.parse_delete()
        } else if self.eat_kw("CREATE") {
            self.parse_create_table()
        } else if self.eat_kw("DROP") {
            self.parse_drop_table()
        } else if self.eat_kw("SHOW") {
            self.expect_kw("TABLES")?;
            Ok(Statement::ShowTables)
        } else {
            Err(String::from(
                "Unsupported SQL statement (use SELECT, INSERT, UPDATE, DELETE, CREATE TABLE, DROP TABLE, SHOW TABLES, .schema)",
            ))
        }
    }

    fn parse_create_table(&mut self) -> Result<Statement, String> {
        self.expect_kw("TABLE")?;
        let mut if_not_exists = false;
        if self.eat_kw("IF") {
            self.expect_kw("NOT")?;
            self.expect_kw("EXISTS")?;
            if_not_exists = true;
        }
        let name = self.expect_ident("table name")?;
        self.expect_tok(&Token::LParen, "'('")?;
        let columns = self.parse_column_defs()?;
        Ok(Statement::CreateTable {
            name,
            if_not_exists,
            columns,
        })
    }

    fn parse_column_defs(&mut self) -> Result<Vec<ColumnDef>, String> {
        let mut cols = Vec::new();
        while self.peek().is_some() && self.peek() != Some(&Token::RParen) {
            // Skip table-level constraints like PRIMARY KEY (...), FOREIGN KEY (...), UNIQUE (...)
            if self.peek_kw("PRIMARY")
                || self.peek_kw("FOREIGN")
                || self.peek_kw("UNIQUE")
                || self.peek_kw("CONSTRAINT")
                || self.peek_kw("CHECK")
            {
                let mut depth = 0i32;
                while let Some(tok) = self.peek() {
                    if *tok == Token::LParen {
                        depth += 1;
                    } else if *tok == Token::RParen {
                        if depth == 0 {
                            break;
                        }
                        depth -= 1;
                    } else if *tok == Token::Comma && depth == 0 {
                        break;
                    }
                    self.pos += 1;
                }
                if self.peek() == Some(&Token::Comma) {
                    self.pos += 1;
                }
                continue;
            }

            let col_name = self.expect_ident("column name")?;
            let mut col_type = String::from("TEXT");
            let mut primary_key = false;
            let mut not_null = false;

            // Optional type keyword (e.g. INTEGER, TEXT, REAL, VARCHAR(64))
            if let Some(Token::Ident(t)) = self.peek() {
                if !is_constraint_kw(t) {
                    col_type = t.to_ascii_uppercase();
                    self.pos += 1;
                    // Optional type precision like VARCHAR(64)
                    if self.peek() == Some(&Token::LParen) {
                        self.pos += 1;
                        while let Some(tok) = self.next() {
                            if *tok == Token::RParen {
                                break;
                            }
                        }
                    }
                }
            }

            // Optional column constraints until ',' or ')'
            let mut depth = 0i32;
            while let Some(tok) = self.peek() {
                if *tok == Token::Comma && depth == 0 {
                    self.pos += 1;
                    break;
                }
                if *tok == Token::RParen && depth == 0 {
                    break;
                }
                if self.eat_kw("PRIMARY") {
                    let _ = self.eat_kw("KEY");
                    primary_key = true;
                    continue;
                }
                if self.eat_kw("NOT") {
                    if self.eat_kw("NULL") {
                        not_null = true;
                    }
                    continue;
                }
                if *tok == Token::LParen {
                    depth += 1;
                } else if *tok == Token::RParen {
                    depth -= 1;
                }
                self.pos += 1;
            }

            cols.push(ColumnDef {
                name: col_name,
                col_type,
                primary_key,
                not_null,
            });
        }
        let _ = self.expect_tok(&Token::RParen, "')'");
        Ok(cols)
    }

    fn parse_drop_table(&mut self) -> Result<Statement, String> {
        self.expect_kw("TABLE")?;
        let mut if_exists = false;
        if self.eat_kw("IF") {
            self.expect_kw("EXISTS")?;
            if_exists = true;
        }
        let name = self.expect_ident("table name")?;
        Ok(Statement::DropTable { name, if_exists })
    }

    fn parse_insert(&mut self) -> Result<Statement, String> {
        self.expect_kw("INTO")?;
        let table = self.expect_ident("table name")?;
        let columns = if self.peek() == Some(&Token::LParen) {
            self.pos += 1;
            let mut cols = Vec::new();
            loop {
                cols.push(self.expect_ident("column name")?);
                if self.peek() == Some(&Token::Comma) {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            self.expect_tok(&Token::RParen, "')'")?;
            Some(cols)
        } else {
            None
        };
        self.expect_kw("VALUES")?;
        let mut rows = Vec::new();
        loop {
            self.expect_tok(&Token::LParen, "'('")?;
            let mut vals = Vec::new();
            loop {
                vals.push(self.parse_value()?);
                if self.peek() == Some(&Token::Comma) {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            self.expect_tok(&Token::RParen, "')'")?;
            rows.push(vals);
            if self.peek() == Some(&Token::Comma) {
                self.pos += 1;
            } else {
                break;
            }
        }
        Ok(Statement::Insert {
            table,
            columns,
            rows,
        })
    }

    fn parse_select(&mut self) -> Result<SelectStmt, String> {
        let distinct = self.eat_kw("DISTINCT");
        let mut items = Vec::new();
        loop {
            if self.peek() == Some(&Token::Star) {
                self.pos += 1;
                items.push(SelectItem {
                    kind: SelectKind::Star,
                    alias: None,
                });
            } else {
                let ident = self.expect_ident("column or aggregate")?;
                let kind = if self.peek() == Some(&Token::LParen) {
                    let func = match ident.to_ascii_uppercase().as_str() {
                        "COUNT" => AggFunc::Count,
                        "SUM" => AggFunc::Sum,
                        "AVG" => AggFunc::Avg,
                        "MIN" => AggFunc::Min,
                        "MAX" => AggFunc::Max,
                        other => return Err(format!("Unsupported function '{other}'")),
                    };
                    self.pos += 1;
                    let arg = if self.peek() == Some(&Token::Star) {
                        self.pos += 1;
                        None
                    } else {
                        Some(self.expect_ident("aggregate column")?)
                    };
                    self.expect_tok(&Token::RParen, "')'")?;
                    SelectKind::Agg(func, arg)
                } else {
                    SelectKind::Col(ident)
                };
                let alias = if self.eat_kw("AS") {
                    Some(self.expect_ident("alias")?)
                } else if let Some(Token::Ident(next_w)) = self.peek() {
                    if !is_select_clause_kw(next_w) {
                        let a = next_w.clone();
                        self.pos += 1;
                        Some(a)
                    } else {
                        None
                    }
                } else {
                    None
                };
                items.push(SelectItem { kind, alias });
            }
            if self.peek() == Some(&Token::Comma) {
                self.pos += 1;
            } else {
                break;
            }
        }

        self.expect_kw("FROM")?;
        let from = self.expect_ident("table name")?;

        let where_expr = if self.eat_kw("WHERE") {
            Some(self.parse_or_expr()?)
        } else {
            None
        };

        let group_by = if self.eat_kw("GROUP") {
            self.expect_kw("BY")?;
            Some(self.expect_ident("GROUP BY column")?)
        } else {
            None
        };

        let mut order_by = Vec::new();
        if self.eat_kw("ORDER") {
            self.expect_kw("BY")?;
            loop {
                let col = self.expect_ident("ORDER BY column")?;
                let desc = if self.eat_kw("DESC") {
                    true
                } else {
                    let _ = self.eat_kw("ASC");
                    false
                };
                order_by.push(OrderBy { col, desc });
                if self.peek() == Some(&Token::Comma) {
                    self.pos += 1;
                } else {
                    break;
                }
            }
        }

        let limit = if self.eat_kw("LIMIT") {
            match self.next() {
                Some(Token::Number(n)) => Some(
                    n.parse::<usize>()
                        .map_err(|_| format!("Invalid LIMIT '{n}'"))?,
                ),
                _ => return Err(String::from("Expected integer after LIMIT")),
            }
        } else {
            None
        };

        let offset = if self.eat_kw("OFFSET") {
            match self.next() {
                Some(Token::Number(n)) => Some(
                    n.parse::<usize>()
                        .map_err(|_| format!("Invalid OFFSET '{n}'"))?,
                ),
                _ => return Err(String::from("Expected integer after OFFSET")),
            }
        } else {
            None
        };

        Ok(SelectStmt {
            distinct,
            items,
            from,
            where_expr,
            group_by,
            order_by,
            limit,
            offset,
        })
    }

    fn parse_update(&mut self) -> Result<Statement, String> {
        let table = self.expect_ident("table name")?;
        self.expect_kw("SET")?;
        let mut assignments = Vec::new();
        loop {
            let col = self.expect_ident("column name")?;
            self.expect_tok(&Token::Eq, "'='")?;
            let val = self.parse_value()?;
            assignments.push((col, val));
            if self.peek() == Some(&Token::Comma) {
                self.pos += 1;
            } else {
                break;
            }
        }
        let where_expr = if self.eat_kw("WHERE") {
            Some(self.parse_or_expr()?)
        } else {
            None
        };
        Ok(Statement::Update {
            table,
            assignments,
            where_expr,
        })
    }

    fn parse_delete(&mut self) -> Result<Statement, String> {
        self.expect_kw("FROM")?;
        let table = self.expect_ident("table name")?;
        let where_expr = if self.eat_kw("WHERE") {
            Some(self.parse_or_expr()?)
        } else {
            None
        };
        Ok(Statement::Delete { table, where_expr })
    }

    fn parse_or_expr(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_and_expr()?;
        while self.eat_kw("OR") {
            let right = self.parse_and_expr()?;
            left = Expr::Or(alloc::boxed::Box::new(left), alloc::boxed::Box::new(right));
        }
        Ok(left)
    }

    fn parse_and_expr(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_primary_expr()?;
        while self.eat_kw("AND") {
            let right = self.parse_primary_expr()?;
            left = Expr::And(alloc::boxed::Box::new(left), alloc::boxed::Box::new(right));
        }
        Ok(left)
    }

    fn parse_primary_expr(&mut self) -> Result<Expr, String> {
        if self.eat_kw("NOT") {
            let inner = self.parse_primary_expr()?;
            return Ok(Expr::Not(alloc::boxed::Box::new(inner)));
        }
        if self.peek() == Some(&Token::LParen) {
            self.pos += 1;
            let inner = self.parse_or_expr()?;
            self.expect_tok(&Token::RParen, "')'")?;
            return Ok(inner);
        }
        let col = self.expect_ident("column name in WHERE")?;
        if self.eat_kw("IS") {
            let negated = self.eat_kw("NOT");
            self.expect_kw("NULL")?;
            return Ok(Expr::IsNull { col, negated });
        }
        let op = if self.eat_kw("LIKE") {
            CmpOp::Like
        } else {
            match self.next() {
                Some(Token::Eq) => CmpOp::Eq,
                Some(Token::Ne) => CmpOp::Ne,
                Some(Token::Lt) => CmpOp::Lt,
                Some(Token::Le) => CmpOp::Le,
                Some(Token::Gt) => CmpOp::Gt,
                Some(Token::Ge) => CmpOp::Ge,
                _ => return Err(format!("Expected comparison operator after '{col}'")),
            }
        };
        let val = self.parse_value()?;
        Ok(Expr::Cmp { col, op, val })
    }
}

fn is_constraint_kw(s: &str) -> bool {
    s.eq_ignore_ascii_case("PRIMARY")
        || s.eq_ignore_ascii_case("NOT")
        || s.eq_ignore_ascii_case("NULL")
        || s.eq_ignore_ascii_case("UNIQUE")
        || s.eq_ignore_ascii_case("DEFAULT")
        || s.eq_ignore_ascii_case("CHECK")
        || s.eq_ignore_ascii_case("REFERENCES")
}

fn is_select_clause_kw(s: &str) -> bool {
    s.eq_ignore_ascii_case("FROM")
        || s.eq_ignore_ascii_case("WHERE")
        || s.eq_ignore_ascii_case("ORDER")
        || s.eq_ignore_ascii_case("GROUP")
        || s.eq_ignore_ascii_case("LIMIT")
        || s.eq_ignore_ascii_case("OFFSET")
}

/// Extract column definitions from a SQLite3 `CREATE TABLE ...` DDL string.
pub fn parse_create_table_columns(sql: &str) -> Option<Vec<ColumnDef>> {
    let toks = tokenize(sql).ok()?;
    let mut p = Parser::new(&toks);
    if !p.eat_kw("CREATE") {
        return None;
    }
    let _ = p.eat_kw("TEMP") || p.eat_kw("TEMPORARY");
    if !p.eat_kw("TABLE") {
        return None;
    }
    if p.eat_kw("IF") {
        let _ = p.eat_kw("NOT");
        let _ = p.eat_kw("EXISTS");
    }
    let _ = p.expect_ident("table").ok()?;
    p.expect_tok(&Token::LParen, "'('").ok()?;
    let cols = p.parse_column_defs().ok()?;
    if cols.is_empty() {
        None
    } else {
        Some(cols)
    }
}

// ── CSV / TSV Helpers ────────────────────────────────────────────────────────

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
    let needs_quote = field
        .bytes()
        .any(|b| b == b',' || b == b'"' || b == b'\n' || b == b'\r');
    if !needs_quote {
        out.push_str(field);
        return;
    }
    out.push('"');
    for ch in field.chars() {
        if ch == '"' {
            out.push_str("\"\"");
        } else {
            out.push(ch);
        }
    }
    out.push('"');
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
    let mut cur_row = Vec::new();
    let mut cur_field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    let _ = chars.next();
                    cur_field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cur_field.push(ch);
            }
        } else if ch == '"' && cur_field.is_empty() {
            in_quotes = true;
        } else if ch == delim {
            cur_row.push(core::mem::take(&mut cur_field));
        } else if ch == '\n' {
            cur_row.push(core::mem::take(&mut cur_field));
            if !(cur_row.len() == 1 && cur_row[0].is_empty()) {
                rows.push(core::mem::take(&mut cur_row));
            } else {
                cur_row.clear();
            }
        } else if ch != '\r' {
            cur_field.push(ch);
        }
    }
    if !cur_field.is_empty() || !cur_row.is_empty() {
        cur_row.push(cur_field);
        if !(cur_row.len() == 1 && cur_row[0].is_empty()) {
            rows.push(cur_row);
        }
    }
    rows
}

fn infer_column_type(rows: &[Vec<String>], col: usize) -> &'static str {
    let mut saw_any = false;
    let mut all_int = true;
    let mut all_num = true;
    for r in rows {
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
        } else if (ch == '-' || ch == ' ') && !out.ends_with('_') {
            out.push('_');
        }
    }
    if out.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
        out.insert(0, 't');
    }
    out
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        let kb10 = (bytes * 10) / 1024;
        format!("{}.{} KB", kb10 / 10, kb10 % 10)
    } else {
        let mb10 = (bytes * 10) / (1024 * 1024);
        format!("{}.{} MB", mb10 / 10, mb10 % 10)
    }
}
