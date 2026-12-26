//! Pure-integer `no_std + alloc` JSON persistence for CardTable 4-in-1:
//! - `/home/.appdata/cardtable/stats.json` (Career wins/losses/best scores + Blackjack bankroll)
//! - `/home/.appdata/cardtable/save.json` (Full active 4-game state snapshot round-trip)

use alloc::{format, string::String, vec::Vec};
use studio_io::FsBackend;

use crate::blackjack::{BjOutcome, BjPhase, BlackjackState};
use crate::cards::{Card, CareerStats, GameKind, GameRecord, Suit};
use crate::freecell::{FreeCellState, FC_CASCADES, FC_CELLS, FC_FOUNDATIONS};
use crate::klondike::{KlondikeDraw, KlondikeState, KL_COLS, KL_FOUNDATIONS};
use crate::spider::{SpiderMode, SpiderState, SP_COLS};

pub const APPDATA_DIR: &str = "/home/.appdata/cardtable";
pub const STATS_PATH: &str = "/home/.appdata/cardtable/stats.json";
pub const SAVE_PATH: &str = "/home/.appdata/cardtable/save.json";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveBundle {
    pub active_game: GameKind,
    pub seed_counter: u64,
    pub klondike: KlondikeState,
    pub freecell: FreeCellState,
    pub spider: SpiderState,
    pub blackjack: BlackjackState,
}

// ============================================================================
// Career Stats JSON
// ============================================================================

pub fn serialize_stats_json(s: &CareerStats) -> String {
    format!(
        "{{\n\
  \"version\": 1,\n\
  \"kl_wins\": {},\n\
  \"kl_losses\": {},\n\
  \"kl_best\": {},\n\
  \"fc_wins\": {},\n\
  \"fc_losses\": {},\n\
  \"fc_best\": {},\n\
  \"sp_wins\": {},\n\
  \"sp_losses\": {},\n\
  \"sp_best\": {},\n\
  \"bj_wins\": {},\n\
  \"bj_losses\": {},\n\
  \"bj_best\": {},\n\
  \"bj_bankroll\": {},\n\
  \"bj_best_bankroll\": {},\n\
  \"bj_blackjacks\": {},\n\
  \"bj_pushes\": {}\n\
}}\n",
        s.klondike.wins,
        s.klondike.losses,
        s.klondike.best_score,
        s.freecell.wins,
        s.freecell.losses,
        s.freecell.best_score,
        s.spider.wins,
        s.spider.losses,
        s.spider.best_score,
        s.blackjack.wins,
        s.blackjack.losses,
        s.blackjack.best_score,
        s.bj_bankroll,
        s.bj_best_bankroll,
        s.bj_blackjacks,
        s.bj_pushes,
    )
}

pub fn parse_stats_json(text: &str) -> Result<CareerStats, String> {
    let mut s = CareerStats::default();
    if let Some(v) = find_i64(text, "kl_wins") { s.klondike.wins = v.max(0) as u32; }
    if let Some(v) = find_i64(text, "kl_losses") { s.klondike.losses = v.max(0) as u32; }
    if let Some(v) = find_i64(text, "kl_best") { s.klondike.best_score = v as i32; }
    if let Some(v) = find_i64(text, "fc_wins") { s.freecell.wins = v.max(0) as u32; }
    if let Some(v) = find_i64(text, "fc_losses") { s.freecell.losses = v.max(0) as u32; }
    if let Some(v) = find_i64(text, "fc_best") { s.freecell.best_score = v as i32; }
    if let Some(v) = find_i64(text, "sp_wins") { s.spider.wins = v.max(0) as u32; }
    if let Some(v) = find_i64(text, "sp_losses") { s.spider.losses = v.max(0) as u32; }
    if let Some(v) = find_i64(text, "sp_best") { s.spider.best_score = v as i32; }
    if let Some(v) = find_i64(text, "bj_wins") { s.blackjack.wins = v.max(0) as u32; }
    if let Some(v) = find_i64(text, "bj_losses") { s.blackjack.losses = v.max(0) as u32; }
    if let Some(v) = find_i64(text, "bj_best") { s.blackjack.best_score = v as i32; }
    if let Some(v) = find_i64(text, "bj_bankroll") { s.bj_bankroll = v.max(0) as i32; }
    if let Some(v) = find_i64(text, "bj_best_bankroll") { s.bj_best_bankroll = v.max(0) as i32; }
    if let Some(v) = find_i64(text, "bj_blackjacks") { s.bj_blackjacks = v.max(0) as u32; }
    if let Some(v) = find_i64(text, "bj_pushes") { s.bj_pushes = v.max(0) as u32; }
    let _ = GameRecord::default();
    Ok(s)
}

