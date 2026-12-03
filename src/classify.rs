//! Move classification (brilliant, best, blunder…) and accuracy.
//!
//! Our own rules, built on Lichess's "winning chances" curve: every evaluation
//! becomes the mover's chance to win (0–100 %), and a move is judged by how
//! many points of that chance it threw away, with the limits chess.com
//! publishes for its Game Review.
//! Scores passed in are always from White's view.
//!
//! Opening names: lichess-org/chess-openings (CC0, public domain).

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Serialize;

use shakmaty::san::San;
use shakmaty::uci::UciMove;
use shakmaty::{Bitboard, Board, Chess, Color, Move, Position, Role, Square};

use crate::game;
use crate::uci::Score;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Classification {
    /// A best move that gives away material on purpose.
    Brilliant,
    /// The only good move: every other move was much worse.
    Critical,
    Best,
    Excellent,
    Okay,
    Inaccuracy,
    Mistake,
    Blunder,
    /// Didn't take a win that was there: the opponent's mistake went
    /// unpunished, or a forced mate was thrown away.
    Miss,
    /// Opening theory ("book" move).
    Theory,
    /// The only legal move.
    Forced,
}

#[cfg(test)]
impl Classification {
    /// Every label, for tests that must cover them all.
    pub const ALL: [Self; 11] = [
        Self::Brilliant,
        Self::Critical,
        Self::Best,
        Self::Excellent,
        Self::Okay,
        Self::Inaccuracy,
        Self::Mistake,
        Self::Blunder,
        Self::Miss,
        Self::Theory,
        Self::Forced,
    ];

    /// The name in JSON and in icon file names ("brilliant").
    pub fn name(self) -> String {
        serde_json::to_value(self)
            .unwrap()
            .as_str()
            .unwrap()
            .to_string()
    }

    /// Won't compile when a label is added, so `ALL` can't fall behind.
    #[allow(dead_code)]
    fn all_is_complete(self) {
        match self {
            Self::Brilliant
            | Self::Critical
            | Self::Best
            | Self::Excellent
            | Self::Okay
            | Self::Inaccuracy
            | Self::Mistake
            | Self::Blunder
            | Self::Miss
            | Self::Theory
            | Self::Forced => {}
        }
    }
}

/// What the engine said about one position (White's view).
#[derive(Debug, Clone)]
pub struct PositionEval {
    pub score: Score,
    /// Score of the second-best move, if there was one.
    pub second: Option<Score>,
    pub best_move: String,
    /// The line the engine expects from here (UCI moves, best move first):
    /// shows a sacrifice that is only cashed in a few moves later.
    pub pv: Vec<String>,
}

// ---------- tuning ----------

/// Winning chances (0–100) a move may lose and still count as each class.
/// These are chess.com's published limits (its "expected points lost" × 100).
const BEST_BELOW: f64 = 0.5;
const EXCELLENT_BELOW: f64 = 2.0;
const OKAY_BELOW: f64 = 5.0;
const INACCURACY_BELOW: f64 = 10.0;
const MISTAKE_BELOW: f64 = 20.0;

/// Miss: the opponent's last move handed over at least this many points…
const MISS_GIFT: f64 = 20.0;
/// …and this move gave back at least this many (an Inaccuracy or worse).
const MISS_GAVE_BACK: f64 = OKAY_BELOW;
/// Miss: a forced mate made at least this many moves longer…
const MISS_MATE_DELAY: i32 = 6;
/// …or swapped for a position with less than this winning chance.
const MISS_MATE_LEFT: f64 = 90.0;
/// Swapping a mate for a position this won (or more) is still Excellent.
const MATE_STILL_WON: f64 = 97.0;
/// "Only move": the second-best move is at least this much worse.
const ONLY_MOVE_GAP: f64 = 20.0;
/// Brilliant: the best or nearly best move (Best or Excellent) that gives away
/// at least this much (centipawns: a piece for a pawn)…
const BRILLIANT_MIN_SACRIFICE: i32 = 200;
/// In a position this won (or more), only the engine's own sacrifice, or one
/// that forces mate, counts: there are many moves that keep a big win.
const ALREADY_WINNING: f64 = 95.0;
/// …and is still at least equal after it.
const BRILLIANT_MIN_RESULT: f64 = 50.0;

// ---------- opening names ----------

/// Lichess's opening files: `eco<TAB>name<TAB>pgn`, one header line each.
const OPENING_FILES: [&str; 5] = [
    include_str!("../data/openings/a.tsv"),
    include_str!("../data/openings/b.tsv"),
    include_str!("../data/openings/c.tsv"),
    include_str!("../data/openings/d.tsv"),
    include_str!("../data/openings/e.tsv"),
];

/// Opening names by board layout and side to move (first two FEN fields).
pub struct Openings(HashMap<String, &'static str>);

static SHARED_OPENINGS: LazyLock<Result<Openings, String>> = LazyLock::new(Openings::load);

impl Openings {
    /// The table, built once per program run (building it replays ~3,500 lines).
    pub fn shared() -> Result<&'static Self, String> {
        SHARED_OPENINGS.as_ref().map_err(Clone::clone)
    }

    /// Builds the table by playing every opening's moves from the start.
    pub fn load() -> Result<Self, String> {
        let mut map = HashMap::new();
        for file in OPENING_FILES {
            for line in file.lines().skip(1).filter(|l| !l.trim().is_empty()) {
                let (name, pgn) =
                    parse_opening_line(line).ok_or_else(|| format!("bad opening line: {line}"))?;
                let layout =
                    layout_after(pgn).ok_or_else(|| format!("illegal opening moves: {line}"))?;
                // Transpositions: the first (lowest ECO code) name wins.
                map.entry(layout).or_insert(name);
            }
        }
        Ok(Self(map))
    }

    pub fn name(&self, fen: &str) -> Option<&str> {
        let mut fields = fen.split_whitespace();
        let key = format!("{} {}", fields.next()?, fields.next()?);
        self.0.get(&key).copied()
    }
}

/// `(name, pgn)` from one TSV line, or `None` if a column is missing or empty.
fn parse_opening_line(line: &'static str) -> Option<(&'static str, &'static str)> {
    let mut columns = line.split('\t');
    let (_eco, name, pgn) = (columns.next()?, columns.next()?, columns.next()?);
    let complete = columns.next().is_none() && !name.is_empty() && !pgn.is_empty();
    complete.then_some((name, pgn))
}

/// Board layout after playing `pgn` ("1. e4 e5 2. Nf3") from the start.
fn layout_after(pgn: &str) -> Option<String> {
    let mut pos = Chess::default();
    for token in pgn.split_whitespace().filter(|t| !t.ends_with('.')) {
        let mv = token.parse::<San>().ok()?.to_move(&pos).ok()?;
        pos = pos.play(mv).ok()?;
    }
    Some(format!("{} {}", pos.board(), pos.turn().char()))
}

// ---------- winning chances and accuracy ----------

/// White's winning chances 0–100 (Lichess curve). `white_to_move` decides "mate in 0".
/// Lichess's winning-chances curve: evals beyond ±10 pawns count as ±10,
/// and this is the curve's steepness per centipawn.
const WIN_CP_CAP: i32 = 1000;
const WIN_CURVE: f64 = 0.003_682_08;

pub fn win_percent(score: Score, white_to_move: bool) -> f64 {
    match score {
        Score::Mate(0) => {
            if white_to_move {
                0.0
            } else {
                100.0
            }
        }
        Score::Mate(n) => {
            if n > 0 {
                100.0
            } else {
                0.0
            }
        }
        Score::Cp(cp) => {
            let cp = f64::from(cp.clamp(-WIN_CP_CAP, WIN_CP_CAP));
            50.0 + 50.0 * (2.0 / (1.0 + (-WIN_CURVE * cp).exp()) - 1.0)
        }
    }
}

/// `mover`'s winning chances 0–100 in a position where `to_move` is on move.
fn mover_win(score: Score, mover: Color, to_move: Color) -> f64 {
    let white = win_percent(score, to_move == Color::White);
    if mover == Color::White {
        white
    } else {
        100.0 - white
    }
}

/// Winning chances `mover` threw away with one move (0–100, never negative).
fn win_loss(before: Score, after: Score, mover: Color) -> f64 {
    (mover_win(before, mover, mover) - mover_win(after, mover, !mover)).max(0.0)
}

/// 100 = perfect move (Lichess formula on the mover's winning chances).
pub fn move_accuracy(prev: Score, cur: Score, mover: Color) -> f64 {
    lichess_move_accuracy(mover_win(prev, mover, mover), mover_win(cur, mover, !mover))
}

// ---------- game accuracy (Lichess method) ----------
// A plain average hides blunders: once a game is lost, every move "loses
// nothing". Lichess weights moves by how volatile the game was around them,
// and mixes in a harmonic mean, where one terrible move drags the result down.

/// Accuracy of one move from the mover's winning chances before and after.
fn lichess_move_accuracy(before: f64, after: f64) -> f64 {
    if after >= before {
        return 100.0;
    }
    let raw = 103.166_810_071_164_9 * (-0.043_544_153_867_539_51 * (before - after)).exp()
        - 3.166_924_740_191_411;
    (raw + 1.0).clamp(0.0, 100.0) // +1: bonus for imperfect analysis, as Lichess does
}

fn std_dev(xs: &[f64]) -> f64 {
    let n = xs.len() as f64;
    let mean = xs.iter().sum::<f64>() / n;
    (xs.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n).sqrt()
}

/// Lichess's game accuracy: volatility window size (moves) and the limits on
/// each move's weight.
const MIN_WINDOW: usize = 2;
const MAX_WINDOW: usize = 8;
const MIN_WEIGHT: f64 = 0.5;
const MAX_WEIGHT: f64 = 12.0;

/// (White, Black) accuracy 0–100. `wins[i]` = White's win % in position `i`
/// (start position first); `first_mover` played the move from position 0.
pub fn game_accuracy(wins: &[f64], first_mover: Color) -> (Option<f64>, Option<f64>) {
    if wins.len() < 2 {
        return (None, None);
    }
    let window = (wins.len() / 10)
        .clamp(MIN_WINDOW, MAX_WINDOW)
        .min(wins.len());
    // One window per move: repeat the first window so early moves get one too.
    let mut windows: Vec<&[f64]> = vec![&wins[..window]; window.saturating_sub(2)];
    windows.extend(wins.windows(window));
    let weights = windows
        .iter()
        .map(|w| std_dev(w).clamp(MIN_WEIGHT, MAX_WEIGHT));

    // (accuracy, weight) per side: index 0 = White, 1 = Black.
    let mut sides: [Vec<(f64, f64)>; 2] = [Vec::new(), Vec::new()];
    for (i, (pair, weight)) in wins.windows(2).zip(weights).enumerate() {
        let white = (i % 2 == 0) == (first_mover == Color::White);
        let accuracy = if white {
            lichess_move_accuracy(pair[0], pair[1])
        } else {
            lichess_move_accuracy(100.0 - pair[0], 100.0 - pair[1])
        };
        sides[usize::from(!white)].push((accuracy, weight));
    }
    let score = |moves: &[(f64, f64)]| {
        if moves.is_empty() {
            return None;
        }
        let total_weight: f64 = moves.iter().map(|(_, w)| w).sum();
        let weighted = moves.iter().map(|(a, w)| a * w).sum::<f64>() / total_weight;
        let harmonic =
            moves.len() as f64 / moves.iter().map(|(a, _)| 1.0 / a.max(1.0)).sum::<f64>();
        Some((weighted + harmonic) / 2.0)
    };
    (score(&sides[0]), score(&sides[1]))
}

