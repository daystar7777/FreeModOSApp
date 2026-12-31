//! Pure, `no_std + alloc`, zero-float game engines, layout geometry, hit-testing,
//! and high-score serialization for ArcadePack 3-in-1 (Tetris, 2048, Gomoku).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::Rect;

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIN_W: u32 = 820;
pub const WIN_H: u32 = 560;

pub const TETRIS_W: usize = 10;
pub const TETRIS_H: usize = 20;
pub const GOMOKU_N: usize = 15;

/// Simple deterministic XorShift64 PRNG (zero-float, `no_std`).
#[derive(Clone, Copy, Debug)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        let s = if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        };
        Self { state: s }
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    pub fn next_usize(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            return 0;
        }
        (self.next_u64() as usize) % bound
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameTab {
    Tetris,
    Game2048,
    Gomoku,
}

impl GameTab {
    pub fn next(self) -> Self {
        match self {
            Self::Tetris => Self::Game2048,
            Self::Game2048 => Self::Gomoku,
            Self::Gomoku => Self::Tetris,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Tetris => Self::Gomoku,
            Self::Game2048 => Self::Tetris,
            Self::Gomoku => Self::Game2048,
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::Tetris => "tetris",
            Self::Game2048 => "2048",
            Self::Gomoku => "gomoku",
        }
    }
}

// ============================================================================
// Game 1: Tetris
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PieceKind {
    I = 1,
    O = 2,
    T = 3,
    S = 4,
    Z = 5,
    J = 6,
    L = 7,
}

impl PieceKind {
    pub const ALL: [Self; 7] = [
        Self::I,
        Self::O,
        Self::T,
        Self::S,
        Self::Z,
        Self::J,
        Self::L,
    ];

    pub fn id(self) -> u8 {
        self as u8
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::I => "I",
            Self::O => "O",
            Self::T => "T",
            Self::S => "S",
            Self::Z => "Z",
            Self::J => "J",
            Self::L => "L",
        }
    }

    /// 4 cells `(dx, dy)` in a 4x4 local grid for rotation `rot & 3`.
    pub const fn cells(self, rot: u8) -> [(i32, i32); 4] {
        match (self, rot & 3) {
            (Self::I, 0) => [(0, 1), (1, 1), (2, 1), (3, 1)],
            (Self::I, 1) => [(2, 0), (2, 1), (2, 2), (2, 3)],
            (Self::I, 2) => [(0, 2), (1, 2), (2, 2), (3, 2)],
            (Self::I, _) => [(1, 0), (1, 1), (1, 2), (1, 3)],

            (Self::O, _) => [(1, 0), (2, 0), (1, 1), (2, 1)],

            (Self::T, 0) => [(1, 0), (0, 1), (1, 1), (2, 1)],
            (Self::T, 1) => [(1, 0), (1, 1), (2, 1), (1, 2)],
            (Self::T, 2) => [(0, 1), (1, 1), (2, 1), (1, 2)],
            (Self::T, _) => [(1, 0), (0, 1), (1, 1), (1, 2)],

            (Self::S, 0) => [(1, 0), (2, 0), (0, 1), (1, 1)],
            (Self::S, 1) => [(1, 0), (1, 1), (2, 1), (2, 2)],
            (Self::S, 2) => [(1, 1), (2, 1), (0, 2), (1, 2)],
            (Self::S, _) => [(0, 0), (0, 1), (1, 1), (1, 2)],

            (Self::Z, 0) => [(0, 0), (1, 0), (1, 1), (2, 1)],
            (Self::Z, 1) => [(2, 0), (1, 1), (2, 1), (1, 2)],
            (Self::Z, 2) => [(0, 1), (1, 1), (1, 2), (2, 2)],
            (Self::Z, _) => [(1, 0), (0, 1), (1, 1), (0, 2)],

            (Self::J, 0) => [(0, 0), (0, 1), (1, 1), (2, 1)],
            (Self::J, 1) => [(1, 0), (2, 0), (1, 1), (1, 2)],
            (Self::J, 2) => [(0, 1), (1, 1), (2, 1), (2, 2)],
            (Self::J, _) => [(1, 0), (1, 1), (0, 2), (1, 2)],

            (Self::L, 0) => [(2, 0), (0, 1), (1, 1), (2, 1)],
            (Self::L, 1) => [(1, 0), (1, 1), (1, 2), (2, 2)],
            (Self::L, 2) => [(0, 1), (1, 1), (2, 1), (0, 2)],
            (Self::L, _) => [(0, 0), (1, 0), (1, 1), (1, 2)],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActivePiece {
    pub kind: PieceKind,
    pub rot: u8,
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Debug)]
pub struct TetrisGame {
    pub board: [[u8; TETRIS_W]; TETRIS_H],
    pub active: ActivePiece,
    pub hold: Option<PieceKind>,
    pub hold_used: bool,
    pub queue: Vec<PieceKind>,
    pub score: u32,
    pub lines: u32,
    pub level: u32,
    pub combo: u32,
    pub paused: bool,
    pub game_over: bool,
    pub last_event: &'static str,
    rng: Rng,
}

impl TetrisGame {
    /// Rich playable first-launch starter challenge so the UI immediately showcases
    /// colorful blocks, ghost preview, hold slot, next queue, and an imminent line clear.
    pub fn new_starter(seed: u64) -> Self {
        let mut g = Self {
            board: [[0u8; TETRIS_W]; TETRIS_H],
            active: ActivePiece {
                kind: PieceKind::T,
                rot: 0,
                x: 4,
                y: 3,
            },
            hold: Some(PieceKind::I),
            hold_used: false,
            queue: Vec::new(),
            score: 420,
            lines: 3,
            level: 1,
            combo: 0,
            paused: false,
            game_over: false,
            last_event: "Starter Challenge - Drop & Clear!",
            rng: Rng::new(seed ^ 0x5445_5452_4953),
        };
        // Neat colorful 3-row starter foundation with an open T/I slot in column 5-6
        let rows: [(usize, [u8; TETRIS_W]); 4] = [
            (16, [0, 0, 0, 0, 0, 0, 0, 0, 4, 0]),
            (17, [7, 0, 0, 3, 3, 0, 0, 4, 4, 2]),
            (18, [7, 7, 6, 3, 5, 5, 0, 1, 2, 2]),
            (19, [7, 6, 6, 6, 4, 5, 0, 1, 1, 1]),
        ];
        for (r, row) in rows {
            g.board[r] = row;
        }
        g.queue.push(PieceKind::L);
        g.queue.push(PieceKind::O);
        g.queue.push(PieceKind::S);
        g.queue.push(PieceKind::J);
        g.queue.push(PieceKind::Z);
        g.ensure_queue();
        g
    }

    /// Clean empty 10x20 Tetris game starting at score 0.
    pub fn new_fresh(seed: u64) -> Self {
        let mut g = Self {
            board: [[0u8; TETRIS_W]; TETRIS_H],
            active: ActivePiece {
                kind: PieceKind::T,
                rot: 0,
                x: 3,
                y: 0,
            },
            hold: None,
            hold_used: false,
            queue: Vec::new(),
            score: 0,
            lines: 0,
            level: 1,
            combo: 0,
            paused: false,
            game_over: false,
            last_event: "New Game Ready",
            rng: Rng::new(seed ^ 0xA1B2_C3D4_E5F6),
        };
        g.ensure_queue();
        g.spawn_next();
        g
    }

    fn ensure_queue(&mut self) {
        while self.queue.len() < 7 {
            let mut bag = PieceKind::ALL;
            // Fisher-Yates shuffle
            for i in (1..bag.len()).rev() {
                let j = self.rng.next_usize(i + 1);
                bag.swap(i, j);
            }
            for p in bag {
                self.queue.push(p);
            }
        }
    }

    pub fn next_preview(&self) -> [PieceKind; 3] {
        [
            self.queue.first().copied().unwrap_or(PieceKind::I),
            self.queue.get(1).copied().unwrap_or(PieceKind::O),
            self.queue.get(2).copied().unwrap_or(PieceKind::T),
        ]
    }

    pub fn drop_interval_ms(&self) -> u64 {
        let lvl = self.level.saturating_sub(1) as u64;
        850u64.saturating_sub(lvl.saturating_mul(70)).max(120)
    }

    /// Height (0..=20) of locked blocks in each column (used for semantic board summary).
    pub fn column_heights(&self) -> [u8; TETRIS_W] {
        let mut h = [0u8; TETRIS_W];
        for c in 0..TETRIS_W {
            for r in 0..TETRIS_H {
                if self.board[r][c] != 0 {
                    h[c] = (TETRIS_H - r) as u8;
                    break;
                }
            }
        }
        h
    }

    pub fn fits(&self, piece: ActivePiece) -> bool {
        for (dx, dy) in piece.kind.cells(piece.rot) {
            let nx = piece.x + dx;
            let ny = piece.y + dy;
            if nx < 0 || nx >= TETRIS_W as i32 || ny >= TETRIS_H as i32 {
                return false;
            }
            if ny >= 0 && self.board[ny as usize][nx as usize] != 0 {
                return false;
            }
        }
        true
    }

    pub fn ghost_y(&self) -> i32 {
        let mut test = self.active;
        while self.fits(ActivePiece {
            y: test.y + 1,
            ..test
        }) {
            test.y += 1;
        }
        test.y
    }

    pub fn toggle_pause(&mut self) -> bool {
        if self.game_over {
            return false;
        }
        self.paused = !self.paused;
        self.last_event = if self.paused { "Paused" } else { "Resumed" };
        true
    }

    pub fn move_horiz(&mut self, dx: i32) -> bool {
        if self.paused || self.game_over {
            return false;
        }
        let cand = ActivePiece {
            x: self.active.x + dx,
            ..self.active
        };
        if self.fits(cand) {
            self.active = cand;
            true
        } else {
            false
        }
    }

    pub fn rotate(&mut self, cw: bool) -> bool {
        if self.paused || self.game_over {
            return false;
        }
        let new_rot = if cw {
            (self.active.rot + 1) & 3
        } else {
            (self.active.rot + 3) & 3
        };
        // SRS-inspired kick sequence
        const KICKS: [(i32, i32); 8] = [
            (0, 0),
            (-1, 0),
            (1, 0),
            (0, -1),
            (-2, 0),
            (2, 0),
            (-1, -1),
            (1, -1),
        ];
        for (kx, ky) in KICKS {
            let cand = ActivePiece {
                rot: new_rot,
                x: self.active.x + kx,
                y: self.active.y + ky,
                ..self.active
            };
            if self.fits(cand) {
                self.active = cand;
                self.last_event = if cw { "Rotated CW" } else { "Rotated CCW" };
                return true;
            }
        }
        false
    }

    pub fn hold_piece(&mut self) -> bool {
        if self.paused || self.game_over || self.hold_used {
            return false;
        }
        let cur = self.active.kind;
        if let Some(prev) = self.hold.replace(cur) {
            self.active = ActivePiece {
                kind: prev,
                rot: 0,
                x: 3,
                y: 0,
            };
            if !self.fits(self.active) {
                self.game_over = true;
                self.last_event = "Game Over!";
            } else {
                self.last_event = "Swapped Hold Piece";
            }
        } else {
            self.hold = Some(cur);
            self.spawn_next();
            if !self.game_over {
                self.last_event = "Held Piece";
            }
        }
        self.hold_used = true;
        true
    }

    /// Soft drop by 1 row (awards +1 point if moved; locks if blocked).
    pub fn soft_drop(&mut self) -> bool {
        if self.paused || self.game_over {
            return false;
        }
        let cand = ActivePiece {
            y: self.active.y + 1,
            ..self.active
        };
        if self.fits(cand) {
            self.active = cand;
            self.score = self.score.saturating_add(1);
            true
        } else {
            self.lock_and_spawn();
            true
        }
    }

    /// Automatic gravity tick (no soft-drop bonus).
    pub fn tick(&mut self) -> bool {
        if self.paused || self.game_over {
            return false;
        }
        let cand = ActivePiece {
            y: self.active.y + 1,
            ..self.active
        };
        if self.fits(cand) {
            self.active = cand;
            true
        } else {
            self.lock_and_spawn();
            true
        }
    }

    /// Hard drop immediately to ghost position (+2 points per row dropped).
    pub fn hard_drop(&mut self) -> bool {
        if self.paused || self.game_over {
            return false;
        }
        let gy = self.ghost_y();
        let dist = (gy - self.active.y).max(0) as u32;
        self.active.y = gy;
        self.score = self.score.saturating_add(dist.saturating_mul(2));
        let lines_before = self.lines;
        self.lock_and_spawn();
        if !self.game_over && self.lines == lines_before {
            self.last_event = "Hard Drop";
        }
        true
    }

    fn lock_and_spawn(&mut self) {
        let id = self.active.kind.id();
        for (dx, dy) in self.active.kind.cells(self.active.rot) {
            let nx = self.active.x + dx;
            let ny = self.active.y + dy;
            if ny >= 0 && ny < TETRIS_H as i32 && nx >= 0 && nx < TETRIS_W as i32 {
                self.board[ny as usize][nx as usize] = id;
            }
        }
        let cleared = self.clear_full_lines();
        if cleared > 0 {
            self.combo = self.combo.saturating_add(1);
            let base = match cleared {
                1 => 100,
                2 => 300,
                3 => 500,
                _ => 800,
            };
            let combo_bonus = self.combo.saturating_sub(1).saturating_mul(50);
            self.score = self
                .score
                .saturating_add((base + combo_bonus).saturating_mul(self.level));
            self.lines = self.lines.saturating_add(cleared);
            self.level = 1 + (self.lines / 10);
            self.last_event = match cleared {
                1 => "SINGLE! +100",
                2 => "DOUBLE! +300",
                3 => "TRIPLE! +500",
                _ => "TETRIS! +800",
            };
        } else {
            self.combo = 0;
        }
        self.hold_used = false;
        self.spawn_next();
    }

    fn clear_full_lines(&mut self) -> u32 {
        let mut cleared = 0u32;
        let mut write_row = TETRIS_H;
        for read_row in (0..TETRIS_H).rev() {
            if self.board[read_row].iter().all(|&c| c != 0) {
                cleared += 1;
            } else {
                write_row -= 1;
                self.board[write_row] = self.board[read_row];
            }
        }
        for r in 0..write_row {
            self.board[r] = [0u8; TETRIS_W];
        }
        cleared
    }

    fn spawn_next(&mut self) {
        self.ensure_queue();
        let kind = if self.queue.is_empty() {
            PieceKind::T
        } else {
            self.queue.remove(0)
        };
        self.ensure_queue();
        self.active = ActivePiece {
            kind,
            rot: 0,
            x: 3,
            y: 0,
        };
        if !self.fits(self.active) {
            self.game_over = true;
            self.last_event = "Game Over - Press N for New";
        }
    }
}

// ============================================================================
// Game 2: 2048
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir2048 {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug)]
struct Undo2048 {
    grid: [[u32; 4]; 4],
    score: u32,
    moves: u32,
    won: bool,
}

