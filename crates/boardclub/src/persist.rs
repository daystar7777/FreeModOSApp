//! Persistence for BoardClub 4-in-1 (pure integer, zero-dependency JSON + SGF FF[4]).
//!
//! Supported formats:
//! - Smart Game Format `.sgf` (`/home/game.sgf`) — standard FF[4] Go 9x9 export & import
//! - `.board.json` (`/home/boardclub.board.json`) — full game save & load across all 4 games
//! - Persistent W/L/D stats (`/home/.appdata/boardclub/stats.json`)

use alloc::{format, string::String, vec::Vec};
use studio_io::FsBackend;

use crate::checkers::CheckersGame;
use crate::connect4::Connect4Game;
use crate::go::{GoAreaScore, GoGame, GoMove, GO_SIZE};
use crate::othello::{format_oth_coord, parse_oth_coord, OthelloGame};
use crate::types::{ClubStats, Difficulty, GameKind, GameStatus, Player};

pub const SGF_PATH: &str = "/home/game.sgf";
pub const BOARD_JSON_PATH: &str = "/home/boardclub.board.json";
pub const STATS_PATH: &str = "/home/.appdata/boardclub/stats.json";

// ============================================================================
// Smart Game Format (SGF FF[4]) for 9x9 Go
// ============================================================================

fn go_move_to_sgf_coords(mv: GoMove) -> String {
    match mv {
        GoMove::Place(c, r) => {
            let cx = (b'a' + c.min(8)) as char;
            let ry = (b'a' + r.min(8)) as char;
            format!("{cx}{ry}")
        }
        GoMove::Pass => String::new(),
    }
}

fn parse_sgf_coords(val: &str) -> Option<GoMove> {
    let t = val.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("tt") {
        return Some(GoMove::Pass);
    }
    let b = t.as_bytes();
    if b.len() != 2 {
        return None;
    }
    let c = b[0].to_ascii_lowercase().checked_sub(b'a')?;
    let r = b[1].to_ascii_lowercase().checked_sub(b'a')?;
    if (c as usize) < GO_SIZE && (r as usize) < GO_SIZE {
        Some(GoMove::Place(c, r))
    } else {
        None
    }
}

pub fn export_go_sgf(game: &GoGame, diff: Difficulty) -> String {
    let komi_str = GoAreaScore::format_half(game.komi_half);
    let pw = if diff.is_ai() {
        format!("BoardClub {}", diff.long_label())
    } else {
        String::from("White")
    };
    let result_str = match &game.status {
        GameStatus::InProgress => String::from("?"),
        GameStatus::Finished { winner, reason } => {
            if reason.contains("resignation") {
                match winner {
                    Some(Player::P1) => String::from("B+R"),
                    Some(Player::P2) => String::from("W+R"),
                    None => String::from("0"),
                }
            } else {
                let sc = game.area_score();
                let m = GoAreaScore::format_half(sc.margin_half());
                match winner {
                    Some(Player::P1) => format!("B+{m}"),
                    Some(Player::P2) => format!("W+{m}"),
                    None => String::from("0"),
                }
            }
        }
    };

    let mut out = format!(
        "(;GM[1]FF[4]CA[UTF-8]AP[BoardClub:0.1.0]SZ[9]RU[Chinese]KM[{komi_str}]PB[Black]PW[{pw}]RE[{result_str}]"
    );
    for &(player, mv) in &game.raw_moves {
        let color = if player == Player::P1 { 'B' } else { 'W' };
        let cc = go_move_to_sgf_coords(mv);
        out.push_str(&format!(";{color}[{cc}]"));
    }
    out.push_str(")\n");
    out
}

pub fn import_go_sgf(text: &str) -> Result<GoGame, String> {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    let n = bytes.len();
    let mut game = GoGame::new_empty();
    let mut saw_root = false;
    let mut moves_applied = 0usize;

    while i < n {
        // Advance to next property identifier (uppercase ASCII letters)
        while i < n && !bytes[i].is_ascii_uppercase() {
            if bytes[i] == b'(' {
                saw_root = true;
            }
            i += 1;
        }
        if i >= n {
            break;
        }
        let id_start = i;
        while i < n && bytes[i].is_ascii_uppercase() {
            i += 1;
        }
        let prop = &text[id_start..i];

        // Skip whitespace before '['
        while i < n && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= n || bytes[i] != b'[' {
            continue;
        }

        // Read one or more `[...]` values for this property
        while i < n && bytes[i] == b'[' {
            i += 1;
            let mut val = String::new();
            while i < n && bytes[i] != b']' {
                if bytes[i] == b'\\' && i + 1 < n {
                    i += 1;
                }
                val.push(bytes[i] as char);
                i += 1;
            }
            if i < n && bytes[i] == b']' {
                i += 1;
            }

            match prop {
                "SZ" => {
                    let sz = parse_i32_str(&val).unwrap_or(9);
                    if sz != 9 {
                        return Err(format!("Only 9x9 SGF supported (got SZ[{sz}])"));
                    }
                }
                "KM" => {
                    if let Some(hp) = parse_half_points(&val) {
                        game.komi_half = hp;
                    }
                }
                "B" | "W" => {
                    let player = if prop == "B" { Player::P1 } else { Player::P2 };
                    let mv = parse_sgf_coords(&val)
                        .ok_or_else(|| format!("Invalid SGF coordinate '{val}'"))?;
                    game.turn = player;
                    game.play(mv)?;
                    moves_applied += 1;
                }
                _ => {}
            }

            while i < n && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
        }
    }

    if !saw_root && moves_applied == 0 {
        return Err(String::from("Not a valid SGF file"));
    }
    Ok(game)
}