// ---------- judging by the evaluation ----------

/// Class for a move that lost `loss` points of winning chances.
fn by_loss(loss: f64) -> Classification {
    use Classification::*;
    match loss {
        l if l < BEST_BELOW => Best,
        l if l < EXCELLENT_BELOW => Excellent,
        l if l < OKAY_BELOW => Okay,
        l if l < INACCURACY_BELOW => Inaccuracy,
        l if l < MISTAKE_BELOW => Mistake,
        _ => Blunder,
    }
}

/// Mate distance for `color`: positive = `color` mates, negative = gets mated.
fn mate_for(score: Score, color: Color) -> Option<i32> {
    match score {
        Score::Mate(n) if color == Color::White => Some(n),
        Score::Mate(n) => Some(-n),
        Score::Cp(_) => None,
    }
}

/// Class from the evaluations alone. `engine_move` = the engine's own choice.
fn judge(before: Score, after: Score, mover: Color, engine_move: bool) -> Classification {
    use Classification::*;
    if engine_move {
        return Best;
    }
    let by_chances = by_loss(win_loss(before, after, mover));
    match (mate_for(before, mover), mate_for(after, mover)) {
        // Kept a forced mate: best play makes it one move shorter.
        (Some(b), Some(a)) if b > 0 && a > 0 => match a - (b - 1) {
            ..=0 => Best,
            d if d < MISS_MATE_DELAY => Excellent,
            _ => Miss,
        },
        // Already getting mated: nothing left to lose.
        (Some(b), Some(_)) if b < 0 => by_chances,
        // Had a forced mate and let it go.
        (Some(b), None) if b > 0 => match mover_win(after, mover, !mover) {
            w if w < MISS_MATE_LEFT => Miss,
            w if w >= MATE_STILL_WON => Excellent,
            _ => by_chances,
        },
        // Let the opponent force mate when the best move avoided it: always a
        // blunder, even in a lost position (losing faster is worse).
        (_, Some(a)) if a < 0 => Blunder,
        _ => by_chances,
    }
}

/// True if the opponent's last move (from `earlier` to `before`) handed the
/// mover a big chance and this move (to `after`) gave much of it back.
fn missed(earlier: Option<Score>, before: Score, after: Score, mover: Color) -> bool {
    let Some(earlier) = earlier else {
        return false;
    };
    let gift = mover_win(before, mover, mover) - mover_win(earlier, mover, !mover);
    gift >= MISS_GIFT && win_loss(before, after, mover) >= MISS_GAVE_BACK
}

/// True if the best move beats the second best by at least [`ONLY_MOVE_GAP`].
fn is_big_gap(best_win: f64, second_win: f64) -> bool {
    best_win - second_win >= ONLY_MOVE_GAP
}

// ---------- material: exchanges and sacrifices ----------

/// Material value in centipawns. The king never gets captured in an exchange.
fn value(role: Role) -> i32 {
    match role {
        Role::Pawn => 100,
        Role::Knight | Role::Bishop => 300,
        Role::Rook => 500,
        Role::Queen => 900,
        Role::King => 0,
    }
}

/// Static exchange: what the side moving from `from` nets by capturing a
/// `captured` piece on `target`, if both sides then keep recapturing with
/// their cheapest piece and each may stop when going on would lose.
fn exchange_gain(board: &Board, from: Square, target: Square, captured: Role) -> i32 {
    let Some(first) = board.piece_at(from) else {
        return 0;
    };
    let mut occupied = board.occupied() ^ Bitboard::from(from);
    // gains[i] = what the side making capture i nets if the exchange stops there.
    let mut gains = vec![value(captured)];
    let mut on_target = value(first.role);
    let mut side = !first.color;
    while let Some((square, role)) = cheapest_attacker(board, target, side, occupied) {
        let without = occupied ^ Bitboard::from(square);
        let defended = board
            .attacks_to(target, !side, without)
            .intersect(without)
            .any();
        if role == Role::King && defended {
            break; // the king can't capture into check
        }
        let last = gains[gains.len() - 1];
        gains.push(on_target - last);
        on_target = value(role);
        occupied = without;
        side = !side;
    }
    // Each side recaptures only if that is better than stopping.
    while gains.len() > 1 {
        let last = gains.pop().unwrap_or(0);
        let i = gains.len() - 1;
        gains[i] = -(-gains[i]).max(last);
    }
    gains[0]
}

/// Material `played` gives away: the opponent's best capture afterwards,
/// minus what the move itself won (a capture, or a promotion).
fn sacrificed(cur: &Chess, played: &Move) -> i32 {
    let won = played.capture().map_or(0, value)
        + played
            .promotion()
            .map_or(0, |role| value(role) - value(Role::Pawn));
    best_grab(cur).map_or(0, |(gain, _)| gain.max(0)) - won
}

/// The opponent's best capture in `cur` by static exchange: (gain, square).
fn best_grab(cur: &Chess) -> Option<(i32, Square)> {
    cur.legal_moves()
        .iter()
        .filter_map(|mv| {
            let captured = mv.capture()?;
            Some((
                exchange_gain(cur.board(), mv.from()?, mv.to(), captured),
                mv.to(),
            ))
        })
        .max_by_key(|&(gain, _)| gain)
}

/// What the move gives away. If the engine's line takes the offered piece,
/// what that line really costs decides (a piece taken and won straight back
/// is no sacrifice); if it declines (taking would lose), what was offered
/// counts; with no usable line, the larger of the two.
fn sacrifice(prev: &Chess, cur: &Chess, played: &Move, pv: &[String]) -> i32 {
    let offered = sacrificed(cur, played);
    let realized = realized_sacrifice(prev, cur, pv);
    let target = best_grab(cur).map(|(_, square)| square);
    let taken = pv
        .first()
        .and_then(|uci| uci.parse::<UciMove>().ok()?.to_move(cur).ok())
        .is_some_and(|reply| reply.is_capture() && Some(reply.to()) == target);
    match realized {
        Some(real) if taken => real,
        real => offered.max(real.unwrap_or(0)),
    }
}

/// Plies of the engine's expected line read for a sacrifice: the opponent's
/// reply and our answer.
const SACRIFICE_PLIES: usize = 2;

/// The mover's material lead on `board`: (everything, pieces only).
fn material_lead(board: &Board, mover: Color) -> (i32, i32) {
    let mut lead = (0, 0);
    for (_, piece) in board {
        let worth = if piece.color == mover { 1 } else { -1 } * value(piece.role);
        lead.0 += worth;
        if piece.role != Role::Pawn {
            lead.1 += worth;
        }
    }
    lead
}

/// Piece material the mover is down after the opponent's reply and our
/// answer along the engine's expected line (`pv`, from `cur`, the position
/// after the move; `prev` is before it). `None`: the line is too short or
/// broken to tell.
///
/// What the static check can't see: a defender that can't recapture, or a
/// piece won straight back (then it was a trade, not a sacrifice). Material
/// won back later doesn't undo it: like chess.com, a pseudo-sacrifice (Bxf7+
/// Kxf7 Ng5+ and the material returns) counts. Pawns alone are no *piece*
/// sacrifice: the deficit is the smaller of all material and pieces only.
fn realized_sacrifice(prev: &Chess, cur: &Chess, pv: &[String]) -> Option<i32> {
    let mover = prev.turn();
    let start = material_lead(prev.board(), mover);
    let mut pos = cur.clone();
    for uci in pv.get(..SACRIFICE_PLIES)? {
        let mv = uci.parse::<UciMove>().ok()?.to_move(&pos).ok()?;
        pos.play_unchecked(mv);
    }
    let now = material_lead(pos.board(), mover);
    Some((start.0 - now.0).min(start.1 - now.1).max(0))
}

/// The cheapest piece of `side` attacking `target` (only pieces in `occupied`).
fn cheapest_attacker(
    board: &Board,
    target: Square,
    side: Color,
    occupied: Bitboard,
) -> Option<(Square, Role)> {
    let attackers = board.attacks_to(target, side, occupied).intersect(occupied);
    Role::ALL
        .into_iter()
        .find_map(|role| Some((attackers.intersect(board.by_role(role)).first()?, role)))
}

/// A capture that doesn't lose material: natural, never an "only move" find.
fn wins_or_trades_material(prev: &Chess, played: &Move) -> bool {
    match (played.capture(), played.from()) {
        (Some(captured), Some(from)) => {
            exchange_gain(prev.board(), from, played.to(), captured) >= 0
        }
        _ => false,
    }
}

// ---------- the classifier ----------

fn parse_fen(fen: &str) -> Option<Chess> {
    game::parse_fen(fen).ok()
}

/// Classifies the move `played_uci` that turned `fen_before` into `fen_after`.
/// `earlier` is the eval before the opponent's last move, used to spot a Miss.
/// Returns `None` if a FEN or the move can't be read, or they don't match.
pub fn classify(
    fen_before: &str,
    fen_after: &str,
    played_uci: &str,
    before: &PositionEval,
    after: &PositionEval,
    earlier: Option<Score>,
    openings: &Openings,
) -> Option<Classification> {
    use Classification::*;
    let prev = parse_fen(fen_before)?;
    let cur = parse_fen(fen_after)?;
    let played = played_uci.parse::<UciMove>().ok()?.to_move(&prev).ok()?;
    // `played` is legal in `prev` (to_move checked it), so no second check.
    let mut next = prev.clone();
    next.play_unchecked(played);
    if next.board() != cur.board() {
        return None;
    }
    if prev.legal_moves().len() == 1 {
        return Some(Forced);
    }
    if openings.name(fen_after).is_some() {
        return Some(Theory);
    }
    if cur.is_checkmate() {
        return Some(Best);
    }
    let mover = prev.turn();
    let engine_move = played_uci == before.best_move;
    let verdict = judge(before.score, after.score, mover, engine_move);
    // A Blunder stays a Blunder even right after a gift (decided 2026-12-03).
    if !engine_move && verdict != Blunder && missed(earlier, before.score, after.score, mover) {
        return Some(Miss);
    }
    if verdict != Best && verdict != Excellent {
        return Some(verdict);
    }
    let win_before = mover_win(before.score, mover, mover);
    let win_after = mover_win(after.score, mover, !mover);
    let forces_mate = mate_for(after.score, mover).is_some_and(|n| n > 0);
    let brilliant = (win_before < ALREADY_WINNING || engine_move || forces_mate)
        && win_after >= BRILLIANT_MIN_RESULT
        && sacrifice(&prev, &cur, &played, &after.pv) >= BRILLIANT_MIN_SACRIFICE;
    if brilliant {
        return Some(Brilliant);
    }
    if verdict == Excellent {
        return Some(Excellent);
    }
    let only_move = engine_move
        && before
            .second
            .is_some_and(|second| is_big_gap(win_before, mover_win(second, mover, mover)))
        && !wins_or_trades_material(&prev, &played);
    Some(if only_move { Critical } else { Best })
}