#[derive(Clone, Debug)]
pub struct Game2048 {
    pub grid: [[u32; 4]; 4],
    pub score: u32,
    pub moves: u32,
    pub won: bool,
    pub game_over: bool,
    pub last_spawn: Option<(usize, usize)>,
    pub last_merged: [[bool; 4]; 4],
    pub last_event: &'static str,
    undo: Vec<Undo2048>,
    rng: Rng,
}

impl Game2048 {
    /// Playable mid-game starter layout showcasing vibrant multi-tier tiles (`2`..`128`)
    /// with legal moves and immediate merges in all 4 directions!
    pub fn new_starter(seed: u64) -> Self {
        Self {
            grid: [
                [2, 4, 8, 2],
                [4, 16, 32, 4],
                [8, 64, 128, 8],
                [2, 2, 4, 0],
            ],
            score: 840,
            moves: 42,
            won: false,
            game_over: false,
            last_spawn: Some((3, 0)),
            last_merged: [[false; 4]; 4],
            last_event: "Slide Arrows / WASD to Merge!",
            undo: Vec::new(),
            rng: Rng::new(seed ^ 0x2048_2048_1337),
        }
    }

    pub fn new_fresh(seed: u64) -> Self {
        let mut g = Self {
            grid: [[0; 4]; 4],
            score: 0,
            moves: 0,
            won: false,
            game_over: false,
            last_spawn: None,
            last_merged: [[false; 4]; 4],
            last_event: "New 2048 Board Ready",
            undo: Vec::new(),
            rng: Rng::new(seed ^ 0x4096_2048_7777),
        };
        g.spawn_tile();
        g.spawn_tile();
        g
    }

    pub fn max_tile(&self) -> u32 {
        let mut m = 0u32;
        for row in &self.grid {
            for &v in row {
                if v > m {
                    m = v;
                }
            }
        }
        m
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo.pop() {
            self.grid = prev.grid;
            self.score = prev.score;
            self.moves = prev.moves;
            self.won = prev.won;
            self.game_over = false;
            self.last_spawn = None;
            self.last_merged = [[false; 4]; 4];
            self.last_event = "Undid Last Move";
            true
        } else {
            false
        }
    }

    fn compress_merge_line(line: [u32; 4]) -> ([u32; 4], [bool; 4], u32) {
        let mut compact = [0u32; 4];
        let mut n = 0usize;
        for &v in &line {
            if v != 0 {
                compact[n] = v;
                n += 1;
            }
        }
        let mut out = [0u32; 4];
        let mut merged = [false; 4];
        let mut gain = 0u32;
        let mut r = 0usize;
        let mut w = 0usize;
        while r < n {
            if r + 1 < n && compact[r] == compact[r + 1] {
                let val = compact[r].saturating_mul(2);
                out[w] = val;
                merged[w] = true;
                gain = gain.saturating_add(val);
                r += 2;
            } else {
                out[w] = compact[r];
                r += 1;
            }
            w += 1;
        }
        (out, merged, gain)
    }

