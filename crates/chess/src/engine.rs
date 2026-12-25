//! Complete `no_std + alloc` chess rules engine, SAN/FEN/PGN codecs, opening book
//! detector, built-in tactical/opening presets, and alpha-beta minimax AI with
//! quiescence search and piece-square evaluation.

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::fmt::Write as _;

pub const MATE_SCORE: i32 = 30_000;
const INF_SCORE: i32 = 32_000;

pub const CASTLE_WK: u8 = 1 << 0;
pub const CASTLE_WQ: u8 = 1 << 1;
pub const CASTLE_BK: u8 = 1 << 2;
pub const CASTLE_BQ: u8 = 1 << 3;

pub const STANDARD_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
pub const MORPHY_MATE2_FEN: &str = "4kb1r/p2n1ppp/4q3/4p1B1/4P3/1Q6/PPP2PPP/2KR4 w k - 1 16";
pub const ENDGAME_FEN: &str = "1K1k4/1P6/8/8/8/8/r7/2R5 w - - 0 1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    White,
    Black,
}

impl Side {
    #[inline]
    pub const fn opposite(self) -> Self {
        match self {
            Self::White => Self::Black,
            Self::Black => Self::White,
        }
    }

    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::White => "White",
            Self::Black => "Black",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PieceKind {
    Pawn,
    Knight,
    Bishop,
    Rook,
    Queen,
    King,
}

impl PieceKind {
    #[inline]
    pub const fn value(self) -> i32 {
        match self {
            Self::Pawn => 100,
            Self::Knight => 320,
            Self::Bishop => 330,
            Self::Rook => 500,
            Self::Queen => 900,
            Self::King => 20_000,
        }
    }

    #[inline]
    pub const fn material_points(self) -> i32 {
        match self {
            Self::Pawn => 1,
            Self::Knight => 3,
            Self::Bishop => 3,
            Self::Rook => 5,
            Self::Queen => 9,
            Self::King => 0,
        }
    }