#[cfg(test)]
mod tests {
    use super::*;
    use Classification::*;
    use shakmaty::EnPassantMode;
    use shakmaty::fen::Fen;

    const W: Color = Color::White;
    const B: Color = Color::Black;
    const START: &str = crate::golden::START_FEN;

    fn eval(score: Score, best: &str) -> PositionEval {
        PositionEval {
            score,
            second: None,
            best_move: best.to_string(),
            pv: Vec::new(),
        }
    }

    fn eval2(score: Score, second: Score, best: &str) -> PositionEval {
        PositionEval {
            score,
            second: Some(second),
            best_move: best.to_string(),
            pv: Vec::new(),
        }
    }

    fn no_book() -> Openings {
        Openings(HashMap::new())
    }

    /// FEN after playing `uci` from `fen`.
    fn after(fen: &str, uci: &str) -> String {
        let pos = parse_fen(fen).unwrap();
        let mv = uci.parse::<UciMove>().unwrap().to_move(&pos).unwrap();
        let next = pos.play(mv).unwrap();
        Fen::from_position(&next, EnPassantMode::Legal).to_string()
    }

    /// Classifies `uci` from `fen` with the given evals and no opening book.
    fn run(
        fen: &str,
        uci: &str,
        before: &PositionEval,
        after_eval: &PositionEval,
    ) -> Classification {
        classify_after(fen, uci, before, after_eval, None)
    }

    /// Like [`run`], with the eval from before the opponent's last move.
    fn classify_after(
        fen: &str,
        uci: &str,
        before: &PositionEval,
        after_eval: &PositionEval,
        earlier: Option<Score>,
    ) -> Classification {
        let next = after(fen, uci);
        classify(fen, &next, uci, before, after_eval, earlier, &no_book()).unwrap()
    }