    pub fn slide(&mut self, dir: Dir2048) -> bool {
        if self.game_over {
            return false;
        }
        let old_grid = self.grid;
        let mut next = [[0u32; 4]; 4];
        let mut merged_mask = [[false; 4]; 4];
        let mut gain = 0u32;

        for i in 0..4 {
            let line = match dir {
                Dir2048::Left => [
                    self.grid[i][0],
                    self.grid[i][1],
                    self.grid[i][2],
                    self.grid[i][3],
                ],
                Dir2048::Right => [
                    self.grid[i][3],
                    self.grid[i][2],
                    self.grid[i][1],
                    self.grid[i][0],
                ],
                Dir2048::Up => [
                    self.grid[0][i],
                    self.grid[1][i],
                    self.grid[2][i],
                    self.grid[3][i],
                ],
                Dir2048::Down => [
                    self.grid[3][i],
                    self.grid[2][i],
                    self.grid[1][i],
                    self.grid[0][i],
                ],
            };
            let (out, m, g) = Self::compress_merge_line(line);
            gain = gain.saturating_add(g);
            for k in 0..4 {
                match dir {
                    Dir2048::Left => {
                        next[i][k] = out[k];
                        merged_mask[i][k] = m[k];
                    }
                    Dir2048::Right => {
                        next[i][3 - k] = out[k];
                        merged_mask[i][3 - k] = m[k];
                    }
                    Dir2048::Up => {
                        next[k][i] = out[k];
                        merged_mask[k][i] = m[k];
                    }
                    Dir2048::Down => {
                        next[3 - k][i] = out[k];
                        merged_mask[3 - k][i] = m[k];
                    }
                }
            }
        }

        if next == old_grid {
            return false;
        }

        if self.undo.len() >= 16 {
            self.undo.remove(0);
        }
        self.undo.push(Undo2048 {
            grid: old_grid,
            score: self.score,
            moves: self.moves,
            won: self.won,
        });

        self.grid = next;
        self.last_merged = merged_mask;
        self.score = self.score.saturating_add(gain);
        self.moves = self.moves.saturating_add(1);
        self.spawn_tile();

        if !self.won && self.max_tile() >= 2048 {
            self.won = true;
            self.last_event = "2048 REACHED! Keep Playing!";
        } else if !self.has_any_move() {
            self.game_over = true;
            self.last_event = "No Moves Left - Game Over";
        } else if gain > 0 {
            self.last_event = "Nice Merge!";
        } else {
            self.last_event = "Moved";
        }
        true
    }

    fn spawn_tile(&mut self) {
        let mut empties = [(0usize, 0usize); 16];
        let mut count = 0usize;
        for r in 0..4 {
            for c in 0..4 {
                if self.grid[r][c] == 0 {
                    empties[count] = (r, c);
                    count += 1;
                }
            }
        }
        if count == 0 {
            self.last_spawn = None;
            return;
        }
        let (r, c) = empties[self.rng.next_usize(count)];
        let val = if self.rng.next_usize(10) == 0 { 4 } else { 2 };
        self.grid[r][c] = val;
        self.last_spawn = Some((r, c));
    }

    pub fn has_any_move(&self) -> bool {
        for r in 0..4 {
            for c in 0..4 {
                let v = self.grid[r][c];
                if v == 0 {
                    return true;
                }
                if r + 1 < 4 && self.grid[r + 1][c] == v {
                    return true;
                }
                if c + 1 < 4 && self.grid[r][c + 1] == v {
                    return true;
                }
            }
        }
        false
    }
}

// ============================================================================
// Game 3: Gomoku (오목 - 5 in a row with AI)
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Stone {
    Empty = 0,
    Black = 1,
    White = 2,
}

