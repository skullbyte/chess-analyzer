//! The text side of UCI (Universal Chess Interface), with no process: reading
//! Stockfish's `info` / `bestmove` lines and writing its `go` command. The
//! desktop engine (engine.rs) and the browser engine (a Web Worker) share it,
//! so both read Stockfish the same way.

use std::io;

use serde::Serialize;
use shakmaty::fen::Fen;
use shakmaty::{CastlingMode, Chess, Color};

use crate::classify::PositionEval;

/// Engine evaluation, from the point of view of the side to move.
/// Serialized as `{"cp": 32}` or `{"mate": -3}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Score {
    /// Centipawns: 100 = one pawn of advantage.
    Cp(i32),
    /// Forced mate in N moves (negative = we get mated).
    Mate(i32),
}

/// Who moves in `fen` (second field); anything but "b" counts as White.
pub fn side_to_move(fen: &str) -> Color {
    if fen.split_whitespace().nth(1) == Some("b") {
        Color::Black
    } else {
        Color::White
    }
}

/// Engines score for the side to move; this flips it to White's view,
/// so + always means White is better. `fen` is the analysed position.
pub fn white_pov(score: Score, fen: &str) -> Score {
    if side_to_move(fen) == Color::White {
        return score;
    }
    match score {
        Score::Cp(cp) => Score::Cp(-cp),
        Score::Mate(n) => Score::Mate(-n),
    }
}

/// One `info` line from the engine, reduced to what we need.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    /// 1 = best line, 2 = second best… (only above 1 with the MultiPV option).
    pub multipv: u32,
    pub depth: u32,
    pub score: Score,
    /// Principal variation: the line the engine expects, in UCI moves (e2e4).
    pub pv: Vec<String>,
}

/// Parses a UCI `info` line. Returns `None` for lines without depth + score.
pub fn parse_info(line: &str) -> Option<Info> {
    let mut words = line.split_whitespace();
    if words.next()? != "info" {
        return None;
    }
    let (mut depth, mut score, mut pv) = (None, None, Vec::new());
    let mut multipv = 1;
    while let Some(word) = words.next() {
        match word {
            "depth" => depth = words.next()?.parse().ok(),
            "multipv" => multipv = words.next()?.parse().ok()?,
            "score" => {
                let kind = words.next()?;
                let value: i32 = words.next()?.parse().ok()?;
                score = match kind {
                    "cp" => Some(Score::Cp(value)),
                    "mate" => Some(Score::Mate(value)),
                    _ => None,
                };
            }
            // `pv` is always last: the rest of the line is the move list.
            "pv" => pv = words.by_ref().map(String::from).collect(),
            _ => {}
        }
    }
    Some(Info {
        multipv,
        depth: depth?,
        score: score?,
        pv,
    })
}

/// When the engine should stop searching.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    /// Search to this many plies (half-moves). Slow but repeatable.
    Depth(u32),
    /// Think for exactly this many milliseconds.
    MoveTime(u64),
}

/// Cap for depth searches: a few sharp positions take a minute to reach depth 22
/// and would hold up the whole review; the deepest result so far is used. A
/// node count (about 10 s on one modern thread), not a time: it stops at the
/// same point on every run and every machine, so a review never changes.
pub const DEPTH_CAP_NODES: u64 = 15_000_000;
/// Time guard for depth searches, only for very slow machines (the node cap
/// comes first on anything at least 4× slower than a 2022 desktop thread).
pub const DEPTH_SAFETY_MS: u64 = 60_000;

/// The `go` command for `limit`, and the longest the search may take (ms).
/// UCI stops at whichever limit comes first.
pub fn go_command(limit: Limit) -> (String, u64) {
    match limit {
        Limit::Depth(depth) => (
            format!("go depth {depth} nodes {DEPTH_CAP_NODES} movetime {DEPTH_SAFETY_MS}"),
            DEPTH_SAFETY_MS,
        ),
        Limit::MoveTime(ms) => (format!("go movetime {ms}"), ms),
    }
}

/// Result of analysing one position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Analysis {
    /// The deepest best line the engine sent.
    pub info: Info,
    /// The deepest second-best line, if MultiPV ≥ 2 and there was another legal move.
    pub second: Option<Info>,
    pub best_move: String,
}

impl Analysis {
    /// The eval as the classifier wants it: every score from White's side.
    pub fn into_eval(self, fen: &str) -> PositionEval {
        PositionEval {
            score: white_pov(self.info.score, fen),
            second: self.second.map(|s| white_pov(s.score, fen)),
            best_move: self.best_move,
            pv: self.info.pv,
        }
    }
}

/// The result of one search from everything the engine printed for it,
/// ending with its `bestmove` line.
pub fn analysis_from_lines(lines: &[String]) -> io::Result<Analysis> {
    // Newest lines are the deepest, so search from the end. "lowerbound" /
    // "upperbound" lines are provisional scores, so skip them.
    let deepest = |multipv: u32| {
        lines
            .iter()
            .rev()
            .filter(|line| !line.contains("bound"))
            .filter_map(|line| parse_info(line))
            .find(|info| info.multipv == multipv)
    };
    let info = deepest(1).ok_or_else(|| io::Error::other("engine sent no score"))?;
    let second = deepest(2);
    let best_move = lines
        .last()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("(none)")
        .to_string();
    Ok(Analysis {
        info,
        second,
        best_move,
    })
}

/// Rejects anything that is not a legal chess position. This also blocks
/// newlines, which could otherwise smuggle extra UCI commands to the engine.
pub fn check_fen(fen: &str) -> io::Result<()> {
    let legal = !fen.contains(['\n', '\r'])
        && fen
            .parse::<Fen>()
            .is_ok_and(|f| f.into_position::<Chess>(CastlingMode::Standard).is_ok());
    if legal {
        Ok(())
    } else {
        Err(io::Error::other(format!("invalid FEN: {fen:?}")))
    }
}