pub fn save_stats_to_fs<F: FsBackend>(fs: &mut F, stats: &CareerStats) -> Result<(), String> {
    fs.ensure_dir_tree(APPDATA_DIR)?;
    let data = serialize_stats_json(stats);
    fs.write_file(STATS_PATH, data.as_bytes())
}

pub fn load_stats_from_fs<F: FsBackend>(fs: &F) -> Result<CareerStats, String> {
    let bytes = fs.read_file(STATS_PATH, 32 * 1024)?;
    let text = core::str::from_utf8(&bytes).map_err(|_| String::from("Invalid UTF-8 in stats.json"))?;
    parse_stats_json(text)
}

// ============================================================================
// Active Save Bundle JSON
// ============================================================================

fn encode_cards(cards: &[Card]) -> String {
    let mut out = String::new();
    for (i, &c) in cards.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(&c.serialize_token());
    }
    out
}

fn decode_cards(s: &str) -> Result<Vec<Card>, String> {
    let mut out = Vec::new();
    for tok in s.split_whitespace() {
        let c = Card::parse_token(tok).ok_or_else(|| format!("Invalid card token: {tok}"))?;
        out.push(c);
    }
    Ok(out)
}

fn encode_suits(suits: &[Suit]) -> String {
    let mut out = String::new();
    for (i, &s) in suits.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push(s.letter());
    }
    out
}

fn decode_suits(s: &str) -> Result<Vec<Suit>, String> {
    let mut out = Vec::new();
    for tok in s.split_whitespace() {
        let ch = tok.chars().next().ok_or_else(|| String::from("Empty suit"))?;
        let suit = Suit::from_letter(ch).ok_or_else(|| format!("Invalid suit: {tok}"))?;
        out.push(suit);
    }
    Ok(out)
}

fn encode_opt_cards(slots: &[Option<Card>]) -> String {
    let mut out = String::new();
    for (i, slot) in slots.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        match slot {
            Some(c) => out.push_str(&c.serialize_token()),
            None => out.push('-'),
        }
    }
    out
}

fn decode_opt_cards<const N: usize>(s: &str) -> Result<[Option<Card>; N], String> {
    let mut out = [None; N];
    for (i, tok) in s.split_whitespace().enumerate().take(N) {
        if tok == "-" {
            out[i] = None;
        } else {
            out[i] = Some(Card::parse_token(tok).ok_or_else(|| format!("Invalid card: {tok}"))?);
        }
    }
    Ok(out)
}