impl Stone {
    pub fn opposite(self) -> Self {
        match self {
            Self::Black => Self::White,
            Self::White => Self::Black,
            Self::Empty => Self::Empty,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiDifficulty {
    Easy,
    Normal,
    Hard,
}

impl AiDifficulty {
    pub fn label(self) -> &'static str {
        match self {
            Self::Easy => "Easy",
            Self::Normal => "Normal",
            Self::Hard => "Hard",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GomokuOutcome {
    Ongoing,
    BlackWin,
    WhiteWin,
    Draw,
}

#[derive(Clone, Debug)]
pub struct GomokuGame {
    pub board: [[Stone; GOMOKU_N]; GOMOKU_N],
    pub turn: Stone,
    pub vs_ai: bool,
    pub difficulty: AiDifficulty,
    pub history: Vec<(usize, usize, Stone)>,
    pub cursor: (usize, usize),
    pub hint: Option<(usize, usize)>,
    pub outcome: GomokuOutcome,
    pub win_line: Option<[(usize, usize); 5]>,
    pub last_event: &'static str,
    rng: Rng,
}

impl GomokuGame {
    /// Balanced 6-stone central joseki opening so the board immediately looks vibrant & playable.
    pub fn new_starter(seed: u64) -> Self {
        let mut g = Self::new_fresh(seed, true, AiDifficulty::Normal);
        let opening = [
            (7, 7, Stone::Black),
            (6, 7, Stone::White),
            (6, 6, Stone::Black),
            (7, 8, Stone::White),
            (8, 7, Stone::Black),
            (7, 6, Stone::White),
        ];
        for (r, c, st) in opening {
            g.board[r][c] = st;
            g.history.push((r, c, st));
        }
        g.turn = Stone::Black;
        g.cursor = (8, 8);
        g.last_event = "Classic Opening - Your Move (Black)";
        g
    }

    pub fn new_fresh(seed: u64, vs_ai: bool, difficulty: AiDifficulty) -> Self {
        Self {
            board: [[Stone::Empty; GOMOKU_N]; GOMOKU_N],
            turn: Stone::Black,
            vs_ai,
            difficulty,
            history: Vec::new(),
            cursor: (7, 7),
            hint: None,
            outcome: GomokuOutcome::Ongoing,
            win_line: None,
            last_event: "Black to Play First",
            rng: Rng::new(seed ^ 0x0505_6F6D_6F6B),
        }
    }

    pub fn last_move(&self) -> Option<(usize, usize)> {
        self.history.last().map(|&(r, c, _)| (r, c))
    }

    pub fn stone_counts(&self) -> (usize, usize) {
        let mut b = 0;
        let mut w = 0;
        for row in &self.board {
            for &s in row {
                match s {
                    Stone::Black => b += 1,
                    Stone::White => w += 1,
                    Stone::Empty => {}
                }
            }
        }
        (b, w)
    }

    pub fn move_cursor(&mut self, dr: i32, dc: i32) {
        let nr = (self.cursor.0 as i32 + dr).clamp(0, (GOMOKU_N - 1) as i32) as usize;
        let nc = (self.cursor.1 as i32 + dc).clamp(0, (GOMOKU_N - 1) as i32) as usize;
        self.cursor = (nr, nc);
    }

    /// Formats `(row, col)` as algebraic Gomoku coordinate `"A1"`..`"O15"`.
    pub fn coord_label(r: usize, c: usize) -> String {
        let col_ch = (b'A' + (c.min(GOMOKU_N - 1) as u8)) as char;
        format!("{}{}", col_ch, r + 1)
    }

    /// Parses algebraic `"A1"`..`"O15"` (case-insensitive) or 0-indexed `"row,col"` into `(row, col)`.
    pub fn parse_coord(raw: &str) -> Option<(usize, usize)> {
        let s = raw.trim();
        if s.is_empty() {
            return None;
        }
        // Try "row,col" (0-indexed)
        if let Some((a, b)) = s.split_once(',') {
            let r = a.trim().parse::<usize>().ok()?;
            let c = b.trim().parse::<usize>().ok()?;
            if r < GOMOKU_N && c < GOMOKU_N {
                return Some((r, c));
            }
            return None;
        }
        // Try algebraic "A1".."O15"
        let bytes = s.as_bytes();
        let first = bytes[0].to_ascii_uppercase();
        if !(b'A'..=(b'A' + GOMOKU_N as u8 - 1)).contains(&first) {
            return None;
        }
        let col = (first - b'A') as usize;
        let row_1based = core::str::from_utf8(&bytes[1..]).ok()?.trim().parse::<usize>().ok()?;
        if row_1based >= 1 && row_1based <= GOMOKU_N {
            Some((row_1based - 1, col))
        } else {
            None
        }
    }

    pub fn clear_hint(&mut self) -> bool {
        if self.hint.take().is_some() {
            self.last_event = "Hint Cleared";
            true
        } else {
            false
        }
    }

    /// Deterministic top empty candidate cells (Hint first, then Cursor, then best heuristic cells).
    pub fn top_candidates(&self, limit: usize) -> Vec<(usize, usize)> {
        if self.outcome != GomokuOutcome::Ongoing || limit == 0 {
            return Vec::new();
        }
        let mut out: Vec<(usize, usize)> = Vec::with_capacity(limit);
        if let Some((hr, hc)) = self.hint {
            if hr < GOMOKU_N && hc < GOMOKU_N && self.board[hr][hc] == Stone::Empty {
                out.push((hr, hc));
            }
        }
        let (cr, cc) = self.cursor;
        if out.len() < limit
            && cr < GOMOKU_N
            && cc < GOMOKU_N
            && self.board[cr][cc] == Stone::Empty
            && !out.contains(&(cr, cc))
        {
            out.push((cr, cc));
        }
        let mut scored: Vec<((usize, usize), i32)> = Self::candidate_cells(&self.board)
            .into_iter()
            .filter(|pt| !out.contains(pt))
            .map(|(r, c)| ((r, c), Self::score_move(&self.board, r, c, self.turn)))
            .collect();
        scored.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        for (pt, _) in scored {
            if out.len() >= limit {
                break;
            }
            out.push(pt);
        }
        out
    }

    /// Places stone at `(r, c)`. In `vs_ai` mode, if the game continues and it becomes
    /// White's turn, the AI immediately computes and plays its reply.
    /// Returns `Some(outcome)` if the match just concluded on this turn.
    pub fn play_at(&mut self, r: usize, c: usize) -> Option<GomokuOutcome> {
        if self.outcome != GomokuOutcome::Ongoing || r >= GOMOKU_N || c >= GOMOKU_N {
            return None;
        }
        if self.board[r][c] != Stone::Empty {
            return None;
        }
        self.hint = None;
        self.cursor = (r, c);
        let placed = self.turn;
        self.place_internal(r, c, placed);

        if self.outcome != GomokuOutcome::Ongoing {
            return Some(self.outcome);
        }

        if self.vs_ai && self.turn == Stone::White {
            if let Some((ar, ac)) = self.choose_ai_move(Stone::White, self.difficulty) {
                self.place_internal(ar, ac, Stone::White);
                if self.outcome != GomokuOutcome::Ongoing {
                    return Some(self.outcome);
                }
            }
        }
        None
    }

    fn place_internal(&mut self, r: usize, c: usize, stone: Stone) {
        self.board[r][c] = stone;
        self.history.push((r, c, stone));
        if let Some(line) = Self::find_win_line(&self.board, r, c, stone) {
            self.win_line = Some(line);
            self.outcome = if stone == Stone::Black {
                GomokuOutcome::BlackWin
            } else {
                GomokuOutcome::WhiteWin
            };
            self.last_event = match (self.outcome, self.vs_ai) {
                (GomokuOutcome::BlackWin, true) => "Victory! You Connected 5!",
                (GomokuOutcome::WhiteWin, true) => "AI Wins! 5-in-a-Row",
                (GomokuOutcome::BlackWin, false) => "Black Wins! 5-in-a-Row",
                (GomokuOutcome::WhiteWin, false) => "White Wins! 5-in-a-Row",
                _ => "Match Complete",
            };
            return;
        }
        if self.history.len() >= GOMOKU_N * GOMOKU_N {
            self.outcome = GomokuOutcome::Draw;
            self.last_event = "Draw - Board Full";
            return;
        }
        self.turn = stone.opposite();
        self.last_event = match (self.turn, self.vs_ai) {
            (Stone::Black, true) => "Your Turn (Black)",
            (Stone::White, true) => "AI Thinking...",
            (Stone::Black, false) => "Black's Turn",
            (Stone::White, false) => "White's Turn",
            _ => "",
        };
    }

    pub fn undo(&mut self) -> bool {
        if self.history.is_empty() {
            return false;
        }
        let steps = if self.vs_ai && self.turn == Stone::Black && self.history.len() >= 2 {
            2
        } else {
            1
        };
        for _ in 0..steps {
            if let Some((r, c, st)) = self.history.pop() {
                self.board[r][c] = Stone::Empty;
                self.turn = st;
            }
        }
        self.outcome = GomokuOutcome::Ongoing;
        self.win_line = None;
        self.hint = None;
        self.last_event = "Undid Move";
        true
    }

    pub fn compute_hint(&mut self) -> Option<(usize, usize)> {
        if self.outcome != GomokuOutcome::Ongoing {
            return None;
        }
        let mv = self.choose_ai_move(self.turn, AiDifficulty::Hard);
        self.hint = mv;
        if mv.is_some() {
            self.last_event = "Hint Highlighted in Gold";
        }
        mv
    }

    pub fn find_win_line(
        board: &[[Stone; GOMOKU_N]; GOMOKU_N],
        r: usize,
        c: usize,
        stone: Stone,
    ) -> Option<[(usize, usize); 5]> {
        const DIRS: [(i32, i32); 4] = [(0, 1), (1, 0), (1, 1), (1, -1)];
        for (dr, dc) in DIRS {
            let mut coords = Vec::with_capacity(9);
            let mut cr = r as i32;
            let mut cc = c as i32;
            while cr - dr >= 0
                && cr - dr < GOMOKU_N as i32
                && cc - dc >= 0
                && cc - dc < GOMOKU_N as i32
                && board[(cr - dr) as usize][(cc - dc) as usize] == stone
            {
                cr -= dr;
                cc -= dc;
            }
            while cr >= 0
                && cr < GOMOKU_N as i32
                && cc >= 0
                && cc < GOMOKU_N as i32
                && board[cr as usize][cc as usize] == stone
            {
                coords.push((cr as usize, cc as usize));
                cr += dr;
                cc += dc;
            }
            if coords.len() >= 5 {
                return Some([coords[0], coords[1], coords[2], coords[3], coords[4]]);
            }
        }
        None
    }

    fn candidate_cells(board: &[[Stone; GOMOKU_N]; GOMOKU_N]) -> Vec<(usize, usize)> {
        let mut any_stone = false;
        let mut near = [[false; GOMOKU_N]; GOMOKU_N];
        for r in 0..GOMOKU_N {
            for c in 0..GOMOKU_N {
                if board[r][c] != Stone::Empty {
                    any_stone = true;
                    let r0 = r.saturating_sub(2);
                    let r1 = (r + 2).min(GOMOKU_N - 1);
                    let c0 = c.saturating_sub(2);
                    let c1 = (c + 2).min(GOMOKU_N - 1);
                    for nr in r0..=r1 {
                        for nc in c0..=c1 {
                            if board[nr][nc] == Stone::Empty {
                                near[nr][nc] = true;
                            }
                        }
                    }
                }
            }
        }
        let mut out = Vec::new();
        if !any_stone {
            out.push((7, 7));
            return out;
        }
        for r in 0..GOMOKU_N {
            for c in 0..GOMOKU_N {
                if near[r][c] {
                    out.push((r, c));
                }
            }
        }
        out
    }

    /// Evaluates placing `stone` at `(r, c)` along one direction `(dr, dc)`.
    /// Returns `(line_score, is_live_four, is_dead_four, is_live_three)`.
    fn eval_axis(
        board: &[[Stone; GOMOKU_N]; GOMOKU_N],
        r: usize,
        c: usize,
        dr: i32,
        dc: i32,
        stone: Stone,
    ) -> (i32, bool, bool, bool) {
        let mut count = 1i32;
        let mut open_ends = 0i32;
        let mut gap_ext = 0i32;

        for sign in [-1i32, 1i32] {
            let mut step = 1i32;
            loop {
                let nr = r as i32 + dr * sign * step;
                let nc = c as i32 + dc * sign * step;
                if nr < 0 || nr >= GOMOKU_N as i32 || nc < 0 || nc >= GOMOKU_N as i32 {
                    break;
                }
                let cell = board[nr as usize][nc as usize];
                if cell == stone {
                    count += 1;
                    step += 1;
                } else if cell == Stone::Empty {
                    open_ends += 1;
                    // Check for single-gap pattern like XX_X
                    let nr2 = nr + dr * sign;
                    let nc2 = nc + dc * sign;
                    if nr2 >= 0
                        && nr2 < GOMOKU_N as i32
                        && nc2 >= 0
                        && nc2 < GOMOKU_N as i32
                        && board[nr2 as usize][nc2 as usize] == stone
                    {
                        gap_ext += 1;
                    }
                    break;
                } else {
                    break;
                }
            }
        }

        if count >= 5 {
            return (1_000_000, false, false, false);
        }
        if count == 4 && open_ends == 2 {
            return (120_000, true, false, false);
        }
        if count == 4 && open_ends == 1 {
            return (18_000, false, true, false);
        }
        if count == 3 && open_ends == 2 {
            let bonus = if gap_ext > 0 { 16_000 } else { 8_500 };
            return (bonus, false, gap_ext > 0, true);
        }
        if count == 3 && open_ends == 1 {
            let bonus = if gap_ext > 0 { 4_500 } else { 900 };
            return (bonus, false, false, false);
        }
        if count == 2 && open_ends == 2 {
            let bonus = if gap_ext > 0 { 2_400 } else { 450 };
            return (bonus, false, false, gap_ext > 0);
        }
        if count == 2 && open_ends == 1 {
            return (80, false, false, false);
        }
        if count == 1 && open_ends == 2 {
            return (25, false, false, false);
        }
        (5, false, false, false)
    }

    fn eval_cell_for(board: &[[Stone; GOMOKU_N]; GOMOKU_N], r: usize, c: usize, stone: Stone) -> i32 {
        const DIRS: [(i32, i32); 4] = [(0, 1), (1, 0), (1, 1), (1, -1)];
        let mut total = 0i32;
        let mut dead_fours = 0;
        let mut live_threes = 0;
        for (dr, dc) in DIRS {
            let (s, _lf, df, lt) = Self::eval_axis(board, r, c, dr, dc, stone);
            total = total.saturating_add(s);
            if df {
                dead_fours += 1;
            }
            if lt {
                live_threes += 1;
            }
        }
        // Double-threat fork bonuses (4-4, 4-3, 3-3)
        if dead_fours >= 2 || (dead_fours >= 1 && live_threes >= 1) {
            total = total.saturating_add(70_000);
        } else if live_threes >= 2 {
            total = total.saturating_add(45_000);
        }
        total
    }

    fn score_move(board: &[[Stone; GOMOKU_N]; GOMOKU_N], r: usize, c: usize, me: Stone) -> i32 {
        let opp = me.opposite();
        let atk = Self::eval_cell_for(board, r, c, me);
        let def = Self::eval_cell_for(board, r, c, opp);
        let center = (7 - (r as i32 - 7).abs()) + (7 - (c as i32 - 7).abs());
        // Slightly prioritize immediate win over block, and strong defense over mild offense
        if atk >= 1_000_000 {
            return 5_000_000 + center;
        }
        if def >= 1_000_000 {
            return 4_000_000 + center;
        }
        atk.saturating_add(def.saturating_mul(11) / 10).saturating_add(center * 3)
    }

    pub fn choose_ai_move(&mut self, me: Stone, difficulty: AiDifficulty) -> Option<(usize, usize)> {
        let cands = Self::candidate_cells(&self.board);
        if cands.is_empty() {
            return None;
        }
        let mut scored: Vec<((usize, usize), i32)> = cands
            .into_iter()
            .map(|(r, c)| ((r, c), Self::score_move(&self.board, r, c, me)))
            .collect();
        scored.sort_by(|a, b| b.1.cmp(&a.1));

        match difficulty {
            AiDifficulty::Easy => {
                // Still take instant win / mandatory block, otherwise pick among top 3
                if scored[0].1 >= 1_000_000 {
                    return Some(scored[0].0);
                }
                let k = scored.len().min(3);
                Some(scored[self.rng.next_usize(k)].0)
            }
            AiDifficulty::Normal => Some(scored[0].0),
            AiDifficulty::Hard => {
                if scored[0].1 >= 1_000_000 {
                    return Some(scored[0].0);
                }
                let opp = me.opposite();
                let top_n = scored.len().min(8);
                let mut best_mv = scored[0].0;
                let mut best_val = i32::MIN;
                let mut sim = self.board;
                for &((r, c), base_score) in &scored[..top_n] {
                    sim[r][c] = me;
                    // Check opponent's best counter-move after we play (r, c)
                    let opp_cands = Self::candidate_cells(&sim);
                    let mut opp_best = 0i32;
                    for (or, oc) in opp_cands {
                        let s = Self::eval_cell_for(&sim, or, oc, opp);
                        if s > opp_best {
                            opp_best = s;
                        }
                    }
                    sim[r][c] = Stone::Empty;
                    let net = base_score.saturating_sub(opp_best * 7 / 10);
                    if net > best_val {
                        best_val = net;
                        best_mv = (r, c);
                    }
                }
                Some(best_mv)
            }
        }
    }
}

// ============================================================================
// Persistent High Scores (/home/.appdata/arcadepack/scores.txt)
// ============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HighScores {
    pub tetris_top: [u32; 3],
    pub tetris_best_lines: u32,
    pub g2048_top: [u32; 3],
    pub g2048_best_tile: u32,
    pub gomoku_wins: u32,
    pub gomoku_losses: u32,
    pub gomoku_draws: u32,
    pub gomoku_streak: u32,
    pub gomoku_best_streak: u32,
}

impl Default for HighScores {
    fn default() -> Self {
        Self {
            tetris_top: [4800, 2650, 1200],
            tetris_best_lines: 42,
            g2048_top: [6420, 3180, 1440],
            g2048_best_tile: 512,
            gomoku_wins: 5,
            gomoku_losses: 2,
            gomoku_draws: 1,
            gomoku_streak: 3,
            gomoku_best_streak: 4,
        }
    }
}

impl HighScores {
    fn insert_top3(top: &mut [u32; 3], score: u32) -> bool {
        if score == 0 || score <= top[2] {
            return false;
        }
        // Avoid duplicating an identical score already at top slot unless strictly higher
        if score == top[0] || score == top[1] {
            return false;
        }
        let mut arr = [top[0], top[1], top[2], score];
        arr.sort_by(|a, b| b.cmp(a));
        let changed = top[0] != arr[0] || top[1] != arr[1] || top[2] != arr[2];
        top[0] = arr[0];
        top[1] = arr[1];
        top[2] = arr[2];
        changed
    }

    pub fn record_tetris(&mut self, score: u32, lines: u32) -> bool {
        let mut changed = Self::insert_top3(&mut self.tetris_top, score);
        if lines > self.tetris_best_lines {
            self.tetris_best_lines = lines;
            changed = true;
        }
        changed
    }

    pub fn record_2048(&mut self, score: u32, max_tile: u32) -> bool {
        let mut changed = Self::insert_top3(&mut self.g2048_top, score);
        if max_tile > self.g2048_best_tile {
            self.g2048_best_tile = max_tile;
            changed = true;
        }
        changed
    }

    pub fn record_gomoku(&mut self, outcome: GomokuOutcome, vs_ai: bool) -> bool {
        if !vs_ai {
            return false;
        }
        match outcome {
            GomokuOutcome::BlackWin => {
                self.gomoku_wins = self.gomoku_wins.saturating_add(1);
                self.gomoku_streak = self.gomoku_streak.saturating_add(1);
                if self.gomoku_streak > self.gomoku_best_streak {
                    self.gomoku_best_streak = self.gomoku_streak;
                }
                true
            }
            GomokuOutcome::WhiteWin => {
                self.gomoku_losses = self.gomoku_losses.saturating_add(1);
                self.gomoku_streak = 0;
                true
            }
            GomokuOutcome::Draw => {
                self.gomoku_draws = self.gomoku_draws.saturating_add(1);
                true
            }
            GomokuOutcome::Ongoing => false,
        }
    }

    pub fn serialize(&self) -> String {
        format!(
            "tetris_top={},{},{}\ntetris_best_lines={}\ng2048_top={},{},{}\ng2048_best_tile={}\ngomoku_wins={}\ngomoku_losses={}\ngomoku_draws={}\ngomoku_streak={}\ngomoku_best_streak={}\n",
            self.tetris_top[0],
            self.tetris_top[1],
            self.tetris_top[2],
            self.tetris_best_lines,
            self.g2048_top[0],
            self.g2048_top[1],
            self.g2048_top[2],
            self.g2048_best_tile,
            self.gomoku_wins,
            self.gomoku_losses,
            self.gomoku_draws,
            self.gomoku_streak,
            self.gomoku_best_streak,
        )
    }

    fn parse_top3(v: &str) -> Option<[u32; 3]> {
        let mut it = v.split(',');
        let a = it.next()?.trim().parse::<u32>().ok()?;
        let b = it.next()?.trim().parse::<u32>().ok()?;
        let c = it.next()?.trim().parse::<u32>().ok()?;
        let mut arr = [a, b, c];
        arr.sort_by(|x, y| y.cmp(x));
        Some(arr)
    }

    pub fn parse(text: &str) -> Self {
        let mut hs = Self::default();
        for raw in text.lines() {
            let line = raw.trim();
            if let Some((k, v)) = line.split_once('=') {
                let k = k.trim();
                let v = v.trim();
                match k {
                    "tetris_top" => {
                        if let Some(t) = Self::parse_top3(v) {
                            hs.tetris_top = t;
                        }
                    }
                    "tetris_best_lines" => {
                        if let Ok(n) = v.parse::<u32>() {
                            hs.tetris_best_lines = n;
                        }
                    }
                    "g2048_top" => {
                        if let Some(t) = Self::parse_top3(v) {
                            hs.g2048_top = t;
                        }
                    }
                    "g2048_best_tile" => {
                        if let Ok(n) = v.parse::<u32>() {
                            hs.g2048_best_tile = n;
                        }
                    }
                    "gomoku_wins" => {
                        if let Ok(n) = v.parse::<u32>() {
                            hs.gomoku_wins = n;
                        }
                    }
                    "gomoku_losses" => {
                        if let Ok(n) = v.parse::<u32>() {
                            hs.gomoku_losses = n;
                        }
                    }
                    "gomoku_draws" => {
                        if let Ok(n) = v.parse::<u32>() {
                            hs.gomoku_draws = n;
                        }
                    }
                    "gomoku_streak" => {
                        if let Ok(n) = v.parse::<u32>() {
                            hs.gomoku_streak = n;
                        }
                    }
                    "gomoku_best_streak" => {
                        if let Ok(n) = v.parse::<u32>() {
                            hs.gomoku_best_streak = n;
                        }
                    }
                    _ => {}
                }
            }
        }
        hs
    }
}

// ============================================================================
// Shared UI Layout & Hit-Testing Geometry (820 x 560)
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitTarget {
    TabTetris,
    Tab2048,
    TabGomoku,
    HeaderAction1, // Pause in Tetris, Undo in 2048/Gomoku
    HeaderNewGame,
    // Tetris controls
    TetrisLeft,
    TetrisRotate,
    TetrisRight,
    TetrisSoftDrop,
    TetrisHardDrop,
    TetrisHold,
    // 2048 controls
    Move2048(Dir2048),
    // Gomoku controls
    GomokuModeAi,
    GomokuMode2P,
    GomokuDiff(AiDifficulty),
    GomokuHint,
    GomokuUndo,
    GomokuCell(usize, usize),
}

pub struct Layout;

impl Layout {
    pub const APP_CTL_RECT: Rect = Rect::from_xywh(1, 0, (WIN_W as i32) - 2, 32);
    pub const HEADER_BAR: Rect = Rect::from_xywh(1, 32, 818, 50);
    pub const BRAND_PILL: Rect = Rect::from_xywh(14, 41, 66, 32);
    pub const TAB_TETRIS: Rect = Rect::from_xywh(90, 41, 134, 32);
    pub const TAB_2048: Rect = Rect::from_xywh(232, 41, 134, 32);
    pub const TAB_GOMOKU: Rect = Rect::from_xywh(374, 41, 158, 32);
    pub const HEADER_ACT1: Rect = Rect::from_xywh(594, 41, 98, 32);
    pub const HEADER_NEW: Rect = Rect::from_xywh(700, 41, 106, 32);

    pub const STAGE_CARD: Rect = Rect::from_xywh(14, 88, 530, 444);
    pub const CARD_SCORE: Rect = Rect::from_xywh(556, 88, 250, 124);
    pub const METRIC_1: Rect = Rect::from_xywh(566, 98, 112, 48);
    pub const METRIC_2: Rect = Rect::from_xywh(684, 98, 112, 48);
    pub const METRIC_3: Rect = Rect::from_xywh(566, 154, 112, 48);
    pub const METRIC_4: Rect = Rect::from_xywh(684, 154, 112, 48);
    pub const CARD_CONTROLS: Rect = Rect::from_xywh(556, 222, 250, 152);
    pub const CARD_SCORES: Rect = Rect::from_xywh(556, 384, 250, 148);
    pub const STATUS_BAR: Rect = Rect::from_xywh(1, 536, 818, 23);

    // Tetris stage sub-boxes
    pub const TETRIS_HOLD_BOX: Rect = Rect::from_xywh(28, 110, 120, 104);
    pub const TETRIS_INFO_BOX: Rect = Rect::from_xywh(28, 226, 120, 148);
    pub const TETRIS_TIP_BOX: Rect = Rect::from_xywh(28, 386, 120, 126);
    pub const TETRIS_WELL_OUTER: Rect = Rect::from_xywh(164, 104, 208, 408);
    pub const TETRIS_CELL: i32 = 20;
    pub const TETRIS_GRID_X: i32 = 168;
    pub const TETRIS_GRID_Y: i32 = 108;
    pub const TETRIS_NEXT_BOX: Rect = Rect::from_xywh(388, 110, 142, 274);
    pub const TETRIS_KEYS_BOX: Rect = Rect::from_xywh(388, 396, 142, 116);

    // Tetris control buttons (Card 2)
    pub const BTN_T_LEFT: Rect = Rect::from_xywh(568, 254, 72, 34);
    pub const BTN_T_ROT: Rect = Rect::from_xywh(645, 254, 72, 34);
    pub const BTN_T_RIGHT: Rect = Rect::from_xywh(722, 254, 72, 34);
    pub const BTN_T_DOWN: Rect = Rect::from_xywh(568, 296, 72, 34);
    pub const BTN_T_DROP: Rect = Rect::from_xywh(645, 296, 72, 34);
    pub const BTN_T_HOLD: Rect = Rect::from_xywh(722, 296, 72, 34);
    pub const TETRIS_EVENT_BAR: Rect = Rect::from_xywh(568, 338, 226, 24);

    // 2048 board & buttons
    pub const BOARD_2048: Rect = Rect::from_xywh(87, 118, 384, 384);
    pub const TILE_2048_PAD: i32 = 13;
    pub const TILE_2048_GAP: i32 = 10;
    pub const TILE_2048_SIZE: i32 = 82;

    pub const BTN_2048_UP: Rect = Rect::from_xywh(645, 252, 72, 32);
    pub const BTN_2048_LEFT: Rect = Rect::from_xywh(568, 290, 72, 32);
    pub const BTN_2048_DOWN: Rect = Rect::from_xywh(645, 290, 72, 32);
    pub const BTN_2048_RIGHT: Rect = Rect::from_xywh(722, 290, 72, 32);
    pub const GOAL_2048_BAR: Rect = Rect::from_xywh(568, 330, 226, 36);

    // Gomoku board & buttons
    pub const BOARD_GOMOKU: Rect = Rect::from_xywh(71, 102, 416, 416);
    pub const GOMOKU_ORIGIN_X: i32 = 97;
    pub const GOMOKU_ORIGIN_Y: i32 = 128;
    pub const GOMOKU_STEP: i32 = 26;

    pub const BTN_G_AI: Rect = Rect::from_xywh(568, 248, 110, 26);
    pub const BTN_G_2P: Rect = Rect::from_xywh(684, 248, 110, 26);
    pub const BTN_G_EASY: Rect = Rect::from_xywh(568, 280, 72, 26);
    pub const BTN_G_NORM: Rect = Rect::from_xywh(645, 280, 72, 26);
    pub const BTN_G_HARD: Rect = Rect::from_xywh(722, 280, 72, 26);
    pub const BTN_G_HINT: Rect = Rect::from_xywh(568, 312, 110, 28);
    pub const BTN_G_UNDO: Rect = Rect::from_xywh(684, 312, 110, 28);
    pub const GOMOKU_STATUS_BAR: Rect = Rect::from_xywh(568, 345, 226, 22);

    pub fn tile_2048_rect(r: usize, c: usize) -> Rect {
        let x = Self::BOARD_2048.left
            + Self::TILE_2048_PAD
            + (c as i32) * (Self::TILE_2048_SIZE + Self::TILE_2048_GAP);
        let y = Self::BOARD_2048.top
            + Self::TILE_2048_PAD
            + (r as i32) * (Self::TILE_2048_SIZE + Self::TILE_2048_GAP);
        Rect::from_xywh(x, y, Self::TILE_2048_SIZE, Self::TILE_2048_SIZE)
    }

    pub fn gomoku_point(r: usize, c: usize) -> (i32, i32) {
        (
            Self::GOMOKU_ORIGIN_X + (c as i32) * Self::GOMOKU_STEP,
            Self::GOMOKU_ORIGIN_Y + (r as i32) * Self::GOMOKU_STEP,
        )
    }

    pub fn hit_gomoku_cell(x: i32, y: i32) -> Option<(usize, usize)> {
        if !Self::BOARD_GOMOKU.contains_point(x, y) {
            return None;
        }
        let col = (x - Self::GOMOKU_ORIGIN_X + Self::GOMOKU_STEP / 2) / Self::GOMOKU_STEP;
        let row = (y - Self::GOMOKU_ORIGIN_Y + Self::GOMOKU_STEP / 2) / Self::GOMOKU_STEP;
        if col < 0 || col >= GOMOKU_N as i32 || row < 0 || row >= GOMOKU_N as i32 {
            return None;
        }
        let (cx, cy) = Self::gomoku_point(row as usize, col as usize);
        if (x - cx).abs() <= 13 && (y - cy).abs() <= 13 {
            Some((row as usize, col as usize))
        } else {
            None
        }
    }

    pub fn hit_test(tab: GameTab, x: i32, y: i32) -> Option<HitTarget> {
        if Self::TAB_TETRIS.contains_point(x, y) {
            return Some(HitTarget::TabTetris);
        }
        if Self::TAB_2048.contains_point(x, y) {
            return Some(HitTarget::Tab2048);
        }
        if Self::TAB_GOMOKU.contains_point(x, y) {
            return Some(HitTarget::TabGomoku);
        }
        if Self::HEADER_ACT1.contains_point(x, y) {
            return Some(HitTarget::HeaderAction1);
        }
        if Self::HEADER_NEW.contains_point(x, y) {
            return Some(HitTarget::HeaderNewGame);
        }

        match tab {
            GameTab::Tetris => {
                if Self::BTN_T_LEFT.contains_point(x, y) {
                    return Some(HitTarget::TetrisLeft);
                }
                if Self::BTN_T_ROT.contains_point(x, y) {
                    return Some(HitTarget::TetrisRotate);
                }
                if Self::BTN_T_RIGHT.contains_point(x, y) {
                    return Some(HitTarget::TetrisRight);
                }
                if Self::BTN_T_DOWN.contains_point(x, y) {
                    return Some(HitTarget::TetrisSoftDrop);
                }
                if Self::BTN_T_DROP.contains_point(x, y) {
                    return Some(HitTarget::TetrisHardDrop);
                }
                if Self::BTN_T_HOLD.contains_point(x, y) || Self::TETRIS_HOLD_BOX.contains_point(x, y) {
                    return Some(HitTarget::TetrisHold);
                }
            }
            GameTab::Game2048 => {
                if Self::BTN_2048_UP.contains_point(x, y) {
                    return Some(HitTarget::Move2048(Dir2048::Up));
                }
                if Self::BTN_2048_LEFT.contains_point(x, y) {
                    return Some(HitTarget::Move2048(Dir2048::Left));
                }
                if Self::BTN_2048_DOWN.contains_point(x, y) {
                    return Some(HitTarget::Move2048(Dir2048::Down));
                }
                if Self::BTN_2048_RIGHT.contains_point(x, y) {
                    return Some(HitTarget::Move2048(Dir2048::Right));
                }
            }
            GameTab::Gomoku => {
                if Self::BTN_G_AI.contains_point(x, y) {
                    return Some(HitTarget::GomokuModeAi);
                }
                if Self::BTN_G_2P.contains_point(x, y) {
                    return Some(HitTarget::GomokuMode2P);
                }
                if Self::BTN_G_EASY.contains_point(x, y) {
                    return Some(HitTarget::GomokuDiff(AiDifficulty::Easy));
                }
                if Self::BTN_G_NORM.contains_point(x, y) {
                    return Some(HitTarget::GomokuDiff(AiDifficulty::Normal));
                }
                if Self::BTN_G_HARD.contains_point(x, y) {
                    return Some(HitTarget::GomokuDiff(AiDifficulty::Hard));
                }
                if Self::BTN_G_HINT.contains_point(x, y) {
                    return Some(HitTarget::GomokuHint);
                }
                if Self::BTN_G_UNDO.contains_point(x, y) {
                    return Some(HitTarget::GomokuUndo);
                }
                if let Some((r, c)) = Self::hit_gomoku_cell(x, y) {
                    return Some(HitTarget::GomokuCell(r, c));
                }
            }
        }
        None
    }
}

// ============================================================================
// Unified Application State Controller
// ============================================================================

pub struct ArcadeState {
    pub tab: GameTab,
    pub tetris: TetrisGame,
    pub g2048: Game2048,
    pub gomoku: GomokuGame,
    pub scores: HighScores,
    pub scores_dirty: bool,
    pub saved_ok: bool,
    pub focused_node: u32,
    pub status_override: Option<&'static str>,
    pub status_dyn: Option<String>,
    pub sem_log: SemanticLogger,
    seed: u64,
}

impl ArcadeState {
    pub fn default_board_node(tab: GameTab) -> u32 {
        match tab {
            GameTab::Tetris => 60,
            GameTab::Game2048 => 61,
            GameTab::Gomoku => 62,
        }
    }

    pub fn new(seed: u64, scores: HighScores) -> Self {
        let mut sem_log = SemanticLogger::new("arcadepack");
        #[cfg(target_os = "none")]
        let start_ms = userlib::syscall::clock_ns() / 1_000_000;
        #[cfg(not(target_os = "none"))]
        let start_ms = 1u64;
        sem_log.record(
            start_ms,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "arcadepack",
            "tab=tetris",
        );
        Self {
            tab: GameTab::Tetris,
            tetris: TetrisGame::new_starter(seed),
            g2048: Game2048::new_starter(seed.wrapping_add(17)),
            gomoku: GomokuGame::new_starter(seed.wrapping_add(53)),
            scores,
            scores_dirty: false,
            saved_ok: true,
            focused_node: 60,
            status_override: None,
            status_dyn: None,
            sem_log,
            seed,
        }
    }

    pub fn set_status_dyn(&mut self, msg: String) {
        self.status_override = None;
        self.status_dyn = Some(msg);
    }

    pub fn clear_status_overrides(&mut self) {
        self.status_override = None;
        self.status_dyn = None;
    }

    pub fn status_text(&self) -> &str {
        if let Some(ref msg) = self.status_dyn {
            return msg.as_str();
        }
        if let Some(msg) = self.status_override {
            return msg;
        }
        match self.tab {
            GameTab::Tetris => self.tetris.last_event,
            GameTab::Game2048 => self.g2048.last_event,
            GameTab::Gomoku => self.gomoku.last_event,
        }
    }

    fn next_seed(&mut self) -> u64 {
        self.seed = self
            .seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.seed
    }

    pub fn switch_tab(&mut self, tab: GameTab) -> bool {
        if self.tab == tab {
            return false;
        }
        self.tab = tab;
        self.focused_node = Self::default_board_node(tab);
        self.clear_status_overrides();
        true
    }

    pub fn new_game(&mut self) -> bool {
        let s = self.next_seed();
        self.clear_status_overrides();
        self.focused_node = Self::default_board_node(self.tab);
        match self.tab {
            GameTab::Tetris => {
                if self.scores.record_tetris(self.tetris.score, self.tetris.lines) {
                    self.scores_dirty = true;
                }
                self.tetris = TetrisGame::new_fresh(s);
            }
            GameTab::Game2048 => {
                if self.scores.record_2048(self.g2048.score, self.g2048.max_tile()) {
                    self.scores_dirty = true;
                }
                self.g2048 = Game2048::new_fresh(s);
            }
            GameTab::Gomoku => {
                let vs_ai = self.gomoku.vs_ai;
                let diff = self.gomoku.difficulty;
                self.gomoku = GomokuGame::new_fresh(s, vs_ai, diff);
            }
        }
        true
    }

    pub fn sync_tetris_scores(&mut self) {
        if self.tetris.game_over || self.tetris.score > self.scores.tetris_top[0] || self.tetris.lines > self.scores.tetris_best_lines {
            if self.scores.record_tetris(self.tetris.score, self.tetris.lines) {
                self.scores_dirty = true;
            }
        }
    }

    pub fn sync_2048_scores(&mut self) {
        let mt = self.g2048.max_tile();
        if self.g2048.game_over || self.g2048.score > self.scores.g2048_top[0] || mt > self.scores.g2048_best_tile {
            if self.scores.record_2048(self.g2048.score, mt) {
                self.scores_dirty = true;
            }
        }
    }

    pub fn apply_hit(&mut self, hit: HitTarget) -> bool {
        self.clear_status_overrides();
        match hit {
            HitTarget::TabTetris => self.switch_tab(GameTab::Tetris),
            HitTarget::Tab2048 => self.switch_tab(GameTab::Game2048),
            HitTarget::TabGomoku => self.switch_tab(GameTab::Gomoku),
            HitTarget::HeaderAction1 => match self.tab {
                GameTab::Tetris => self.tetris.toggle_pause(),
                GameTab::Game2048 => self.g2048.undo(),
                GameTab::Gomoku => self.gomoku.undo(),
            },
            HitTarget::HeaderNewGame => self.new_game(),

            HitTarget::TetrisLeft => self.tetris.move_horiz(-1),
            HitTarget::TetrisRight => self.tetris.move_horiz(1),
            HitTarget::TetrisRotate => self.tetris.rotate(true),
            HitTarget::TetrisSoftDrop => {
                let c = self.tetris.soft_drop();
                self.sync_tetris_scores();
                c
            }
            HitTarget::TetrisHardDrop => {
                let c = self.tetris.hard_drop();
                self.sync_tetris_scores();
                c
            }
            HitTarget::TetrisHold => self.tetris.hold_piece(),

            HitTarget::Move2048(dir) => {
                let c = self.g2048.slide(dir);
                if c {
                    self.sync_2048_scores();
                    true
                } else if !self.g2048.game_over {
                    self.g2048.last_event = match dir {
                        Dir2048::Up => "Can't Slide Up",
                        Dir2048::Down => "Can't Slide Down",
                        Dir2048::Left => "Can't Slide Left",
                        Dir2048::Right => "Can't Slide Right",
                    };
                    true
                } else {
                    false
                }
            }

            HitTarget::GomokuModeAi => {
                if !self.gomoku.vs_ai {
                    let s = self.next_seed();
                    let d = self.gomoku.difficulty;
                    self.gomoku = GomokuGame::new_fresh(s, true, d);
                    self.gomoku.last_event = "Mode: vs AI (Black First)";
                    true
                } else {
                    false
                }
            }
            HitTarget::GomokuMode2P => {
                if self.gomoku.vs_ai {
                    let s = self.next_seed();
                    let d = self.gomoku.difficulty;
                    self.gomoku = GomokuGame::new_fresh(s, false, d);
                    self.gomoku.last_event = "Mode: 2-Player Local";
                    true
                } else {
                    false
                }
            }
            HitTarget::GomokuDiff(diff) => {
                if !self.gomoku.vs_ai {
                    return false;
                }
                if self.gomoku.difficulty != diff {
                    self.gomoku.difficulty = diff;
                    self.gomoku.last_event = match diff {
                        AiDifficulty::Easy => "AI Difficulty: Easy",
                        AiDifficulty::Normal => "AI Difficulty: Normal",
                        AiDifficulty::Hard => "AI Difficulty: Hard",
                    };
                    true
                } else {
                    false
                }
            }
            HitTarget::GomokuHint => self.gomoku.compute_hint().is_some(),
            HitTarget::GomokuUndo => self.gomoku.undo(),
            HitTarget::GomokuCell(r, c) => {
                if self.gomoku.outcome != GomokuOutcome::Ongoing {
                    return false;
                }
                if r < GOMOKU_N && c < GOMOKU_N && self.gomoku.board[r][c] != Stone::Empty {
                    self.gomoku.cursor = (r, c);
                    self.gomoku.last_event = "Cell Occupied - Pick Empty";
                    return true;
                }
                let before = self.gomoku.history.len();
                if let Some(outcome) = self.gomoku.play_at(r, c) {
                    if self.scores.record_gomoku(outcome, self.gomoku.vs_ai) {
                        self.scores_dirty = true;
                    }
                }
                self.gomoku.history.len() != before
            }
        }
    }

    pub fn tick_tetris(&mut self) -> bool {
        if self.tab != GameTab::Tetris || self.tetris.paused || self.tetris.game_over {
            return false;
        }
        let changed = self.tetris.tick();
        if changed {
            self.sync_tetris_scores();
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tetris_line_clear_and_scoring() {
        let mut g = TetrisGame::new_fresh(42);
        // Fill bottom 2 rows completely except column 0..4, then drop an I-piece flat or fill col 0
        for c in 1..TETRIS_W {
            g.board[TETRIS_H - 1][c] = 3;
            g.board[TETRIS_H - 2][c] = 4;
        }
        // Vertical I-piece in column 0 (rot 3 has cells at x+1 => x = -1 puts blocks at col 0)
        g.active = ActivePiece {
            kind: PieceKind::I,
            rot: 3,
            x: -1,
            y: 12,
        };
        assert!(g.fits(g.active));
        let score_before = g.score;
        assert!(g.hard_drop());
        assert_eq!(g.lines, 2);
        assert!(g.score >= score_before + 300);
        // The two full rows cleared; remaining 2 cells of the vertical I-piece stay at bottom col 0
        assert_eq!(g.board[TETRIS_H - 1][0], PieceKind::I.id());
        assert_eq!(g.board[TETRIS_H - 2][0], PieceKind::I.id());
        assert_eq!(g.board[TETRIS_H - 1][5], 0);
    }

    #[test]
    fn tetris_wall_kick_and_hold_swap() {
        let mut g = TetrisGame::new_fresh(99);
        g.active = ActivePiece {
            kind: PieceKind::I,
            rot: 1, // vertical at col x+2
            x: 7,   // blocks at col 9 (right wall!)
            y: 5,
        };
        assert!(g.fits(g.active));
        // Rotating clockwise against right wall should kick left and succeed
        assert!(g.rotate(true));
        assert_eq!(g.active.rot, 2);
        assert!(g.fits(g.active));

        // Hold piece works once per lock
        let first_kind = g.active.kind;
        assert!(g.hold_piece());
        assert_eq!(g.hold, Some(first_kind));
        assert!(!g.hold_piece(), "cannot hold twice before locking");
    }

    #[test]
    fn tetris_starter_is_playable_and_valid() {
        let mut g = TetrisGame::new_starter(12345);
        assert!(g.fits(g.active));
        let gy = g.ghost_y();
        assert!(gy > g.active.y);
        assert!(g.move_horiz(1));
        assert!(g.rotate(true));
        assert!(g.hard_drop());
        assert!(!g.game_over);
    }

    #[test]
    fn game2048_single_merge_per_tile_rule() {
        let mut g = Game2048::new_fresh(7);
        g.grid = [
            [2, 2, 4, 0],
            [2, 2, 2, 2],
            [4, 0, 4, 8],
            [0, 0, 0, 0],
        ];
        g.score = 0;
        assert!(g.slide(Dir2048::Left));
        // Row 0: [2,2,4,0] -> [4,4,0,0] (NOT [8,0,0,0]!)
        assert_eq!(&g.grid[0][0..2], &[4, 4]);
        // Row 1: [2,2,2,2] -> [4,4,0,0]
        assert_eq!(&g.grid[1][0..2], &[4, 4]);
        // Row 2: [4,0,4,8] -> [8,8,0,0]
        assert_eq!(&g.grid[2][0..2], &[8, 8]);
        // Total score gain = 4 + 4 + 4 + 8 = 20
        assert_eq!(g.score, 20);
        // Undo restores exact previous state
        assert!(g.undo());
        assert_eq!(g.score, 0);
        assert_eq!(g.grid[0], [2, 2, 4, 0]);
    }

    #[test]
    fn game2048_starter_responds_to_wasd_and_detects_gameover() {
        let mut g = Game2048::new_starter(55);
        let initial_score = g.score;
        for dir in [Dir2048::Left, Dir2048::Right, Dir2048::Down, Dir2048::Up] {
            g.slide(dir);
        }
        assert!(g.score > initial_score, "starter board should merge tiles on WASD");
        assert!(!g.game_over);

        // Full board with no adjacent duplicates => game over
        let mut dead = Game2048::new_fresh(1);
        dead.grid = [
            [2, 4, 8, 16],
            [32, 64, 128, 256],
            [2, 4, 8, 16],
            [32, 64, 128, 512],
        ];
        assert!(!dead.has_any_move());
    }

    #[test]
    fn gomoku_detects_five_in_a_row_all_directions() {
        // Horizontal win
        let mut g = GomokuGame::new_fresh(1, false, AiDifficulty::Normal);
        for c in 3..8 {
            g.board[5][c] = Stone::Black;
        }
        let line = GomokuGame::find_win_line(&g.board, 5, 5, Stone::Black).expect("horizontal 5");
        assert_eq!(line[0], (5, 3));
        assert_eq!(line[4], (5, 7));

        // Anti-diagonal win
        let mut g2 = GomokuGame::new_fresh(2, false, AiDifficulty::Normal);
        for i in 0..5 {
            g2.board[2 + i][10 - i] = Stone::White;
        }
        let line2 = GomokuGame::find_win_line(&g2.board, 4, 8, Stone::White).expect("anti-diag 5");
        assert_eq!(line2[0], (2, 10));
        assert_eq!(line2[4], (6, 6));
    }

    #[test]
    fn gomoku_ai_blocks_immediate_four_and_takes_winning_five() {
        // AI must block Black's 4-in-a-row immediately
        let mut g = GomokuGame::new_fresh(10, true, AiDifficulty::Hard);
        for c in 4..8 {
            g.board[7][c] = Stone::Black;
        }
        g.board[7][3] = Stone::White; // One side blocked, so (7, 8) is the ONLY block!
        let mv = g.choose_ai_move(Stone::White, AiDifficulty::Hard).unwrap();
        assert_eq!(mv, (7, 8), "AI must block mandatory 5-in-a-row threat");

        // AI must take immediate winning 5 over defending a non-5 threat
        let mut g2 = GomokuGame::new_fresh(11, true, AiDifficulty::Hard);
        for c in 4..8 {
            g2.board[3][c] = Stone::White;
        }
        for c in 4..7 {
            g2.board[9][c] = Stone::Black;
        }
        let win_mv = g2.choose_ai_move(Stone::White, AiDifficulty::Hard).unwrap();
        assert!(win_mv == (3, 3) || win_mv == (3, 8));
    }

    #[test]
    fn gomoku_undo_restores_board_and_turn() {
        let mut g = GomokuGame::new_fresh(12, true, AiDifficulty::Normal);
        assert!(g.play_at(7, 7).is_none());
        // Player played Black, AI replied White => 2 moves in history, Black's turn
        assert_eq!(g.history.len(), 2);
        assert_eq!(g.turn, Stone::Black);
        assert!(g.undo());
        assert_eq!(g.history.len(), 0);
        assert_eq!(g.board[7][7], Stone::Empty);
        assert_eq!(g.turn, Stone::Black);
    }

    #[test]
    fn high_scores_roundtrip_and_fault_tolerance() {
        let mut hs = HighScores::default();
        assert!(hs.record_tetris(9200, 64));
        assert_eq!(hs.tetris_top[0], 9200);
        assert_eq!(hs.tetris_best_lines, 64);

        assert!(hs.record_2048(12000, 2048));
        assert_eq!(hs.g2048_top[0], 12000);
        assert_eq!(hs.g2048_best_tile, 2048);

        assert!(hs.record_gomoku(GomokuOutcome::BlackWin, true));
        assert_eq!(hs.gomoku_wins, 6);
        assert_eq!(hs.gomoku_streak, 4);

        let serialized = hs.serialize();
        let parsed = HighScores::parse(&serialized);
        assert_eq!(parsed, hs);

        // Corrupt input must never panic and falls back cleanly to defaults
        let fallback = HighScores::parse("garbage=???\ntetris_top=abc,def\n\n");
        assert_eq!(fallback, HighScores::default());
    }

    #[test]
    fn layout_hit_testing_tabs_buttons_and_gomoku_intersections() {
        assert_eq!(Layout::hit_test(GameTab::Tetris, 157, 57), Some(HitTarget::TabTetris));
        assert_eq!(Layout::hit_test(GameTab::Tetris, 299, 57), Some(HitTarget::Tab2048));
        assert_eq!(Layout::hit_test(GameTab::Tetris, 453, 57), Some(HitTarget::TabGomoku));
        assert_eq!(Layout::hit_test(GameTab::Tetris, 750, 57), Some(HitTarget::HeaderNewGame));
        assert_eq!(Layout::hit_test(GameTab::Tetris, 680, 310), Some(HitTarget::TetrisHardDrop));
        assert_eq!(Layout::hit_test(GameTab::Game2048, 680, 265), Some(HitTarget::Move2048(Dir2048::Up)));

        let (cx, cy) = Layout::gomoku_point(7, 7);
        assert_eq!(Layout::hit_test(GameTab::Gomoku, cx + 3, cy - 4), Some(HitTarget::GomokuCell(7, 7)));
        let (cx0, cy0) = Layout::gomoku_point(0, 0);
        assert_eq!(Layout::hit_test(GameTab::Gomoku, cx0, cy0), Some(HitTarget::GomokuCell(0, 0)));
        let (cx14, cy14) = Layout::gomoku_point(14, 14);
        assert_eq!(Layout::hit_test(GameTab::Gomoku, cx14, cy14), Some(HitTarget::GomokuCell(14, 14)));
    }

    #[test]
    fn arcade_state_tab_switching_and_interaction_flow() {
        let mut st = ArcadeState::new(42, HighScores::default());
        assert_eq!(st.tab, GameTab::Tetris);
        assert!(st.apply_hit(HitTarget::Tab2048));
        assert_eq!(st.tab, GameTab::Game2048);
        let s0 = st.g2048.score;
        assert!(st.apply_hit(HitTarget::Move2048(Dir2048::Left)));
        assert!(st.g2048.score > s0);

        assert!(st.apply_hit(HitTarget::TabGomoku));
        assert_eq!(st.tab, GameTab::Gomoku);
        assert!(st.apply_hit(HitTarget::GomokuHint));
        assert!(st.gomoku.hint.is_some());
        let before = st.gomoku.history.len();
        assert!(st.apply_hit(HitTarget::GomokuCell(8, 8)));
        assert_eq!(st.gomoku.history.len(), before + 2);
    }

    #[test]
    fn screen_interact_coords_hit_2048_tab_and_wasd_advances_score() {
        // Screen click (389, 112) => local (299, 57) hits Tab2048
        let lx = 389 - WIN_X;
        let ly = 112 - WIN_Y;
        assert_eq!(Layout::hit_test(GameTab::Tetris, lx, ly), Some(HitTarget::Tab2048));
        let mut st = ArcadeState::new(777, HighScores::default());
        assert!(st.apply_hit(HitTarget::Tab2048));
        let s0 = st.g2048.score;
        let m0 = st.g2048.moves;
        for dir in [Dir2048::Left, Dir2048::Right, Dir2048::Down, Dir2048::Up] {
            let _ = st.apply_hit(HitTarget::Move2048(dir));
        }
        assert!(st.g2048.score > s0);
        assert!(st.g2048.moves > m0);
    }
}