fn parse_i32_str(s: &str) -> Option<i32> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    let mut neg = false;
    let mut idx = 0;
    let b = t.as_bytes();
    if b[0] == b'-' {
        neg = true;
        idx = 1;
    } else if b[0] == b'+' {
        idx = 1;
    }
    if idx >= b.len() {
        return None;
    }
    let mut val: i32 = 0;
    for &ch in &b[idx..] {
        if !ch.is_ascii_digit() {
            return None;
        }
        val = val.checked_mul(10)?.checked_add((ch - b'0') as i32)?;
    }
    Some(if neg { -val } else { val })
}

/// Parse decimal half-points like `"6.5"` -> `13`, `"7"` -> `14`, `"0.5"` -> `1` without floats!
fn parse_half_points(s: &str) -> Option<i32> {
    let t = s.trim();
    if let Some((w, f)) = t.split_once('.') {
        let whole = parse_i32_str(w)?;
        let neg = t.starts_with('-');
        let half = if f.starts_with('5') { 1 } else { 0 };
        Some(if neg { whole * 2 - half } else { whole * 2 + half })
    } else {
        Some(parse_i32_str(t)? * 2)
    }
}

// ============================================================================
// Pure-integer minimal JSON helpers (zero float, zero serde bloat)
// ============================================================================

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

fn find_json_string(src: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = src.find(&needle)?;
    let rest = &src[pos + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    if !after.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut chars = after[1..].chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(esc) = chars.next() {
                out.push(match esc {
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    other => other,
                });
            }
        } else if c == '"' {
            return Some(out);
        } else {
            out.push(c);
        }
    }
    None
}

fn find_json_u32(src: &str, key: &str) -> Option<u32> {
    let needle = format!("\"{key}\"");
    let pos = src.find(&needle)?;
    let rest = &src[pos + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    let end = after
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(after.len());
    if end == 0 {
        return None;
    }
    let mut val: u32 = 0;
    for b in after[..end].bytes() {
        val = val.checked_mul(10)?.checked_add((b - b'0') as u32)?;
    }
    Some(val)
}

fn find_json_string_array(src: &str, key: &str) -> Option<Vec<String>> {
    let needle = format!("\"{key}\"");
    let pos = src.find(&needle)?;
    let rest = &src[pos + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    if !after.starts_with('[') {
        return None;
    }
    let mut out = Vec::new();
    let bytes = after.as_bytes();
    let mut i = 1usize;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] == b']' {
            break;
        }
        if bytes[i] == b'"' {
            i += 1;
            let mut s = String::new();
            while i < bytes.len() && bytes[i] != b'"' {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 1;
                }
                s.push(bytes[i] as char);
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b'"' {
                i += 1;
            }
            out.push(s);
        } else {
            i += 1;
        }
    }
    Some(out)
}

// ============================================================================
// `.board.json` Save / Load (all 4 games)
// ============================================================================

#[derive(Debug, Clone)]
pub struct SavedBoardPayload {
    pub active_game: GameKind,
    pub difficulty: Difficulty,
    pub go: GoGame,
    pub othello: OthelloGame,
    pub checkers: CheckersGame,
    pub connect4: Connect4Game,
}

pub fn serialize_board_json(
    active: GameKind,
    diff: Difficulty,
    go: &GoGame,
    othello: &OthelloGame,
    checkers: &CheckersGame,
    connect4: &Connect4Game,
) -> String {
    let mut go_moves = Vec::with_capacity(go.raw_moves.len());
    for &(p, mv) in &go.raw_moves {
        let tag = if p == Player::P1 { 'B' } else { 'W' };
        go_moves.push(format!("\"{tag}:{}\"", json_escape(&mv.label())));
    }

    let mut oth_moves = Vec::with_capacity(othello.raw_moves.len());
    for &(p, mv) in &othello.raw_moves {
        if let Some((c, r)) = mv {
            let tag = if p == Player::P1 { 'B' } else { 'W' };
            oth_moves.push(format!("\"{tag}:{}\"", format_oth_coord(c, r)));
        }
    }

    let mut chk_moves = Vec::with_capacity(checkers.raw_moves.len());
    for &(_, ref mv) in &checkers.raw_moves {
        chk_moves.push(format!("\"{}\"", json_escape(&mv.notation())));
    }

    let mut c4_moves = Vec::with_capacity(connect4.raw_moves.len());
    for &(_, col) in &connect4.raw_moves {
        c4_moves.push(format!("\"{}\"", col + 1));
    }

    format!(
        "{{\n  \"format\": \"boardclub-v1\",\n  \"active_game\": \"{}\",\n  \"difficulty\": \"{}\",\n  \"go_komi_half\": {},\n  \"go_moves\": [{}],\n  \"othello_moves\": [{}],\n  \"checkers_moves\": [{}],\n  \"connect4_moves\": [{}]\n}}\n",
        active.id(),
        diff.id(),
        go.komi_half,
        go_moves.join(", "),
        oth_moves.join(", "),
        chk_moves.join(", "),
        c4_moves.join(", "),
    )
}