    /// Centipawns (rounded up) at which the mover's winning chance reaches `win`.
    fn cp_for_win(win: f64) -> i32 {
        let y = win / 50.0;
        (-(2.0 / y - 1.0).ln() / WIN_CURVE).ceil() as i32
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    fn sq(name: &str) -> Square {
        name.parse().unwrap()
    }

    fn board(fen: &str) -> Board {
        parse_fen(fen).unwrap().board().clone()
    }

    // ----- opening names -----

    #[test]
    fn opening_line_needs_three_filled_columns() {
        assert_eq!(
            parse_opening_line("B00\tKing's Pawn Game\t1. e4"),
            Some(("King's Pawn Game", "1. e4"))
        );
        assert_eq!(parse_opening_line("B00\tKing's Pawn Game"), None);
        assert_eq!(parse_opening_line("B00\t\t1. e4"), None);
        assert_eq!(parse_opening_line("B00\tName\t"), None);
        assert_eq!(parse_opening_line("B00\tName\t1. e4\textra"), None);
        assert_eq!(parse_opening_line(""), None);
    }

    #[test]
    fn layout_after_plays_san_and_skips_move_numbers() {
        assert_eq!(
            layout_after("1. e4").as_deref(),
            Some("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b")
        );
        assert_eq!(
            layout_after("1. e4 e5 2. Nf3").as_deref(),
            Some("rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R b")
        );
        // Castling and checks in SAN.
        assert!(layout_after("1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. O-O").is_some());
        assert!(layout_after("1. e4 f6 2. Qh5+").is_some());
    }

    #[test]
    fn layout_after_rejects_illegal_or_garbage_moves() {
        assert_eq!(layout_after("1. e5"), None);
        assert_eq!(layout_after("1. Ke2"), None);
        assert_eq!(layout_after("1. xyz"), None);
    }

    #[test]
    fn every_bundled_opening_loads() {
        let openings = Openings::shared().unwrap();
        let lines: usize = OPENING_FILES
            .iter()
            .map(|file| {
                file.lines()
                    .skip(1)
                    .filter(|l| !l.trim().is_empty())
                    .count()
            })
            .sum();
        assert_eq!(lines, 3865);
        // One line reaches an earlier line's position by transposition.
        assert_eq!(openings.0.len(), 3864);
    }

    #[test]
    fn known_openings_have_their_lichess_names() {
        let o = Openings::shared().unwrap();
        let named = |moves: &[&str]| {
            let mut fen = START.to_string();
            for m in moves {
                fen = after(&fen, m);
            }
            o.name(&fen).map(str::to_string)
        };
        assert_eq!(named(&["e2e4"]).as_deref(), Some("King's Pawn Game"));
        assert_eq!(
            named(&["e2e4", "c7c5"]).as_deref(),
            Some("Sicilian Defense")
        );
        assert_eq!(
            named(&["e2e4", "e7e5", "g1f3", "b8c6", "f1b5"]).as_deref(),
            Some("Ruy Lopez")
        );
        assert_eq!(
            named(&["d2d4", "d7d5", "c2c4"]).as_deref(),
            Some("Queen's Gambit")
        );
        assert_eq!(named(&["g1h3"]).as_deref(), Some("Amar Opening"));
    }

    #[test]
    fn opening_lookup_ignores_castling_en_passant_and_clocks() {
        let o = Openings::shared().unwrap();
        let layout = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR";
        assert_eq!(
            o.name(&format!("{layout} b KQkq - 0 1")),
            Some("King's Pawn Game")
        );
        assert_eq!(
            o.name(&format!("{layout} b - - 7 30")),
            Some("King's Pawn Game")
        );
        // A board without a side to move can't be matched.
        assert_eq!(o.name(layout), None);
    }

    #[test]
    fn start_position_and_garbage_have_no_opening_name() {
        let o = Openings::shared().unwrap();
        assert_eq!(o.name(START), None);
        assert_eq!(o.name(""), None);
        assert_eq!(o.name("   "), None);
        assert_eq!(o.name("not a fen"), None);
    }

    // ----- winning chances -----

    #[test]
    fn win_percent_matches_lichess_curve() {
        assert!(close(win_percent(Score::Cp(0), true), 50.0));
        assert!(win_percent(Score::Cp(300), true) > 75.0);
        assert!(close(
            win_percent(Score::Cp(300), true) + win_percent(Score::Cp(-300), true),
            100.0
        ));
        // Clamped at ±10 pawns.
        assert!(close(
            win_percent(Score::Cp(5000), true),
            win_percent(Score::Cp(1000), true)
        ));
        assert_eq!(win_percent(Score::Mate(0), true), 0.0); // White is mated
        assert_eq!(win_percent(Score::Mate(0), false), 100.0); // Black is mated
        assert_eq!(win_percent(Score::Mate(5), false), 100.0);
        assert_eq!(win_percent(Score::Mate(-2), false), 0.0);
    }

    #[test]
    fn mover_win_is_from_the_movers_side() {
        assert!(close(mover_win(Score::Cp(0), W, W), 50.0));
        assert!(close(mover_win(Score::Cp(0), B, B), 50.0));
        assert!(close(
            mover_win(Score::Cp(200), W, W) + mover_win(Score::Cp(200), B, W),
            100.0
        ));
        assert_eq!(mover_win(Score::Mate(3), W, W), 100.0);
        assert_eq!(mover_win(Score::Mate(3), B, W), 0.0);
        assert_eq!(mover_win(Score::Mate(-3), B, W), 100.0);
        // Mate on the board: whoever is to move lost.
        assert_eq!(mover_win(Score::Mate(0), W, B), 100.0);
        assert_eq!(mover_win(Score::Mate(0), B, W), 100.0);
        assert_eq!(mover_win(Score::Mate(0), W, W), 0.0);
    }

    #[test]
    fn win_loss_is_never_negative_and_symmetric() {
        assert_eq!(win_loss(Score::Cp(0), Score::Cp(150), W), 0.0); // improved
        assert_eq!(win_loss(Score::Cp(0), Score::Cp(-150), B), 0.0);
        assert!(close(
            win_loss(Score::Cp(0), Score::Cp(-300), W),
            win_loss(Score::Cp(0), Score::Cp(300), B)
        ));
        assert!(close(win_loss(Score::Cp(0), Score::Mate(-1), W), 50.0));
        assert!(close(win_loss(Score::Mate(2), Score::Mate(-1), W), 100.0));
    }

    #[test]
    fn move_accuracy_is_100_without_loss_and_drops_with_it() {
        assert_eq!(move_accuracy(Score::Cp(20), Score::Cp(20), W), 100.0);
        assert_eq!(move_accuracy(Score::Cp(0), Score::Cp(300), W), 100.0);
        assert_eq!(move_accuracy(Score::Cp(0), Score::Mate(0), W), 100.0); // gave mate
        let small = move_accuracy(Score::Cp(0), Score::Cp(-50), W);
        let big = move_accuracy(Score::Cp(0), Score::Cp(-500), W);
        assert!(small > big && small < 100.0 && big < 30.0, "{small} {big}");
        assert!(close(
            move_accuracy(Score::Cp(0), Score::Cp(-200), W),
            move_accuracy(Score::Cp(0), Score::Cp(200), B)
        ));
        let worst = move_accuracy(Score::Mate(1), Score::Mate(-1), W);
        assert!((0.0..=1.0).contains(&worst), "{worst}");
    }

    // ----- game accuracy -----

    #[test]
    fn perfect_game_is_near_100() {
        let wins = vec![50.0; 41];
        let (w, b) = game_accuracy(&wins, W);
        assert!(w.unwrap() > 99.0 && b.unwrap() > 99.0);
    }

    #[test]
    fn game_accuracy_needs_a_move() {
        assert_eq!(game_accuracy(&[], W), (None, None));
        assert_eq!(game_accuracy(&[50.0], W), (None, None));
        let (w, b) = game_accuracy(&[50.0, 50.0], W);
        assert!(w.is_some() && b.is_none());
        let (w, b) = game_accuracy(&[50.0, 50.0], B);
        assert!(w.is_none() && b.is_some());
    }

    #[test]
    fn one_blunder_hurts_more_than_a_plain_average() {
        // White's 3rd move (from position 4) throws the game away: 50% → 5%.
        let mut wins = vec![50.0; 5];
        wins.extend(vec![5.0; 56]);
        let (white, _) = game_accuracy(&wins, W);
        let white = white.unwrap();
        let plain_mean = (29.0 * 100.0 + lichess_move_accuracy(50.0, 5.0)) / 30.0;
        assert!(plain_mean > 96.0);
        assert!(white < plain_mean - 10.0, "got {white}");
    }

    // ----- judging by the evaluation -----

    #[test]
    fn loss_limits_are_exact() {
        // chess.com's published limits (expected points lost × 100).
        let cases = [
            (0.0, Best),
            (0.499, Best),
            (0.5, Excellent),
            (1.999, Excellent),
            (2.0, Okay),
            (4.999, Okay),
            (5.0, Inaccuracy),
            (9.999, Inaccuracy),
            (10.0, Mistake),
            (19.999, Mistake),
            (20.0, Blunder),
            (100.0, Blunder),
        ];
        for (loss, class) in cases {
            assert_eq!(by_loss(loss), class, "loss {loss}");
        }
    }

    #[test]
    fn mate_for_turns_to_the_colors_view() {
        assert_eq!(mate_for(Score::Mate(3), W), Some(3));
        assert_eq!(mate_for(Score::Mate(3), B), Some(-3));
        assert_eq!(mate_for(Score::Mate(-2), B), Some(2));
        assert_eq!(mate_for(Score::Cp(300), W), None);
    }

    #[test]
    fn centipawn_losses_for_white() {
        let j = |cp| judge(Score::Cp(0), Score::Cp(cp), W, false);
        assert_eq!(j(-2), Best); // ~0.2 points
        assert_eq!(j(-10), Excellent); // ~0.9
        assert_eq!(j(-30), Okay); // ~2.8
        assert_eq!(j(-60), Inaccuracy); // ~5.5
        assert_eq!(j(-150), Mistake); // ~13.5
        assert_eq!(j(-300), Blunder); // ~25
        assert_eq!(j(200), Best); // got better
    }

    #[test]
    fn centipawn_losses_for_black_are_mirrored() {
        let j = |cp| judge(Score::Cp(0), Score::Cp(cp), B, false);
        assert_eq!(j(10), Excellent);
        assert_eq!(j(150), Mistake);
        assert_eq!(j(400), Blunder);
        assert_eq!(j(-400), Best);
    }

    #[test]
    fn the_engines_own_move_is_always_best() {
        assert_eq!(judge(Score::Cp(0), Score::Cp(-500), W, true), Best);
        assert_eq!(judge(Score::Cp(0), Score::Mate(-3), W, true), Best);
    }

    #[test]
    fn in_a_lost_position_little_can_be_lost() {
        // −10 → −12 hardly changes a 2.5 % chance.
        assert_eq!(judge(Score::Cp(-1000), Score::Cp(-1200), W, false), Best);
    }

    #[test]
    fn keeping_a_forced_mate_is_judged_by_its_length() {
        // Best play shortens mate in 3 to mate in 2.
        assert_eq!(judge(Score::Mate(3), Score::Mate(2), W, false), Best);
        assert_eq!(judge(Score::Mate(3), Score::Mate(1), W, false), Best);
        assert_eq!(judge(Score::Mate(3), Score::Mate(3), W, false), Excellent);
        assert_eq!(judge(Score::Mate(3), Score::Mate(4), W, false), Excellent);
        assert_eq!(judge(Score::Mate(3), Score::Mate(5), W, false), Excellent);
        assert_eq!(judge(Score::Mate(3), Score::Mate(7), W, false), Excellent); // 5 longer
        assert_eq!(judge(Score::Mate(3), Score::Mate(8), W, false), Miss); // 6 longer
        assert_eq!(judge(Score::Mate(1), Score::Mate(7), W, false), Miss);
        // Black's mates are negative in White's view.
        assert_eq!(judge(Score::Mate(-3), Score::Mate(-2), B, false), Best);
        assert_eq!(judge(Score::Mate(-3), Score::Mate(-5), B, false), Excellent);
        assert_eq!(judge(Score::Mate(-3), Score::Mate(-9), B, false), Miss);
    }

    #[test]
    fn not_punishing_a_gift_is_a_miss() {
        // The opponent's last move took White from 50 % (0.00) to ~80 % (+4):
        // a gift of ~30 points. Giving most of it back is a Miss.
        let earlier = Some(Score::Cp(0));
        assert!(missed(earlier, Score::Cp(400), Score::Cp(50), W));
        // Same for Black (scores are from White's side).
        assert!(missed(
            Some(Score::Cp(0)),
            Score::Cp(-400),
            Score::Cp(-50),
            B
        ));
        // Keeping the gift (losing under 5 points) is fine.
        assert!(!missed(earlier, Score::Cp(400), Score::Cp(380), W));
        // A small gift (+1, ~9 points) isn't one worth calling out.
        assert!(!missed(earlier, Score::Cp(100), Score::Cp(-100), W));
        // No earlier position (first move of the game): never a Miss.
        assert!(!missed(None, Score::Cp(400), Score::Cp(50), W));
        // Gift exactly at the limit counts: 20 points.
        let at_limit = Score::Cp(cp_for_win(70.0));
        assert!(missed(earlier, at_limit, Score::Cp(0), W));
    }

    #[test]
    fn classify_marks_an_unpunished_gift_as_miss() {
        // +4 → +2: a Mistake-sized loss right after a gift (+4 → +0.5 would
        // be a Blunder, which stays a Blunder).
        let before = eval(Score::Cp(400), "d2d4");
        let after_eval = eval(Score::Cp(200), "e7e5");
        let class = classify_after(START, "e2e4", &before, &after_eval, Some(Score::Cp(0)));
        assert_eq!(class, Miss);
        // The engine's own move is never a Miss.
        let best = eval(Score::Cp(400), "e2e4");
        let class = classify_after(START, "e2e4", &best, &after_eval, Some(Score::Cp(0)));
        assert_eq!(class, Best);
    }

    #[test]
    fn letting_a_forced_mate_slip_counts_the_lost_chances() {
        // +5 is about 86 %, so 14 points lost.
        // Below 90 % the mate was thrown away: a Miss.
        assert_eq!(judge(Score::Mate(3), Score::Cp(500), W, false), Miss);
        assert_eq!(judge(Score::Mate(3), Score::Cp(0), W, false), Miss);
        assert_eq!(judge(Score::Mate(-3), Score::Cp(-500), B, false), Miss);
        // Still completely winning (97 % or more): Excellent.
        assert_eq!(judge(Score::Mate(3), Score::Cp(1500), W, false), Excellent);
        assert_eq!(judge(Score::Mate(3), Score::Cp(1000), W, false), Excellent);
        // In between (+9 is ~96.5 %): judged by the chances lost.
        assert_eq!(judge(Score::Mate(3), Score::Cp(900), W, false), Okay);
        // Walking into a mate is still a Blunder, not a Miss.
        assert_eq!(judge(Score::Mate(2), Score::Mate(-1), W, false), Blunder);
    }

    #[test]
    fn allowing_checkmate_next_move_is_always_a_blunder() {
        assert_eq!(judge(Score::Cp(-1400), Score::Mate(-1), W, false), Blunder);
        assert_eq!(judge(Score::Cp(1400), Score::Mate(1), B, false), Blunder);
        assert_eq!(judge(Score::Mate(2), Score::Mate(-1), W, false), Blunder);
    }

    #[test]
    fn allowing_a_forced_mate_that_could_be_avoided_is_a_blunder() {
        // From equal, getting mated throws the game away.
        assert_eq!(judge(Score::Cp(0), Score::Mate(-2), W, false), Blunder);
        // Even when already lost (decided 2026-12-04, unlike chess.com): losing
        // faster is worse, and the best move still avoided the mate.
        assert_eq!(judge(Score::Cp(-1500), Score::Mate(-8), W, false), Blunder);
        assert_eq!(judge(Score::Cp(-876), Score::Mate(-2), W, false), Blunder);
        assert_eq!(judge(Score::Cp(1500), Score::Mate(8), B, false), Blunder);
        // Had a mate, now gets mated.
        assert_eq!(judge(Score::Mate(3), Score::Mate(-5), W, false), Blunder);
        // Already getting mated: unchanged, judged by the chances (none left).
        assert_eq!(judge(Score::Mate(-5), Score::Mate(-2), W, false), Best);
    }

    #[test]
    fn a_real_game_move_that_allowed_mate_in_two_is_a_blunder() {
        // White had only b3 to stop ...Qe1+ Rd1 Qxd1# (the a4 bishop guards d1
        // and c2); 40.Rd2 allowed it. Stockfish 19 at depth 22.
        let before = "8/kpp1R2p/p5p1/3p4/b5P1/3PP2P/PP2q3/2KR4 w - - 0 40";
        let after = "8/kpp1R2p/p5p1/3p4/b5P1/3PP2P/PP1Rq3/2K5 b - - 1 40";
        let label = classify(
            before,
            after,
            "d1d2",
            &eval2(Score::Cp(-876), Score::Mate(-2), "b2b3"),
            &eval2(Score::Mate(-2), Score::Mate(-2), "e2e1"),
            None,
            Openings::shared().unwrap(),
        );
        assert_eq!(label, Some(Blunder));
    }

    #[test]
    fn already_getting_mated_loses_nothing_more() {
        assert_eq!(judge(Score::Mate(-4), Score::Mate(-3), W, false), Best);
        assert_eq!(judge(Score::Mate(-4), Score::Mate(-1), W, false), Best);
    }

    #[test]
    fn only_move_gap_limit_is_exact() {
        assert!(is_big_gap(70.0, 50.0));
        assert!(!is_big_gap(70.0, 50.001));
        assert!(is_big_gap(100.0, 0.0));
        assert!(!is_big_gap(50.0, 60.0));
    }

    // ----- exchanges -----

    #[test]
    fn taking_a_free_piece_wins_it() {
        let b = board("4k3/8/8/3n4/8/8/8/3QK3 w - - 0 1");
        assert_eq!(exchange_gain(&b, sq("d1"), sq("d5"), Role::Knight), 300);
    }

    #[test]
    fn queen_takes_knight_defended_by_pawn_loses() {
        let b = board("4k3/4p3/3n4/8/8/8/8/3QK3 w - - 0 1");
        assert_eq!(exchange_gain(&b, sq("d1"), sq("d6"), Role::Knight), -600);
    }

    #[test]
    fn pawn_takes_defended_knight_still_wins() {
        let b = board("4k3/4p3/3n4/4P3/8/8/8/4K3 w - - 0 1");
        assert_eq!(exchange_gain(&b, sq("e5"), sq("d6"), Role::Knight), 200);
    }

    #[test]
    fn rook_behind_rook_counts_as_an_attacker() {
        // Rd2xd5 Rxd5 Rd1xd5: White ends a knight up.
        let b = board("3rk3/8/8/3n4/8/8/3R4/3RK3 w - - 0 1");
        assert_eq!(exchange_gain(&b, sq("d2"), sq("d5"), Role::Knight), 300);
    }

    #[test]
    fn king_cannot_recapture_a_defended_piece() {
        let defended = board("4k3/5p2/8/6N1/2B5/8/8/4K3 w - - 0 1");
        assert_eq!(
            exchange_gain(&defended, sq("g5"), sq("f7"), Role::Pawn),
            100
        );
        let undefended = board("4k3/5p2/8/6N1/8/8/8/4K3 w - - 0 1");
        assert_eq!(
            exchange_gain(&undefended, sq("g5"), sq("f7"), Role::Pawn),
            -200
        );
    }

    #[test]
    fn equal_trade_nets_nothing() {
        // Bxc6 bxc6.
        let b = board("4k3/1p6/2n5/1B6/8/8/8/4K3 w - - 0 1");
        assert_eq!(exchange_gain(&b, sq("b5"), sq("c6"), Role::Knight), 0);
    }

    // ----- classify: special cases -----

    #[test]
    fn only_legal_move_is_forced() {
        let fen = "k7/8/8/8/8/8/1q6/K7 w - - 0 1";
        let e = eval(Score::Cp(-900), "a1b2");
        assert_eq!(run(fen, "a1b2", &e, &e), Forced);
    }

    #[test]
    fn book_move_is_theory() {
        let e = eval(Score::Cp(20), "e2e4");
        let fen_after = after(START, "e2e4");
        let class = classify(
            START,
            &fen_after,
            "e2e4",
            &e,
            &e,
            None,
            Openings::shared().unwrap(),
        );
        assert_eq!(class, Some(Theory));
    }

    #[test]
    fn giving_checkmate_is_best_whatever_the_evals_say() {
        let fools_mate = "rnbqkbnr/pppp1ppp/8/4p3/6P1/5P2/PPPPP2P/RNBQKBNR b KQkq g3 0 2";
        let e = eval(Score::Cp(0), "a7a6");
        assert_eq!(run(fools_mate, "d8h4", &e, &e), Best);
    }

    #[test]
    fn unreadable_or_mismatched_input_gives_none() {
        let e = eval(Score::Cp(0), "e2e4");
        let book = no_book();
        let e4 = after(START, "e2e4");
        assert_eq!(classify("garbage", &e4, "e2e4", &e, &e, None, &book), None);
        assert_eq!(
            classify(START, "garbage", "e2e4", &e, &e, None, &book),
            None
        );
        assert_eq!(classify(START, &e4, "e2e5", &e, &e, None, &book), None); // illegal
        assert_eq!(classify(START, &e4, "zz", &e, &e, None, &book), None);
        assert_eq!(classify(START, START, "e2e4", &e, &e, None, &book), None); // FENs don't match
        assert_eq!(classify(START, &e4, "d2d4", &e, &e, None, &book), None);
    }

    #[test]
    fn hanging_the_queen_is_a_blunder() {
        let fen = "6k1/2p2ppp/8/8/8/8/5PPP/3Q2K1 w - - 0 1";
        let before = eval(Score::Cp(100), "g2g3");
        let after_eval = eval(Score::Cp(-800), "c7d6");
        assert_eq!(run(fen, "d1d6", &before, &after_eval), Blunder);
    }

    // ----- classify: brilliant -----

    const GREEK_GIFT: &str = "r1bq1rk1/pppn1ppp/4p3/3pP3/1b1P4/2NB1N2/PPP2PPP/R2QK2R w KQ - 0 1";

    #[test]
    fn sound_bishop_sacrifice_is_brilliant() {
        let e = eval(Score::Cp(150), "d3h7");
        assert_eq!(run(GREEK_GIFT, "d3h7", &e, &e), Brilliant);
    }

    #[test]
    fn sacrifice_that_is_not_the_engines_choice_but_as_good_is_brilliant() {
        let before = eval(Score::Cp(150), "e1g1");
        let after_eval = eval(Score::Cp(150), "g8h7");
        assert_eq!(run(GREEK_GIFT, "d3h7", &before, &after_eval), Brilliant);
    }

    #[test]
    fn sacrifice_into_a_worse_position_is_not_brilliant() {
        let before = eval(Score::Cp(-300), "d3h7");
        assert_eq!(run(GREEK_GIFT, "d3h7", &before, &before), Best);
    }

    #[test]
    fn sacrifice_when_already_winning_is_still_brilliant() {
        // chess.com's brilliant moves include sacrifices at +10 and more.
        let e = eval(Score::Cp(900), "d3h7");
        assert_eq!(run(GREEK_GIFT, "d3h7", &e, &e), Brilliant);
        let e = eval(Score::Cp(1500), "d3h7");
        assert_eq!(run(GREEK_GIFT, "d3h7", &e, &e), Brilliant);
    }

    #[test]
    fn in_a_won_position_only_the_engines_sacrifice_is_brilliant() {
        // At +9 a sacrifice the engine didn't pick is just a good move: a win
        // that big leaves many moves that keep it.
        let before = eval(Score::Cp(900), "e1g1");
        let after_eval = eval(Score::Cp(900), "g8h7");
        assert_eq!(run(GREEK_GIFT, "d3h7", &before, &after_eval), Best);
        // Unless it forces mate.
        let mates = eval(Score::Mate(5), "g8h7");
        assert_eq!(run(GREEK_GIFT, "d3h7", &before, &mates), Brilliant);
    }

    #[test]
    fn nearly_best_sacrifice_is_brilliant() {
        // +1.5 -> +1.3 loses ~1.5 points: Excellent, so it still counts.
        let before = eval(Score::Cp(150), "e1g1");
        let after_eval = eval(Score::Cp(130), "g8h7");
        assert_eq!(run(GREEK_GIFT, "d3h7", &before, &after_eval), Brilliant);
    }

    #[test]
    fn sacrifice_that_gives_away_more_is_not_brilliant() {
        // +1.5 -> +1.1 loses ~3.4 points: only Good.
        let before = eval(Score::Cp(150), "e1g1");
        let after_eval = eval(Score::Cp(110), "g8h7");
        assert_eq!(run(GREEK_GIFT, "d3h7", &before, &after_eval), Okay);
    }

    /// Morphy's Opera Game (1858), before 16.Qb8+!! Nxb8 17.Rd8#.
    const OPERA_QB8: &str = "4kb1r/p2n1ppp/4q3/4p1B1/4P3/1Q6/PPP2PPP/2KR4 w k - 0 16";

    #[test]
    fn sacrifice_that_forces_mate_is_brilliant_even_when_already_winning() {
        let before = eval(Score::Mate(2), "b3b8");
        let after_eval = eval(Score::Mate(1), "d7b8");
        assert_eq!(run(OPERA_QB8, "b3b8", &before, &after_eval), Brilliant);
    }

    #[test]
    fn queen_sacrifice_when_crushing_is_brilliant() {
        // The engine's move, the queen given away, still +9 after it.
        let before = eval(Score::Cp(1200), "b3b8");
        let after_eval = eval(Score::Cp(900), "d7b8");
        assert_eq!(run(OPERA_QB8, "b3b8", &before, &after_eval), Brilliant);
    }

    #[test]
    fn unsound_sacrifice_is_judged_by_its_loss() {
        let before = eval(Score::Cp(150), "e1g1");
        let after_eval = eval(Score::Cp(-50), "g8h7"); // ~18 points lost
        assert_eq!(run(GREEK_GIFT, "d3h7", &before, &after_eval), Mistake);
    }

    #[test]
    fn queen_sacrifice_that_holds_is_brilliant() {
        let fen = "6k1/2p2ppp/8/8/8/8/5PPP/3Q2K1 w - - 0 1";
        let e = eval(Score::Cp(100), "d1d6");
        assert_eq!(run(fen, "d1d6", &e, &e), Brilliant);
    }

    #[test]
    fn equal_trade_is_not_brilliant() {
        let fen = "4k3/1p6/2n5/1B6/8/8/8/4K3 w - - 0 1";
        let e = eval(Score::Cp(0), "b5c6");
        assert_eq!(run(fen, "b5c6", &e, &e), Best);
    }

    #[test]
    fn pawn_gambit_is_not_brilliant() {
        let fen = "4k3/8/8/3p4/8/8/4P3/4K3 w - - 0 1";
        let e = eval(Score::Cp(0), "e2e4");
        assert_eq!(run(fen, "e2e4", &e, &e), Best);
    }

    #[test]
    fn promoting_into_a_capture_is_not_brilliant() {
        let fen = "r6k/4P3/8/8/8/8/8/4K3 w - - 0 1";
        let e = eval(Score::Cp(0), "e7e8q");
        assert_eq!(run(fen, "e7e8q", &e, &e), Best);
    }

    // ----- sacrifices the engine's line shows (realized_sacrifice) -----

    /// What `uci` from `fen` sacrifices along `pv` (the line after the move).
    fn realized(fen: &str, uci: &str, pv: &[&str]) -> Option<i32> {
        let prev = parse_fen(fen).unwrap();
        let mv = uci.parse::<UciMove>().unwrap().to_move(&prev).unwrap();
        let cur = prev.clone().play(mv).unwrap();
        let pv: Vec<String> = pv.iter().map(|m| m.to_string()).collect();
        realized_sacrifice(&prev, &cur, &pv)
    }

    /// White's knight on c3 is taken; White checks first, then takes back.
    const IN_BETWEEN: &str = "6k1/5pp1/7p/8/1b6/2N5/1P5P/3Q2K1 w - - 0 1";
    /// White's d5 bishop looks defended by e4, but that pawn is pinned.
    const PINNED_DEFENDER: &str = "4r1k1/5ppp/5n2/3B4/4P3/8/P4PPP/4K3 w - - 0 1";

    #[test]
    fn a_piece_given_after_the_first_exchange_counts() {
        // Greek gift: Bxh7+ Kxh7 Ng5+, a bishop for a pawn.
        let pv = ["g8h7", "f3g5", "h7g8", "d1h5"];
        assert_eq!(realized(GREEK_GIFT, "d3h7", &pv), Some(200));
        // A knight left to a rook.
        let pv = ["a8a2", "g2f3", "a2a1", "f3e4"];
        assert_eq!(
            realized("r5k1/8/8/8/8/8/N7/7K w - - 0 1", "h1g2", &pv),
            Some(300)
        );
    }

    #[test]
    fn a_sacrifice_that_ends_in_mate_counts_at_once() {
        // Opera Game, 16. Qb8+ Nxb8 17. Rd8#: the whole queen (b8 was empty).
        let game = crate::golden::fixture_game("opera");
        let ply = game.plies.iter().find(|p| p.san == "Qb8+").unwrap();
        assert_eq!(
            realized(&ply.fen_before, &ply.uci, &["d7b8", "d1d8"]),
            Some(900)
        );
    }

    #[test]
    fn a_piece_the_defender_cannot_take_back_counts() {
        // Nxd5 can't be answered by exd5 (pinned): the bishop is really gone.
        let pv = ["f6d5", "e1d2", "d5f6", "d2e3"];
        assert_eq!(realized(PINNED_DEFENDER, "a2a3", &pv), Some(300));
    }

    #[test]
    fn a_piece_taken_back_at_once_was_a_trade() {
        let pv = ["b4c3", "b2c3", "g8h7", "d1d3"];
        assert_eq!(realized(IN_BETWEEN, "h2h3", &pv), Some(0));
    }

    #[test]
    fn material_won_back_later_still_counts_as_given() {
        // Like chess.com's pseudo-sacrifices: Bxc3 Qd8+ (a check first) Kh7
        // bxc3 gets the knight back, but only after the first exchange.
        let pv = ["b4c3", "d1d8", "g8h7", "b2c3"];
        assert_eq!(realized(IN_BETWEEN, "h2h3", &pv), Some(300));
    }

    #[test]
    fn pawns_alone_are_no_piece_sacrifice() {
        // Two pawns given (200 in material) but no piece.
        let pv = ["a8a2", "h1g1", "a2b2", "g1h1"];
        assert_eq!(
            realized("r5k1/8/8/8/8/8/PP6/6K1 w - - 0 1", "g1h1", &pv),
            Some(0)
        );
    }

    #[test]
    fn a_later_sacrifice_belongs_to_the_later_move() {
        // A quiet move, then Bxh7+ at ply two: not this move's sacrifice.
        let pv = ["a7a6", "d3h7", "g8h7", "f3g5"];
        assert_eq!(realized(GREEK_GIFT, "a2a3", &pv), Some(0));
    }

    #[test]
    fn a_line_too_short_or_broken_is_unknown() {
        assert_eq!(realized(GREEK_GIFT, "d3h7", &["g8h7"]), None);
        assert_eq!(realized(GREEK_GIFT, "d3h7", &[]), None);
        // f3g6 is no knight move: the line stops there.
        assert_eq!(
            realized(GREEK_GIFT, "d3h7", &["g8h7", "f3g6", "h7g8", "d1h5"]),
            None
        );
        assert_eq!(realized(GREEK_GIFT, "d3h7", &["g8h7", "nonsense"]), None);
    }

    #[test]
    fn only_the_first_two_plies_are_read() {
        // Material given back at ply 3 doesn't undo the sacrifice.
        let pv = ["a8a2", "g2f3", "a2a1", "f3e4", "a1a2", "e4d3"];
        assert_eq!(
            realized("r5k1/8/8/8/8/8/N7/7K w - - 0 1", "h1g2", &pv),
            Some(300)
        );
        // Material lost only at ply 3 isn't counted either.
        let pv = ["g8h8", "g2f3", "a8a2", "f3e3"];
        assert_eq!(
            realized("r5k1/8/8/8/8/8/N7/7K w - - 0 1", "h1g2", &pv),
            Some(0)
        );
    }

    #[test]
    fn sacrifices_count_the_same_for_black() {
        // The knight example, colours swapped.
        let pv = ["a1a7", "g7f6", "a7a8", "f6e5"];
        assert_eq!(
            realized("7k/n7/8/8/8/8/8/R5K1 b - - 0 1", "h8g7", &pv),
            Some(300)
        );
    }

    // ----- classify: sacrifices only the engine's line shows -----

    #[test]
    fn a_sacrifice_only_the_engines_line_shows_is_brilliant() {
        let mut after_eval = eval(Score::Cp(150), "f6d5");
        after_eval.pv = ["f6d5", "e1d2", "d5f6", "d2e3"].map(String::from).to_vec();
        let before = eval(Score::Cp(150), "a2a3");
        assert_eq!(
            run(PINNED_DEFENDER, "a2a3", &before, &after_eval),
            Brilliant
        );
        // Without the line, the static check alone sees no sacrifice.
        let plain = eval(Score::Cp(150), "f6d5");
        assert_eq!(run(PINNED_DEFENDER, "a2a3", &before, &plain), Best);
    }

    /// The engine's line after a move, as a `PositionEval`.
    fn with_line(score: Score, pv: &[&str]) -> PositionEval {
        let mut e = eval(score, pv.first().copied().unwrap_or(""));
        e.pv = pv.iter().map(|m| m.to_string()).collect();
        e
    }

    /// A real game (Lichess, 2026): 17. c4 leaves the queen on c7 to the rook,
    /// but attacks Black's queen: Rxc7 cxb5 is just a queen trade.
    const QUEEN_TRADE: &str = "5b1r/2Qr1k1p/p2p1pp1/1q6/8/2P5/PPP2PPP/R1B2RK1 w - - 1 17";

    #[test]
    fn a_piece_taken_and_won_straight_back_is_no_sacrifice() {
        let prev = parse_fen(QUEEN_TRADE).unwrap();
        let mv = "c3c4".parse::<UciMove>().unwrap().to_move(&prev).unwrap();
        let cur = prev.clone().play(mv).unwrap();
        assert_eq!(sacrificed(&cur, &mv), 900); // one move ahead it looks like a queen
        let before = eval2(Score::Cp(150), Score::Cp(-200), "c3c4");
        let after_eval = with_line(Score::Cp(150), &["d7c7", "c4b5", "a6b5", "c2c3"]);
        assert_eq!(run(QUEEN_TRADE, "c3c4", &before, &after_eval), Critical);
    }

    #[test]
    fn an_offer_the_opponent_declines_still_counts() {
        // Bxh7+ Kh8: the bishop isn't taken, because taking it loses.
        let before = eval(Score::Cp(150), "d3h7");
        let after_eval = with_line(Score::Cp(150), &["g8h8", "f3g5", "g7g6", "d1g4"]);
        assert_eq!(run(GREEK_GIFT, "d3h7", &before, &after_eval), Brilliant);
    }

    #[test]
    fn a_taken_offer_with_too_short_a_line_falls_back_to_the_offer() {
        let before = eval(Score::Cp(150), "d3h7");
        let after_eval = with_line(Score::Cp(150), &["g8h7"]);
        assert_eq!(run(GREEK_GIFT, "d3h7", &before, &after_eval), Brilliant);
    }

    #[test]
    fn giving_up_pawns_is_never_brilliant() {
        let mut after_eval = eval(Score::Cp(150), "a8a2");
        after_eval.pv = ["a8a2", "h1g1", "a2b2", "g1h1"].map(String::from).to_vec();
        let before = eval(Score::Cp(150), "g1h1");
        let fen = "r5k1/8/8/8/8/8/PP6/6K1 w - - 0 1";
        assert_eq!(run(fen, "g1h1", &before, &after_eval), Best);
    }

    #[test]
    fn sacrificed_counts_what_the_move_won() {
        let pos = |fen: &str, uci: &str| {
            let prev = parse_fen(fen).unwrap();
            let mv = uci.parse::<UciMove>().unwrap().to_move(&prev).unwrap();
            (prev.play(mv).unwrap(), mv)
        };
        let (cur, mv) = pos(GREEK_GIFT, "d3h7");
        assert_eq!(sacrificed(&cur, &mv), 200); // bishop for a pawn
        let (cur, mv) = pos("4k3/1p6/2n5/1B6/8/8/8/4K3 w - - 0 1", "b5c6");
        assert_eq!(sacrificed(&cur, &mv), 0);
        let (cur, mv) = pos("r6k/4P3/8/8/8/8/8/4K3 w - - 0 1", "e7e8q");
        assert_eq!(sacrificed(&cur, &mv), 100);
        let (cur, mv) = pos("4k3/8/8/3q4/4P3/8/8/4K3 w - - 0 1", "e4d5");
        assert!(sacrificed(&cur, &mv) < 0); // won a queen
    }

    // ----- classify: only good move ("Genial") -----

    #[test]
    fn engine_move_far_ahead_of_the_rest_is_critical() {
        let fen = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
        let before = eval2(Score::Cp(0), Score::Cp(-300), "e2e3");
        let after_eval = eval(Score::Cp(0), "e8e7");
        assert_eq!(run(fen, "e2e3", &before, &after_eval), Critical);
    }

    #[test]
    fn small_gap_to_the_second_move_is_just_best() {
        let fen = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
        let before = eval2(Score::Cp(0), Score::Cp(-200), "e2e3");
        let after_eval = eval(Score::Cp(0), "e8e7");
        assert_eq!(run(fen, "e2e3", &before, &after_eval), Best);
    }

    #[test]
    fn no_second_line_means_no_critical() {
        let fen = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
        let e = eval(Score::Cp(0), "e2e3");
        assert_eq!(run(fen, "e2e3", &e, &e), Best);
    }

    #[test]
    fn critical_needs_the_engines_own_move() {
        let fen = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
        let before = eval2(Score::Cp(0), Score::Cp(-300), "e2e4");
        let after_eval = eval(Score::Cp(0), "e8e7");
        assert_eq!(run(fen, "e2e3", &before, &after_eval), Best);
    }

    #[test]
    fn taking_free_material_is_never_critical() {
        let fen = "4k3/8/8/3q4/4P3/8/8/4K3 w - - 0 1";
        let before = eval2(Score::Cp(800), Score::Cp(-200), "e4d5");
        let after_eval = eval(Score::Cp(800), "e8e7");
        assert_eq!(run(fen, "e4d5", &before, &after_eval), Best);
    }

    #[test]
    fn an_even_trade_is_never_critical() {
        // Bxc6 bxc6 nets nothing (exchange gain exactly 0): a natural recapture
        // race, not a hard-to-find only move, however big the gap.
        let fen = "4k3/1p6/2n5/1B6/8/8/8/4K3 w - - 0 1";
        let before = eval2(Score::Cp(0), Score::Cp(-300), "b5c6");
        let after_eval = eval(Score::Cp(0), "b7c6");
        assert_eq!(run(fen, "b5c6", &before, &after_eval), Best);
    }

    #[test]
    fn critical_works_for_black() {
        let fen = "4k3/4p3/8/8/8/8/8/4K3 b - - 0 1";
        let before = eval2(Score::Cp(0), Score::Cp(300), "e7e6");
        let after_eval = eval(Score::Cp(0), "e1e2");
        assert_eq!(run(fen, "e7e6", &before, &after_eval), Critical);
    }

    #[test]
    fn brilliant_wins_over_critical() {
        let before = eval2(Score::Cp(150), Score::Cp(-200), "d3h7");
        let after_eval = eval(Score::Cp(150), "g8h7");
        assert_eq!(run(GREEK_GIFT, "d3h7", &before, &after_eval), Brilliant);
    }

    // ---------- decisions of 2026-12-03 ----------

    const QUIET_BEFORE: &str = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
    const QUIET_AFTER: &str = "4k3/8/8/8/8/4P3/8/4K3 b - - 0 1";

    fn quiet(before: i32, after: i32, earlier: i32) -> Option<Classification> {
        classify(
            QUIET_BEFORE,
            QUIET_AFTER,
            "e2e3",
            &eval(Score::Cp(before), "a1a2"),
            &eval(Score::Cp(after), "e1d1"),
            Some(Score::Cp(earlier)),
            Openings::shared().unwrap(),
        )
    }

    #[test]
    fn a_blunder_after_a_gift_stays_a_blunder() {
        // The opponent handed over a big chance (-3 → +3), then this move
        // throws away six pawns: that is a Blunder first of all.
        assert_eq!(quiet(300, -300, -300), Some(Blunder));
        // Giving back only part of the gift is still a Miss.
        assert_eq!(quiet(300, 150, -300), Some(Miss));
    }

    #[test]
    fn book_needs_the_same_side_to_move() {
        let book = Openings::shared().unwrap();
        let after_e4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
        assert_eq!(book.name(after_e4), Some("King's Pawn Game"));
        // Same board, but White to move: not a position from the book.
        let wrong_turn = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 1";
        assert_eq!(book.name(wrong_turn), None);
    }
}

/// Sweeps that pin every tuning limit to the centipawn: each line lists the
/// label for every eval step, merged into runs ("best 0..5 excellent 6..21").
/// Moving any limit moves a run border, so the golden fails.
#[cfg(test)]
mod golden_tests {
    use super::*;
    use crate::golden::check;
    use Score::{Cp, Mate};

