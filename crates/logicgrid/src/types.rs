//! Core types, constants, records, and minimal no_std integer JSON helpers for LogicGrid 3-in-1.

use alloc::{format, string::String, vec::Vec};

pub const MAX_UNDO: usize = 24;
pub const RECORDS_PATH: &str = "/home/.appdata/logicgrid/records.json";
pub const SESSION_PATH: &str = "/home/puzzle.logicgrid.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameKind {
    Nonogram = 0,
    Sudoku = 1,
    Minesweeper = 2,
}

impl GameKind {
    pub const ALL: [GameKind; 3] = [GameKind::Nonogram, GameKind::Sudoku, GameKind::Minesweeper];

    pub const fn from_index(i: usize) -> Self {
        match i {
            0 => GameKind::Nonogram,
            1 => GameKind::Sudoku,
            _ => GameKind::Minesweeper,
        }
    }

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn tab_label(self) -> &'static str {
        match self {
            GameKind::Nonogram => "Nonogram 10x10",
            GameKind::Sudoku => "Sudoku 9x9",
            GameKind::Minesweeper => "Mines 12x10",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            GameKind::Nonogram => "Nonogram Picross 10x10",
            GameKind::Sudoku => "Sudoku 9x9",
            GameKind::Minesweeper => "Minesweeper Pro 12x10",
        }
    }

    pub const fn grid_dims(self) -> (usize, usize) {
        match self {
            GameKind::Nonogram => (10, 10),
            GameKind::Sudoku => (9, 9),
            GameKind::Minesweeper => (12, 10),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    CommandInput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PuzzleOutcome {
    Playing,
    Won,
    Lost,
}

impl PuzzleOutcome {
    pub const fn is_finished(self) -> bool {
        !matches!(self, PuzzleOutcome::Playing)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PuzzleRecords {
    pub nonogram_solved: u32,
    pub nonogram_mask: u32,
    pub sudoku_solved: u32,
    pub sudoku_easy_solved: u32,
    pub sudoku_med_solved: u32,
    pub sudoku_hard_solved: u32,
    pub mines_solved: u32,
    pub mines_lost: u32,
    pub hints_used: u32,
}

impl PuzzleRecords {
    #[cfg(test)]
    pub fn total_solved(&self) -> u32 {
        self.nonogram_solved
            .saturating_add(self.sudoku_solved)
            .saturating_add(self.mines_solved)
    }

    pub fn unique_nonograms_solved(&self) -> u32 {
        (self.nonogram_mask & 0x3F).count_ones()
    }

    pub fn summary_line(&self) -> String {
        format!(
            "Nono:{}/6({}w) Sudo:{} Mines:{}w/{}l",
            self.unique_nonograms_solved(),
            self.nonogram_solved,
            self.sudoku_solved,
            self.mines_solved,
            self.mines_lost
        )
    }

    pub fn to_json(&self) -> String {
        format!(
            concat!(
                "{{\n",
                "  \"schema\": \"logicgrid-records-v1\",\n",
                "  \"nonogram_solved\": {},\n",
                "  \"nonogram_mask\": {},\n",
                "  \"sudoku_solved\": {},\n",
                "  \"sudoku_easy_solved\": {},\n",
                "  \"sudoku_med_solved\": {},\n",
                "  \"sudoku_hard_solved\": {},\n",
                "  \"mines_solved\": {},\n",
                "  \"mines_lost\": {},\n",
                "  \"hints_used\": {}\n",
                "}}\n"
            ),
            self.nonogram_solved,
            self.nonogram_mask,
            self.sudoku_solved,
            self.sudoku_easy_solved,
            self.sudoku_med_solved,
            self.sudoku_hard_solved,
            self.mines_solved,
            self.mines_lost,
            self.hints_used
        )
    }

    pub fn from_json(text: &str) -> Result<Self, String> {
        if !text.contains("logicgrid-records-v1") {
            return Err(String::from("Invalid records schema"));
        }
        Ok(Self {
            nonogram_solved: json_u32(text, "nonogram_solved").unwrap_or(0),
            nonogram_mask: json_u32(text, "nonogram_mask").unwrap_or(0),
            sudoku_solved: json_u32(text, "sudoku_solved").unwrap_or(0),
            sudoku_easy_solved: json_u32(text, "sudoku_easy_solved").unwrap_or(0),
            sudoku_med_solved: json_u32(text, "sudoku_med_solved").unwrap_or(0),
            sudoku_hard_solved: json_u32(text, "sudoku_hard_solved").unwrap_or(0),
            mines_solved: json_u32(text, "mines_solved").unwrap_or(0),
            mines_lost: json_u32(text, "mines_lost").unwrap_or(0),
            hints_used: json_u32(text, "hints_used").unwrap_or(0),
        })
    }
}

/// Extract an unsigned integer JSON field value by exact key name.
pub fn json_u32(text: &str, key: &str) -> Option<u32> {
    json_u64(text, key).and_then(|v| u32::try_from(v).ok())
}

pub fn json_u64(text: &str, key: &str) -> Option<u64> {
    let needle = format!("\"{key}\"");
    let pos = text.find(&needle)?;
    let rest = &text[pos + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    let mut val: u64 = 0;
    let mut digits = 0usize;
    for b in after.bytes() {
        if b.is_ascii_digit() {
            val = val.saturating_mul(10).saturating_add((b - b'0') as u64);
            digits += 1;
        } else {
            break;
        }
    }
    if digits > 0 { Some(val) } else { None }
}

pub fn json_bool(text: &str, key: &str) -> Option<bool> {
    let needle = format!("\"{key}\"");
    let pos = text.find(&needle)?;
    let rest = &text[pos + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    if after.starts_with("true") {
        Some(true)
    } else if after.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

pub fn json_str(text: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = text.find(&needle)?;
    let rest = &text[pos + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    if !after.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut esc = false;
    for ch in after[1..].chars() {
        if esc {
            out.push(ch);
            esc = false;
        } else if ch == '\\' {
            esc = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

pub fn json_u16_array(text: &str, key: &str) -> Option<Vec<u16>> {
    let needle = format!("\"{key}\"");
    let pos = text.find(&needle)?;
    let rest = &text[pos + needle.len()..];
    let open = rest.find('[')?;
    let close = rest[open + 1..].find(']')?;
    let inner = &rest[open + 1..open + 1 + close];
    let mut out = Vec::new();
    for tok in inner.split(',') {
        let t = tok.trim();
        if t.is_empty() {
            continue;
        }
        let mut val: u16 = 0;
        let mut digits = 0usize;
        for b in t.bytes() {
            if b.is_ascii_digit() {
                val = val.saturating_mul(10).saturating_add((b - b'0') as u16);
                digits += 1;
            } else {
                return None;
            }
        }
        if digits > 0 {
            out.push(val);
        }
    }
    Some(out)
}