pub fn deserialize_board_json(src: &str) -> Result<SavedBoardPayload, String> {
    let fmt = find_json_string(src, "format").ok_or_else(|| String::from("Missing format field"))?;
    if fmt != "boardclub-v1" {
        return Err(format!("Unsupported board.json format: {fmt}"));
    }
    let active_game = find_json_string(src, "active_game")
        .and_then(|s| GameKind::from_id(&s))
        .unwrap_or(GameKind::Go);
    let difficulty = find_json_string(src, "difficulty")
        .and_then(|s| Difficulty::from_id(&s))
        .unwrap_or(Difficulty::Normal);

    let mut go = GoGame::new_empty();
    if let Some(kh) = find_json_u32(src, "go_komi_half") {
        go.komi_half = kh as i32;
    }
    if let Some(moves) = find_json_string_array(src, "go_moves") {
        for item in moves {
            let (player, coord_str) = if let Some((p, m)) = item.split_once(':') {
                (if p == "W" { Player::P2 } else { Player::P1 }, m)
            } else {
                (go.turn, item.as_str())
            };
            if let Some(mv) = GoMove::parse(coord_str) {
                go.turn = player;
                go.play(mv)?;
            }
        }
    }

    let mut othello = OthelloGame::new();
    if let Some(moves) = find_json_string_array(src, "othello_moves") {
        for item in moves {
            let coord_str = item.split_once(':').map(|x| x.1).unwrap_or(item.as_str());
            if let Some((c, r)) = parse_oth_coord(coord_str) {
                othello.play(c, r)?;
            }
        }
    }

    let mut checkers = CheckersGame::new();
    if let Some(moves) = find_json_string_array(src, "checkers_moves") {
        for item in moves {
            if let Some(mv) = checkers.parse_move(&item) {
                checkers.play_move(mv)?;
            }
        }
    }

    let mut connect4 = Connect4Game::new();
    if let Some(moves) = find_json_string_array(src, "connect4_moves") {
        for item in moves {
            if let Some(col1) = parse_i32_str(&item) {
                if (1..=7).contains(&col1) {
                    connect4.drop((col1 - 1) as u8)?;
                }
            }
        }
    }

    Ok(SavedBoardPayload {
        active_game,
        difficulty,
        go,
        othello,
        checkers,
        connect4,
    })
}

// ============================================================================
// Persistent Club W/L/D Stats (`/home/.appdata/boardclub/stats.json`)
// ============================================================================

pub fn serialize_stats_json(stats: &ClubStats) -> String {
    let g = stats.get(GameKind::Go);
    let o = stats.get(GameKind::Othello);
    let c = stats.get(GameKind::Checkers);
    let f = stats.get(GameKind::Connect4);
    format!(
        "{{\n  \"go_w\": {}, \"go_l\": {}, \"go_d\": {},\n  \"othello_w\": {}, \"othello_l\": {}, \"othello_d\": {},\n  \"checkers_w\": {}, \"checkers_l\": {}, \"checkers_d\": {},\n  \"connect4_w\": {}, \"connect4_l\": {}, \"connect4_d\": {}\n}}\n",
        g.wins, g.losses, g.draws,
        o.wins, o.losses, o.draws,
        c.wins, c.losses, c.draws,
        f.wins, f.losses, f.draws,
    )
}

pub fn deserialize_stats_json(src: &str) -> ClubStats {
    let mut s = ClubStats::default();
    let pairs = [
        (GameKind::Go, "go_w", "go_l", "go_d"),
        (GameKind::Othello, "othello_w", "othello_l", "othello_d"),
        (GameKind::Checkers, "checkers_w", "checkers_l", "checkers_d"),
        (GameKind::Connect4, "connect4_w", "connect4_l", "connect4_d"),
    ];
    for (kind, kw, kl, kd) in pairs {
        let rec = s.get_mut(kind);
        rec.wins = find_json_u32(src, kw).unwrap_or(0);
        rec.losses = find_json_u32(src, kl).unwrap_or(0);
        rec.draws = find_json_u32(src, kd).unwrap_or(0);
    }
    s
}

pub fn load_stats_from_fs(fs: &dyn FsBackend) -> ClubStats {
    match fs.read_file(STATS_PATH, 16_384) {
        Ok(bytes) => match core::str::from_utf8(&bytes) {
            Ok(text) => deserialize_stats_json(text),
            Err(_) => ClubStats::default(),
        },
        Err(_) => ClubStats::default(),
    }
}

pub fn save_stats_to_fs(fs: &mut dyn FsBackend, stats: &ClubStats) -> Result<(), String> {
    let json = serialize_stats_json(stats);
    fs.write_file(STATS_PATH, json.as_bytes())
}
