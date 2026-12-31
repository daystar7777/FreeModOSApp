//! SciCalc pure application state, deterministic window layout, hit-testing,
//! history tape, keypad mapping, programmer bit inspector, unit converter,
//! and host unit tests (`no_std + alloc`, compiles on both host and FreeModOS).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::SemanticLogger;
use gui_core::{Rect, FONT_W};

use crate::expr::{
    convert_unit, eval_statement, format_bases, format_eval_value, format_f64, preview_statement,
    AngleMode, BaseStrings, BitWidth, EvalOptions, EvalValue, UnitCategory, VarEnv, BUILTIN_CONSTS,
};

pub const WIN_W: u32 = 820;
pub const WIN_H: u32 = 560;
pub const WIN_X: i32 = 92;
pub const WIN_Y: i32 = 48;
pub const TITLEBAR_H: i32 = 32;
pub const STATUSBAR_H: i32 = 26;

pub const MAX_EXPR_LEN: usize = 256;
pub const MAX_HISTORY: usize = 64;
pub const VISIBLE_HIST_ROWS: usize = 8;
pub const VISIBLE_VAR_ROWS: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalcTab {
    Scientific = 0,
    Programmer = 1,
    Units = 2,
    Variables = 3,
}

impl CalcTab {
    pub const ALL: [Self; 4] = [
        Self::Scientific,
        Self::Programmer,
        Self::Units,
        Self::Variables,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn from_index(idx: usize) -> Option<Self> {
        match idx {
            0 => Some(Self::Scientific),
            1 => Some(Self::Programmer),
            2 => Some(Self::Units),
            3 => Some(Self::Variables),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Scientific => "Scientific",
            Self::Programmer => "Programmer",
            Self::Units => "Units",
            Self::Variables => "Variables",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyStyle {
    Digit,
    Operator,
    Function,
    Action,
    Primary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    Insert(&'static str),
    Backspace,
    Clear,
    Evaluate,
}

#[derive(Debug, Clone, Copy)]
pub struct CalcKey {
    pub label: &'static str,
    pub sem_label: &'static str,
    pub action: KeyAction,
    pub style: KeyStyle,
}

/// 6x6 Scientific Keypad (36 keys) covering digits, operators, trig/log/roots,
/// constants, memory (`ans`), parentheses, edit controls, and evaluate.
pub const SCI_KEYS: [CalcKey; 36] = [
    // Row 0: Trig & Log & Sqrt
    CalcKey { label: "sin", sem_label: "sin", action: KeyAction::Insert("sin("), style: KeyStyle::Function },
    CalcKey { label: "cos", sem_label: "cos", action: KeyAction::Insert("cos("), style: KeyStyle::Function },
    CalcKey { label: "tan", sem_label: "tan", action: KeyAction::Insert("tan("), style: KeyStyle::Function },
    CalcKey { label: "ln", sem_label: "ln", action: KeyAction::Insert("ln("), style: KeyStyle::Function },
    CalcKey { label: "log10", sem_label: "log10", action: KeyAction::Insert("log10("), style: KeyStyle::Function },
    CalcKey { label: "sqrt", sem_label: "sqrt", action: KeyAction::Insert("sqrt("), style: KeyStyle::Function },
    // Row 1: Inverse, Exp, Parens, Edit
    CalcKey { label: "asin", sem_label: "asin", action: KeyAction::Insert("asin("), style: KeyStyle::Function },
    CalcKey { label: "exp", sem_label: "exp", action: KeyAction::Insert("exp("), style: KeyStyle::Function },
    CalcKey { label: "(", sem_label: "Open Paren (", action: KeyAction::Insert("("), style: KeyStyle::Function },
    CalcKey { label: ")", sem_label: "Close Paren )", action: KeyAction::Insert(")"), style: KeyStyle::Function },
    CalcKey { label: "Bksp", sem_label: "Backspace", action: KeyAction::Backspace, style: KeyStyle::Action },
    CalcKey { label: "C", sem_label: "Clear", action: KeyAction::Clear, style: KeyStyle::Action },
    // Row 2: pi, ^, 7, 8, 9, /
    CalcKey { label: "pi", sem_label: "pi", action: KeyAction::Insert("pi"), style: KeyStyle::Function },
    CalcKey { label: "^", sem_label: "Power (^)", action: KeyAction::Insert("^"), style: KeyStyle::Operator },
    CalcKey { label: "7", sem_label: "7", action: KeyAction::Insert("7"), style: KeyStyle::Digit },
    CalcKey { label: "8", sem_label: "8", action: KeyAction::Insert("8"), style: KeyStyle::Digit },
    CalcKey { label: "9", sem_label: "9", action: KeyAction::Insert("9"), style: KeyStyle::Digit },
    CalcKey { label: "/", sem_label: "Divide (/)", action: KeyAction::Insert("/"), style: KeyStyle::Operator },
    // Row 3: e, %, 4, 5, 6, *
    CalcKey { label: "e", sem_label: "e", action: KeyAction::Insert("e"), style: KeyStyle::Function },
    CalcKey { label: "%", sem_label: "Modulo (%)", action: KeyAction::Insert("%"), style: KeyStyle::Operator },
    CalcKey { label: "4", sem_label: "4", action: KeyAction::Insert("4"), style: KeyStyle::Digit },
    CalcKey { label: "5", sem_label: "5", action: KeyAction::Insert("5"), style: KeyStyle::Digit },
    CalcKey { label: "6", sem_label: "6", action: KeyAction::Insert("6"), style: KeyStyle::Digit },
    CalcKey { label: "*", sem_label: "Multiply (*)", action: KeyAction::Insert("*"), style: KeyStyle::Operator },
    // Row 4: ans, fact, 1, 2, 3, -
    CalcKey { label: "ans", sem_label: "ans", action: KeyAction::Insert("ans"), style: KeyStyle::Function },
    CalcKey { label: "fact", sem_label: "fact", action: KeyAction::Insert("fact("), style: KeyStyle::Function },
    CalcKey { label: "1", sem_label: "1", action: KeyAction::Insert("1"), style: KeyStyle::Digit },
    CalcKey { label: "2", sem_label: "2", action: KeyAction::Insert("2"), style: KeyStyle::Digit },
    CalcKey { label: "3", sem_label: "3", action: KeyAction::Insert("3"), style: KeyStyle::Digit },
    CalcKey { label: "-", sem_label: "Subtract (-)", action: KeyAction::Insert("-"), style: KeyStyle::Operator },
    // Row 5: cbrt, abs, 0, ., +, =
    CalcKey { label: "cbrt", sem_label: "cbrt", action: KeyAction::Insert("cbrt("), style: KeyStyle::Function },
    CalcKey { label: "abs", sem_label: "abs", action: KeyAction::Insert("abs("), style: KeyStyle::Function },
    CalcKey { label: "0", sem_label: "0", action: KeyAction::Insert("0"), style: KeyStyle::Digit },
    CalcKey { label: ".", sem_label: "Decimal Point", action: KeyAction::Insert("."), style: KeyStyle::Digit },
    CalcKey { label: "+", sem_label: "Add (+)", action: KeyAction::Insert("+"), style: KeyStyle::Operator },
    CalcKey { label: "=", sem_label: "Keypad Equals (=)", action: KeyAction::Evaluate, style: KeyStyle::Primary },
];

/// Bitwise operator buttons in Programmer tab.
pub const BIT_OPS: [(&str, &str, &str); 8] = [
    ("&", "Bitwise AND (&)", " & "),
    ("|", "Bitwise OR (|)", " | "),
    ("^", "Bitwise XOR (^)", " ^ "),
    ("~", "Bitwise NOT (~)", "~"),
    ("<<", "Shift Left (<<)", " << "),
    (">>", "Shift Right (>>)", " >> "),
    ("0x", "Hex Prefix (0x)", "0x"),
    ("0b", "Bin Prefix (0b)", "0b"),
];

/// Quick bit manipulation actions on the Bit Inspector header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitQuickAction {
    Shl1 = 0,
    Shr1 = 1,
    Not = 2,
    Zero = 3,
}

impl BitQuickAction {
    pub const ALL: [Self; 4] = [Self::Shl1, Self::Shr1, Self::Not, Self::Zero];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Shl1 => "<<1",
            Self::Shr1 => ">>1",
            Self::Not => "~INV",
            Self::Zero => "Zero",
        }
    }

    pub const fn sem_label(self) -> &'static str {
        match self {
            Self::Shl1 => "Shift Left 1",
            Self::Shr1 => "Shift Right 1",
            Self::Not => "Invert Bits",
            Self::Zero => "Zero Bits",
        }
    }
}

/// 4x5 Hex keypad in Programmer tab.
pub const HEX_KEYS: [(&str, KeyAction); 20] = [
    ("A", KeyAction::Insert("A")),
    ("B", KeyAction::Insert("B")),
    ("C", KeyAction::Insert("C")),
    ("D", KeyAction::Insert("D")),
    ("E", KeyAction::Insert("E")),
    ("F", KeyAction::Insert("F")),
    ("0x", KeyAction::Insert("0x")),
    ("0b", KeyAction::Insert("0b")),
    ("7", KeyAction::Insert("7")),
    ("8", KeyAction::Insert("8")),
    ("9", KeyAction::Insert("9")),
    ("Bksp", KeyAction::Backspace),
    ("4", KeyAction::Insert("4")),
    ("5", KeyAction::Insert("5")),
    ("6", KeyAction::Insert("6")),
    ("CLR", KeyAction::Clear),
    ("1", KeyAction::Insert("1")),
    ("2", KeyAction::Insert("2")),
    ("3", KeyAction::Insert("3")),
    ("0", KeyAction::Insert("0")),
];

#[derive(Debug, Clone, PartialEq)]
pub struct HistoryEntry {
    pub expr: String,
    pub result: String,
    pub value: EvalValue,
    pub angle_mode: AngleMode,
    pub assigned_var: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LivePreview {
    Empty,
    Ok {
        formatted: String,
        value: EvalValue,
        assigned_var: Option<String>,
    },
    Err(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseKind {
    Hex = 0,
    Dec = 1,
    Oct = 2,
    Bin = 3,
}

impl BaseKind {
    pub const ALL: [Self; 4] = [Self::Hex, Self::Dec, Self::Oct, Self::Bin];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Hex => "HEX",
            Self::Dec => "DEC",
            Self::Oct => "OCT",
            Self::Bin => "BIN",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    Tab(CalcTab),
    DegCheckbox,
    CopyResult,
    ClearHistory,
    ExprInput,
    PreviewBadge,
    EvalButton,
    // Scientific tab
    SciKey(usize),
    HistoryRow(usize),
    HistScrollUp,
    HistScrollDown,
    // Programmer tab
    ProgBaseRow(BaseKind),
    BitWidthBtn(BitWidth),
    SignedCheckbox,
    BitOpBtn(usize),
    BitQuick(BitQuickAction),
    BitCell(u8),
    HexKey(usize),
    // Units tab
    UnitCategoryBtn(UnitCategory),
    UnitSwap,
    UnitCopy,
    UnitFromRow(usize),
    UnitToRow(usize),
    // Variables tab
    VarResetBtn,
    VarRow(usize),
    VarDelete(usize),
    ConstRow(usize),
}

// ---------------------------------------------------------------------------
// Deterministic Pixel Layout (820 x 560, all integer math)
// ---------------------------------------------------------------------------

pub struct Layout;

impl Layout {
    pub fn app_control_rect() -> Rect {
        Rect::from_xywh(0, 0, WIN_W as i32, TITLEBAR_H)
    }

    pub fn topbar_rect() -> Rect {
        Rect::new(1, TITLEBAR_H, WIN_W as i32 - 1, 70)
    }

    pub fn tab_rect(tab: CalcTab) -> Rect {
        match tab {
            CalcTab::Scientific => Rect::from_xywh(12, 37, 120, 28),
            CalcTab::Programmer => Rect::from_xywh(138, 37, 120, 28),
            CalcTab::Units => Rect::from_xywh(264, 37, 90, 28),
            CalcTab::Variables => Rect::from_xywh(360, 37, 104, 28),
        }
    }

    pub fn deg_checkbox_rect() -> Rect {
        Rect::from_xywh(510, 37, 76, 28)
    }

    pub fn copy_result_rect() -> Rect {
        Rect::from_xywh(592, 37, 110, 28)
    }

    pub fn clear_history_rect() -> Rect {
        Rect::from_xywh(708, 37, 100, 28)
    }

    pub fn expr_input_rect() -> Rect {
        Rect::from_xywh(12, 78, 534, 40)
    }

    pub fn preview_badge_rect() -> Rect {
        Rect::from_xywh(554, 78, 190, 40)
    }

    pub fn eval_btn_rect() -> Rect {
        Rect::from_xywh(750, 78, 58, 40)
    }

    pub fn statusbar_rect() -> Rect {
        Rect::new(1, WIN_H as i32 - STATUSBAR_H, WIN_W as i32 - 1, WIN_H as i32 - 1)
    }

    // --- Scientific Tab ---

    pub fn history_panel_rect() -> Rect {
        Rect::from_xywh(12, 126, 336, 404)
    }

    pub fn history_list_rect() -> Rect {
        Rect::from_xywh(16, 156, 328, 370)
    }

    pub fn hist_scroll_up_rect() -> Rect {
        Rect::from_xywh(292, 130, 22, 20)
    }

    pub fn hist_scroll_down_rect() -> Rect {
        Rect::from_xywh(318, 130, 22, 20)
    }

    pub fn history_row_rect(vis_idx: usize) -> Rect {
        let y = 158 + (vis_idx as i32) * 46;
        Rect::from_xywh(18, y, 324, 44)
    }

    pub fn keypad_panel_rect() -> Rect {
        Rect::from_xywh(358, 126, 450, 404)
    }

    pub fn sci_key_rect(idx: usize) -> Rect {
        let row = (idx / 6) as i32;
        let col = (idx % 6) as i32;
        let x = 367 + col * (67 + 6);
        let y = 162 + row * (55 + 6);
        Rect::from_xywh(x, y, 67, 55)
    }

    // --- Programmer Tab ---

    pub fn prog_bases_panel_rect() -> Rect {
        Rect::from_xywh(12, 126, 796, 128)
    }

    pub fn prog_bases_list_rect() -> Rect {
        Rect::from_xywh(16, 130, 788, 120)
    }

    pub fn prog_base_row_rect(kind: BaseKind) -> Rect {
        let y = 132 + (kind as i32) * 30;
        Rect::from_xywh(20, y, 780, 26)
    }

    pub fn bit_width_rect(idx: usize) -> Rect {
        let x = 12 + (idx as i32) * 68;
        Rect::from_xywh(x, 264, 62, 32)
    }

    pub fn signed_checkbox_rect() -> Rect {
        Rect::from_xywh(288, 264, 92, 32)
    }

    pub fn bit_op_rect(idx: usize) -> Rect {
        let x = 392 + (idx as i32) * 52;
        Rect::from_xywh(x, 264, 48, 32)
    }

    pub fn bit_grid_panel_rect() -> Rect {
        Rect::from_xywh(12, 304, 584, 226)
    }

    pub fn bit_grid_body_rect() -> Rect {
        Rect::from_xywh(20, 340, 568, 184)
    }

    pub fn bit_quick_rect(idx: usize) -> Rect {
        let x = 384 + (idx as i32) * 51;
        Rect::from_xywh(x, 309, 47, 22)
    }

    /// Interactive 64-bit grid: 4 rows of 16 bits (63..48, 47..32, 31..16, 15..0).
    pub fn bit_cell_rect(bit: u8) -> Rect {
        let b = (bit.min(63)) as i32;
        let row = 3 - (b / 16); // row 0 = 63..48, row 3 = 15..0
        let col_in_row = 15 - (b % 16); // 0 = MSB in row, 15 = LSB in row
        let nibble = col_in_row / 4;
        let in_nibble = col_in_row % 4;
        let x = 34 + nibble * (4 * 30 + 3 * 2 + 12) + in_nibble * 32;
        let y = 356 + row * 43;
        Rect::from_xywh(x, y, 30, 26)
    }

    pub fn hex_pad_panel_rect() -> Rect {
        Rect::from_xywh(604, 304, 204, 226)
    }

    pub fn hex_key_rect(idx: usize) -> Rect {
        let row = (idx / 4) as i32;
        let col = (idx % 4) as i32;
        let x = 610 + col * 49;
        let y = 338 + row * 38;
        Rect::from_xywh(x, y, 45, 34)
    }

    // --- Units Tab ---

    pub fn unit_cat_rect(cat: UnitCategory) -> Rect {
        let idx = cat.index() as i32;
        let x = 12 + idx * 161;
        Rect::from_xywh(x, 126, 152, 32)
    }

    pub fn unit_summary_rect() -> Rect {
        Rect::from_xywh(12, 166, 796, 64)
    }

    pub fn unit_swap_rect() -> Rect {
        Rect::from_xywh(562, 180, 94, 36)
    }

    pub fn unit_copy_rect() -> Rect {
        Rect::from_xywh(664, 180, 134, 36)
    }

    pub fn unit_from_panel_rect() -> Rect {
        Rect::from_xywh(12, 238, 386, 292)
    }

    pub fn unit_from_list_rect() -> Rect {
        Rect::from_xywh(16, 266, 378, 258)
    }

    pub fn unit_to_panel_rect() -> Rect {
        Rect::from_xywh(410, 238, 398, 292)
    }

    pub fn unit_to_list_rect() -> Rect {
        Rect::from_xywh(414, 266, 390, 258)
    }

    pub fn unit_from_row_rect(idx: usize) -> Rect {
        Rect::from_xywh(20, 270 + (idx as i32) * 28, 370, 26)
    }

    pub fn unit_to_row_rect(idx: usize) -> Rect {
        Rect::from_xywh(418, 270 + (idx as i32) * 28, 382, 26)
    }

    // --- Variables Tab ---

    pub fn var_panel_rect() -> Rect {
        Rect::from_xywh(12, 126, 412, 404)
    }

    pub fn var_list_rect() -> Rect {
        Rect::from_xywh(16, 160, 404, 364)
    }

    pub fn var_reset_rect() -> Rect {
        Rect::from_xywh(324, 131, 92, 24)
    }

    pub fn var_row_rect(idx: usize) -> Rect {
        Rect::from_xywh(20, 164 + (idx as i32) * 33, 396, 30)
    }

    pub fn var_delete_rect(idx: usize) -> Rect {
        Rect::from_xywh(386, 168 + (idx as i32) * 33, 24, 22)
    }

    pub fn const_panel_rect() -> Rect {
        Rect::from_xywh(434, 126, 374, 224)
    }

    pub fn const_list_rect() -> Rect {
        Rect::from_xywh(438, 156, 366, 188)
    }

    pub fn const_row_rect(idx: usize) -> Rect {
        Rect::from_xywh(442, 160 + (idx as i32) * 30, 358, 26)
    }

    pub fn func_ref_panel_rect() -> Rect {
        Rect::from_xywh(434, 358, 374, 172)
    }
}

// ---------------------------------------------------------------------------
// Application State
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct SciCalcState {
    pub tab: CalcTab,
    pub angle_mode: AngleMode,
    pub expr: String,
    pub cursor: usize,
    pub input_focused: bool,
    pub env: VarEnv,
    pub history: Vec<HistoryEntry>,
    pub hist_scroll: usize,
    pub hist_nav: Option<usize>,
    pub preview: LivePreview,
    // Programmer mode state
    pub bit_width: BitWidth,
    pub prog_signed: bool,
    pub prog_value: i64,
    // Unit converter state
    pub unit_cat: UnitCategory,
    pub unit_from: usize,
    pub unit_to: usize,
    // Variables tab scroll
    pub var_scroll: usize,
    // Status & persistence
    pub status: String,
    pub status_is_err: bool,
    pub dirty_persist: bool,
    // Bounded Semantic Log v1
    pub sem_log: SemanticLogger,
}

impl Default for SciCalcState {
    fn default() -> Self {
        Self::new()
    }
}

impl SciCalcState {
    pub fn new() -> Self {
        let mut s = Self {
            tab: CalcTab::Scientific,
            angle_mode: AngleMode::Deg,
            expr: String::new(),
            cursor: 0,
            input_focused: true,
            env: VarEnv::new(),
            history: Vec::new(),
            hist_scroll: 0,
            hist_nav: None,
            preview: LivePreview::Empty,
            bit_width: BitWidth::Bits32,
            prog_signed: true,
            prog_value: 0,
            unit_cat: UnitCategory::Length,
            unit_from: 2, // m
            unit_to: 3,   // km
            var_scroll: 0,
            status: String::from("Ready — SciCalc Scientific & Programmer Calculator"),
            status_is_err: false,
            dirty_persist: false,
            sem_log: SemanticLogger::new("scicalc"),
        };
        s.seed_starter_history();
        s.set_expr("pi * r^2");
        s.set_status("Ready — type any expression and press Enter (DEG mode)", false);
        s.dirty_persist = false;
        s
    }

    fn seed_starter_history(&mut self) {
        let starters = [
            "r = 5",
            "45 * pi",
            "sin(30) + sqrt(16) + 2^3",
        ];
        for ex in starters {
            self.set_expr(ex);
            let _ = self.evaluate_current();
        }
        self.hist_scroll = 0;
    }

    pub fn eval_options(&self) -> EvalOptions {
        EvalOptions {
            angle_mode: self.angle_mode,
            caret_is_xor: self.tab == CalcTab::Programmer,
            bit_width: self.bit_width,
        }
    }

    pub fn set_status(&mut self, msg: impl Into<String>, is_err: bool) {
        self.status = msg.into();
        self.status_is_err = is_err;
    }

    pub fn switch_tab(&mut self, tab: CalcTab) {
        if self.tab != tab {
            self.tab = tab;
            self.recompute_preview();
            self.set_status(format!("Switched to {} mode", tab.label()), false);
            self.dirty_persist = true;
        }
    }

    pub fn toggle_angle_mode(&mut self) {
        self.angle_mode = self.angle_mode.toggle();
        self.recompute_preview();
        self.set_status(format!("Angle mode set to {}", self.angle_mode.label()), false);
        self.dirty_persist = true;
    }

    pub fn set_expr(&mut self, text: &str) {
        let mut clean = String::new();
        for ch in text.chars() {
            if matches!(ch, '\n' | '\r' | '\t') {
                continue;
            }
            if (ch as u32) < 0x20 || (ch as u32) == 0x7F {
                continue;
            }
            if clean.len() + ch.len_utf8() > MAX_EXPR_LEN {
                break;
            }
            clean.push(ch);
        }
        self.expr = clean;
        self.cursor = self.expr.len();
        self.hist_nav = None;
        self.recompute_preview();
    }

    pub fn clear_expr(&mut self) {
        self.expr.clear();
        self.cursor = 0;
        self.hist_nav = None;
        self.recompute_preview();
        self.set_status("Cleared expression input", false);
    }

    pub fn insert_str(&mut self, s: &str) {
        self.clamp_cursor();
        let mut added = false;
        for ch in s.chars() {
            if matches!(ch, '\n' | '\r' | '\t') || (ch as u32) < 0x20 || (ch as u32) == 0x7F {
                continue;
            }
            if self.expr.len() + ch.len_utf8() > MAX_EXPR_LEN {
                break;
            }
            self.expr.insert(self.cursor, ch);
            self.cursor += ch.len_utf8();
            added = true;
        }
        if added {
            self.hist_nav = None;
            self.recompute_preview();
        }
    }

    pub fn insert_char(&mut self, ch: char) -> bool {
        if (ch as u32) < 0x20 || (ch as u32) == 0x7F {
            return false;
        }
        self.clamp_cursor();
        if self.expr.len() + ch.len_utf8() > MAX_EXPR_LEN {
            return false;
        }
        self.expr.insert(self.cursor, ch);
        self.cursor += ch.len_utf8();
        self.hist_nav = None;
        self.recompute_preview();
        true
    }

    pub fn backspace(&mut self) -> bool {
        self.clamp_cursor();
        if self.cursor == 0 {
            return false;
        }
        let prev = prev_char_boundary(&self.expr, self.cursor);
        self.expr.drain(prev..self.cursor);
        self.cursor = prev;
        self.hist_nav = None;
        self.recompute_preview();
        true
    }

    pub fn delete(&mut self) -> bool {
        self.clamp_cursor();
        if self.cursor >= self.expr.len() {
            return false;
        }
        let next = next_char_boundary(&self.expr, self.cursor);
        self.expr.drain(self.cursor..next);
        self.hist_nav = None;
        self.recompute_preview();
        true
    }

    pub fn move_left(&mut self) {
        self.clamp_cursor();
        self.cursor = prev_char_boundary(&self.expr, self.cursor);
    }

    pub fn move_right(&mut self) {
        self.clamp_cursor();
        self.cursor = next_char_boundary(&self.expr, self.cursor);
    }

    pub fn move_home(&mut self) {
        self.cursor = 0;
    }

    pub fn move_end(&mut self) {
        self.cursor = self.expr.len();
    }

    pub fn place_cursor_from_x(&mut self, x: i32) {
        let text_left = Layout::expr_input_rect().left + 36;
        let col = ((x - text_left).max(0) / FONT_W) as usize;
        let mut cur = self.expr.len();
        for (idx, (bi, _)) in self.expr.char_indices().enumerate() {
            if idx == col {
                cur = bi;
                break;
            }
        }
        self.cursor = cur;
    }

    fn clamp_cursor(&mut self) {
        if self.cursor > self.expr.len() {
            self.cursor = self.expr.len();
        }
        while self.cursor > 0 && !self.expr.is_char_boundary(self.cursor) {
            self.cursor -= 1;
        }
    }

    pub fn recompute_preview(&mut self) {
        if self.expr.trim().is_empty() {
            self.preview = LivePreview::Empty;
            self.prog_value = self.env.ans.to_i64_saturating();
            return;
        }
        match preview_statement(&self.expr, &self.env, self.eval_options()) {
            Ok(out) => {
                let formatted = format_eval_value(&out.value);
                self.prog_value = out.value.to_i64_saturating();
                self.preview = LivePreview::Ok {
                    formatted,
                    value: out.value,
                    assigned_var: out.assigned_var,
                };
            }
            Err(e) => {
                self.preview = LivePreview::Err(e.message);
            }
        }
    }

    pub fn evaluate_current(&mut self) -> bool {
        let raw = self.expr.trim();
        if raw.is_empty() {
            self.set_status("Enter an expression to evaluate", true);
            return false;
        }
        let expr_owned = String::from(raw);
        let opts = self.eval_options();
        match eval_statement(&expr_owned, &mut self.env, opts) {
            Ok(out) => {
                let formatted = format_eval_value(&out.value);
                self.prog_value = out.value.to_i64_saturating();
                let entry = HistoryEntry {
                    expr: expr_owned.clone(),
                    result: formatted.clone(),
                    value: out.value.clone(),
                    angle_mode: self.angle_mode,
                    assigned_var: out.assigned_var.clone(),
                };
                self.history.insert(0, entry);
                if self.history.len() > MAX_HISTORY {
                    self.history.truncate(MAX_HISTORY);
                }
                self.hist_scroll = 0;
                self.hist_nav = None;
                self.preview = LivePreview::Ok {
                    formatted: formatted.clone(),
                    value: out.value,
                    assigned_var: out.assigned_var.clone(),
                };
                if let Some(vname) = out.assigned_var {
                    self.set_status(format!("Assigned {vname} = {formatted} (ans updated)"), false);
                } else {
                    self.set_status(format!("{expr_owned} = {formatted}"), false);
                }
                self.dirty_persist = true;
                true
            }
            Err(e) => {
                self.preview = LivePreview::Err(e.message.clone());
                self.set_status(format!("Error: {}", e.message), true);
                false
            }
        }
    }

    pub fn press_sci_key(&mut self, idx: usize) {
        let Some(key) = SCI_KEYS.get(idx) else {
            return;
        };
        self.input_focused = true;
        match key.action {
            KeyAction::Insert(s) => {
                self.insert_str(s);
                self.set_status(format!("Inserted '{}'", key.label), false);
            }
            KeyAction::Backspace => {
                self.backspace();
            }
            KeyAction::Clear => {
                self.clear_expr();
            }
            KeyAction::Evaluate => {
                let _ = self.evaluate_current();
            }
        }
    }

    pub fn press_hex_key(&mut self, idx: usize) {
        let Some(&(label, action)) = HEX_KEYS.get(idx) else {
            return;
        };
        self.input_focused = true;
        match action {
            KeyAction::Insert(s) => {
                self.insert_str(s);
                self.set_status(format!("Inserted '{label}'"), false);
            }
            KeyAction::Backspace => {
                self.backspace();
            }
            KeyAction::Clear => {
                self.clear_expr();
            }
            KeyAction::Evaluate => {
                let _ = self.evaluate_current();
            }
        }
    }

    pub fn recall_history(&mut self, hist_idx: usize) -> bool {
        let Some(item) = self.history.get(hist_idx).cloned() else {
            return false;
        };
        self.set_expr(&item.expr);
        self.input_focused = true;
        self.set_status(format!("Recalled: {} (= {})", item.expr, item.result), false);
        true
    }

    pub fn navigate_history(&mut self, dir: i32) -> bool {
        if self.history.is_empty() {
            return false;
        }
        let next = match self.hist_nav {
            None if dir < 0 => Some(0),
            None => return false,
            Some(cur) if dir < 0 => Some((cur + 1).min(self.history.len() - 1)),
            Some(0) => {
                self.hist_nav = None;
                self.expr.clear();
                self.cursor = 0;
                self.recompute_preview();
                return true;
            }
            Some(cur) => Some(cur - 1),
        };
        if let Some(idx) = next {
            let expr = self.history[idx].expr.clone();
            self.expr = expr;
            self.cursor = self.expr.len();
            self.hist_nav = Some(idx);
            self.recompute_preview();
            return true;
        }
        false
    }

    pub fn scroll_history(&mut self, delta: i32) -> bool {
        let max_scroll = self.history.len().saturating_sub(VISIBLE_HIST_ROWS);
        let new_scroll = if delta < 0 {
            self.hist_scroll.saturating_sub((-delta) as usize)
        } else {
            (self.hist_scroll + delta as usize).min(max_scroll)
        };
        if new_scroll != self.hist_scroll {
            self.hist_scroll = new_scroll;
            true
        } else {
            false
        }
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
        self.hist_scroll = 0;
        self.hist_nav = None;
        self.dirty_persist = true;
        self.set_status("Cleared calculation history", false);
    }

    /// Best text to copy when the user clicks "Copy Result" or presses Ctrl+C.
    pub fn result_copy_text(&self) -> String {
        if self.tab == CalcTab::Units {
            if let Some(v) = self.unit_converted_value() {
                return format_f64(v);
            }
        }
        match &self.preview {
            LivePreview::Ok { formatted, .. } => formatted.clone(),
            _ => format_eval_value(&self.env.ans),
        }
    }

    pub fn preview_badge_text(&self) -> String {
        match &self.preview {
            LivePreview::Empty => format!("ans = {}", format_eval_value(&self.env.ans)),
            LivePreview::Ok { formatted, assigned_var: Some(v), .. } => {
                format!("{v} = {formatted}")
            }
            LivePreview::Ok { formatted, assigned_var: None, .. } => {
                format!("= {formatted}")
            }
            LivePreview::Err(msg) => format!("! {msg}"),
        }
    }

    // --- Programmer Helpers ---

    pub fn prog_bases(&self) -> BaseStrings {
        format_bases(self.prog_value, self.bit_width, self.prog_signed)
    }

    pub fn set_bit_width(&mut self, width: BitWidth) {
        self.bit_width = width;
        self.recompute_preview();
        self.set_status(format!("Word width set to {}", width.label()), false);
        self.dirty_persist = true;
    }

    pub fn toggle_prog_signed(&mut self) {
        self.prog_signed = !self.prog_signed;
        self.set_status(
            if self.prog_signed {
                "Programmer display: Signed two's complement"
            } else {
                "Programmer display: Unsigned"
            },
            false,
        );
        self.dirty_persist = true;
    }

    pub fn toggle_bit(&mut self, bit: u8) -> bool {
        if (bit as u32) >= self.bit_width.bits() {
            return false;
        }
        let raw = ((self.prog_value as u64) & self.bit_width.mask()) ^ (1u64 << bit);
        let next_val = self.bit_width.sign_extend(raw);
        self.prog_value = next_val;
        let hex_lit = format!("0x{:X}", raw & self.bit_width.mask());
        self.set_expr(&hex_lit);
        self.set_status(format!("Toggled bit {bit} -> {hex_lit}"), false);
        true
    }

    pub fn apply_bit_quick(&mut self, act: BitQuickAction) {
        let mask = self.bit_width.mask();
        let cur = (self.prog_value as u64) & mask;
        let next = match act {
            BitQuickAction::Shl1 => cur.wrapping_shl(1) & mask,
            BitQuickAction::Shr1 => cur.wrapping_shr(1) & mask,
            BitQuickAction::Not => (!cur) & mask,
            BitQuickAction::Zero => 0,
        };
        self.prog_value = self.bit_width.sign_extend(next);
        let hex_lit = format!("0x{next:X}");
        self.set_expr(&hex_lit);
        self.set_status(format!("{} -> {hex_lit}", act.sem_label()), false);
    }

    pub fn copy_base(&mut self, kind: BaseKind) -> String {
        let b = self.prog_bases();
        let text = match kind {
            BaseKind::Hex => b.hex_raw,
            BaseKind::Dec => b.dec_raw,
            BaseKind::Oct => b.oct_raw,
            BaseKind::Bin => b.bin_raw,
        };
        self.set_status(format!("Copied {}: {text}", kind.label()), false);
        text
    }

    // --- Unit Converter Helpers ---

    pub fn unit_input_value(&self) -> f64 {
        match &self.preview {
            LivePreview::Ok { value, .. } if value.float.is_finite() => value.float,
            _ => {
                if self.env.ans.float.is_finite() && self.env.ans.float != 0.0 {
                    self.env.ans.float
                } else {
                    1.0
                }
            }
        }
    }

    pub fn unit_converted_value(&self) -> Option<f64> {
        convert_unit(self.unit_cat, self.unit_from, self.unit_to, self.unit_input_value())
    }

    pub fn unit_summary_text(&self) -> String {
        let units = self.unit_cat.units();
        let from_sym = units.get(self.unit_from).map(|u| u.symbol).unwrap_or("?");
        let to_sym = units.get(self.unit_to).map(|u| u.symbol).unwrap_or("?");
        let inp = format_f64(self.unit_input_value());
        match self.unit_converted_value() {
            Some(out) => format!("{inp} {from_sym} = {} {to_sym}", format_f64(out)),
            None => format!("{inp} {from_sym} -> {to_sym} (invalid)"),
        }
    }

    pub fn set_unit_category(&mut self, cat: UnitCategory) {
        self.unit_cat = cat;
        let (f, t) = cat.default_pair();
        self.unit_from = f;
        self.unit_to = t;
        self.set_status(format!("Unit category: {}", cat.label()), false);
    }

    pub fn swap_units(&mut self) {
        core::mem::swap(&mut self.unit_from, &mut self.unit_to);
        self.set_status(format!("Swapped units: {}", self.unit_summary_text()), false);
    }

    // --- Variables Helpers ---

    /// Visible variable entries: index 0 is always `ans`, followed by user variables.
    pub fn var_entry_count(&self) -> usize {
        1 + self.env.vars.len()
    }

    pub fn var_entry(&self, idx: usize) -> Option<(&str, &EvalValue, bool)> {
        if idx == 0 {
            return Some(("ans", &self.env.ans, false));
        }
        self.env.vars.get(idx - 1).map(|(k, v)| (k.as_str(), v, true))
    }

    pub fn insert_var_by_index(&mut self, idx: usize) -> bool {
        let Some((name, _, _)) = self.var_entry(idx) else {
            return false;
        };
        let owned = String::from(name);
        self.insert_str(&owned);
        self.input_focused = true;
        self.set_status(format!("Inserted variable '{owned}'"), false);
        true
    }

    pub fn delete_var_by_index(&mut self, idx: usize) -> bool {
        if idx == 0 {
            return false;
        }
        let Some((name, _)) = self.env.vars.get(idx - 1).cloned() else {
            return false;
        };
        if self.env.remove(&name) {
            self.recompute_preview();
            self.dirty_persist = true;
            self.set_status(format!("Deleted variable '{name}'"), false);
            return true;
        }
        false
    }

    pub fn reset_user_vars(&mut self) {
        self.env.clear_user_vars();
        self.var_scroll = 0;
        self.recompute_preview();
        self.dirty_persist = true;
        self.set_status("Cleared all user variables (ans kept)", false);
    }

    pub fn insert_const_by_index(&mut self, idx: usize) -> bool {
        let Some(c) = BUILTIN_CONSTS.get(idx) else {
            return false;
        };
        self.insert_str(c.name);
        self.input_focused = true;
        self.set_status(format!("Inserted constant '{}'", c.name), false);
        true
    }

    // --- Hit Testing ---

    pub fn hit_test(&self, x: i32, y: i32) -> Option<HitTarget> {
        for tab in CalcTab::ALL {
            if Layout::tab_rect(tab).contains_point(x, y) {
                return Some(HitTarget::Tab(tab));
            }
        }
        if Layout::deg_checkbox_rect().contains_point(x, y) {
            return Some(HitTarget::DegCheckbox);
        }
        if Layout::copy_result_rect().contains_point(x, y) {
            return Some(HitTarget::CopyResult);
        }
        if Layout::clear_history_rect().contains_point(x, y) {
            return Some(HitTarget::ClearHistory);
        }
        if Layout::expr_input_rect().contains_point(x, y) {
            return Some(HitTarget::ExprInput);
        }
        if Layout::preview_badge_rect().contains_point(x, y) {
            return Some(HitTarget::PreviewBadge);
        }
        if Layout::eval_btn_rect().contains_point(x, y) {
            return Some(HitTarget::EvalButton);
        }

        match self.tab {
            CalcTab::Scientific => {
                if Layout::hist_scroll_up_rect().contains_point(x, y) {
                    return Some(HitTarget::HistScrollUp);
                }
                if Layout::hist_scroll_down_rect().contains_point(x, y) {
                    return Some(HitTarget::HistScrollDown);
                }
                for vis in 0..VISIBLE_HIST_ROWS {
                    let hi = self.hist_scroll + vis;
                    if hi < self.history.len() && Layout::history_row_rect(vis).contains_point(x, y) {
                        return Some(HitTarget::HistoryRow(hi));
                    }
                }
                for idx in 0..SCI_KEYS.len() {
                    if Layout::sci_key_rect(idx).contains_point(x, y) {
                        return Some(HitTarget::SciKey(idx));
                    }
                }
            }
            CalcTab::Programmer => {
                for b in BaseKind::ALL {
                    if Layout::prog_base_row_rect(b).contains_point(x, y) {
                        return Some(HitTarget::ProgBaseRow(b));
                    }
                }
                for (idx, w) in BitWidth::ALL.iter().enumerate() {
                    if Layout::bit_width_rect(idx).contains_point(x, y) {
                        return Some(HitTarget::BitWidthBtn(*w));
                    }
                }
                if Layout::signed_checkbox_rect().contains_point(x, y) {
                    return Some(HitTarget::SignedCheckbox);
                }
                for idx in 0..BIT_OPS.len() {
                    if Layout::bit_op_rect(idx).contains_point(x, y) {
                        return Some(HitTarget::BitOpBtn(idx));
                    }
                }
                for (idx, qa) in BitQuickAction::ALL.iter().enumerate() {
                    if Layout::bit_quick_rect(idx).contains_point(x, y) {
                        return Some(HitTarget::BitQuick(*qa));
                    }
                }
                for bit in 0..64u8 {
                    if (bit as u32) < self.bit_width.bits()
                        && Layout::bit_cell_rect(bit).contains_point(x, y)
                    {
                        return Some(HitTarget::BitCell(bit));
                    }
                }
                for idx in 0..HEX_KEYS.len() {
                    if Layout::hex_key_rect(idx).contains_point(x, y) {
                        return Some(HitTarget::HexKey(idx));
                    }
                }
            }
            CalcTab::Units => {
                for cat in UnitCategory::ALL {
                    if Layout::unit_cat_rect(cat).contains_point(x, y) {
                        return Some(HitTarget::UnitCategoryBtn(cat));
                    }
                }
                if Layout::unit_swap_rect().contains_point(x, y) {
                    return Some(HitTarget::UnitSwap);
                }
                if Layout::unit_copy_rect().contains_point(x, y) {
                    return Some(HitTarget::UnitCopy);
                }
                let ulen = self.unit_cat.units().len();
                for i in 0..ulen {
                    if Layout::unit_from_row_rect(i).contains_point(x, y) {
                        return Some(HitTarget::UnitFromRow(i));
                    }
                    if Layout::unit_to_row_rect(i).contains_point(x, y) {
                        return Some(HitTarget::UnitToRow(i));
                    }
                }
            }
            CalcTab::Variables => {
                if Layout::var_reset_rect().contains_point(x, y) {
                    return Some(HitTarget::VarResetBtn);
                }
                let total = self.var_entry_count();
                for vis in 0..VISIBLE_VAR_ROWS {
                    let vi = self.var_scroll + vis;
                    if vi < total {
                        if vi > 0 && Layout::var_delete_rect(vis).contains_point(x, y) {
                            return Some(HitTarget::VarDelete(vi));
                        }
                        if Layout::var_row_rect(vis).contains_point(x, y) {
                            return Some(HitTarget::VarRow(vi));
                        }
                    }
                }
                for i in 0..BUILTIN_CONSTS.len() {
                    if Layout::const_row_rect(i).contains_point(x, y) {
                        return Some(HitTarget::ConstRow(i));
                    }
                }
            }
        }
        None
    }

    pub fn scroll_vars(&mut self, delta: i32) -> bool {
        let max_s = self.var_entry_count().saturating_sub(VISIBLE_VAR_ROWS);
        let next = if delta < 0 {
            self.var_scroll.saturating_sub((-delta) as usize)
        } else {
            (self.var_scroll + delta as usize).min(max_s)
        };
        if next != self.var_scroll {
            self.var_scroll = next;
            true
        } else {
            false
        }
    }

    pub fn scroll_at(&mut self, x: i32, y: i32, delta: i32) -> bool {
        match self.tab {
            CalcTab::Scientific if Layout::history_panel_rect().contains_point(x, y) => {
                self.scroll_history(delta)
            }
            CalcTab::Variables if Layout::var_panel_rect().contains_point(x, y) => {
                self.scroll_vars(delta)
            }
            _ => false,
        }
    }

    // --- Safe Plaintext Persistence (zero panics on malformed input) ---

    pub fn serialize_state(&self) -> String {
        let mut out = String::from("SCICALC1\n");
        out.push_str(&format!("angle={}\n", self.angle_mode.label()));
        out.push_str(&format!("tab={}\n", self.tab.index()));
        out.push_str(&format!("width={}\n", self.bit_width.bits()));
        out.push_str(&format!("signed={}\n", if self.prog_signed { 1 } else { 0 }));
        out.push_str(&format!("ans={}\n", format_eval_value(&self.env.ans)));
        for (name, val) in &self.env.vars {
            out.push_str(&format!("var={}={}\n", name, format_eval_value(val)));
        }
        for h in self.history.iter().take(MAX_HISTORY) {
            let safe_expr = h.expr.replace(['\n', '\r', '|'], " ");
            let safe_res = h.result.replace(['\n', '\r', '|'], " ");
            out.push_str(&format!(
                "hist={}|{}|{}\n",
                h.angle_mode.label(),
                safe_expr,
                safe_res
            ));
        }
        out
    }

    pub fn deserialize_state(&mut self, raw: &str) -> bool {
        let mut lines = raw.lines();
        if lines.next() != Some("SCICALC1") {
            return false;
        }
        let mut loaded_hist: Vec<HistoryEntry> = Vec::new();
        let mut loaded_vars: Vec<(String, EvalValue)> = Vec::new();
        let mut loaded_ans = self.env.ans.clone();

        for line in lines.take(256) {
            if let Some(v) = line.strip_prefix("angle=") {
                self.angle_mode = if v == "RAD" { AngleMode::Rad } else { AngleMode::Deg };
            } else if let Some(v) = line.strip_prefix("tab=") {
                if let Ok(idx) = v.parse::<usize>() {
                    if let Some(t) = CalcTab::from_index(idx) {
                        self.tab = t;
                    }
                }
            } else if let Some(v) = line.strip_prefix("width=") {
                self.bit_width = match v {
                    "64" => BitWidth::Bits64,
                    "16" => BitWidth::Bits16,
                    "8" => BitWidth::Bits8,
                    _ => BitWidth::Bits32,
                };
            } else if let Some(v) = line.strip_prefix("signed=") {
                self.prog_signed = v != "0";
            } else if let Some(v) = line.strip_prefix("ans=") {
                if let Ok(f) = v.parse::<f64>() {
                    if f.is_finite() {
                        loaded_ans = EvalValue { float: f, int: v.parse::<i64>().ok() };
                    }
                }
            } else if let Some(rest) = line.strip_prefix("var=") {
                if loaded_vars.len() < 64 {
                    if let Some((name, val_str)) = rest.split_once('=') {
                        if let Ok(f) = val_str.parse::<f64>() {
                            if f.is_finite() && !name.is_empty() {
                                loaded_vars.push((
                                    String::from(name),
                                    EvalValue { float: f, int: val_str.parse::<i64>().ok() },
                                ));
                            }
                        }
                    }
                }
            } else if let Some(rest) = line.strip_prefix("hist=") {
                if loaded_hist.len() < MAX_HISTORY {
                    let mut parts = rest.splitn(3, '|');
                    if let (Some(ang), Some(ex), Some(res)) =
                        (parts.next(), parts.next(), parts.next())
                    {
                        if !ex.is_empty() && !res.is_empty() {
                            let val = EvalValue {
                                float: res.parse::<f64>().unwrap_or(0.0),
                                int: res.parse::<i64>().ok(),
                            };
                            loaded_hist.push(HistoryEntry {
                                expr: String::from(ex),
                                result: String::from(res),
                                value: val,
                                angle_mode: if ang == "RAD" {
                                    AngleMode::Rad
                                } else {
                                    AngleMode::Deg
                                },
                                assigned_var: None,
                            });
                        }
                    }
                }
            }
        }

        self.env.ans = loaded_ans;
        if !loaded_vars.is_empty() {
            self.env.vars = loaded_vars;
            self.env.vars.sort_by(|a, b| a.0.cmp(&b.0));
        }
        if !loaded_hist.is_empty() {
            self.history = loaded_hist;
            self.hist_scroll = 0;
        }
        self.recompute_preview();
        self.dirty_persist = false;
        true
    }
}

fn prev_char_boundary(s: &str, mut idx: usize) -> usize {
    if idx == 0 {
        return 0;
    }
    idx = idx.min(s.len()) - 1;
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn next_char_boundary(s: &str, mut idx: usize) -> usize {
    if idx >= s.len() {
        return s.len();
    }
    idx += 1;
    while idx < s.len() && !s.is_char_boundary(idx) {
        idx += 1;
    }
    idx
}

// ---------------------------------------------------------------------------
// Comprehensive Host Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expr::{eval_statement, format_bases, format_eval_value, BitWidth};

    fn eval_ok(expr: &str, env: &mut VarEnv, opts: EvalOptions) -> f64 {
        eval_statement(expr, env, opts).expect("eval failed").value.float
    }

    fn approx_eq(a: f64, b: f64, eps: f64) {
        assert!(
            libm::fabs(a - b) <= eps,
            "expected {a} ≈ {b} (diff {}, eps {eps})",
            libm::fabs(a - b)
        );
    }

    #[test]
    fn precedence_right_assoc_power_and_implicit_mul() {
        let mut env = VarEnv::new();
        let opts = EvalOptions::default();
        approx_eq(eval_ok("2 + 3 * 4", &mut env, opts), 14.0, 1e-12);
        approx_eq(eval_ok("2^3^2", &mut env, opts), 512.0, 1e-12);
        approx_eq(eval_ok("-2^2", &mut env, opts), -4.0, 1e-12);
        approx_eq(eval_ok("(-2)^2", &mut env, opts), 4.0, 1e-12);
        approx_eq(eval_ok("2^-3", &mut env, opts), 0.125, 1e-12);
        approx_eq(eval_ok("3(4+5)", &mut env, opts), 27.0, 1e-12);
        approx_eq(eval_ok("(2+3)(4+5)", &mut env, opts), 45.0, 1e-12);
        approx_eq(eval_ok("2*pi", &mut env, opts), core::f64::consts::TAU, 1e-12);
        approx_eq(eval_ok("2pi", &mut env, opts), core::f64::consts::TAU, 1e-12);
        approx_eq(eval_ok("1.5e-3 * 1000", &mut env, opts), 1.5, 1e-12);
        approx_eq(eval_ok("17 % 5", &mut env, opts), 2.0, 1e-12);
    }

    #[test]
    fn hex_binary_octal_literals_and_constants() {
        let mut env = VarEnv::new();
        let opts = EvalOptions::default();
        approx_eq(eval_ok("0xFF", &mut env, opts), 255.0, 1e-12);
        approx_eq(eval_ok("0b1010", &mut env, opts), 10.0, 1e-12);
        approx_eq(eval_ok("0o77", &mut env, opts), 63.0, 1e-12);
        approx_eq(eval_ok("0xFF + 0b1010 + 0o77", &mut env, opts), 328.0, 1e-12);
        approx_eq(eval_ok("tau / pi", &mut env, opts), 2.0, 1e-12);
        approx_eq(eval_ok("phi^2 - phi - 1", &mut env, opts), 0.0, 1e-12);
        approx_eq(eval_ok("c", &mut env, opts), 299_792_458.0, 1e-12);
        approx_eq(eval_ok("g", &mut env, opts), 9.80665, 1e-12);
        approx_eq(eval_ok("ln(e)", &mut env, opts), 1.0, 1e-12);
    }

    #[test]
    fn trig_deg_vs_rad_and_hyperbolic_functions() {
        let mut env = VarEnv::new();
        let deg = EvalOptions { angle_mode: AngleMode::Deg, ..EvalOptions::default() };
        let rad = EvalOptions { angle_mode: AngleMode::Rad, ..EvalOptions::default() };

        approx_eq(eval_ok("sin(30)", &mut env, deg), 0.5, 1e-12);
        approx_eq(eval_ok("cos(60)", &mut env, deg), 0.5, 1e-12);
        approx_eq(eval_ok("cos(90)", &mut env, deg), 0.0, 1e-12);
        approx_eq(eval_ok("tan(45)", &mut env, deg), 1.0, 1e-12);
        approx_eq(eval_ok("asin(0.5)", &mut env, deg), 30.0, 1e-12);
        approx_eq(eval_ok("acos(0.5)", &mut env, deg), 60.0, 1e-12);
        approx_eq(eval_ok("atan(1)", &mut env, deg), 45.0, 1e-12);

        approx_eq(eval_ok("sin(pi / 2)", &mut env, rad), 1.0, 1e-12);
        approx_eq(eval_ok("cos(pi)", &mut env, rad), -1.0, 1e-12);
        approx_eq(eval_ok("atan(1)", &mut env, rad), core::f64::consts::FRAC_PI_4, 1e-12);

        approx_eq(eval_ok("sinh(0) + cosh(0) + tanh(0)", &mut env, deg), 1.0, 1e-12);
        assert!(eval_statement("tan(90)", &mut env, deg).is_err());
        assert!(eval_statement("asin(2)", &mut env, deg).is_err());
    }

    #[test]
    fn scientific_combinatorics_and_integer_functions() {
        let mut env = VarEnv::new();
        let opts = EvalOptions::default();

        approx_eq(eval_ok("sqrt(144)", &mut env, opts), 12.0, 1e-12);
        approx_eq(eval_ok("cbrt(27)", &mut env, opts), 3.0, 1e-12);
        approx_eq(eval_ok("abs(-42.5)", &mut env, opts), 42.5, 1e-12);
        approx_eq(eval_ok("log10(1000)", &mut env, opts), 3.0, 1e-12);
        approx_eq(eval_ok("log2(1024)", &mut env, opts), 10.0, 1e-12);
        approx_eq(eval_ok("exp(0)", &mut env, opts), 1.0, 1e-12);
        approx_eq(eval_ok("floor(3.9)", &mut env, opts), 3.0, 1e-12);
        approx_eq(eval_ok("ceil(3.1)", &mut env, opts), 4.0, 1e-12);
        approx_eq(eval_ok("round(3.6)", &mut env, opts), 4.0, 1e-12);
        approx_eq(eval_ok("fact(6)", &mut env, opts), 720.0, 1e-12);
        approx_eq(eval_ok("5!", &mut env, opts), 120.0, 1e-12);
        approx_eq(eval_ok("ncr(10, 3)", &mut env, opts), 120.0, 1e-12);
        approx_eq(eval_ok("npr(10, 3)", &mut env, opts), 720.0, 1e-12);
        approx_eq(eval_ok("gcd(48, 18)", &mut env, opts), 6.0, 1e-12);
        approx_eq(eval_ok("min(9, -3, 4)", &mut env, opts), -3.0, 1e-12);
        approx_eq(eval_ok("max(9, -3, 4)", &mut env, opts), 9.0, 1e-12);
        approx_eq(eval_ok("pow(2, 10)", &mut env, opts), 1024.0, 1e-12);
    }

    #[test]
    fn variables_assignment_and_ans_auto_update() {
        let mut st = SciCalcState::new();
        assert_eq!(st.history.len(), 3);
        st.set_expr("x = 42");
        assert!(st.evaluate_current());
        assert_eq!(st.env.get("x").unwrap().int, Some(42));
        assert_eq!(st.env.ans.int, Some(42));

        st.set_expr("ans * 2 + x");
        assert!(st.evaluate_current());
        assert_eq!(st.env.ans.int, Some(126));

        // Built-in constants cannot be overwritten
        st.set_expr("pi = 3");
        assert!(!st.evaluate_current());
        assert!(st.status_is_err);
    }

    #[test]
    fn programmer_bitwise_ops_and_base_inspector() {
        let mut st = SciCalcState::new();
        st.switch_tab(CalcTab::Programmer);

        st.set_expr("0xFF & 0x0F");
        assert!(st.evaluate_current());
        assert_eq!(st.prog_value, 0x0F);

        st.set_expr("0xA0 | 0x05");
        assert!(st.evaluate_current());
        assert_eq!(st.prog_value, 0xA5);

        // In Programmer mode, `^` is bitwise XOR!
        st.set_expr("0xFF ^ 0x0F");
        assert!(st.evaluate_current());
        assert_eq!(st.prog_value, 0xF0);

        st.set_expr("(1 << 8) >> 2");
        assert!(st.evaluate_current());
        assert_eq!(st.prog_value, 64);

        let bases = format_bases(255, BitWidth::Bits16, true);
        assert_eq!(bases.hex_raw, "0xFF");
        assert_eq!(bases.dec_raw, "255");
        assert_eq!(bases.oct_raw, "0o377");
        assert_eq!(bases.bin_raw, "0b11111111");

        // Bit toggle flips bit 0 cleanly
        st.set_expr("0xF0");
        assert!(st.toggle_bit(0));
        assert_eq!(st.prog_value, 0xF1);
        assert_eq!(st.expr, "0xF1");
    }

    #[test]
    fn unit_converter_all_five_categories() {
        // Length: 1 km == 1000 m
        approx_eq(convert_unit(UnitCategory::Length, 3, 2, 1.0).unwrap(), 1000.0, 1e-9);
        // Mass: 1 kg == 1000 g
        approx_eq(convert_unit(UnitCategory::Mass, 2, 1, 1.0).unwrap(), 1000.0, 1e-9);
        // Temperature: 100 C == 212 F, 0 C == 273.15 K
        approx_eq(convert_unit(UnitCategory::Temperature, 0, 1, 100.0).unwrap(), 212.0, 1e-9);
        approx_eq(convert_unit(UnitCategory::Temperature, 0, 2, 0.0).unwrap(), 273.15, 1e-9);
        approx_eq(convert_unit(UnitCategory::Temperature, 1, 0, 32.0).unwrap(), 0.0, 1e-9);
        // Data Storage: 1024 MiB == 1 GiB, 1024 KiB == 1 MiB
        approx_eq(convert_unit(UnitCategory::DataStorage, 4, 6, 1024.0).unwrap(), 1.0, 1e-9);
        approx_eq(convert_unit(UnitCategory::DataStorage, 2, 4, 1024.0).unwrap(), 1.0, 1e-9);
        // Time: 3600 s == 1 h
        approx_eq(convert_unit(UnitCategory::Time, 1, 3, 3600.0).unwrap(), 1.0, 1e-9);
    }

    #[test]
    fn malformed_inputs_never_panic_and_report_clean_errors() {
        let mut env = VarEnv::new();
        let opts = EvalOptions::default();
        let bad_cases = [
            "",
            "   ",
            "1 / 0",
            "10 % 0",
            "sqrt(-1)",
            "ln(0)",
            "log10(-5)",
            "log2(0)",
            "fact(-1)",
            "fact(200)",
            "fact(2.5)",
            "0x",
            "0b2",
            "0o9",
            "((1+2)",
            "1+2)",
            "unknown_var + 1",
            "sin()",
            "sin(1, 2)",
            "1 << 99",
            "((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((1))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))",
        ];
        for expr in bad_cases {
            assert!(
                eval_statement(expr, &mut env, opts).is_err(),
                "expected error for malformed input: {expr:?}"
            );
        }
    }

    #[test]
    fn formatting_matches_clean_scientific_expectations() {
        let mut env = VarEnv::new();
        let out = eval_statement("45 * pi", &mut env, EvalOptions::default()).unwrap();
        assert_eq!(format_eval_value(&out.value), "141.37166941");

        let out2 = eval_statement("0.1 + 0.2", &mut env, EvalOptions::default()).unwrap();
        assert_eq!(format_eval_value(&out2.value), "0.3");
    }

    #[test]
    fn persistence_round_trip_and_corrupt_input_safety() {
        let mut st = SciCalcState::new();
        st.toggle_angle_mode(); // RAD
        st.set_expr("velocity = 12.5");
        assert!(st.evaluate_current());
        let saved = st.serialize_state();

        let mut restored = SciCalcState::new();
        assert!(restored.deserialize_state(&saved));
        assert_eq!(restored.angle_mode, AngleMode::Rad);
        approx_eq(restored.env.get("velocity").unwrap().float, 12.5, 1e-9);

        // Corrupted payload is cleanly rejected without panicking
        assert!(!restored.deserialize_state("GARBAGE\n\0\u{FF}\nvar=bad=notnum"));
    }

    #[test]
    fn hit_testing_bounds_and_keypad_actions() {
        let mut st = SciCalcState::new();
        st.clear_expr();

        // Click '7', '*', '6', '=' via layout centers
        let click_key = |st: &mut SciCalcState, idx: usize| {
            let r = Layout::sci_key_rect(idx);
            let cx = (r.left + r.right) / 2;
            let cy = (r.top + r.bottom) / 2;
            assert_eq!(st.hit_test(cx, cy), Some(HitTarget::SciKey(idx)));
            st.press_sci_key(idx);
        };
        click_key(&mut st, 14); // 7
        click_key(&mut st, 23); // *
        click_key(&mut st, 22); // 6
        click_key(&mut st, 35); // =
        assert_eq!(st.env.ans.int, Some(42));

        // Out-of-bounds clicks never panic
        assert_eq!(st.hit_test(-10, -10), None);
        assert_eq!(st.hit_test(9999, 9999), None);
    }
}
