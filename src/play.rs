//! Playing against Stockfish: legal moves, applying a move, and the engine's reply
//! at a chosen difficulty level.

use serde::Serialize;
use shakmaty::fen::Fen;
use shakmaty::san::SanPlus;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, EnPassantMode, Position};

use crate::engine::{Engine, Limit, stockfish_path};
use crate::game::BoxError;

/// Difficulty levels 1–8 → (Stockfish "Skill Level" 0–20, think time in ms).
const LEVELS: [(u8, u64); 8] = [
    (0, 100),
    (3, 150),
    (6, 200),
    (9, 300),
    (12, 400),
    (15, 600),
    (18, 800),
    (20, 1500),
];

static ENGINE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// One move that was played, with the positions around it (same shape as a PGN ply).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlayedMove {
    pub san: String,
    pub uci: String,
    pub fen_before: String,
    pub fen_after: String,
}

/// Position after a move: whether the game is over, and how.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Played {
    #[serde(flatten)]
    pub played: PlayedMove,
    /// "1-0", "0-1", "1/2-1/2" when the game just ended.
    pub result: Option<String>,
    /// Human reason: "jaque mate", "ahogado", "material insuficiente".
    pub reason: Option<String>,
}

fn position(fen: &str) -> Result<Chess, BoxError> {
    let fen: Fen = fen.parse()?;
    Ok(fen.into_position(CastlingMode::Standard)?)
}

fn fen_of(pos: &Chess) -> String {
    Fen::from_position(pos, EnPassantMode::Legal).to_string()
}

/// All legal moves in UCI notation ("e2e4", castling as "e1g1").
pub fn legal_moves(fen: &str) -> Result<Vec<String>, BoxError> {
    let pos = position(fen)?;
    Ok(pos
        .legal_moves()
        .iter()
        .map(|mv| mv.to_uci(CastlingMode::Standard).to_string())
        .collect())
}

/// Board, side to move, castling and en passant: the FEN fields that decide
/// whether two positions are "the same" for repetition.
fn repetition_key(fen: &str) -> String {
    fen.split_whitespace().take(4).collect::<Vec<_>>().join(" ")
}

/// Halfmove clock: moves since the last capture or pawn move (5th FEN field).
fn halfmove_clock(fen: &str) -> u32 {
    fen.split_whitespace()
        .nth(4)
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

/// Plays `uci` in `fen`. `history` = every earlier position of the game (FEN),
/// used to spot threefold repetition. Errors if the move is illegal.
pub fn apply_move(fen: &str, uci: &str, history: &[String]) -> Result<Played, BoxError> {
    let pos = position(fen)?;
    let mv = uci
        .parse::<UciMove>()?
        .to_move(&pos)
        .map_err(|_| format!("illegal move: {uci}"))?;
    let san = SanPlus::from_move(pos.clone(), mv).to_string();
    let mut after = pos;
    after.play_unchecked(mv);
    let fen_after = fen_of(&after);
    let key = repetition_key(&fen_after);
    let repetitions = history
        .iter()
        .chain(std::iter::once(&fen.to_string()))
        .filter(|old| repetition_key(old) == key)
        .count()
        + 1; // + the position we just reached
    let (result, reason) = if after.is_checkmate() {
        // The side to move is mated, so the other side won.
        let result = if after.turn().is_white() {
            "0-1"
        } else {
            "1-0"
        };
        (Some(result), Some("jaque mate"))
    } else if after.is_stalemate() {
        (Some("1/2-1/2"), Some("ahogado"))
    } else if after.is_insufficient_material() {
        (Some("1/2-1/2"), Some("material insuficiente"))
    } else if repetitions >= 3 {
        (Some("1/2-1/2"), Some("triple repetición"))
    } else if halfmove_clock(&fen_after) >= 100 {
        // 50 moves each without a capture or pawn move.
        (Some("1/2-1/2"), Some("regla de 50 jugadas"))
    } else {
        (None, None)
    };
    Ok(Played {
        played: PlayedMove {
            san,
            uci: mv.to_uci(CastlingMode::Standard).to_string(),
            fen_before: fen.to_string(),
            fen_after,
        },
        result: result.map(String::from),
        reason: reason.map(String::from),
    })
}

/// Stockfish's move in `fen` at difficulty `level` (1 = easiest, 8 = full strength).
pub fn engine_move(fen: &str, level: u8, history: &[String]) -> Result<Played, BoxError> {
    // One play engine at a time: many tabs or fast clicks must not start a
    // pile of Stockfish processes next to a running analysis.
    let _one_at_a_time = ENGINE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let (skill, ms) = LEVELS[usize::from(level.clamp(1, 8) - 1)];
    let mut engine = Engine::start(&stockfish_path())?;
    engine.set_option("Threads", "4")?;
    engine.set_option("Hash", "64")?;
    engine.set_option("Skill Level", &skill.to_string())?;
    let analysis = engine.analyse(fen, Limit::MoveTime(ms))?;
    apply_move(fen, &analysis.best_move, history)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threefold_repetition_is_a_draw() {
        // Knights out and back twice: the start position appears a 3rd time.
        let mut history = Vec::new();
        let mut fen = START.to_string();
        let mut last = None;
        for uci in [
            "g1f3", "g8f6", "f3g1", "f6g8", "g1f3", "g8f6", "f3g1", "f6g8",
        ] {
            let played = apply_move(&fen, uci, &history).unwrap();
            history.push(fen);
            fen = played.played.fen_after.clone();
            last = Some(played);
        }
        let last = last.unwrap();
        assert_eq!(last.result.as_deref(), Some("1/2-1/2"));
        assert_eq!(last.reason.as_deref(), Some("triple repetición"));
    }

    #[test]
    fn fifty_move_rule_is_a_draw() {
        // Halfmove clock at 99: one more quiet move reaches 100 (50 each).
        let fen = "4k3/8/8/8/8/8/8/4K2R w - - 99 80";
        let played = apply_move(fen, "h1h2", &[]).unwrap();
        assert_eq!(played.reason.as_deref(), Some("regla de 50 jugadas"));
    }

    const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    #[test]
    fn start_has_twenty_legal_moves() {
        let moves = legal_moves(START).unwrap();
        assert_eq!(moves.len(), 20);
        assert!(moves.contains(&"e2e4".to_string()));
    }

    #[test]
    fn applies_a_legal_move() {
        let played = apply_move(START, "g1f3", &[]).unwrap();
        assert_eq!(played.played.san, "Nf3");
        assert!(
            played
                .played
                .fen_after
                .starts_with("rnbqkbnr/pppppppp/8/8/8/5N2/")
        );
        assert_eq!(played.result, None);
    }

    #[test]
    fn rejects_an_illegal_move() {
        assert!(apply_move(START, "e2e5", &[]).is_err());
    }

    #[test]
    fn detects_checkmate() {
        // Fool's mate: 1. f3 e5 2. g4 Qh4#
        let fen = "rnbqkbnr/pppp1ppp/8/4p3/6P1/5P2/PPPPP2P/RNBQKBNR b KQkq - 0 2";
        let played = apply_move(fen, "d8h4", &[]).unwrap();
        assert_eq!(played.played.san, "Qh4#");
        assert_eq!(played.result.as_deref(), Some("0-1"));
        assert_eq!(played.reason.as_deref(), Some("jaque mate"));
    }

    /// Needs the real `stockfish` binary in PATH.
    #[test]
    fn engine_plays_a_legal_move_at_every_level() {
        for level in [1, 8] {
            let played = engine_move(START, level, &[]).unwrap();
            assert!(legal_moves(START).unwrap().contains(&played.played.uci));
        }
    }
}