    /// A quiet pawn move for each side, far from any opening book.
    const WHITE_QUIET: (&str, &str, &str) = (
        "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1",
        "4k3/8/8/8/8/4P3/8/4K3 b - - 0 1",
        "e2e3",
    );
    const BLACK_QUIET: (&str, &str, &str) = (
        "4k3/4p3/8/8/8/8/8/4K3 b - - 0 1",
        "4k3/8/4p3/8/8/8/8/4K3 w - - 0 2",
        "e7e6",
    );
    /// Opera Game 13. Rxd7: a real rook sacrifice.
    const ROOK_SAC: (&str, &str, &str) = (
        "3rkb1r/p2nqppp/5n2/1B2p1B1/4P3/1Q6/PPP2PPP/2KR3R w k - 3 13",
        "3rkb1r/p2Rqppp/5n2/1B2p1B1/4P3/1Q6/PPP2PPP/2K4R b k - 0 13",
        "d1d7",
    );

    fn eval(score: Score, second: Option<Score>, best: &str) -> PositionEval {
        PositionEval {
            score,
            second,
            best_move: best.to_string(),
            pv: Vec::new(),
        }
    }

    fn label(c: Option<Classification>) -> String {
        c.map_or("none".into(), |c| format!("{c:?}").to_lowercase())
    }

