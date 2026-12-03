//! Playing against Stockfish: legal moves, applying a move, and the engine's reply
//! at a chosen difficulty level.

use serde::Serialize;
use shakmaty::san::SanPlus;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Position};

#[cfg(feature = "native")]
use crate::engine::{Engine, Limit, stockfish_path};
use crate::game::{BoxError, Ply, fen_of, parse_fen, same_position};

/// Difficulty levels 1–8 → (Stockfish "Skill Level" 0–20, think time in ms).
pub const LEVELS: [(u8, u64); 8] = [
    (0, 100),
    (3, 150),
    (6, 200),
    (9, 300),
    (12, 400),
    (15, 600),
    (18, 800),
    (20, 1500),
];

#[cfg(feature = "native")]
/// The play engine is small: it must not slow down an analysis running next to it.
const PLAY_THREADS: u32 = 4;
#[cfg(feature = "native")]
const PLAY_HASH_MB: u32 = 64;

#[cfg(feature = "native")]
static ENGINE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Stockfish "Skill Level" and think time (ms) for difficulty `level`; out of
/// range levels count as the nearest one (1–8).
pub fn level_settings(level: u8) -> (u8, u64) {
    LEVELS[usize::from(level.clamp(1, 8) - 1)]
}

/// Position after a move: whether the game is over, and how.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Played {
    #[serde(flatten)]
    pub played: Ply,
    /// "1-0", "0-1", "1/2-1/2" when the game just ended.
    pub result: Option<String>,
    /// Human reason: "jaque mate", "ahogado", "material insuficiente".
    pub reason: Option<String>,
}

/// All legal moves in UCI notation ("e2e4", castling as "e1g1").
pub fn legal_moves(fen: &str) -> Result<Vec<String>, BoxError> {
    let pos = parse_fen(fen)?;
    Ok(pos
        .legal_moves()
        .iter()
        .map(|mv| mv.to_uci(CastlingMode::Standard).to_string())
        .collect())
}

/// Plays `uci` in `fen`. `history` = every earlier position of the game (FEN),
/// used to spot threefold repetition. Errors if the move is illegal.
pub fn apply_move(fen: &str, uci: &str, history: &[String]) -> Result<Played, BoxError> {
    let pos = parse_fen(fen)?;
    let mv = uci
        .parse::<UciMove>()?
        .to_move(&pos)
        .map_err(|_| format!("illegal move: {uci}"))?;
    let san = SanPlus::from_move(pos.clone(), mv).to_string();
    let mut after = pos;
    after.play_unchecked(mv);
    let fen_after = fen_of(&after);
    let repetitions = history
        .iter()
        .map(String::as_str)
        .chain([fen])
        .filter(|old| same_position(old, &fen_after))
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
    } else if after.halfmoves() >= 100 {
        // 50 moves each without a capture or pawn move.
        (Some("1/2-1/2"), Some("regla de 50 jugadas"))
    } else {
        (None, None)
    };
    Ok(Played {
        played: Ply {
            san,
            uci: mv.to_uci(CastlingMode::Standard).to_string(),
            fen_before: fen.to_string(),
            fen_after,
        },
        result: result.map(String::from),
        reason: reason.map(String::from),
    })
}