pub fn serialize_save_json(b: &SaveBundle) -> String {
    let mut s = String::with_capacity(4096);
    s.push_str("{\n");
    s.push_str(&format!("  \"version\": 1,\n"));
    s.push_str(&format!("  \"active_game\": \"{}\",\n", b.active_game.key()));
    s.push_str(&format!("  \"seed_counter\": {},\n", b.seed_counter));

    // Klondike
    let k = &b.klondike;
    s.push_str(&format!("  \"kl_draw\": {},\n", k.draw_mode.count()));
    s.push_str(&format!("  \"kl_score\": {},\n", k.score));
    s.push_str(&format!("  \"kl_moves\": {},\n", k.moves));
    s.push_str(&format!("  \"kl_recycles\": {},\n", k.recycles));
    s.push_str(&format!("  \"kl_won\": {},\n", if k.won { 1 } else { 0 }));
    s.push_str(&format!("  \"kl_seed\": {},\n", k.seed));
    s.push_str(&format!("  \"kl_stock\": \"{}\",\n", encode_cards(&k.stock)));
    s.push_str(&format!("  \"kl_waste\": \"{}\",\n", encode_cards(&k.waste)));
    for f in 0..KL_FOUNDATIONS {
        s.push_str(&format!("  \"kl_fnd_{f}\": \"{}\",\n", encode_cards(&k.foundations[f])));
    }
    for c in 0..KL_COLS {
        s.push_str(&format!("  \"kl_col_{c}\": \"{}\",\n", encode_cards(&k.tableau[c])));
    }

    // FreeCell
    let fc = &b.freecell;
    s.push_str(&format!("  \"fc_safe\": {},\n", if fc.safe_auto { 1 } else { 0 }));
    s.push_str(&format!("  \"fc_score\": {},\n", fc.score));
    s.push_str(&format!("  \"fc_moves\": {},\n", fc.moves));
    s.push_str(&format!("  \"fc_won\": {},\n", if fc.won { 1 } else { 0 }));
    s.push_str(&format!("  \"fc_seed\": {},\n", fc.seed));
    s.push_str(&format!("  \"fc_cells\": \"{}\",\n", encode_opt_cards(&fc.freecells)));
    for f in 0..FC_FOUNDATIONS {
        s.push_str(&format!("  \"fc_fnd_{f}\": \"{}\",\n", encode_cards(&fc.foundations[f])));
    }
    for c in 0..FC_CASCADES {
        s.push_str(&format!("  \"fc_col_{c}\": \"{}\",\n", encode_cards(&fc.cascades[c])));
    }

    // Spider
    let sp = &b.spider;
    s.push_str(&format!("  \"sp_mode\": {},\n", sp.mode as u8));
    s.push_str(&format!("  \"sp_score\": {},\n", sp.score));
    s.push_str(&format!("  \"sp_moves\": {},\n", sp.moves));
    s.push_str(&format!("  \"sp_won\": {},\n", if sp.won { 1 } else { 0 }));
    s.push_str(&format!("  \"sp_seed\": {},\n", sp.seed));
    s.push_str(&format!("  \"sp_stock\": \"{}\",\n", encode_cards(&sp.stock)));
    s.push_str(&format!("  \"sp_runs\": \"{}\",\n", encode_suits(&sp.completed_runs)));
    for c in 0..SP_COLS {
        s.push_str(&format!("  \"sp_col_{c}\": \"{}\",\n", encode_cards(&sp.columns[c])));
    }

    // Blackjack
    let bj = &b.blackjack;
    s.push_str(&format!("  \"bj_bankroll\": {},\n", bj.bankroll));
    s.push_str(&format!("  \"bj_bet\": {},\n", bj.bet));
    s.push_str(&format!("  \"bj_wager\": {},\n", bj.active_wager));
    s.push_str(&format!("  \"bj_doubled\": {},\n", if bj.doubled { 1 } else { 0 }));
    s.push_str(&format!("  \"bj_phase\": {},\n", bj.phase as u8));
    s.push_str(&format!("  \"bj_outcome\": {},\n", bj.outcome as u8));
    s.push_str(&format!("  \"bj_delta\": {},\n", bj.last_payout_delta));
    s.push_str(&format!("  \"bj_hands\": {},\n", bj.hands_played));
    s.push_str(&format!("  \"bj_seed\": {},\n", bj.seed));
    s.push_str(&format!("  \"bj_rng\": {},\n", bj.rng_state));
    s.push_str(&format!("  \"bj_dealer\": \"{}\",\n", encode_cards(&bj.dealer_hand)));
    s.push_str(&format!("  \"bj_player\": \"{}\",\n", encode_cards(&bj.player_hand)));
    s.push_str(&format!("  \"bj_shoe\": \"{}\"\n", encode_cards(&bj.shoe)));
    s.push_str("}\n");
    s
}

