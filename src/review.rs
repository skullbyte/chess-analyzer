//! Reviews a game one position at a time, in game order: the label and
//! accuracy of each move, the opening name and both players' accuracy.
//! Pure code (no engine, no threads), so the browser version can run it too.

use serde::Serialize;
use shakmaty::Color;

use crate::classify::{
    Classification, Openings, PositionEval, classify, game_accuracy, move_accuracy, win_percent,
};
use crate::game;
use crate::uci::{Score, side_to_move};

/// One analysed position, as the page receives it.
#[derive(Clone, Serialize)]
pub struct Eval {
    /// From White's point of view.
    pub score: Score,
    /// Score of the second-best move, from White's point of view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub second: Option<Score>,
    pub depth: u32,
    pub best_move: String,
    /// The same move in human notation ("Nf3"); `None` when the game is over.
    pub best_move_san: Option<String>,
    /// For the move that led to this position (none for the start position).
    pub classification: Option<Classification>,
    /// 0–100 for the move that led here.
    pub accuracy: Option<f64>,
    /// Opening name, if this position is in the book.
    pub opening: Option<String>,
}

pub struct Review<'a> {
    fens: Vec<String>,
    moves: Vec<String>,
    openings: &'a Openings,
    /// Eval of the last position added.
    previous: Option<PositionEval>,
    /// Score of the position before `previous`, to spot a Miss.
    earlier: Option<Score>,
    first_mover: Color,
    /// White's win % per position, for game accuracy.
    wins: Vec<f64>,
}

impl<'a> Review<'a> {
    /// `fens`: every position of the game; `moves[i]` turns `fens[i]` into `fens[i + 1]`.
    pub fn new(fens: Vec<String>, moves: Vec<String>, openings: &'a Openings) -> Self {
        let first_mover = fens.first().map_or(Color::White, |fen| side_to_move(fen));
        Self {
            fens,
            moves,
            openings,
            previous: None,
            earlier: None,
            first_mover,
            wins: Vec::new(),
        }
    }

    /// Adds the next position's engine eval and judges the move that led to
    /// it. `None` once every position has been added.
    pub fn push(&mut self, current: PositionEval, depth: u32) -> Option<Eval> {
        let i = self.wins.len();
        let fen = self.fens.get(i)?;
        let (classification, accuracy) = match (&self.previous, i.checked_sub(1)) {
            (Some(before), Some(prev)) => {
                let fen_before = &self.fens[prev];
                let label = classify(
                    fen_before,
                    fen,
                    self.moves.get(prev)?,
                    before,
                    &current,
                    self.earlier,
                    self.openings,
                );
                let mover = side_to_move(fen_before);
                (
                    label,
                    Some(move_accuracy(before.score, current.score, mover)),
                )
            }
            _ => (None, None),
        };
        self.wins.push(win_percent(
            current.score,
            side_to_move(fen) == Color::White,
        ));
        let eval = Eval {
            score: current.score,
            second: current.second,
            depth,
            best_move_san: game::uci_to_san(fen, &current.best_move),
            best_move: current.best_move.clone(),
            classification,
            accuracy,
            opening: self.openings.name(fen).map(String::from),
        };
        self.earlier = self.previous.as_ref().map(|p| p.score);
        self.previous = Some(current);
        Some(eval)
    }

    /// [White, Black] game accuracy (Lichess method, 0–100) so far.
    pub fn game_accuracy(&self) -> [Option<f64>; 2] {
        let (white, black) = game_accuracy(&self.wins, self.first_mover);
        [white, black]
    }
}

/// Longest game we analyse (positions), and deepest search allowed.
pub const MAX_POSITIONS: usize = 600;
pub const MAX_DEPTH: u32 = 40;

/// The first four FEN fields (board, turn, castling, en passant).
fn position_key(fen: &str) -> String {
    fen.split_whitespace().take(4).collect::<Vec<_>>().join(" ")
}

/// Checks the whole request before any engine starts: sizes, every FEN, and
/// that `moves[i]` really turns `fens[i]` into `fens[i + 1]`.
pub fn check_request(fens: &[String], moves: &[String], depth: Option<u32>) -> Result<(), String> {
    let n = fens.len();
    if n == 0 || n > MAX_POSITIONS {
        return Err(format!("need 1–{MAX_POSITIONS} positions, got {n}"));
    }
    if moves.len() + 1 != n {
        return Err("need exactly one move between each pair of positions".into());
    }
    if depth.is_some_and(|d| d == 0 || d > MAX_DEPTH) {
        return Err(format!("depth must be 1–{MAX_DEPTH}"));
    }
    // Every FEN, not only the first: a bad one must fail now, not mid-run.
    for fen in fens {
        crate::uci::check_fen(fen).map_err(|e| e.to_string())?;
    }
    for (i, uci) in moves.iter().enumerate() {
        let played = crate::play::apply_move(&fens[i], uci, &[]).map_err(|e| e.to_string())?;
        if position_key(&played.played.fen_after) != position_key(&fens[i + 1]) {
            return Err(format!("move {uci} does not lead to position {}", i + 1));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(cp: i32) -> PositionEval {
        PositionEval {
            score: Score::Cp(cp),
            second: None,
            best_move: "e2e4".into(),
            pv: Vec::new(),
        }
    }

    #[test]
    fn stops_after_the_last_position() {
        let fens = vec![crate::golden::START_FEN.to_string()];
        let mut review = Review::new(fens.clone(), vec![], Openings::shared().unwrap());
        assert!(review.push(eval(20), 10).is_some());
        assert!(review.push(eval(20), 10).is_none());
        assert_eq!(review.wins.len(), 1);
    }

    #[test]
    fn missing_move_gives_no_review_instead_of_a_panic() {
        let fens = vec![
            crate::golden::START_FEN.to_string(),
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1".to_string(),
        ];
        let mut review = Review::new(fens.clone(), vec![], Openings::shared().unwrap());
        assert!(review.push(eval(20), 10).is_some());
        assert!(review.push(eval(20), 10).is_none());
    }

    #[test]
    fn empty_game_has_no_accuracy() {
        let review = Review::new(vec![], vec![], Openings::shared().unwrap());
        assert_eq!(review.game_accuracy(), [None, None]);
    }
}