#[cfg(feature = "native")]
/// Stockfish's move in `fen` at difficulty `level` (1 = easiest, 8 = full strength).
pub fn engine_move(fen: &str, level: u8, history: &[String]) -> Result<Played, BoxError> {
    // One play engine at a time: many tabs or fast clicks must not start a
    // pile of Stockfish processes next to a running analysis.
    if parse_fen(fen)?.legal_moves().is_empty() {
        return Err("the game is over".into());
    }
    let _one_at_a_time = ENGINE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let (skill, ms) = level_settings(level);
    let mut engine = Engine::start(&stockfish_path())?;
    engine.set_option("Threads", &PLAY_THREADS.to_string())?;
    engine.set_option("Hash", &PLAY_HASH_MB.to_string())?;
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

    const START: &str = crate::golden::START_FEN;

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

    #[test]
    fn engine_is_not_asked_to_move_in_a_finished_game() {
        for over in [
            "R5k1/5ppp/8/8/8/8/8/6K1 b - - 1 1", // checkmated
            "k7/2Q5/8/8/8/8/8/7K b - - 1 1",     // stalemated
        ] {
            let err = engine_move(over, 4, &[]).unwrap_err();
            assert_eq!(err.to_string(), "the game is over");
        }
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

/// Exact output frozen in `tests/golden/` (see `golden.rs`).
#[cfg(test)]
mod golden_tests {
    use super::*;
    use crate::golden::{self, FIXTURES, check, pretty};
    use serde_json::{Value, json};

    fn result_json<T: Serialize>(result: Result<T, BoxError>) -> Value {
        match result {
            Ok(value) => serde_json::to_value(value).unwrap(),
            Err(err) => json!({ "error": err.to_string() }),
        }
    }

    /// Replays every fixture game move by move, as the Play tab does, with
    /// the legal moves of every position on the way.
    #[test]
    fn golden_fixture_games_replayed_move_by_move() {
        for name in FIXTURES {
            let game = golden::fixture_game(name);
            let fens = golden::fens(&game);
            let mut steps = Vec::new();
            for (i, uci) in golden::moves(&game).iter().enumerate() {
                steps.push(json!({
                    "legal": result_json(legal_moves(&fens[i])),
                    "played": result_json(apply_move(&fens[i], uci, &fens[..i])),
                }));
            }
            let last = fens.last().unwrap();
            steps.push(json!({ "legal": result_json(legal_moves(last)) }));
            check(&format!("play_{name}.json"), &pretty(&steps));
        }
    }

    #[test]
    fn golden_apply_move_special_cases() {
        let start = crate::golden::START_FEN;
        let cases: [(&str, &str, &str, &[&str]); 15] = [
            ("stalemate", "k7/8/1Q6/8/8/8/8/7K w - - 0 1", "b6c7", &[]),
            (
                "fifty_moves",
                "4k3/8/8/8/8/8/8/R6K w - - 99 80",
                "a1b1",
                &[],
            ),
            (
                "forty_nine_and_a_half",
                "4k3/8/8/8/8/8/8/R6K w - - 98 80",
                "a1b1",
                &[],
            ),
            (
                "capture_resets_clock",
                "k7/8/8/8/8/8/p7/R6K w - - 99 80",
                "a1a2",
                &[],
            ),
            ("bare_kings", "8/8/8/8/8/8/kR6/7K b - - 0 80", "a2b2", &[]),
            (
                "king_and_bishop",
                "k7/8/8/8/8/8/1b6/R6K b - - 0 80",
                "b2a1",
                &[],
            ),
            (
                "promote_queen_check",
                "8/P7/8/8/8/8/8/k6K w - - 0 1",
                "a7a8q",
                &[],
            ),
            (
                "promote_knight",
                "8/P7/8/8/8/8/8/k6K w - - 0 1",
                "a7a8n",
                &[],
            ),
            (
                "promotion_needs_piece",
                "8/P7/8/8/8/8/8/k6K w - - 0 1",
                "a7a8",
                &[],
            ),
            (
                "black_long_castle",
                "r3k3/8/8/8/8/8/8/4K3 b q - 0 1",
                "e8c8",
                &[],
            ),
            (
                "castle_without_rights",
                "r3k3/8/8/8/8/8/8/4K3 b - - 0 1",
                "e8c8",
                &[],
            ),
            ("illegal_move", start, "e2e5", &[]),
            ("not_uci", start, "zz", &[]),
            ("bad_fen", "not a fen", "e2e4", &[]),
            (
                "en_passant",
                "4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 2",
                "e5d6",
                &[],
            ),
        ];
        let mut out = serde_json::Map::new();
        for (label, fen, uci, history) in cases {
            let history: Vec<String> = history.iter().map(|s| s.to_string()).collect();
            out.insert(label.into(), result_json(apply_move(fen, uci, &history)));
        }
        for (label, fen) in [
            ("legal_bad_fen", "not a fen"),
            ("legal_checkmated", "R5k1/5ppp/8/8/8/8/8/6K1 b - - 1 1"),
            ("legal_stalemated", "k7/2Q5/8/8/8/8/8/7K b - - 1 1"),
            ("legal_in_check", "4k3/8/8/8/8/8/8/4RK2 b - - 0 1"),
        ] {
            out.insert(label.into(), result_json(legal_moves(fen)));
        }
        check("play_special_cases.json", &pretty(&out));
    }
}

/// Chess rules, simulated through the same two functions the Play tab uses
/// (`legal_moves` and `apply_move`, FEN strings in and out).
#[cfg(test)]
mod rules_tests {
    use super::*;

    fn legal(fen: &str) -> Vec<String> {
        let mut moves = legal_moves(fen).unwrap();
        moves.sort();
        moves
    }

    fn sorted(moves: &[&str]) -> Vec<String> {
        let mut moves: Vec<String> = moves.iter().map(|m| m.to_string()).collect();
        moves.sort();
        moves
    }

    /// Plays `moves` from `fen` like a real game (history included) and
    /// returns every result.
    fn play_line(fen: &str, moves: &[&str]) -> Vec<Played> {
        let mut history = vec![fen.to_string()];
        let mut out = Vec::new();
        for uci in moves {
            let current = history.last().unwrap().clone();
            let played = apply_move(&current, uci, &history[..history.len() - 1])
                .unwrap_or_else(|e| panic!("{uci} in {current}: {e}"));
            history.push(played.played.fen_after.clone());
            out.push(played);
        }
        out
    }

    /// Number of move sequences `depth` plies long. Published values for these
    /// positions (chessprogramming.org "Perft Results") catch any rule bug:
    /// en passant, pins, checks, castling, promotion.
    fn perft(fen: &str, depth: u32) -> u64 {
        let moves = legal_moves(fen).unwrap_or_else(|e| panic!("{fen}: {e}"));
        if depth == 1 {
            return moves.len() as u64;
        }
        moves
            .iter()
            .map(|uci| {
                let played =
                    apply_move(fen, uci, &[]).unwrap_or_else(|e| panic!("{uci} in {fen}: {e}"));
                perft(&played.played.fen_after, depth - 1)
            })
            .sum()
    }

    #[test]
    fn perft_matches_published_counts() {
        let cases: [(&str, &[u64]); 7] = [
            (crate::golden::START_FEN, &[20, 400, 8902, 197281]),
            // "Kiwipete": castling, pins, en passant, promotions all at once.
            (
                "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
                &[48, 2039, 97862, 4085603],
            ),
            // En passant that would expose the king along a rank.
            (
                "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
                &[14, 191, 2812, 43238, 674624],
            ),
            (
                "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
                &[6, 264, 9467, 422333],
            ),
            // The same position with colours swapped: Black's rules must match.
            (
                "r2q1rk1/pP1p2pp/Q4n2/bbp1p3/Np6/1B3NBn/pPPP1PPP/R3K2R b KQ - 0 1",
                &[6, 264, 9467, 422333],
            ),
            (
                "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8",
                &[44, 1486, 62379, 2103487],
            ),
            (
                "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
                &[46, 2079, 89890, 3894594],
            ),
        ];
        for (fen, counts) in cases {
            for (depth, &expected) in (1..).zip(counts) {
                assert_eq!(perft(fen, depth), expected, "perft {depth} of {fen}");
            }
        }
    }

    #[test]
    fn en_passant_only_right_after_the_double_step() {
        let start = "4k3/3p4/8/4P3/8/8/8/4K3 b - - 0 1";
        let after_double = &play_line(start, &["d7d5"])[0].played.fen_after;
        assert!(legal(after_double).contains(&"e5d6".to_string()));
        let taken = apply_move(after_double, "e5d6", &[]).unwrap();
        assert_eq!(taken.played.san, "exd6");
        // The captured pawn on d5 is gone; the white pawn stands on d6.
        assert_eq!(taken.played.fen_after, "4k3/8/3P4/8/8/8/8/4K3 b - - 0 2");
        // One move pair later the chance is gone.
        let line = play_line(start, &["d7d5", "e1e2", "e8e7"]);
        assert!(!legal(&line[2].played.fen_after).contains(&"e5d6".to_string()));
        // A single step can't be taken en passant either.
        let single = &play_line("4k3/3p4/8/8/4P3/8/8/4K3 b - - 0 1", &["d7d5"])[0];
        assert!(legal(&single.played.fen_after).contains(&"e4d5".to_string()));
        assert!(!legal(&single.played.fen_after).contains(&"e4d6".to_string()));
    }

    #[test]
    fn en_passant_is_illegal_when_it_exposes_the_king() {
        // Taking c6 would remove both pawns from the 5th rank: rook h5 vs king a5.
        let fen = "8/8/8/KPp4r/8/8/8/4k3 w - c6 0 2";
        assert!(!legal(fen).contains(&"b5c6".to_string()));
        assert!(apply_move(fen, "b5c6", &[]).is_err());
    }

    #[test]
    fn in_check_only_king_moves_blocks_or_captures_are_legal() {
        // Rook e8 checks; the bishop can block on e3, the king can step aside.
        // Rook a1 moves, other bishop moves and castling are all illegal.
        let fen = "4r1k1/8/8/8/8/8/3B4/R3K3 w Q - 0 1";
        assert_eq!(legal(fen), sorted(&["e1d1", "e1f1", "e1f2", "d2e3"]));
        // A queen on a8 may capture the checker (or block on e4), but not
        // make any other move.
        let capture = "Q3r1k1/8/8/8/8/8/8/4K3 w - - 0 1";
        assert!(legal(capture).contains(&"a8e8".to_string()));
        assert!(!legal(capture).contains(&"a8a7".to_string()));
    }

    #[test]
    fn double_check_allows_only_king_moves() {
        // Rook e8 and knight d3 both check: no block or capture can stop both.
        let fen = "4r1k1/8/8/8/8/3n4/8/R3K3 w Q - 0 1";
        assert_eq!(legal(fen), sorted(&["e1d1", "e1d2", "e1f1"]));
    }

    #[test]
    fn pinned_pieces_stay_on_the_pin_line() {
        // Knight e2 pinned by rook e8: it can't move at all.
        let knight = "4r1k1/8/8/8/8/8/4N3/4K3 w - - 0 1";
        assert_eq!(legal(knight), sorted(&["e1d1", "e1d2", "e1f1", "e1f2"]));
        // Rook e2 pinned on the e-file: only along the file, up to the capture.
        let rook = "4r1k1/8/8/8/8/8/4R3/4K3 w - - 0 1";
        let mut expected = vec!["e1d1", "e1d2", "e1f1", "e1f2"];
        expected.extend(["e2e3", "e2e4", "e2e5", "e2e6", "e2e7", "e2e8"]);
        assert_eq!(legal(rook), sorted(&expected));
    }

    #[test]
    fn castling_rules() {
        let both = "4k3/8/8/8/8/8/8/R3K2R w KQ - 0 1";
        assert!(legal(both).contains(&"e1g1".to_string()));
        assert!(legal(both).contains(&"e1c1".to_string()));
        // Through an attacked square (f1): no short castling.
        let through = "4kr2/8/8/8/8/8/8/R3K2R w KQ - 0 1";
        assert!(!legal(through).contains(&"e1g1".to_string()));
        assert!(legal(through).contains(&"e1c1".to_string()));
        // Into check (g1): no short castling.
        let into = "4k1r1/8/8/8/8/8/8/R3K2R w KQ - 0 1";
        assert!(!legal(into).contains(&"e1g1".to_string()));
        // Out of check: neither side.
        let out_of = "4r1k1/8/8/8/8/8/8/R3K2R w KQ - 0 1";
        assert!(!legal(out_of).contains(&"e1g1".to_string()));
        assert!(!legal(out_of).contains(&"e1c1".to_string()));
        // b1 attacked is fine: the king never crosses b1, only the rook does.
        let b_file = "1r2k3/8/8/8/8/8/8/R3K2R w KQ - 0 1";
        assert!(legal(b_file).contains(&"e1c1".to_string()));
        // A piece in between blocks it.
        let blocked = "4k3/8/8/8/8/8/8/RN2K1NR w KQ - 0 1";
        assert!(!legal(blocked).contains(&"e1g1".to_string()));
        assert!(!legal(blocked).contains(&"e1c1".to_string()));
        // The king went out and back: the right is gone for good.
        let line = play_line(both, &["e1e2", "e8d8", "e2e1", "d8e8"]);
        let back = &line[3].played.fen_after;
        assert!(!legal(back).contains(&"e1g1".to_string()));
        assert!(!legal(back).contains(&"e1c1".to_string()));
        // A rook moved and back: only that side's right is gone.
        let line = play_line(both, &["h1h2", "e8d8", "h2h1", "d8e8"]);
        let back = &line[3].played.fen_after;
        assert!(!legal(back).contains(&"e1g1".to_string()));
        assert!(legal(back).contains(&"e1c1".to_string()));
        // Castling moves the rook too.
        let castled = apply_move(both, "e1g1", &[]).unwrap();
        assert_eq!(castled.played.san, "O-O");
        assert_eq!(castled.played.fen_after, "4k3/8/8/8/8/8/8/R4RK1 b - - 1 1");
    }

    #[test]
    fn promotion_offers_all_four_pieces_and_nothing_else() {
        let fen = "8/P7/8/8/8/8/8/k6K w - - 0 1";
        let promotions: Vec<String> = legal(fen)
            .into_iter()
            .filter(|m| m.starts_with("a7"))
            .collect();
        assert_eq!(promotions, sorted(&["a7a8b", "a7a8n", "a7a8q", "a7a8r"]));
        assert!(apply_move(fen, "a7a8", &[]).is_err());
        assert!(apply_move(fen, "a7a8k", &[]).is_err());
        assert!(apply_move(fen, "a7a8p", &[]).is_err());
    }

    #[test]
    fn fifty_move_rule_counts_half_moves_exactly() {
        // Rook and kings shuffle: the 100th half-move without a capture or
        // pawn move ends the game, not one move earlier.
        let line = play_line(
            "4k3/8/8/8/8/8/8/R3K3 w - - 96 60",
            &["a1a2", "e8d8", "a2a1", "d8e8"],
        );
        let results: Vec<_> = line.iter().map(|p| p.reason.as_deref()).collect();
        assert_eq!(results, [None, None, None, Some("regla de 50 jugadas")]);
        assert_eq!(line[3].result.as_deref(), Some("1/2-1/2"));
        // A pawn move or a capture on the 100th half-move resets the count.
        let pawn = apply_move("4k3/8/8/8/8/8/P7/R3K3 w - - 99 60", "a2a3", &[]).unwrap();
        assert_eq!(pawn.result, None);
        assert!(pawn.played.fen_after.ends_with(" 0 60"));
        let capture = apply_move("4k3/8/8/8/8/8/r7/R3K3 w - - 99 60", "a1a2", &[]).unwrap();
        assert_eq!(capture.result, None);
        // Checkmate on that same half-move still wins (FIDE 9.3).
        let mate = apply_move("k7/8/1K6/8/8/8/8/7R w - - 99 80", "h1h8", &[]).unwrap();
        assert_eq!(mate.played.san, "Rh8#");
        assert_eq!(mate.result.as_deref(), Some("1-0"));
        assert_eq!(mate.reason.as_deref(), Some("jaque mate"));
    }

    #[test]
    fn threefold_repetition_needs_the_same_castling_rights() {
        let start = "r3k3/8/8/8/8/8/8/R3K3 w Qq - 0 1";
        let shuffle = ["a1b1", "a8b8", "b1a1", "b8a8"];
        let moves: Vec<&str> = shuffle.iter().cycle().take(12).copied().collect();
        let line = play_line(start, &moves);
        // The start board comes back after half-moves 4 and 8, but without
        // castling rights, so it's not the same position: no draw at index 7.
        // The first real third time is the "rooks on b1/b8" position, reached
        // after half-moves 2, 6 and 10 (index 1, 5, 9).
        let draws: Vec<usize> = (0..line.len())
            .filter(|&i| line[i].result.is_some())
            .collect();
        assert_eq!(draws, [9, 10, 11]);
        assert_eq!(line[9].reason.as_deref(), Some("triple repetición"));
    }

    #[test]
    fn insufficient_material_follows_fide() {
        // Each position: a quiet king move into it, then whether it's a dead draw.
        let cases = [
            ("k7/8/8/8/8/8/8/7K w - - 0 1", true),      // K v K
            ("k7/8/8/8/8/8/8/1B5K w - - 0 1", true),    // K+B v K
            ("k7/8/8/8/8/8/8/1N5K w - - 0 1", true),    // K+N v K
            ("2b1k3/8/8/8/8/8/8/1B5K w - - 0 1", true), // bishops, both light
            ("3bk3/8/8/8/8/8/8/1B5K w - - 0 1", false), // bishops, light v dark
            ("k7/8/8/8/8/8/8/NN5K w - - 0 1", false),   // K+N+N v K: mate exists
            ("k7/8/8/8/8/8/P7/7K w - - 0 1", false),    // a pawn can promote
            ("k7/8/8/8/8/8/8/1R5K w - - 0 1", false),   // K+R v K
        ];
        for (fen, dead) in cases {
            let played = apply_move(fen, "h1h2", &[]).unwrap();
            let got = played.reason.as_deref() == Some("material insuficiente");
            assert_eq!(got, dead, "{fen}");
        }
    }

    #[test]
    fn checkmate_and_stalemate_are_told_apart() {
        // Back-rank mate.
        let mate = apply_move("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1", "a1a8", &[]).unwrap();
        assert_eq!(
            (mate.result.as_deref(), mate.reason.as_deref()),
            (Some("1-0"), Some("jaque mate"))
        );
        // Without the g7 pawn the king escapes to g7: only check.
        let check = apply_move("6k1/5p1p/8/8/8/8/8/R5K1 w - - 0 1", "a1a8", &[]).unwrap();
        assert_eq!(check.result, None);
        assert_eq!(check.played.san, "Ra8+");
        // Checker can be captured: not mate.
        let saved = apply_move("1r4k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1", "a1a8", &[]).unwrap();
        assert_eq!(saved.result, None);
        // Black mates: 0-1.
        let black = apply_move("r5k1/8/8/8/8/8/5PPP/6K1 b - - 0 1", "a8a1", &[]).unwrap();
        assert_eq!(black.result.as_deref(), Some("0-1"));
        // No legal move but not in check: stalemate, a draw.
        let stale = apply_move("k7/8/1Q6/8/8/8/8/7K w - - 0 1", "b6c7", &[]).unwrap();
        assert_eq!(
            (stale.result.as_deref(), stale.reason.as_deref()),
            (Some("1/2-1/2"), Some("ahogado"))
        );
        assert!(legal(&stale.played.fen_after).is_empty());
    }
}