    /// "a 0..5 b 6..9": consecutive x with the same label merged.
    fn runs(items: impl IntoIterator<Item = (i32, String)>) -> String {
        let mut out: Vec<(String, i32, i32)> = Vec::new();
        for (x, l) in items {
            match out.last_mut() {
                Some((last, _, end)) if *last == l => *end = x,
                _ => out.push((l, x, x)),
            }
        }
        out.iter()
            .map(|(l, a, b)| format!("{l} {a}..{b}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// White's point of view: positive loss = worse for the mover.
    fn worse(base: i32, loss: i32, mover: Color) -> i32 {
        if mover == Color::White {
            base - loss
        } else {
            base + loss
        }
    }

    #[test]
    fn golden_label_borders() {
        let openings = Openings::shared().unwrap();
        let parts = [
            loss_borders(openings),
            miss_borders(openings),
            critical_borders(openings),
            sacrifice_borders(openings),
            sacrifice_no_loss_borders(openings),
            miss_gift_borders(openings),
            mate_borders(openings),
            mate_pair_borders(openings),
        ];
        check("classify_borders.txt", &parts.concat());
    }

    /// Loss sweeps: engine's move or not, for both sides, from many evals.
    fn loss_borders(openings: &Openings) -> String {
        let mut out = String::new();
        for (side, (fb, fa, uci), mover) in [
            ("white", WHITE_QUIET, Color::White),
            ("black", BLACK_QUIET, Color::Black),
        ] {
            for engine_move in [true, false] {
                let best = if engine_move { uci } else { "a1a2" };
                for base in [-900, -500, -200, -50, 0, 50, 200, 500, 900] {
                    let base = if mover == Color::White { base } else { -base };
                    let line = runs((0..=900).map(|loss| {
                        let after = eval(Cp(worse(base, loss, mover)), None, "e1d1");
                        let before = eval(Cp(base), None, best);
                        let c = classify(fb, fa, uci, &before, &after, None, openings);
                        (loss, label(c))
                    }));
                    out += &format!("loss {side} engine={engine_move} base={base}: {line}\n");
                }
            }
        }
        out
    }

    /// Miss: an earlier eval (before the opponent's move) that was better.
    fn miss_borders(openings: &Openings) -> String {
        let mut out = String::new();
        for earlier in [
            None,
            Some(-300),
            Some(0),
            Some(150),
            Some(300),
            Some(600),
            Some(1200),
        ] {
            for base in [-200, 0, 100, 300, 600, 1200] {
                let line = runs((0..=900).map(|loss| {
                    let before = eval(Cp(base), None, "a1a2");
                    let after = eval(Cp(base - loss), None, "e1d1");
                    let (fb, fa, uci) = WHITE_QUIET;
                    let c = classify(fb, fa, uci, &before, &after, earlier.map(Cp), openings);
                    (loss, label(c))
                }));
                out += &format!("miss earlier={earlier:?} base={base}: {line}\n");
            }
        }
        out
    }

    /// Only move (Critical): how far below the best the second line is.
    fn critical_borders(openings: &Openings) -> String {
        let mut out = String::new();
        for base in [-600, -300, 0, 100, 300, 600, 900] {
            let line = runs((0..=1200).map(|gap| {
                let (fb, fa, uci) = WHITE_QUIET;
                let before = eval(Cp(base), Some(Cp(base - gap)), uci);
                let after = eval(Cp(base), None, "e1d1");
                (
                    gap,
                    label(classify(fb, fa, uci, &before, &after, None, openings)),
                )
            }));
            out += &format!("critical base={base}: {line}\n");
        }
        out
    }

    /// Brilliant: a real sacrifice, from many evals.
    fn sacrifice_borders(openings: &Openings) -> String {
        let mut out = String::new();
        for engine_move in [true, false] {
            let (fb, fa, uci) = ROOK_SAC;
            let best = if engine_move { uci } else { "b3b7" };
            for base in [-300, 0, 200, 400, 700, 1000, 1500, 3000] {
                let line = runs((0..=900).map(|loss| {
                    let before = eval(Cp(base), None, best);
                    let after = eval(Cp(base - loss), None, "d8d7");
                    (
                        loss,
                        label(classify(fb, fa, uci, &before, &after, None, openings)),
                    )
                }));
                out += &format!("sacrifice engine={engine_move} base={base}: {line}\n");
            }
        }
        out
    }

    /// Brilliant needs "not already winning" unless it's the engine's move:
    /// sweep the eval before the sacrifice.
    fn sacrifice_no_loss_borders(openings: &Openings) -> String {
        let mut out = String::new();
        for engine_move in [true, false] {
            let (fb, fa, uci) = ROOK_SAC;
            let best = if engine_move { uci } else { "b3b7" };
            let line = runs((-500..=2500).map(|base| {
                let before = eval(Cp(base), None, best);
                let after = eval(Cp(base), None, "d8d7");
                (
                    base,
                    label(classify(fb, fa, uci, &before, &after, None, openings)),
                )
            }));
            out += &format!("sacrifice no-loss engine={engine_move}: {line}\n");
        }
        out
    }

    /// Miss: sweep how good the position was before the opponent's move.
    /// The Miss gift limit, to a hundredth of a percent: every whole-centipawn
    /// pair whose gift lands just above or just below it.
    #[test]
    fn miss_gift_border_is_exact() {
        let openings = Openings::shared().unwrap();
        let (fb, fa, uci) = WHITE_QUIET;
        let (mut above, mut below) = (0, 0);
        for base in -400..=400 {
            for drop in 1..=1200 {
                let earlier = base - drop;
                let gift = mover_win(Cp(base), Color::White, Color::White)
                    - mover_win(Cp(earlier), Color::White, Color::Black);
                let near_above = (20.0..20.005).contains(&gift);
                let near_below = (19.995..20.0).contains(&gift);
                if !near_above && !near_below {
                    continue;
                }
                // Gives back a mistake's worth: Miss only if the gift counts.
                let before = eval(Cp(base), None, "a1a2");
                let after = eval(Cp(base - 150), None, "e1d1");
                let c = classify(fb, fa, uci, &before, &after, Some(Cp(earlier)), openings);
                let label = c;
                if near_above {
                    above += 1;
                    assert_eq!(
                        label,
                        Some(Classification::Miss),
                        "gift {gift} base {base} earlier {earlier}"
                    );
                } else {
                    below += 1;
                    assert_ne!(
                        label,
                        Some(Classification::Miss),
                        "gift {gift} base {base} earlier {earlier}"
                    );
                }
            }
        }
        assert!(
            above > 0 && below > 0,
            "no pairs near the limit: {above} / {below}"
        );
    }

    fn miss_gift_borders(openings: &Openings) -> String {
        let mut out = String::new();
        for (side, (fb, fa, uci), mover) in [
            ("white", WHITE_QUIET, Color::White),
            ("black", BLACK_QUIET, Color::Black),
        ] {
            for base in [-300, 0, 300, 800] {
                for loss in [0, 30, 60, 100, 250, 600] {
                    let base = if mover == Color::White { base } else { -base };
                    let line = runs((0..=2000).map(|gift| {
                        let earlier = worse(base, gift, mover);
                        let before = eval(Cp(base), None, "a1a2");
                        let after = eval(Cp(worse(base, loss, mover)), None, "e1d1");
                        let c = classify(fb, fa, uci, &before, &after, Some(Cp(earlier)), openings);
                        (gift, label(c))
                    }));
                    out += &format!("miss gift {side} base={base} loss={loss}: {line}\n");
                }
            }
        }
        out
    }

    /// A forced mate kept, delayed or let go, for both sides.
    fn mate_borders(openings: &Openings) -> String {
        let mut out = String::new();
        for (side, (fb, fa, uci), sign) in [("white", WHITE_QUIET, 1), ("black", BLACK_QUIET, -1)] {
            for engine_move in [true, false] {
                let best = if engine_move { uci } else { "a1a2" };
                for b in 1..=10 {
                    let before = eval(Mate(sign * b), None, best);
                    let kept = runs((1..=30).map(|a| {
                        let after = eval(Mate(sign * a), None, "e1d1");
                        (
                            a,
                            label(classify(fb, fa, uci, &before, &after, None, openings)),
                        )
                    }));
                    let let_go = runs((-3000..=3000).map(|cp| {
                        let after = eval(Cp(sign * cp), None, "e1d1");
                        (
                            cp,
                            label(classify(fb, fa, uci, &before, &after, None, openings)),
                        )
                    }));
                    let mated = runs((1..=10).map(|a| {
                        let after = eval(Mate(-sign * a), None, "e1d1");
                        (
                            a,
                            label(classify(fb, fa, uci, &before, &after, None, openings)),
                        )
                    }));
                    out += &format!(
                        "mate {side} engine={engine_move} in {b}: kept[{kept}] let_go[{let_go}] now_mated[{mated}]\n"
                    );
                }
            }
        }
        out
    }

    /// Mates: every pair of mate / cp evals around a move.
    fn mate_pair_borders(openings: &Openings) -> String {
        let mut out = String::new();
        let scores = [
            Mate(1),
            Mate(2),
            Mate(5),
            Mate(12),
            Mate(-1),
            Mate(-3),
            Mate(-9),
            Cp(3000),
            Cp(800),
            Cp(250),
            Cp(0),
            Cp(-250),
            Cp(-800),
            Cp(-3000),
        ];
        for earlier in [None, Some(Mate(3)), Some(Cp(500))] {
            for before in scores {
                for after in scores {
                    let (fb, fa, uci) = WHITE_QUIET;
                    for best in [uci, "a1a2"] {
                        let c = classify(
                            fb,
                            fa,
                            uci,
                            &eval(before, None, best),
                            &eval(after, None, "e1d1"),
                            earlier,
                            openings,
                        );
                        out += &format!(
                            "mate earlier={earlier:?} {before:?} -> {after:?} engine={}: {}\n",
                            best == uci,
                            label(c)
                        );
                    }
                }
            }
        }
        out
    }

    /// Famous sacrifices in classic games: each famous move's label with why
    /// (engine's move?, winning chances, sacrifice seen statically / along the
    /// engine's line), and every move labelled Brilliant, famous or not, so a
    /// false brilliant shows up here too.
    #[test]
    fn golden_classic_sacrifices() {
        use crate::golden::{CLASSICS, fixture_evals, fixture_game};
        let openings = Openings::shared().unwrap();
        let mut out = String::new();
        for (name, famous) in CLASSICS {
            let game = fixture_game(name);
            let evals = fixture_evals(name);
            let mut brilliants = 0;
            out += &format!("{name}\n");
            for (i, ply) in game.plies.iter().enumerate() {
                let (before, after) = (&evals[i].0, &evals[i + 1].0);
                let earlier = i.checked_sub(1).map(|e| evals[e].0.score);
                let label = classify(
                    &ply.fen_before,
                    &ply.fen_after,
                    &ply.uci,
                    before,
                    after,
                    earlier,
                    openings,
                );
                let fields: Vec<&str> = ply.fen_before.split(' ').collect();
                let dots = if fields[1] == "w" { "." } else { "..." };
                let san = format!("{}{dots} {}", fields[5], ply.san);
                let is_famous = famous.contains(&san.as_str());
                brilliants += usize::from(label == Some(Classification::Brilliant));
                if !is_famous && label != Some(Classification::Brilliant) {
                    continue;
                }
                let prev = parse_fen(&ply.fen_before).unwrap();
                let cur = parse_fen(&ply.fen_after).unwrap();
                let played = ply.uci.parse::<UciMove>().unwrap().to_move(&prev).unwrap();
                let mover = prev.turn();
                out += &format!(
                    "  {} {san}: {label:?} engine_move={} win {:.1} (second {}) -> {:.1} static={} line={}\n",
                    if is_famous { "famous" } else { "OTHER " },
                    ply.uci == before.best_move,
                    mover_win(before.score, mover, mover),
                    before
                        .second
                        .map_or("-".into(), |s| format!("{:.1}", mover_win(s, mover, mover))),
                    mover_win(after.score, mover, !mover),
                    sacrificed(&cur, &played),
                    realized_sacrifice(&prev, &cur, &after.pv)
                        .map_or("-".into(), |v| v.to_string()),
                );
            }
            out += &format!("  brilliants: {brilliants} in {} moves\n", game.plies.len());
        }
        check("classic_sacrifices.txt", &out);
    }

    /// Dev tool, not a check: analyses every game in `BRILLIANT_PGN` with
    /// Stockfish (depth 20, one thread per game: the same result every run)
    /// and lists every move labelled Brilliant with what made it one, plus how
    /// many would stay under stricter readings of "already winning".
    /// `BRILLIANT_PGN=games.pgn cargo test --release brilliant_report -- --ignored --nocapture`
    #[test]
    #[ignore = "dev tool: needs Stockfish and BRILLIANT_PGN"]
    fn brilliant_report() {
        use crate::engine::{self, Limit};
        use std::sync::Mutex;
        let path = std::env::var("BRILLIANT_PGN").expect("set BRILLIANT_PGN");
        let games = crate::game::parse_pgn(&std::fs::read_to_string(path).unwrap()).unwrap();
        let fens: Vec<Vec<String>> = games.iter().map(crate::golden::fens).collect();
        let evals: Vec<Mutex<Vec<PositionEval>>> = games.iter().map(|_| Mutex::default()).collect();
        let next = Mutex::new(0);
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get());
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    let mut sf = engine::start_analysis_engine("stockfish", 1, 64).unwrap();
                    loop {
                        let g = {
                            let mut n = next.lock().unwrap();
                            *n += 1;
                            *n - 1
                        };
                        let Some(game_fens) = fens.get(g) else { break };
                        let mut done = Vec::new();
                        for fen in game_fens {
                            sf.new_search().unwrap();
                            done.push(sf.analyse(fen, Limit::Depth(20)).unwrap().into_eval(fen));
                        }
                        *evals[g].lock().unwrap() = done;
                    }
                });
            }
        });
        let openings = Openings::shared().unwrap();
        let (mut moves, mut found, mut by_line, mut strict, mut second_rule) = (0, 0, 0, 0, 0);
        for (g, game) in games.iter().enumerate() {
            let evals = evals[g].lock().unwrap();
            for (i, ply) in game.plies.iter().enumerate() {
                moves += 1;
                let (before, after) = (&evals[i], &evals[i + 1]);
                let earlier = i.checked_sub(1).map(|e| evals[e].score);
                let label = classify(
                    &ply.fen_before,
                    &ply.fen_after,
                    &ply.uci,
                    before,
                    after,
                    earlier,
                    openings,
                );
                if label != Some(Classification::Brilliant) {
                    continue;
                }
                let prev = parse_fen(&ply.fen_before).unwrap();
                let cur = parse_fen(&ply.fen_after).unwrap();
                let played = ply.uci.parse::<UciMove>().unwrap().to_move(&prev).unwrap();
                let mover = prev.turn();
                let (stat, line) = (
                    sacrificed(&cur, &played),
                    realized_sacrifice(&prev, &cur, &after.pv)
                        .map_or("-".into(), |v| v.to_string()),
                );
                let win_before = mover_win(before.score, mover, mover);
                let second = before.second.map(|s| mover_win(s, mover, mover));
                found += 1;
                by_line += usize::from(stat < BRILLIANT_MIN_SACRIFICE);
                strict += usize::from(win_before < ALREADY_WINNING);
                second_rule += usize::from(second.is_none_or(|w| w < ALREADY_WINNING));
                let fields: Vec<&str> = ply.fen_before.split(' ').collect();
                let dots = if fields[1] == "w" { "." } else { "..." };
                println!(
                    "game {g:>2} {}{dots} {:<7} static={stat:<4} line={line:<4} win {win_before:5.1} -> {:5.1} second={} engine={} pv={}  {}",
                    fields[5],
                    ply.san,
                    mover_win(after.score, mover, !mover),
                    second.map_or("-".into(), |w| format!("{w:.1}")),
                    ply.uci == before.best_move,
                    after
                        .pv
                        .iter()
                        .take(4)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(" "),
                    ply.fen_before,
                );
            }
        }
        println!(
            "\n{moves} moves, {found} brilliant ({:.2} per 1000); only by the line: {by_line}; \
             strict (before < 95): {strict}; second-best < 95: {second_rule}",
            1000.0 * found as f64 / moves.max(1) as f64
        );
    }

    #[test]
    fn golden_accuracy_numbers() {
        // 9 decimals: any rule change shows, but not the last-bit rounding of
        // exp()/ln(), which differs between Linux, Windows and macOS.
        let n = |x: f64| format!("{x:.9}");
        let opt = |x: Option<f64>| x.map_or("None".to_string(), n);
        let mut out = String::new();
        for cp in (-1500..=1500)
            .step_by(25)
            .chain([i32::MIN / 2, i32::MAX / 2])
        {
            out += &format!(
                "win_percent cp={cp} white={} black={}\n",
                n(win_percent(Cp(cp), true)),
                n(win_percent(Cp(cp), false))
            );
        }
        for m in [1, 2, 10, -1, -10, 0] {
            out += &format!("win_percent mate={m} {}\n", n(win_percent(Mate(m), true)));
        }
        for base in [-400, 0, 400] {
            for loss in (0..=1000).step_by(10) {
                for mover in [Color::White, Color::Black] {
                    let after = worse(base, loss, mover);
                    out += &format!(
                        "move_accuracy {mover:?} {base} -> {after}: {}\n",
                        n(move_accuracy(Cp(base), Cp(after), mover))
                    );
                }
            }
        }
        let series: [&[f64]; 6] = [
            &[],
            &[50.0],
            &[50.0, 60.0],
            &[50.0, 52.0, 48.0, 90.0, 10.0, 55.0, 55.0],
            &[
                99.0, 1.0, 99.0, 1.0, 99.0, 1.0, 99.0, 1.0, 99.0, 1.0, 99.0, 1.0, 50.0,
            ],
            &[
                50.0, 50.0, 50.0, 50.0, 50.0, 50.0, 50.0, 50.0, 50.0, 50.0, 50.0, 50.0,
            ],
        ];
        for wins in series {
            for first in [Color::White, Color::Black] {
                let (white, black) = game_accuracy(wins, first);
                out += &format!(
                    "game_accuracy {first:?} {wins:?}: ({}, {})\n",
                    opt(white),
                    opt(black)
                );
            }
        }
        check("accuracy_numbers.txt", &out);
    }
}