    #[inline]
    pub const fn san_char(self) -> Option<char> {
        match self {
            Self::Pawn => None,
            Self::Knight => Some('N'),
            Self::Bishop => Some('B'),
            Self::Rook => Some('R'),
            Self::Queen => Some('Q'),
            Self::King => Some('K'),
        }
    }

    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Pawn => "Pawn",
            Self::Knight => "Knight",
            Self::Bishop => "Bishop",
            Self::Rook => "Rook",
            Self::Queen => "Queen",
            Self::King => "King",
        }
    }

    #[inline]
    pub const fn uci_promo_char(self) -> char {
        match self {
            Self::Queen => 'q',
            Self::Rook => 'r',
            Self::Bishop => 'b',
            Self::Knight => 'n',
            Self::Pawn => 'p',
            Self::King => 'k',
        }
    }

    pub const fn from_uci_promo(ch: u8) -> Option<Self> {
        match ch {
            b'q' | b'Q' => Some(Self::Queen),
            b'r' | b'R' => Some(Self::Rook),
            b'b' | b'B' => Some(Self::Bishop),
            b'n' | b'N' => Some(Self::Knight),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Piece {
    pub side: Side,
    pub kind: PieceKind,
}

impl Piece {
    #[inline]
    pub const fn new(side: Side, kind: PieceKind) -> Self {
        Self { side, kind }
    }

    pub const fn to_fen_char(self) -> char {
        let ch = match self.kind {
            PieceKind::Pawn => 'p',
            PieceKind::Knight => 'n',
            PieceKind::Bishop => 'b',
            PieceKind::Rook => 'r',
            PieceKind::Queen => 'q',
            PieceKind::King => 'k',
        };
        match self.side {
            Side::White => ch.to_ascii_uppercase(),
            Side::Black => ch,
        }
    }

    pub const fn from_fen_char(ch: u8) -> Option<Self> {
        let side = if ch.is_ascii_uppercase() {
            Side::White
        } else if ch.is_ascii_lowercase() {
            Side::Black
        } else {
            return None;
        };
        let kind = match ch.to_ascii_lowercase() {
            b'p' => PieceKind::Pawn,
            b'n' => PieceKind::Knight,
            b'b' => PieceKind::Bishop,
            b'r' => PieceKind::Rook,
            b'q' => PieceKind::Queen,
            b'k' => PieceKind::King,
            _ => return None,
        };
        Some(Self { side, kind })
    }
}

/// Square index `0..64` where `sq = rank * 8 + file`:
/// rank 0 = rank '1' (White back rank), rank 7 = rank '8' (Black back rank).
/// file 0 = 'a', file 7 = 'h'.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Square(pub u8);

impl Square {
    #[inline]
    pub const fn from_coords(file: u8, rank: u8) -> Option<Self> {
        if file < 8 && rank < 8 {
            Some(Self(rank * 8 + file))
        } else {
            None
        }
    }

    #[inline]
    pub const fn file(self) -> u8 {
        self.0 & 7
    }

    #[inline]
    pub const fn rank(self) -> u8 {
        self.0 >> 3
    }

    #[inline]
    pub const fn idx(self) -> usize {
        self.0 as usize
    }

    #[inline]
    pub const fn is_light(self) -> bool {
        ((self.file() + self.rank()) & 1) == 1
    }

    pub fn from_algebraic(s: &str) -> Option<Self> {
        let b = s.as_bytes();
        if b.len() != 2 {
            return None;
        }
        let file = b[0].checked_sub(b'a')?;
        let rank = b[1].checked_sub(b'1')?;
        Self::from_coords(file, rank)
    }

    pub fn to_algebraic(self) -> [u8; 2] {
        [b'a' + self.file(), b'1' + self.rank()]
    }

    pub fn to_string_alg(self) -> String {
        let a = self.to_algebraic();
        let mut s = String::with_capacity(2);
        s.push(a[0] as char);
        s.push(a[1] as char);
        s
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ChessMove {
    pub from: Square,
    pub to: Square,
    pub promotion: Option<PieceKind>,
    pub is_en_passant: bool,
    pub is_castle: bool,
}

impl ChessMove {
    pub const fn normal(from: Square, to: Square) -> Self {
        Self {
            from,
            to,
            promotion: None,
            is_en_passant: false,
            is_castle: false,
        }
    }

    pub fn to_uci(self) -> String {
        let f = self.from.to_algebraic();
        let t = self.to.to_algebraic();
        let mut out = String::with_capacity(5);
        out.push(f[0] as char);
        out.push(f[1] as char);
        out.push(t[0] as char);
        out.push(t[1] as char);
        if let Some(p) = self.promotion {
            out.push(p.uci_promo_char());
        }
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameOutcome {
    Ongoing,
    Checkmate(Side), // Winning side
    DrawStalemate,
    DrawFiftyMove,
    DrawRepetition,
    DrawInsufficientMaterial,
}

impl GameOutcome {
    pub const fn is_over(self) -> bool {
        !matches!(self, Self::Ongoing)
    }

    pub const fn pgn_result(self) -> &'static str {
        match self {
            Self::Ongoing => "*",
            Self::Checkmate(Side::White) => "1-0",
            Self::Checkmate(Side::Black) => "0-1",
            Self::DrawStalemate
            | Self::DrawFiftyMove
            | Self::DrawRepetition
            | Self::DrawInsufficientMaterial => "1/2-1/2",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Position {
    pub squares: [Option<Piece>; 64],
    pub side_to_move: Side,
    pub castling: u8,
    pub en_passant: Option<Square>,
    pub halfmove_clock: u16,
    pub fullmove_number: u16,
}

impl Default for Position {
    fn default() -> Self {
        Self::startpos()
    }
}

impl Position {
    pub fn startpos() -> Self {
        Self::from_fen(STANDARD_FEN).unwrap_or_else(|| Self {
            squares: [None; 64],
            side_to_move: Side::White,
            castling: 0,
            en_passant: None,
            halfmove_clock: 0,
            fullmove_number: 1,
        })
    }

    pub fn from_fen(fen: &str) -> Option<Self> {
        let mut parts = fen.split_whitespace();
        let board_part = parts.next()?;
        let side_part = parts.next()?;
        let castle_part = parts.next()?;
        let ep_part = parts.next()?;
        let half_part = parts.next().unwrap_or("0");
        let full_part = parts.next().unwrap_or("1");

        let mut squares = [None; 64];
        let mut rank: i32 = 7;
        let mut file: i32 = 0;

        for b in board_part.bytes() {
            if b == b'/' {
                if file != 8 || rank <= 0 {
                    return None;
                }
                rank -= 1;
                file = 0;
            } else if (b'1'..=b'8').contains(&b) {
                file += (b - b'0') as i32;
                if file > 8 {
                    return None;
                }
            } else {
                if file >= 8 || rank < 0 {
                    return None;
                }
                let piece = Piece::from_fen_char(b)?;
                squares[(rank as usize) * 8 + (file as usize)] = Some(piece);
                file += 1;
            }
        }
        if rank != 0 || file != 8 {
            return None;
        }

        let side_to_move = match side_part {
            "w" => Side::White,
            "b" => Side::Black,
            _ => return None,
        };

        let mut castling = 0u8;
        if castle_part != "-" {
            for b in castle_part.bytes() {
                match b {
                    b'K' => castling |= CASTLE_WK,
                    b'Q' => castling |= CASTLE_WQ,
                    b'k' => castling |= CASTLE_BK,
                    b'q' => castling |= CASTLE_BQ,
                    _ => return None,
                }
            }
        }

        let en_passant = if ep_part == "-" {
            None
        } else {
            Some(Square::from_algebraic(ep_part)?)
        };

        let halfmove_clock = half_part.parse::<u16>().ok()?;
        let fullmove_number = full_part.parse::<u16>().ok()?.max(1);

        Some(Self {
            squares,
            side_to_move,
            castling,
            en_passant,
            halfmove_clock,
            fullmove_number,
        })
    }

    pub fn to_fen(&self) -> String {
        let mut out = String::with_capacity(80);
        for rank in (0..8).rev() {
            let mut empty = 0u8;
            for file in 0..8 {
                if let Some(p) = self.squares[rank * 8 + file] {
                    if empty > 0 {
                        out.push((b'0' + empty) as char);
                        empty = 0;
                    }
                    out.push(p.to_fen_char());
                } else {
                    empty += 1;
                }
            }
            if empty > 0 {
                out.push((b'0' + empty) as char);
            }
            if rank > 0 {
                out.push('/');
            }
        }
        out.push(' ');
        out.push(match self.side_to_move {
            Side::White => 'w',
            Side::Black => 'b',
        });
        out.push(' ');
        if self.castling == 0 {
            out.push('-');
        } else {
            if self.castling & CASTLE_WK != 0 {
                out.push('K');
            }
            if self.castling & CASTLE_WQ != 0 {
                out.push('Q');
            }
            if self.castling & CASTLE_BK != 0 {
                out.push('k');
            }
            if self.castling & CASTLE_BQ != 0 {
                out.push('q');
            }
        }
        out.push(' ');
        if let Some(ep) = self.en_passant {
            let a = ep.to_algebraic();
            out.push(a[0] as char);
            out.push(a[1] as char);
        } else {
            out.push('-');
        }
        let _ = write!(out, " {} {}", self.halfmove_clock, self.fullmove_number);
        out
    }

    /// Position hash (FNV-1a 64-bit over pieces, side, castling, en passant) for repetition checks.
    pub fn position_key(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |h: &mut u64, b: u8| {
            *h ^= b as u64;
            *h = h.wrapping_mul(0x0000_0100_0000_01b3);
        };
        for sq in 0..64 {
            let code = match self.squares[sq] {
                None => 0u8,
                Some(p) => {
                    let k = match p.kind {
                        PieceKind::Pawn => 1,
                        PieceKind::Knight => 2,
                        PieceKind::Bishop => 3,
                        PieceKind::Rook => 4,
                        PieceKind::Queen => 5,
                        PieceKind::King => 6,
                    };
                    if p.side == Side::White { k } else { k + 6 }
                }
            };
            mix(&mut h, code);
        }
        mix(&mut h, if self.side_to_move == Side::White { 1 } else { 2 });
        mix(&mut h, self.castling);
        mix(&mut h, self.en_passant.map(|s| s.0 + 1).unwrap_or(0));
        h
    }

    #[inline]
    pub fn piece_at(&self, sq: Square) -> Option<Piece> {
        self.squares[sq.idx()]
    }

    pub fn king_square(&self, side: Side) -> Option<Square> {
        for i in 0..64 {
            if let Some(p) = self.squares[i] {
                if p.side == side && p.kind == PieceKind::King {
                    return Some(Square(i as u8));
                }
            }
        }
        None
    }

    pub fn is_square_attacked(&self, sq: Square, by: Side) -> bool {
        let f = sq.file() as i32;
        let r = sq.rank() as i32;

        // 1. Pawn attacks
        let pawn_rank = match by {
            Side::White => r - 1,
            Side::Black => r + 1,
        };
        if (0..8).contains(&pawn_rank) {
            for df in [-1i32, 1] {
                let pf = f + df;
                if (0..8).contains(&pf) {
                    if let Some(p) = self.squares[(pawn_rank as usize) * 8 + (pf as usize)] {
                        if p.side == by && p.kind == PieceKind::Pawn {
                            return true;
                        }
                    }
                }
            }
        }

        // 2. Knight attacks
        const KNIGHT_OFFSETS: [(i32, i32); 8] = [
            (-2, -1), (-2, 1), (-1, -2), (-1, 2),
            (1, -2), (1, 2), (2, -1), (2, 1),
        ];
        for (df, dr) in KNIGHT_OFFSETS {
            let nf = f + df;
            let nr = r + dr;
            if (0..8).contains(&nf) && (0..8).contains(&nr) {
                if let Some(p) = self.squares[(nr as usize) * 8 + (nf as usize)] {
                    if p.side == by && p.kind == PieceKind::Knight {
                        return true;
                    }
                }
            }
        }

        // 3. King attacks
        for dr in -1..=1 {
            for df in -1..=1 {
                if dr == 0 && df == 0 {
                    continue;
                }
                let kf = f + df;
                let kr = r + dr;
                if (0..8).contains(&kf) && (0..8).contains(&kr) {
                    if let Some(p) = self.squares[(kr as usize) * 8 + (kf as usize)] {
                        if p.side == by && p.kind == PieceKind::King {
                            return true;
                        }
                    }
                }
            }
        }

        // 4. Orthogonal sliders (Rook / Queen)
        const ORTHO: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
        for (df, dr) in ORTHO {
            let mut cf = f + df;
            let mut cr = r + dr;
            while (0..8).contains(&cf) && (0..8).contains(&cr) {
                if let Some(p) = self.squares[(cr as usize) * 8 + (cf as usize)] {
                    if p.side == by && matches!(p.kind, PieceKind::Rook | PieceKind::Queen) {
                        return true;
                    }
                    break;
                }
                cf += df;
                cr += dr;
            }
        }

        // 5. Diagonal sliders (Bishop / Queen)
        const DIAG: [(i32, i32); 4] = [(1, 1), (1, -1), (-1, 1), (-1, -1)];
        for (df, dr) in DIAG {
            let mut cf = f + df;
            let mut cr = r + dr;
            while (0..8).contains(&cf) && (0..8).contains(&cr) {
                if let Some(p) = self.squares[(cr as usize) * 8 + (cf as usize)] {
                    if p.side == by && matches!(p.kind, PieceKind::Bishop | PieceKind::Queen) {
                        return true;
                    }
                    break;
                }
                cf += df;
                cr += dr;
            }
        }

        false
    }

    pub fn in_check(&self, side: Side) -> bool {
        match self.king_square(side) {
            Some(ksq) => self.is_square_attacked(ksq, side.opposite()),
            None => false,
        }
    }

    /// Generates all strictly legal moves for `self.side_to_move`.
    pub fn legal_moves(&self) -> Vec<ChessMove> {
        let mut pseudo = Vec::with_capacity(48);
        self.generate_pseudo_moves(&mut pseudo, false);
        let us = self.side_to_move;
        let mut legal = Vec::with_capacity(pseudo.len());
        for mv in pseudo {
            let next = self.apply_move_unchecked(mv);
            if !next.in_check(us) {
                legal.push(mv);
            }
        }
        legal
    }

    /// Generates legal captures and promotions (for quiescence search).
    pub fn legal_tactical_moves(&self) -> Vec<ChessMove> {
        let mut pseudo = Vec::with_capacity(24);
        self.generate_pseudo_moves(&mut pseudo, true);
        let us = self.side_to_move;
        let mut legal = Vec::with_capacity(pseudo.len());
        for mv in pseudo {
            let next = self.apply_move_unchecked(mv);
            if !next.in_check(us) {
                legal.push(mv);
            }
        }
        legal
    }

    fn generate_pseudo_moves(&self, out: &mut Vec<ChessMove>, captures_only: bool) {
        let us = self.side_to_move;
        let them = us.opposite();

        for i in 0..64 {
            let Some(piece) = self.squares[i] else {
                continue;
            };
            if piece.side != us {
                continue;
            }
            let from = Square(i as u8);
            let f = from.file() as i32;
            let r = from.rank() as i32;

            match piece.kind {
                PieceKind::Pawn => {
                    let (dir, start_rank, promo_rank) = match us {
                        Side::White => (1i32, 1i32, 7i32),
                        Side::Black => (-1i32, 6i32, 0i32),
                    };
                    let nr = r + dir;
                    if (0..8).contains(&nr) {
                        let fwd = Square((nr as u8) * 8 + (f as u8));
                        if self.squares[fwd.idx()].is_none() {
                            if nr == promo_rank {
                                for promo in [
                                    PieceKind::Queen,
                                    PieceKind::Rook,
                                    PieceKind::Bishop,
                                    PieceKind::Knight,
                                ] {
                                    out.push(ChessMove {
                                        from,
                                        to: fwd,
                                        promotion: Some(promo),
                                        is_en_passant: false,
                                        is_castle: false,
                                    });
                                }
                            } else if !captures_only {
                                out.push(ChessMove::normal(from, fwd));
                                if r == start_rank {
                                    let r2 = r + 2 * dir;
                                    let fwd2 = Square((r2 as u8) * 8 + (f as u8));
                                    if self.squares[fwd2.idx()].is_none() {
                                        out.push(ChessMove::normal(from, fwd2));
                                    }
                                }
                            }
                        }

                        // Diagonal captures & en passant
                        for df in [-1i32, 1] {
                            let nf = f + df;
                            if !(0..8).contains(&nf) {
                                continue;
                            }
                            let to = Square((nr as u8) * 8 + (nf as u8));
                            if let Some(target) = self.squares[to.idx()] {
                                if target.side == them {
                                    if nr == promo_rank {
                                        for promo in [
                                            PieceKind::Queen,
                                            PieceKind::Rook,
                                            PieceKind::Bishop,
                                            PieceKind::Knight,
                                        ] {
                                            out.push(ChessMove {
                                                from,
                                                to,
                                                promotion: Some(promo),
                                                is_en_passant: false,
                                                is_castle: false,
                                            });
                                        }
                                    } else {
                                        out.push(ChessMove::normal(from, to));
                                    }
                                }
                            } else if self.en_passant == Some(to) {
                                out.push(ChessMove {
                                    from,
                                    to,
                                    promotion: None,
                                    is_en_passant: true,
                                    is_castle: false,
                                });
                            }
                        }
                    }
                }
                PieceKind::Knight => {
                    const JUMPS: [(i32, i32); 8] = [
                        (-2, -1), (-2, 1), (-1, -2), (-1, 2),
                        (1, -2), (1, 2), (2, -1), (2, 1),
                    ];
                    for (df, dr) in JUMPS {
                        let nf = f + df;
                        let nr = r + dr;
                        if !(0..8).contains(&nf) || !(0..8).contains(&nr) {
                            continue;
                        }
                        let to = Square((nr as u8) * 8 + (nf as u8));
                        match self.squares[to.idx()] {
                            None if !captures_only => out.push(ChessMove::normal(from, to)),
                            Some(p) if p.side == them => out.push(ChessMove::normal(from, to)),
                            _ => {}
                        }
                    }
                }
                PieceKind::Bishop | PieceKind::Rook | PieceKind::Queen => {
                    let dirs: &[(i32, i32)] = match piece.kind {
                        PieceKind::Bishop => &[(1, 1), (1, -1), (-1, 1), (-1, -1)],
                        PieceKind::Rook => &[(1, 0), (-1, 0), (0, 1), (0, -1)],
                        _ => &[
                            (1, 0), (-1, 0), (0, 1), (0, -1),
                            (1, 1), (1, -1), (-1, 1), (-1, -1),
                        ],
                    };
                    for &(df, dr) in dirs {
                        let mut cf = f + df;
                        let mut cr = r + dr;
                        while (0..8).contains(&cf) && (0..8).contains(&cr) {
                            let to = Square((cr as u8) * 8 + (cf as u8));
                            match self.squares[to.idx()] {
                                None => {
                                    if !captures_only {
                                        out.push(ChessMove::normal(from, to));
                                    }
                                }
                                Some(p) => {
                                    if p.side == them {
                                        out.push(ChessMove::normal(from, to));
                                    }
                                    break;
                                }
                            }
                            cf += df;
                            cr += dr;
                        }
                    }
                }
                PieceKind::King => {
                    for dr in -1..=1 {
                        for df in -1..=1 {
                            if dr == 0 && df == 0 {
                                continue;
                            }
                            let nf = f + df;
                            let nr = r + dr;
                            if !(0..8).contains(&nf) || !(0..8).contains(&nr) {
                                continue;
                            }
                            let to = Square((nr as u8) * 8 + (nf as u8));
                            match self.squares[to.idx()] {
                                None if !captures_only => out.push(ChessMove::normal(from, to)),
                                Some(p) if p.side == them => out.push(ChessMove::normal(from, to)),
                                _ => {}
                            }
                        }
                    }

                    // Castling (only when not captures_only and not currently in check)
                    if !captures_only {
                        match us {
                            Side::White if from == Square(4) => {
                                // Kingside e1 -> g1
                                if (self.castling & CASTLE_WK) != 0
                                    && self.squares[5].is_none()
                                    && self.squares[6].is_none()
                                    && self.squares[7] == Some(Piece::new(Side::White, PieceKind::Rook))
                                    && !self.is_square_attacked(Square(4), Side::Black)
                                    && !self.is_square_attacked(Square(5), Side::Black)
                                    && !self.is_square_attacked(Square(6), Side::Black)
                                {
                                    out.push(ChessMove {
                                        from,
                                        to: Square(6),
                                        promotion: None,
                                        is_en_passant: false,
                                        is_castle: true,
                                    });
                                }
                                // Queenside e1 -> c1
                                if (self.castling & CASTLE_WQ) != 0
                                    && self.squares[1].is_none()
                                    && self.squares[2].is_none()
                                    && self.squares[3].is_none()
                                    && self.squares[0] == Some(Piece::new(Side::White, PieceKind::Rook))
                                    && !self.is_square_attacked(Square(4), Side::Black)
                                    && !self.is_square_attacked(Square(3), Side::Black)
                                    && !self.is_square_attacked(Square(2), Side::Black)
                                {
                                    out.push(ChessMove {
                                        from,
                                        to: Square(2),
                                        promotion: None,
                                        is_en_passant: false,
                                        is_castle: true,
                                    });
                                }
                            }
                            Side::Black if from == Square(60) => {
                                // Kingside e8 -> g8
                                if (self.castling & CASTLE_BK) != 0
                                    && self.squares[61].is_none()
                                    && self.squares[62].is_none()
                                    && self.squares[63] == Some(Piece::new(Side::Black, PieceKind::Rook))
                                    && !self.is_square_attacked(Square(60), Side::White)
                                    && !self.is_square_attacked(Square(61), Side::White)
                                    && !self.is_square_attacked(Square(62), Side::White)
                                {
                                    out.push(ChessMove {
                                        from,
                                        to: Square(62),
                                        promotion: None,
                                        is_en_passant: false,
                                        is_castle: true,
                                    });
                                }
                                // Queenside e8 -> c8
                                if (self.castling & CASTLE_BQ) != 0
                                    && self.squares[57].is_none()
                                    && self.squares[58].is_none()
                                    && self.squares[59].is_none()
                                    && self.squares[56] == Some(Piece::new(Side::Black, PieceKind::Rook))
                                    && !self.is_square_attacked(Square(60), Side::White)
                                    && !self.is_square_attacked(Square(59), Side::White)
                                    && !self.is_square_attacked(Square(58), Side::White)
                                {
                                    out.push(ChessMove {
                                        from,
                                        to: Square(58),
                                        promotion: None,
                                        is_en_passant: false,
                                        is_castle: true,
                                    });
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    pub fn apply_move_unchecked(&self, mv: ChessMove) -> Self {
        let mut next = self.clone();
        let moved = match next.squares[mv.from.idx()] {
            Some(p) => p,
            None => return next,
        };
        let is_capture = next.squares[mv.to.idx()].is_some() || mv.is_en_passant;

        next.squares[mv.from.idx()] = None;
        if mv.is_en_passant {
            let cap_rank = mv.from.rank();
            let cap_sq = Square(cap_rank * 8 + mv.to.file());
            next.squares[cap_sq.idx()] = None;
        }

        let placed = if let Some(promo) = mv.promotion {
            Piece::new(moved.side, promo)
        } else {
            moved
        };
        next.squares[mv.to.idx()] = Some(placed);

        if mv.is_castle {
            match (mv.from.0, mv.to.0) {
                (4, 6) => {
                    next.squares[7] = None;
                    next.squares[5] = Some(Piece::new(Side::White, PieceKind::Rook));
                }
                (4, 2) => {
                    next.squares[0] = None;
                    next.squares[3] = Some(Piece::new(Side::White, PieceKind::Rook));
                }
                (60, 62) => {
                    next.squares[63] = None;
                    next.squares[61] = Some(Piece::new(Side::Black, PieceKind::Rook));
                }
                (60, 58) => {
                    next.squares[56] = None;
                    next.squares[59] = Some(Piece::new(Side::Black, PieceKind::Rook));
                }
                _ => {}
            }
        }

        // Update castling rights whenever king/rook moves or rook is captured on its corner square
        let clear_corner = |castling: &mut u8, sq: u8| match sq {
            0 => *castling &= !CASTLE_WQ,
            4 => *castling &= !(CASTLE_WK | CASTLE_WQ),
            7 => *castling &= !CASTLE_WK,
            56 => *castling &= !CASTLE_BQ,
            60 => *castling &= !(CASTLE_BK | CASTLE_BQ),
            63 => *castling &= !CASTLE_BK,
            _ => {}
        };
        clear_corner(&mut next.castling, mv.from.0);
        clear_corner(&mut next.castling, mv.to.0);

        // En passant square
        next.en_passant = None;
        if moved.kind == PieceKind::Pawn {
            let dr = (mv.to.rank() as i32) - (mv.from.rank() as i32);
            if dr == 2 {
                next.en_passant = Some(Square((mv.from.rank() + 1) * 8 + mv.from.file()));
            } else if dr == -2 {
                next.en_passant = Some(Square((mv.from.rank() - 1) * 8 + mv.from.file()));
            }
        }

        // Halfmove & fullmove clocks
        if moved.kind == PieceKind::Pawn || is_capture {
            next.halfmove_clock = 0;
        } else {
            next.halfmove_clock = next.halfmove_clock.saturating_add(1);
        }
        if self.side_to_move == Side::Black {
            next.fullmove_number = next.fullmove_number.saturating_add(1);
        }
        next.side_to_move = self.side_to_move.opposite();
        next
    }

    pub fn is_insufficient_material(&self) -> bool {
        let mut minor_white: Vec<(PieceKind, bool)> = Vec::new();
        let mut minor_black: Vec<(PieceKind, bool)> = Vec::new();

        for i in 0..64 {
            let Some(p) = self.squares[i] else { continue };
            match p.kind {
                PieceKind::Pawn | PieceKind::Rook | PieceKind::Queen => return false,
                PieceKind::King => {}
                PieceKind::Bishop | PieceKind::Knight => {
                    let light = Square(i as u8).is_light();
                    if p.side == Side::White {
                        minor_white.push((p.kind, light));
                    } else {
                        minor_black.push((p.kind, light));
                    }
                }
            }
        }
        let total = minor_white.len() + minor_black.len();
        if total <= 1 {
            return true;
        }
        if minor_white.len() == 1
            && minor_black.len() == 1
            && minor_white[0].0 == PieceKind::Bishop
            && minor_black[0].0 == PieceKind::Bishop
            && minor_white[0].1 == minor_black[0].1
        {
            return true;
        }
        false
    }

    pub fn move_to_san(&self, mv: ChessMove, legal_moves: &[ChessMove]) -> String {
        let mut s = String::with_capacity(8);
        if mv.is_castle {
            if mv.to.file() > mv.from.file() {
                s.push_str("O-O");
            } else {
                s.push_str("O-O-O");
            }
        } else if let Some(moved) = self.piece_at(mv.from) {
            let is_capture = self.piece_at(mv.to).is_some() || mv.is_en_passant;
            if let Some(ch) = moved.kind.san_char() {
                s.push(ch);
                // Disambiguation if another identical piece can move to mv.to
                let mut same_file = false;
                let mut same_rank = false;
                let mut ambiguous = false;
                for &other in legal_moves {
                    if other.from == mv.from || other.to != mv.to {
                        continue;
                    }
                    if self.piece_at(other.from) == Some(moved) {
                        ambiguous = true;
                        if other.from.file() == mv.from.file() {
                            same_file = true;
                        }
                        if other.from.rank() == mv.from.rank() {
                            same_rank = true;
                        }
                    }
                }
                if ambiguous {
                    if !same_file {
                        s.push((b'a' + mv.from.file()) as char);
                    } else if !same_rank {
                        s.push((b'1' + mv.from.rank()) as char);
                    } else {
                        s.push((b'a' + mv.from.file()) as char);
                        s.push((b'1' + mv.from.rank()) as char);
                    }
                }
            } else if is_capture {
                s.push((b'a' + mv.from.file()) as char);
            }
            if is_capture {
                s.push('x');
            }
            let dst = mv.to.to_algebraic();
            s.push(dst[0] as char);
            s.push(dst[1] as char);
            if let Some(promo) = mv.promotion {
                s.push('=');
                if let Some(ch) = promo.san_char() {
                    s.push(ch);
                }
            }
        }

        let after = self.apply_move_unchecked(mv);
        if after.in_check(after.side_to_move) {
            if after.legal_moves().is_empty() {
                s.push('#');
            } else {
                s.push('+');
            }
        }
        s
    }

    pub fn find_move_from_uci(&self, uci: &str) -> Option<ChessMove> {
        let b = uci.as_bytes();
        if b.len() < 4 || b.len() > 5 {
            return None;
        }
        let mut norm = [0u8; 5];
        for (i, &ch) in b.iter().enumerate() {
            norm[i] = ch.to_ascii_lowercase();
        }
        let from = Square::from_algebraic(core::str::from_utf8(&norm[0..2]).ok()?)?;
        let to = Square::from_algebraic(core::str::from_utf8(&norm[2..4]).ok()?)?;
        let promo = if b.len() == 5 {
            Some(PieceKind::from_uci_promo(norm[4])?)
        } else {
            None
        };
        self.legal_moves()
            .into_iter()
            .find(|m| m.from == from && m.to == to && m.promotion == promo)
    }

    /// Resolves either UCI (`e2e4`, `e7e8q`) or SAN (`d4`, `Nf3`, `exd4`, `O-O`, `0-0`, `b8=Q`)
    /// into a strictly legal `ChessMove` for the current side to move.
    pub fn find_move_from_input(&self, raw: &str) -> Option<ChessMove> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        // 1. Try UCI first (case-insensitive)
        if let Some(mv) = self.find_move_from_uci(trimmed) {
            return Some(mv);
        }
        // 2. Normalize SAN annotations (+, #, !, ?) and castling aliases (0-0, o-o)
        let cleaned = trimmed.trim_end_matches(|c| matches!(c, '+' | '#' | '!' | '?'));
        if cleaned.is_empty() {
            return None;
        }
        let castle_norm = match cleaned {
            "0-0" | "o-o" | "O-O" => Some("O-O"),
            "0-0-0" | "o-o-o" | "O-O-O" => Some("O-O-O"),
            _ => None,
        };
        let target = castle_norm.unwrap_or(cleaned);
        let legal = self.legal_moves();

        // Exact SAN match (ignoring check/mate suffix)
        for &mv in &legal {
            let san = self.move_to_san(mv, &legal);
            let san_clean = san.trim_end_matches(|c| matches!(c, '+' | '#'));
            if san_clean == target {
                return Some(mv);
            }
        }

        // Case-insensitive fallback if strictly unambiguous (e.g. "nf3" or "e8=q")
        let mut ci_match: Option<ChessMove> = None;
        for &mv in &legal {
            let san = self.move_to_san(mv, &legal);
            let san_clean = san.trim_end_matches(|c| matches!(c, '+' | '#'));
            if san_clean.eq_ignore_ascii_case(target) {
                if ci_match.is_some() {
                    return None; // Ambiguous (e.g., "b4" vs "B4")
                }
                ci_match = Some(mv);
            }
        }
        ci_match
    }

    /// Material count `(white_points, black_points)`.
    pub fn material_score(&self) -> (i32, i32) {
        let mut w = 0;
        let mut b = 0;
        for p in self.squares.iter().flatten() {
            let v = p.kind.material_points();
            match p.side {
                Side::White => w += v,
                Side::Black => b += v,
            }
        }
        (w, b)
    }
}

// ============================================================================
// Piece-Square Tables (from White's perspective: index 0 = a8 .. 63 = h1)
// ============================================================================

const PST_PAWN: [i32; 64] = [
     0,  0,  0,  0,  0,  0,  0,  0,
    50, 50, 50, 50, 50, 50, 50, 50,
    12, 12, 20, 30, 30, 20, 12, 12,
     6,  6, 12, 26, 26, 12,  6,  6,
     0,  0,  4, 22, 22,  4,  0,  0,
     5, -4, -8,  0,  0, -8, -4,  5,
     5, 10, 10,-20,-20, 10, 10,  5,
     0,  0,  0,  0,  0,  0,  0,  0,
];

const PST_KNIGHT: [i32; 64] = [
    -50,-40,-30,-30,-30,-30,-40,-50,
    -40,-20,  0,  4,  4,  0,-20,-40,
    -30,  4, 12, 16, 16, 12,  4,-30,
    -30,  6, 16, 22, 22, 16,  6,-30,
    -30,  4, 16, 22, 22, 16,  4,-30,
    -30,  6, 12, 16, 16, 12,  6,-30,
    -40,-20,  0,  6,  6,  0,-20,-40,
    -50,-40,-30,-30,-30,-30,-40,-50,
];

const PST_BISHOP: [i32; 64] = [
    -20,-10,-10,-10,-10,-10,-10,-20,
    -10,  0,  0,  0,  0,  0,  0,-10,
    -10,  0,  8, 12, 12,  8,  0,-10,
    -10,  6,  8, 12, 12,  8,  6,-10,
    -10,  2, 12, 12, 12, 12,  2,-10,
    -10, 10, 10, 10, 10, 10, 10,-10,
    -10,  6,  0,  0,  0,  0,  6,-10,
    -20,-10,-10,-10,-10,-10,-10,-20,
];

const PST_ROOK: [i32; 64] = [
      0,  0,  2,  4,  4,  2,  0,  0,
      6, 12, 12, 12, 12, 12, 12,  6,
     -4,  0,  0,  0,  0,  0,  0, -4,
     -4,  0,  0,  0,  0,  0,  0, -4,
     -4,  0,  0,  0,  0,  0,  0, -4,
     -4,  0,  0,  0,  0,  0,  0, -4,
     -4,  0,  0,  0,  0,  0,  0, -4,
      0,  0,  2,  8,  8,  2,  0,  0,
];

const PST_QUEEN: [i32; 64] = [
    -20,-10,-10, -5, -5,-10,-10,-20,
    -10,  0,  0,  0,  0,  0,  0,-10,
    -10,  0,  6,  6,  6,  6,  0,-10,
     -5,  0,  6,  6,  6,  6,  0, -5,
      0,  0,  6,  6,  6,  6,  0, -5,
    -10,  5,  6,  6,  6,  6,  0,-10,
    -10,  0,  5,  0,  0,  0,  0,-10,
    -20,-10,-10, -5, -5,-10,-10,-20,
];

const PST_KING_MID: [i32; 64] = [
    -30,-40,-40,-50,-50,-40,-40,-30,
    -30,-40,-40,-50,-50,-40,-40,-30,
    -30,-40,-40,-50,-50,-40,-40,-30,
    -30,-40,-40,-50,-50,-40,-40,-30,
    -20,-30,-30,-40,-40,-30,-30,-20,
    -10,-20,-20,-20,-20,-20,-20,-10,
     20, 20,  0,  0,  0,  0, 20, 20,
     20, 32, 10,  0,  0, 10, 32, 20,
];

const PST_KING_END: [i32; 64] = [
    -40,-30,-20,-15,-15,-20,-30,-40,
    -25,-15, -5,  0,  0, -5,-15,-25,
    -20, -5, 12, 18, 18, 12, -5,-20,
    -15,  0, 18, 25, 25, 18,  0,-15,
    -15,  0, 18, 25, 25, 18,  0,-15,
    -20, -5, 12, 18, 18, 12, -5,-20,
    -25,-15, -5,  0,  0, -5,-15,-25,
    -40,-30,-20,-15,-15,-20,-30,-40,
];

#[inline]
fn pst_index(sq: Square, side: Side) -> usize {
    let f = sq.file() as usize;
    let r = sq.rank() as usize;
    match side {
        // White: rank 7 is row 0 of PST, rank 0 is row 7
        Side::White => (7 - r) * 8 + f,
        // Black: rank 0 is row 0 of PST, rank 7 is row 7
        Side::Black => r * 8 + f,
    }
}

/// Static evaluation in centipawns from **White's** perspective (+ favors White, - favors Black).
pub fn evaluate_white_cp(pos: &Position) -> i32 {
    let mut non_pawn_material = 0i32;
    let mut white_bishops = 0u8;
    let mut black_bishops = 0u8;

    for p in pos.squares.iter().flatten() {
        match p.kind {
            PieceKind::Knight | PieceKind::Bishop | PieceKind::Rook | PieceKind::Queen => {
                non_pawn_material += p.kind.value();
                if p.kind == PieceKind::Bishop {
                    if p.side == Side::White {
                        white_bishops += 1;
                    } else {
                        black_bishops += 1;
                    }
                }
            }
            _ => {}
        }
    }
    let endgame = non_pawn_material <= 2400;

    let mut score = 0i32;
    for i in 0..64 {
        let Some(p) = pos.squares[i] else { continue };
        let sq = Square(i as u8);
        let idx = pst_index(sq, p.side);
        let pst = match p.kind {
            PieceKind::Pawn => PST_PAWN[idx],
            PieceKind::Knight => PST_KNIGHT[idx],
            PieceKind::Bishop => PST_BISHOP[idx],
            PieceKind::Rook => PST_ROOK[idx],
            PieceKind::Queen => PST_QUEEN[idx],
            PieceKind::King => {
                if endgame {
                    PST_KING_END[idx]
                } else {
                    PST_KING_MID[idx]
                }
            }
        };
        let total = p.kind.value() + pst;
        if p.side == Side::White {
            score += total;
        } else {
            score -= total;
        }
    }

    if white_bishops >= 2 {
        score += 30;
    }
    if black_bishops >= 2 {
        score -= 30;
    }
    // Standard tempo bonus for having the move
    score += match pos.side_to_move {
        Side::White => 15,
        Side::Black => -15,
    };
    score
}

#[inline]
fn evaluate_stm(pos: &Position) -> i32 {
    let w = evaluate_white_cp(pos);
    if pos.side_to_move == Side::White { w } else { -w }
}

#[derive(Debug, Clone, Copy)]
pub struct SearchResult {
    pub best_move: Option<ChessMove>,
    /// Centipawn score from White's perspective.
    pub white_cp: i32,
    pub depth: u8,
    pub nodes: u32,
}

fn move_order_score(pos: &Position, mv: ChessMove) -> i32 {
    let mut score = 0i32;
    if let Some(victim) = pos.piece_at(mv.to) {
        let attacker_val = pos.piece_at(mv.from).map(|p| p.kind.value()).unwrap_or(100);
        score += 10_000 + victim.kind.value() * 10 - attacker_val;
    } else if mv.is_en_passant {
        score += 10_900;
    }
    if let Some(promo) = mv.promotion {
        score += 8_000 + promo.value();
    }
    if mv.is_castle {
        score += 400;
    }
    // Slight preference for central destinations
    let df = (mv.to.file() as i32 * 2 - 7).abs();
    let dr = (mv.to.rank() as i32 * 2 - 7).abs();
    score += 16 - (df + dr);
    score
}

struct SearchCtx {
    nodes: u32,
    node_limit: u32,
    aborted: bool,
}

impl SearchCtx {
    fn quiesce(&mut self, pos: &Position, mut alpha: i32, beta: i32, qply: u8, ply: i32) -> i32 {
        self.nodes = self.nodes.saturating_add(1);
        if self.nodes >= self.node_limit {
            self.aborted = true;
            return evaluate_stm(pos);
        }

        let in_chk = pos.in_check(pos.side_to_move);
        if !in_chk {
            let stand_pat = evaluate_stm(pos);
            if stand_pat >= beta {
                return beta;
            }
            if stand_pat > alpha {
                alpha = stand_pat;
            }
            if qply == 0 {
                return alpha;
            }
        }

        let mut moves = if in_chk {
            pos.legal_moves()
        } else {
            pos.legal_tactical_moves()
        };
        if moves.is_empty() {
            if in_chk {
                return -(MATE_SCORE - ply);
            }
            return alpha;
        }
        moves.sort_unstable_by(|a, b| move_order_score(pos, *b).cmp(&move_order_score(pos, *a)));

        for mv in moves {
            let next = pos.apply_move_unchecked(mv);
            let score = -self.quiesce(&next, -beta, -alpha, qply.saturating_sub(1), ply + 1);
            if self.aborted {
                return alpha;
            }
            if score >= beta {
                return beta;
            }
            if score > alpha {
                alpha = score;
            }
        }
        alpha
    }

    fn negamax(&mut self, pos: &Position, depth: u8, mut alpha: i32, beta: i32, ply: i32) -> i32 {
        if pos.halfmove_clock >= 100 || pos.is_insufficient_material() {
            return 0;
        }
        if depth == 0 {
            return self.quiesce(pos, alpha, beta, 3, ply);
        }
        self.nodes = self.nodes.saturating_add(1);
        if self.nodes >= self.node_limit {
            self.aborted = true;
            return evaluate_stm(pos);
        }

        let mut moves = pos.legal_moves();
        if moves.is_empty() {
            return if pos.in_check(pos.side_to_move) {
                -(MATE_SCORE - ply)
            } else {
                0
            };
        }

        moves.sort_unstable_by(|a, b| move_order_score(pos, *b).cmp(&move_order_score(pos, *a)));

        let mut best = -INF_SCORE;
        for mv in moves {
            let next = pos.apply_move_unchecked(mv);
            let score = -self.negamax(&next, depth - 1, -beta, -alpha, ply + 1);
            if self.aborted {
                return if best > -INF_SCORE { best } else { alpha };
            }
            if score > best {
                best = score;
            }
            if score > alpha {
                alpha = score;
            }
            if alpha >= beta {
                break;
            }
        }
        best
    }
}

/// Runs iterative-deepening alpha-beta minimax search up to `max_depth` (clamped to `1..=3`)
/// with a generous node budget so QEMU TCG stays responsive.
pub fn find_best_move(pos: &Position, max_depth: u8) -> SearchResult {
    let target_depth = max_depth.clamp(1, 3);
    let mut legal = pos.legal_moves();
    if legal.is_empty() {
        let stm_score = if pos.in_check(pos.side_to_move) {
            -MATE_SCORE
        } else {
            0
        };
        let white_cp = if pos.side_to_move == Side::White { stm_score } else { -stm_score };
        return SearchResult {
            best_move: None,
            white_cp,
            depth: 0,
            nodes: 1,
        };
    }

    legal.sort_unstable_by(|a, b| move_order_score(pos, *b).cmp(&move_order_score(pos, *a)));

    let node_limit = match target_depth {
        1 => 12_000,
        2 => 45_000,
        _ => 110_000,
    };

    let mut total_nodes = 0u32;
    let mut best_move = legal[0];
    let mut best_stm_score = evaluate_stm(pos);
    let mut completed_depth = 0u8;

    for depth in 1..=target_depth {
        let mut ctx = SearchCtx {
            nodes: 0,
            node_limit,
            aborted: false,
        };
        let mut alpha = -INF_SCORE;
        let beta = INF_SCORE;
        let mut iter_best_move = legal[0];
        let mut iter_best_score = -INF_SCORE;

        // Place previous iteration's best move first for maximal pruning
        if let Some(pos_idx) = legal.iter().position(|&m| m == best_move) {
            legal.swap(0, pos_idx);
        }

        for &mv in &legal {
            let next = pos.apply_move_unchecked(mv);
            let score = -ctx.negamax(&next, depth - 1, -beta, -alpha, 1);
            if ctx.aborted {
                break;
            }
            if score > iter_best_score {
                iter_best_score = score;
                iter_best_move = mv;
            }
            if score > alpha {
                alpha = score;
            }
        }
        total_nodes = total_nodes.saturating_add(ctx.nodes);
        if !ctx.aborted || completed_depth == 0 {
            best_move = iter_best_move;
            best_stm_score = iter_best_score;
            completed_depth = depth;
        }
        if ctx.aborted || best_stm_score.abs() >= MATE_SCORE - 20 {
            break;
        }
    }

    let white_cp = if pos.side_to_move == Side::White {
        best_stm_score
    } else {
        -best_stm_score
    };

    SearchResult {
        best_move: Some(best_move),
        white_cp,
        depth: completed_depth,
        nodes: total_nodes,
    }
}

// ============================================================================
// High-Level Game State, Presets, Opening Book, History & PGN/Save Codecs
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpponentMode {
    AiPlaysBlack, // Human plays White
    AiPlaysWhite, // Human plays Black
    TwoPlayer,
}

impl OpponentMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AiPlaysBlack => "ai_black",
            Self::AiPlaysWhite => "ai_white",
            Self::TwoPlayer => "two_player",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "ai_black" => Some(Self::AiPlaysBlack),
            "ai_white" => Some(Self::AiPlaysWhite),
            "two_player" => Some(Self::TwoPlayer),
            _ => None,
        }
    }

    pub const fn is_ai_side(self, side: Side) -> bool {
        match self {
            Self::AiPlaysBlack => matches!(side, Side::Black),
            Self::AiPlaysWhite => matches!(side, Side::White),
            Self::TwoPlayer => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetKind {
    Standard,
    Italian,
    Sicilian,
    MorphyMate2,
    Endgame,
}

impl PresetKind {
    pub const ALL: [Self; 5] = [
        Self::Standard,
        Self::Italian,
        Self::Sicilian,
        Self::MorphyMate2,
        Self::Endgame,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Italian => "italian",
            Self::Sicilian => "sicilian",
            Self::MorphyMate2 => "morphy_mate2",
            Self::Endgame => "endgame",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.id() == s)
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Standard => "Standard Opening",
            Self::Italian => "Italian Game (Giuoco Piano)",
            Self::Sicilian => "Sicilian Defense (Open)",
            Self::MorphyMate2 => "Morphy's Opera Mate in 2",
            Self::Endgame => "Lucena Rook Endgame",
        }
    }

    pub const fn subtitle(self) -> &'static str {
        match self {
            Self::Standard => "Fresh board from Move 1",
            Self::Italian => "1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5",
            Self::Sicilian => "1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4",
            Self::MorphyMate2 => "White to play & mate in 2 (1858)",
            Self::Endgame => "Build a bridge & promote b7 pawn",
        }
    }
}

#[derive(Debug, Clone)]
pub struct HistoryEntry {
    pub mv: ChessMove,
    pub san: String,
    pub uci: String,
    pub captured: Option<Piece>,
    pub prev_position: Position,
    pub eval_after_cp: i32,
}

#[derive(Debug, Clone)]
pub struct MoveRow<'a> {
    pub num: usize,
    pub white: Option<(usize, &'a str)>,
    pub black: Option<(usize, &'a str)>,
    pub eval_cp: i32,
}

pub const fn board_theme_name(idx: u8) -> &'static str {
    match idx % 3 {
        0 => "Walnut",
        1 => "Emerald",
        _ => "Slate",
    }
}

#[derive(Debug, Clone)]
pub struct ChessGame {
    pub initial_fen: String,
    pub position: Position,
    pub history: Vec<HistoryEntry>,
    pub position_keys: Vec<u64>,
    pub mode: OpponentMode,
    pub ai_depth: u8,
    pub flipped: bool,
    pub board_theme: u8,
    pub preset: PresetKind,
    pub last_eval_cp: i32,
    pub last_search_nodes: u32,
    pub last_search_depth: u8,
}

impl ChessGame {
    pub fn from_preset(preset: PresetKind) -> Self {
        let mut game = Self {
            initial_fen: STANDARD_FEN.to_string(),
            position: Position::startpos(),
            history: Vec::new(),
            position_keys: Vec::new(),
            mode: OpponentMode::AiPlaysBlack,
            ai_depth: 2,
            flipped: false,
            board_theme: 0,
            preset,
            last_eval_cp: 0,
            last_search_nodes: 0,
            last_search_depth: 0,
        };
        game.load_preset(preset);
        game
    }

    pub fn load_preset(&mut self, preset: PresetKind) {
        self.preset = preset;
        self.history.clear();
        self.position_keys.clear();
        self.last_search_nodes = 0;
        self.last_search_depth = 0;

        let (fen, seed_moves): (&str, &[&str]) = match preset {
            PresetKind::Standard => (STANDARD_FEN, &[]),
            PresetKind::Italian => (
                STANDARD_FEN,
                &["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "f8c5"],
            ),
            PresetKind::Sicilian => (
                STANDARD_FEN,
                &["e2e4", "c7c5", "g1f3", "d7d6", "d2d4", "c5d4", "f3d4", "g8f6"],
            ),
            PresetKind::MorphyMate2 => (MORPHY_MATE2_FEN, &[]),
            PresetKind::Endgame => (ENDGAME_FEN, &[]),
        };

        self.initial_fen = fen.to_string();
        self.position = Position::from_fen(fen).unwrap_or_else(Position::startpos);
        self.position_keys.push(self.position.position_key());

        for &uci in seed_moves {
            if let Some(mv) = self.position.find_move_from_uci(uci) {
                let _ = self.play_move(mv);
            }
        }
        self.last_eval_cp = evaluate_white_cp(&self.position);
    }

    /// Loads an arbitrary valid FEN position (must contain exactly one king per side).
    pub fn load_custom_fen(&mut self, fen: &str) -> bool {
        let Some(pos) = Position::from_fen(fen.trim()) else {
            return false;
        };
        let mut wk = 0u8;
        let mut bk = 0u8;
        for p in pos.squares.iter().flatten() {
            if p.kind == PieceKind::King {
                match p.side {
                    Side::White => wk += 1,
                    Side::Black => bk += 1,
                }
            }
        }
        if wk != 1 || bk != 1 {
            return false;
        }
        self.initial_fen = pos.to_fen();
        self.position = pos;
        self.history.clear();
        self.position_keys.clear();
        self.position_keys.push(self.position.position_key());
        self.last_search_nodes = 0;
        self.last_search_depth = 0;
        self.last_eval_cp = evaluate_white_cp(&self.position);
        true
    }

    /// Groups plies into numbered `(White, Black)` move rows shared by rendering and Semantic UI.
    pub fn move_rows(&self) -> Vec<MoveRow<'_>> {
        if self.history.is_empty() {
            return Vec::new();
        }
        let init_pos = Position::from_fen(&self.initial_fen).unwrap_or_default();
        let mut num = init_pos.fullmove_number as usize;
        let black_starts = init_pos.side_to_move == Side::Black;

        let mut rows = Vec::with_capacity((self.history.len() + 2) / 2);
        let mut i = 0usize;
        if black_starts {
            rows.push(MoveRow {
                num,
                white: None,
                black: Some((0, self.history[0].san.as_str())),
                eval_cp: self.history[0].eval_after_cp,
            });
            i = 1;
            num += 1;
        }
        while i < self.history.len() {
            let w = Some((i, self.history[i].san.as_str()));
            let (b, eval_cp) = if i + 1 < self.history.len() {
                (
                    Some((i + 1, self.history[i + 1].san.as_str())),
                    self.history[i + 1].eval_after_cp,
                )
            } else {
                (None, self.history[i].eval_after_cp)
            };
            rows.push(MoveRow { num, white: w, black: b, eval_cp });
            i += 2;
            num += 1;
        }
        rows
    }

    pub fn move_row_count(&self) -> usize {
        if self.history.is_empty() {
            return 0;
        }
        let init_pos = Position::from_fen(&self.initial_fen).unwrap_or_default();
        if init_pos.side_to_move == Side::Black {
            1 + self.history.len() / 2
        } else {
            (self.history.len() + 1) / 2
        }
    }

    pub fn legal_moves(&self) -> Vec<ChessMove> {
        if self.outcome().is_over() {
            return Vec::new();
        }
        self.position.legal_moves()
    }

    pub fn legal_moves_from(&self, from: Square) -> Vec<ChessMove> {
        self.legal_moves()
            .into_iter()
            .filter(|m| m.from == from)
            .collect()
    }

    pub fn play_move(&mut self, mv: ChessMove) -> Result<String, &'static str> {
        let legal = self.position.legal_moves();
        let Some(&exact) = legal.iter().find(|m| {
            m.from == mv.from && m.to == mv.to && m.promotion == mv.promotion
        }) else {
            return Err("Illegal move");
        };

        let san = self.position.move_to_san(exact, &legal);
        let uci = exact.to_uci();
        let captured = if exact.is_en_passant {
            let cap_sq = Square(exact.from.rank() * 8 + exact.to.file());
            self.position.piece_at(cap_sq)
        } else {
            self.position.piece_at(exact.to)
        };

        let prev_position = self.position.clone();
        self.position = self.position.apply_move_unchecked(exact);
        self.position_keys.push(self.position.position_key());
        let eval_after_cp = evaluate_white_cp(&self.position);
        self.last_eval_cp = eval_after_cp;

        self.history.push(HistoryEntry {
            mv: exact,
            san: san.clone(),
            uci,
            captured,
            prev_position,
            eval_after_cp,
        });
        Ok(san)
    }

    pub fn undo_one(&mut self) -> bool {
        let Some(last) = self.history.pop() else {
            return false;
        };
        self.position = last.prev_position;
        if self.position_keys.len() > 1 {
            self.position_keys.pop();
        }
        self.last_eval_cp = evaluate_white_cp(&self.position);
        true
    }

    pub fn undo_turn(&mut self) -> usize {
        if self.history.is_empty() {
            return 0;
        }
        if self.mode == OpponentMode::TwoPlayer {
            return usize::from(self.undo_one());
        }
        let mut undone = 0;
        if self.undo_one() {
            undone += 1;
        }
        if self.mode.is_ai_side(self.position.side_to_move) && self.undo_one() {
            undone += 1;
        }
        undone
    }

    pub fn outcome(&self) -> GameOutcome {
        if self.position.halfmove_clock >= 100 {
            return GameOutcome::DrawFiftyMove;
        }
        if self.position.is_insufficient_material() {
            return GameOutcome::DrawInsufficientMaterial;
        }
        if let Some(&cur_key) = self.position_keys.last() {
            let reps = self.position_keys.iter().filter(|&&k| k == cur_key).count();
            if reps >= 3 {
                return GameOutcome::DrawRepetition;
            }
        }
        if self.position.legal_moves().is_empty() {
            if self.position.in_check(self.position.side_to_move) {
                return GameOutcome::Checkmate(self.position.side_to_move.opposite());
            }
            return GameOutcome::DrawStalemate;
        }
        GameOutcome::Ongoing
    }

    pub fn last_move(&self) -> Option<ChessMove> {
        self.history.last().map(|h| h.mv)
    }

    /// Pieces captured BY each side: `(captured_by_white, captured_by_black)` sorted high-to-low value.
    pub fn captured_pieces(&self) -> (Vec<PieceKind>, Vec<PieceKind>) {
        let mut by_white = Vec::new();
        let mut by_black = Vec::new();
        for entry in &self.history {
            if let Some(p) = entry.captured {
                match p.side {
                    Side::Black => by_white.push(p.kind),
                    Side::White => by_black.push(p.kind),
                }
            }
        }
        let rank_key = |k: PieceKind| match k {
            PieceKind::Queen => 0,
            PieceKind::Rook => 1,
            PieceKind::Bishop => 2,
            PieceKind::Knight => 3,
            PieceKind::Pawn => 4,
            PieceKind::King => 5,
        };
        by_white.sort_unstable_by_key(|&k| rank_key(k));
        by_black.sort_unstable_by_key(|&k| rank_key(k));
        (by_white, by_black)
    }

    pub fn run_ai_search(&mut self) -> SearchResult {
        let res = find_best_move(&self.position, self.ai_depth);
        self.last_search_nodes = res.nodes;
        self.last_search_depth = res.depth;
        if res.best_move.is_some() {
            self.last_eval_cp = res.white_cp;
        }
        res
    }

    pub fn opening_name(&self) -> &'static str {
        if self.initial_fen != STANDARD_FEN {
            if self.initial_fen == MORPHY_MATE2_FEN {
                return "Morphy's Opera Game (Paris, 1858)";
            }
            if self.initial_fen == ENDGAME_FEN {
                return "Lucena Rook Endgame Practice";
            }
            return "Custom Position";
        }
        let sans: Vec<&str> = self.history.iter().map(|h| h.san.as_str()).collect();
        detect_opening(&sans)
    }

    pub fn pgn_movetext(&self) -> String {
        let result = self.outcome().pgn_result();
        let mut text = String::with_capacity(256);
        let init_pos = Position::from_fen(&self.initial_fen).unwrap_or_else(Position::startpos);
        let mut move_num = init_pos.fullmove_number;
        let mut side = init_pos.side_to_move;

        for (idx, entry) in self.history.iter().enumerate() {
            if !text.is_empty() {
                text.push(' ');
            }
            if side == Side::White {
                let _ = write!(text, "{}. {}", move_num, entry.san);
                side = Side::Black;
            } else {
                if idx == 0 {
                    let _ = write!(text, "{}... {}", move_num, entry.san);
                } else {
                    text.push_str(&entry.san);
                }
                side = Side::White;
                move_num = move_num.saturating_add(1);
            }
        }
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(result);
        text
    }

    pub fn export_pgn(&self) -> String {
        let white_name = match self.mode {
            OpponentMode::AiPlaysWhite => format!("FreeModOS AI (D{})", self.ai_depth),
            OpponentMode::AiPlaysBlack => "Player".to_string(),
            OpponentMode::TwoPlayer => "White".to_string(),
        };
        let black_name = match self.mode {
            OpponentMode::AiPlaysBlack => format!("FreeModOS AI (D{})", self.ai_depth),
            OpponentMode::AiPlaysWhite => "Player".to_string(),
            OpponentMode::TwoPlayer => "Black".to_string(),
        };
        let result = self.outcome().pgn_result();

        let mut pgn = String::with_capacity(512);
        let _ = writeln!(pgn, "[Event \"FreeModOS Chess\"]");
        let _ = writeln!(pgn, "[Site \"FreeModOS Desktop\"]");
        let _ = writeln!(pgn, "[Date \"2026.12.25\"]");
        let _ = writeln!(pgn, "[Round \"1\"]");
        let _ = writeln!(pgn, "[White \"{}\"]", white_name);
        let _ = writeln!(pgn, "[Black \"{}\"]", black_name);
        let _ = writeln!(pgn, "[Result \"{}\"]", result);
        if self.initial_fen != STANDARD_FEN {
            let _ = writeln!(pgn, "[SetUp \"1\"]");
            let _ = writeln!(pgn, "[FEN \"{}\"]", self.initial_fen);
        }
        let _ = writeln!(pgn, "[Opening \"{}\"]", self.opening_name());
        pgn.push('\n');

        let mut line_len = 0usize;
        let mut push_token = |tok: &str| {
            if line_len > 0 && line_len + 1 + tok.len() > 74 {
                pgn.push('\n');
                line_len = 0;
            } else if line_len > 0 {
                pgn.push(' ');
                line_len += 1;
            }
            pgn.push_str(tok);
            line_len += tok.len();
        };

        let init_pos = Position::from_fen(&self.initial_fen).unwrap_or_else(Position::startpos);
        let mut move_num = init_pos.fullmove_number;
        let mut side = init_pos.side_to_move;

        for (idx, entry) in self.history.iter().enumerate() {
            if side == Side::White {
                let tok = format!("{}. {}", move_num, entry.san);
                push_token(&tok);
                side = Side::Black;
            } else {
                if idx == 0 {
                    let tok = format!("{}... {}", move_num, entry.san);
                    push_token(&tok);
                } else {
                    push_token(&entry.san);
                }
                side = Side::White;
                move_num = move_num.saturating_add(1);
            }
        }
        push_token(result);
        pgn.push('\n');
        pgn
    }

    /// Serializes full app state to a compact line-oriented text format safe for `/home/.appdata/chess/state.txt`.
    pub fn serialize_state(&self) -> String {
        let mut out = String::with_capacity(256);
        let _ = writeln!(out, "version=1");
        let _ = writeln!(out, "mode={}", self.mode.as_str());
        let _ = writeln!(out, "depth={}", self.ai_depth);
        let _ = writeln!(out, "flipped={}", u8::from(self.flipped));
        let _ = writeln!(out, "theme={}", self.board_theme);
        let _ = writeln!(out, "preset={}", self.preset.id());
        let _ = writeln!(out, "initial_fen={}", self.initial_fen);
        out.push_str("moves=");
        for (i, h) in self.history.iter().enumerate() {
            if i > 0 {
                out.push(' ');
            }
            out.push_str(&h.uci);
        }
        out.push('\n');
        out
    }

    pub fn deserialize_state(raw: &str) -> Option<Self> {
        let mut mode = OpponentMode::AiPlaysBlack;
        let mut depth = 2u8;
        let mut flipped = false;
        let mut theme = 0u8;
        let mut preset = PresetKind::Italian;
        let mut initial_fen: Option<&str> = None;
        let mut moves_line = "";
        let mut valid_version = false;

        for line in raw.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match k.trim() {
                "version" if v.trim() == "1" => valid_version = true,
                "mode" => {
                    if let Some(m) = OpponentMode::from_str(v.trim()) {
                        mode = m;
                    }
                }
                "depth" => {
                    if let Ok(d) = v.trim().parse::<u8>() {
                        depth = d.clamp(1, 3);
                    }
                }
                "flipped" => flipped = v.trim() == "1",
                "theme" => {
                    if let Ok(t) = v.trim().parse::<u8>() {
                        theme = t % 3;
                    }
                }
                "preset" => {
                    if let Some(p) = PresetKind::from_id(v.trim()) {
                        preset = p;
                    }
                }
                "initial_fen" => initial_fen = Some(v.trim()),
                "moves" => moves_line = v.trim(),
                _ => {}
            }
        }
        if !valid_version {
            return None;
        }
        let fen = initial_fen?;
        let position = Position::from_fen(fen)?;
        let mut game = Self {
            initial_fen: fen.to_string(),
            position: position.clone(),
            history: Vec::new(),
            position_keys: vec![position.position_key()],
            mode,
            ai_depth: depth,
            flipped,
            board_theme: theme,
            preset,
            last_eval_cp: evaluate_white_cp(&position),
            last_search_nodes: 0,
            last_search_depth: 0,
        };
        if !moves_line.is_empty() {
            for tok in moves_line.split_whitespace() {
                let mv = game.position.find_move_from_uci(tok)?;
                game.play_move(mv).ok()?;
            }
        }
        Some(game)
    }
}

pub fn format_eval_cp(white_cp: i32) -> String {
    if white_cp.abs() >= MATE_SCORE - 100 {
        let plies = (MATE_SCORE - white_cp.abs()).max(1);
        let moves = (plies + 1) / 2;
        if white_cp > 0 {
            format!("+M{moves}")
        } else {
            format!("-M{moves}")
        }
    } else {
        let sign = if white_cp > 0 {
            "+"
        } else if white_cp < 0 {
            "-"
        } else {
            ""
        };
        let abs = white_cp.abs();
        let whole = abs / 100;
        let tenths = (abs % 100 + 5) / 10;
        if tenths == 10 {
            format!("{}{}.0", sign, whole + 1)
        } else {
            format!("{}{}.{}", sign, whole, tenths)
        }
    }
}

pub fn detect_opening(sans: &[&str]) -> &'static str {
    const BOOK: &[(&[&str], &str)] = &[
        (&["e4", "e5", "Nf3", "Nc6", "Bc4", "Bc5", "c3"], "Italian Game - Giuoco Piano"),
        (&["e4", "e5", "Nf3", "Nc6", "Bc4", "Bc5"], "Italian Game - Giuoco Piano"),
        (&["e4", "e5", "Nf3", "Nc6", "Bc4", "Nf6"], "Italian Game - Two Knights"),
        (&["e4", "e5", "Nf3", "Nc6", "Bc4"], "Italian Game"),
        (&["e4", "e5", "Nf3", "Nc6", "Bb5", "a6"], "Ruy Lopez - Morphy Defense"),
        (&["e4", "e5", "Nf3", "Nc6", "Bb5"], "Ruy Lopez (Spanish Opening)"),
        (&["e4", "e5", "Nf3", "Nc6", "d4"], "Scotch Game"),
        (&["e4", "e5", "Nf3", "Nc6", "Nc3", "Nf6"], "Four Knights Game"),
        (&["e4", "e5", "Nf3", "Nf6"], "Petrov's Defense"),
        (&["e4", "e5", "Nf3", "d6"], "Philidor Defense"),
        (&["e4", "e5", "f4"], "King's Gambit"),
        (&["e4", "e5", "Bc4"], "Bishop's Opening"),
        (&["e4", "c5", "Nf3", "d6", "d4", "cxd4", "Nxd4", "Nf6"], "Sicilian Defense - Open"),
        (&["e4", "c5", "Nf3", "Nc6", "d4"], "Sicilian Defense - Open"),
        (&["e4", "c5", "Nc3"], "Sicilian Defense - Closed"),
        (&["e4", "c5"], "Sicilian Defense"),
        (&["e4", "e6", "d4", "d5"], "French Defense"),
        (&["e4", "e6"], "French Defense"),
        (&["e4", "c6", "d4", "d5"], "Caro-Kann Defense"),
        (&["e4", "c6"], "Caro-Kann Defense"),
        (&["e4", "d5"], "Scandinavian Defense"),
        (&["d4", "d5", "c4", "e6"], "Queen's Gambit Declined"),
        (&["d4", "d5", "c4", "dxc4"], "Queen's Gambit Accepted"),
        (&["d4", "d5", "c4", "c6"], "Slav Defense"),
        (&["d4", "d5", "c4"], "Queen's Gambit"),
        (&["d4", "d5", "Bf4"], "London System"),
        (&["d4", "Nf6", "c4", "g6"], "King's Indian Defense"),
        (&["d4", "Nf6", "c4", "e6", "Nc3", "Bb4"], "Nimzo-Indian Defense"),
        (&["d4", "Nf6", "Bf4"], "London System"),
        (&["c4"], "English Opening"),
        (&["Nf3"], "Reti Opening"),
        (&["e4", "e5"], "King's Pawn Game"),
        (&["e4"], "King's Pawn Opening"),
        (&["d4"], "Queen's Pawn Opening"),
    ];

    for &(prefix, name) in BOOK {
        if sans.len() >= prefix.len() && &sans[..prefix.len()] == prefix {
            return name;
        }
    }
    "Starting Position"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startpos_has_20_legal_moves_and_fen_roundtrips() {
        let pos = Position::startpos();
        assert_eq!(pos.to_fen(), STANDARD_FEN);
        let moves = pos.legal_moves();
        assert_eq!(moves.len(), 20);
        assert!(!pos.in_check(Side::White));
        assert!(!pos.in_check(Side::Black));
    }

    #[test]
    fn castling_respects_blocking_check_and_rights() {
        // Both sides of castling available on empty back rank
        let pos = Position::from_fen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1").unwrap();
        let moves = pos.legal_moves();
        assert!(moves.iter().any(|m| m.is_castle && m.to == Square::from_algebraic("g1").unwrap()));
        assert!(moves.iter().any(|m| m.is_castle && m.to == Square::from_algebraic("c1").unwrap()));

        // Rook on f8 attacks f1 -> kingside castling must be illegal, queenside still legal
        let attacked = Position::from_fen("r3kr2/8/8/8/8/8/8/R3K2R w KQ - 0 1").unwrap();
        let moves2 = attacked.legal_moves();
        assert!(!moves2.iter().any(|m| m.is_castle && m.to == Square::from_algebraic("g1").unwrap()));
        assert!(moves2.iter().any(|m| m.is_castle && m.to == Square::from_algebraic("c1").unwrap()));

        // Apply kingside castling and verify rook moved to f1 and castling rights cleared
        let ks = moves.iter().copied().find(|m| m.is_castle && m.to == Square(6)).unwrap();
        let after = pos.apply_move_unchecked(ks);
        assert_eq!(after.piece_at(Square(6)), Some(Piece::new(Side::White, PieceKind::King)));
        assert_eq!(after.piece_at(Square(5)), Some(Piece::new(Side::White, PieceKind::Rook)));
        assert_eq!(after.castling & (CASTLE_WK | CASTLE_WQ), 0);
    }

    #[test]
    fn en_passant_and_discovered_pin_check() {
        // Standard legal en passant capture e5xd6
        let pos = Position::from_fen("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1").unwrap();
        let ep = pos
            .legal_moves()
            .into_iter()
            .find(|m| m.is_en_passant)
            .expect("en passant should be legal");
        assert_eq!(ep.from, Square::from_algebraic("e5").unwrap());
        assert_eq!(ep.to, Square::from_algebraic("d6").unwrap());
        let after = pos.apply_move_unchecked(ep);
        assert_eq!(after.piece_at(Square::from_algebraic("d5").unwrap()), None);
        assert_eq!(
            after.piece_at(Square::from_algebraic("d6").unwrap()),
            Some(Piece::new(Side::White, PieceKind::Pawn))
        );

        // Horizontal pin: White king a5, White pawn e5, Black pawn d5, Black rook h5 -> en passant exposes king!
        let pinned = Position::from_fen("4k3/8/8/K2pP2r/8/8/8/8 w - d6 0 1").unwrap();
        assert!(!pinned.legal_moves().iter().any(|m| m.is_en_passant));
    }

    #[test]
    fn pawn_promotion_generates_four_pieces_and_san() {
        let pos = Position::from_fen("4k3/1P6/8/8/8/8/8/4K3 w - - 0 1").unwrap();
        let promos: Vec<ChessMove> = pos
            .legal_moves()
            .into_iter()
            .filter(|m| m.from == Square::from_algebraic("b7").unwrap())
            .collect();
        assert_eq!(promos.len(), 4);
        let queen_promo = promos.iter().copied().find(|m| m.promotion == Some(PieceKind::Queen)).unwrap();
        let san = pos.move_to_san(queen_promo, &pos.legal_moves());
        assert_eq!(san, "b8=Q+");
    }

    #[test]
    fn fools_mate_checkmate_and_stalemate_detection() {
        let mut game = ChessGame::from_preset(PresetKind::Standard);
        for uci in ["f2f3", "e7e5", "g2g4", "d8h4"] {
            let mv = game.position.find_move_from_uci(uci).unwrap();
            game.play_move(mv).unwrap();
        }
        assert_eq!(game.outcome(), GameOutcome::Checkmate(Side::Black));
        assert_eq!(game.history.last().unwrap().san, "Qh4#");
        assert_eq!(game.outcome().pgn_result(), "0-1");

        // Stalemate: Black king on h8, White king f7, White queen g6 -> Black has no legal moves and not in check
        let mut stale = ChessGame::from_preset(PresetKind::Standard);
        stale.position = Position::from_fen("7k/5K2/6Q1/8/8/8/8/8 b - - 0 1").unwrap();
        stale.position_keys = vec![stale.position.position_key()];
        assert_eq!(stale.outcome(), GameOutcome::DrawStalemate);
    }

    #[test]
    fn morphy_opera_mate_in_2_solved_by_minimax_ai() {
        let mut game = ChessGame::from_preset(PresetKind::MorphyMate2);
        game.ai_depth = 3;
        let res1 = game.run_ai_search();
        let mv1 = res1.best_move.expect("AI should find Qb8+");
        assert_eq!(mv1.to_uci(), "b3b8", "AI must find Paul Morphy's 16. Qb8+!! sacrifice");
        assert!(res1.white_cp > MATE_SCORE - 10);

        let san1 = game.play_move(mv1).unwrap();
        assert_eq!(san1, "Qb8+");

        // Black's only legal reply is Nxb8
        let black_legal = game.legal_moves();
        assert_eq!(black_legal.len(), 1);
        assert_eq!(black_legal[0].to_uci(), "d7b8");
        game.play_move(black_legal[0]).unwrap();

        // White plays Rd8#
        let res2 = game.run_ai_search();
        let mv2 = res2.best_move.expect("AI should find Rd8#");
        assert_eq!(mv2.to_uci(), "d1d8");
        let san2 = game.play_move(mv2).unwrap();
        assert_eq!(san2, "Rd8#");
        assert_eq!(game.outcome(), GameOutcome::Checkmate(Side::White));
    }

    #[test]
    fn pgn_export_and_state_persistence_roundtrip() {
        let mut game = ChessGame::from_preset(PresetKind::Italian);
        assert_eq!(game.history.len(), 6);
        assert_eq!(game.opening_name(), "Italian Game - Giuoco Piano");

        let pgn = game.export_pgn();
        assert!(pgn.contains("[Event \"FreeModOS Chess\"]"));
        assert!(pgn.contains("1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 *"));

        game.ai_depth = 3;
        game.flipped = true;
        game.board_theme = 2;
        let saved = game.serialize_state();
        let loaded = ChessGame::deserialize_state(&saved).expect("state must deserialize");
        assert_eq!(loaded.position.to_fen(), game.position.to_fen());
        assert_eq!(loaded.history.len(), 6);
        assert_eq!(loaded.ai_depth, 3);
        assert!(loaded.flipped);
        assert_eq!(loaded.board_theme, 2);

        // Undo full turn (vs AI: pops 2 plies)
        let undone = game.undo_turn();
        assert_eq!(undone, 2);
        assert_eq!(game.history.len(), 4);
    }

    #[test]
    fn san_disambiguation_and_insufficient_material() {
        // Two knights on b1 and f1 can both reach d2 -> Nbd2
        let pos = Position::from_fen("4k3/8/8/8/8/8/8/1N2KN2 w - - 0 1").unwrap();
        let legal = pos.legal_moves();
        let mv = pos.find_move_from_uci("b1d2").unwrap();
        assert_eq!(pos.move_to_san(mv, &legal), "Nbd2");

        // K+B vs K+B on same-colored squares is insufficient material
        let draw_pos = Position::from_fen("4k3/8/8/3b4/4B3/8/8/4K3 w - - 0 1").unwrap();
        assert!(draw_pos.is_insufficient_material());
        // Opposite-colored bishops can still mate in corner -> not insufficient
        let non_draw = Position::from_fen("4k3/8/8/2b5/4B3/8/8/4K3 w - - 0 1").unwrap();
        assert!(!non_draw.is_insufficient_material());
    }

    #[test]
    fn repetition_fifty_move_eval_format_and_ai_reply_speed() {
        // Threefold repetition via knight shuffling
        let mut rep = ChessGame::from_preset(PresetKind::Standard);
        for uci in ["g1f3", "g8f6", "f3g1", "f6g8", "g1f3", "g8f6", "f3g1", "f6g8"] {
            let mv = rep.position.find_move_from_uci(uci).unwrap();
            rep.play_move(mv).unwrap();
        }
        assert_eq!(rep.outcome(), GameOutcome::DrawRepetition);

        // Fifty-move draw detection
        let mut fifty = ChessGame::from_preset(PresetKind::Standard);
        fifty.position.halfmove_clock = 100;
        assert_eq!(fifty.outcome(), GameOutcome::DrawFiftyMove);

        // Eval formatting edge cases
        assert_eq!(format_eval_cp(0), "0.0");
        assert_eq!(format_eval_cp(145), "+1.5");
        assert_eq!(format_eval_cp(-95), "-1.0");
        assert_eq!(format_eval_cp(MATE_SCORE - 3), "+M2");
        assert_eq!(format_eval_cp(-(MATE_SCORE - 1)), "-M1");

        // AI plays cleanly from default Italian Game at Depth 2
        let mut italian = ChessGame::from_preset(PresetKind::Italian);
        italian.ai_depth = 2;
        let r1 = italian.run_ai_search();
        let mv1 = r1.best_move.expect("white AI move");
        assert!(r1.nodes > 0 && r1.nodes < 45_000);
        italian.play_move(mv1).unwrap();
        let r2 = italian.run_ai_search();
        let mv2 = r2.best_move.expect("black AI reply");
        italian.play_move(mv2).unwrap();
        assert_eq!(italian.history.len(), 8);
        assert!(italian.pgn_movetext().starts_with("1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. "));
    }

    #[test]
    fn san_and_uci_input_parser_and_custom_fen_loader() {
        let mut game = ChessGame::from_preset(PresetKind::Italian);
        // Castling via O-O, 0-0, o-o, and UCI e1g1 all resolve cleanly
        let oo = game.position.find_move_from_input("O-O").expect("O-O");
        assert!(oo.is_castle);
        assert_eq!(game.position.find_move_from_input("0-0"), Some(oo));
        assert_eq!(game.position.find_move_from_input("o-o"), Some(oo));
        assert_eq!(game.position.find_move_from_input("e1g1"), Some(oo));

        // Pawn & piece SAN + UCI
        let d4 = game.position.find_move_from_input("d4").expect("d4");
        assert_eq!(d4.to_uci(), "d2d4");
        assert_eq!(game.position.find_move_from_input("D2D4"), Some(d4));
        assert_eq!(game.position.find_move_from_input("Nc3").map(|m| m.to_uci()), Some("b1c3".into()));
        assert_eq!(game.position.find_move_from_input("xyz"), None);

        // Promotion SAN with check suffix stripped
        let promo_pos = Position::from_fen("4k3/1P6/8/8/8/8/8/4K3 w - - 0 1").unwrap();
        let b8q = promo_pos.find_move_from_input("b8=Q").expect("b8=Q");
        assert_eq!(b8q.promotion, Some(PieceKind::Queen));
        assert_eq!(promo_pos.find_move_from_input("b8=Q+"), Some(b8q));

        // Custom FEN validation (reject kingless, accept valid)
        assert!(!game.load_custom_fen("8/8/8/8/8/8/8/8 w - - 0 1"));
        assert!(game.load_custom_fen("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1"));
        assert_eq!(game.opening_name(), "Custom Position");
        assert_eq!(game.history.len(), 0);
        assert_eq!(game.move_row_count(), 0);
    }
}