pub fn parse_save_json(text: &str) -> Result<SaveBundle, String> {
    let active_game = find_str(text, "active_game")
        .and_then(|s| GameKind::from_key(&s))
        .ok_or_else(|| String::from("Missing active_game"))?;
    let seed_counter = find_u64(text, "seed_counter").unwrap_or(2026);

    // Klondike
    let kl_draw = match find_i64(text, "kl_draw").unwrap_or(1) {
        3 => KlondikeDraw::Three,
        _ => KlondikeDraw::One,
    };
    let mut kl_foundations: [Vec<Card>; KL_FOUNDATIONS] = Default::default();
    for f in 0..KL_FOUNDATIONS {
        if let Some(s) = find_str(text, &format!("kl_fnd_{f}")) {
            kl_foundations[f] = decode_cards(&s)?;
        }
    }
    let mut kl_tableau: [Vec<Card>; KL_COLS] = Default::default();
    for c in 0..KL_COLS {
        if let Some(s) = find_str(text, &format!("kl_col_{c}")) {
            kl_tableau[c] = decode_cards(&s)?;
        }
    }
    let klondike = KlondikeState {
        stock: decode_cards(&find_str(text, "kl_stock").unwrap_or_default())?,
        waste: decode_cards(&find_str(text, "kl_waste").unwrap_or_default())?,
        foundations: kl_foundations,
        tableau: kl_tableau,
        draw_mode: kl_draw,
        score: find_i64(text, "kl_score").unwrap_or(0) as i32,
        moves: find_i64(text, "kl_moves").unwrap_or(0).max(0) as u32,
        recycles: find_i64(text, "kl_recycles").unwrap_or(0).max(0) as u32,
        won: find_i64(text, "kl_won").unwrap_or(0) != 0,
        seed: find_u64(text, "kl_seed").unwrap_or(2026),
    };

    // FreeCell
    let mut fc_foundations: [Vec<Card>; FC_FOUNDATIONS] = Default::default();
    for f in 0..FC_FOUNDATIONS {
        if let Some(s) = find_str(text, &format!("fc_fnd_{f}")) {
            fc_foundations[f] = decode_cards(&s)?;
        }
    }
    let mut fc_cascades: [Vec<Card>; FC_CASCADES] = Default::default();
    for c in 0..FC_CASCADES {
        if let Some(s) = find_str(text, &format!("fc_col_{c}")) {
            fc_cascades[c] = decode_cards(&s)?;
        }
    }
    let fc_cells_str = find_str(text, "fc_cells").unwrap_or_else(|| String::from("- - - -"));
    let freecell = FreeCellState {
        freecells: decode_opt_cards::<FC_CELLS>(&fc_cells_str)?,
        foundations: fc_foundations,
        cascades: fc_cascades,
        safe_auto: find_i64(text, "fc_safe").unwrap_or(1) != 0,
        score: find_i64(text, "fc_score").unwrap_or(0) as i32,
        moves: find_i64(text, "fc_moves").unwrap_or(0).max(0) as u32,
        won: find_i64(text, "fc_won").unwrap_or(0) != 0,
        seed: find_u64(text, "fc_seed").unwrap_or(3001),
    };

    // Spider
    let sp_mode = match find_i64(text, "sp_mode").unwrap_or(1) {
        2 => SpiderMode::TwoSuit,
        _ => SpiderMode::OneSuit,
    };
    let mut sp_columns: [Vec<Card>; SP_COLS] = Default::default();
    for c in 0..SP_COLS {
        if let Some(s) = find_str(text, &format!("sp_col_{c}")) {
            sp_columns[c] = decode_cards(&s)?;
        }
    }
    let spider = SpiderState {
        stock: decode_cards(&find_str(text, "sp_stock").unwrap_or_default())?,
        columns: sp_columns,
        completed_runs: decode_suits(&find_str(text, "sp_runs").unwrap_or_default())?,
        mode: sp_mode,
        score: find_i64(text, "sp_score").unwrap_or(500) as i32,
        moves: find_i64(text, "sp_moves").unwrap_or(0).max(0) as u32,
        won: find_i64(text, "sp_won").unwrap_or(0) != 0,
        seed: find_u64(text, "sp_seed").unwrap_or(4001),
    };

    // Blackjack
    let bj_phase = match find_i64(text, "bj_phase").unwrap_or(0) {
        1 => BjPhase::PlayerTurn,
        2 => BjPhase::RoundOver,
        _ => BjPhase::Betting,
    };
    let bj_outcome = match find_i64(text, "bj_outcome").unwrap_or(0) {
        1 => BjOutcome::PlayerBlackjack,
        2 => BjOutcome::PlayerWin,
        3 => BjOutcome::DealerBust,
        4 => BjOutcome::Push,
        5 => BjOutcome::DealerWin,
        6 => BjOutcome::DealerBlackjack,
        7 => BjOutcome::PlayerBust,
        _ => BjOutcome::None,
    };
    let blackjack = BlackjackState {
        shoe: decode_cards(&find_str(text, "bj_shoe").unwrap_or_default())?,
        dealer_hand: decode_cards(&find_str(text, "bj_dealer").unwrap_or_default())?,
        player_hand: decode_cards(&find_str(text, "bj_player").unwrap_or_default())?,
        bankroll: find_i64(text, "bj_bankroll").unwrap_or(1000) as i32,
        bet: find_i64(text, "bj_bet").unwrap_or(50) as i32,
        active_wager: find_i64(text, "bj_wager").unwrap_or(0) as i32,
        doubled: find_i64(text, "bj_doubled").unwrap_or(0) != 0,
        phase: bj_phase,
        outcome: bj_outcome,
        last_payout_delta: find_i64(text, "bj_delta").unwrap_or(0) as i32,
        hands_played: find_i64(text, "bj_hands").unwrap_or(0).max(0) as u32,
        seed: find_u64(text, "bj_seed").unwrap_or(5001),
        rng_state: find_u64(text, "bj_rng").unwrap_or(5002),
    };

    Ok(SaveBundle {
        active_game,
        seed_counter,
        klondike,
        freecell,
        spider,
        blackjack,
    })
}

pub fn save_game_to_fs<F: FsBackend>(fs: &mut F, bundle: &SaveBundle) -> Result<(), String> {
    fs.ensure_dir_tree(APPDATA_DIR)?;
    let data = serialize_save_json(bundle);
    fs.write_file(SAVE_PATH, data.as_bytes())
}

pub fn load_game_from_fs<F: FsBackend>(fs: &F) -> Result<SaveBundle, String> {
    let bytes = fs.read_file(SAVE_PATH, 128 * 1024)?;
    let text = core::str::from_utf8(&bytes).map_err(|_| String::from("Invalid UTF-8 in save.json"))?;
    parse_save_json(text)
}

// ============================================================================
// Lightweight Flat-JSON Key Extractors (zero floats, no_std safe)
// ============================================================================

fn find_key_value_start<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let pat = format!("\"{key}\"");
    let mut pos = 0usize;
    while let Some(idx) = text[pos..].find(&pat) {
        let abs = pos + idx + pat.len();
        let rest = text[abs..].trim_start();
        if let Some(after_colon) = rest.strip_prefix(':') {
            return Some(after_colon.trim_start());
        }
        pos = abs;
    }
    None
}

fn find_i64(text: &str, key: &str) -> Option<i64> {
    let rest = find_key_value_start(text, key)?;
    let mut end = 0usize;
    for (i, b) in rest.bytes().enumerate() {
        if (i == 0 && b == b'-') || b.is_ascii_digit() {
            end = i + 1;
        } else {
            break;
        }
    }
    if end == 0 {
        return None;
    }
    rest[..end].parse::<i64>().ok()
}

fn find_u64(text: &str, key: &str) -> Option<u64> {
    let rest = find_key_value_start(text, key)?;
    let mut end = 0usize;
    for (i, b) in rest.bytes().enumerate() {
        if b.is_ascii_digit() {
            end = i + 1;
        } else {
            break;
        }
    }
    if end == 0 {
        return None;
    }
    rest[..end].parse::<u64>().ok()
}

fn find_str(text: &str, key: &str) -> Option<String> {
    let rest = find_key_value_start(text, key)?;
    let after_quote = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut escaped = false;
    for ch in after_quote.chars() {
        if escaped {
            out.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}
