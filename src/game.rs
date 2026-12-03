//! Turns PGN text into games: players, result and every move with the
//! position (FEN) before and after it, ready to send to the engine.

use std::error::Error;
use std::io;
use std::ops::ControlFlow;

use pgn_reader::{RawTag, Reader, SanPlus, Visitor};
use serde::Serialize;
use shakmaty::fen::Fen;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, EnPassantMode, Position};

pub type BoxError = Box<dyn Error + Send + Sync>;

/// One half-move (ply) of a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Ply {
    /// Standard Algebraic Notation, as written in the PGN: "Nf3+".
    pub san: String,
    /// The same move in UCI notation, as engines write it: "g1f3".
    pub uci: String,
    pub fen_before: String,
    pub fen_after: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Game {
    pub white: String,
    pub black: String,
    /// "1-0", "0-1", "1/2-1/2" or "*".
    pub result: String,
    pub plies: Vec<Ply>,
}

/// Reads every game in a PGN text. Broken games and variants (Chess960…) are
/// skipped so one bad game never hides the rest; fails only if none is usable.
pub fn parse_pgn(pgn: &str) -> Result<Vec<Game>, BoxError> {
    let mut reader = Reader::new(io::Cursor::new(pgn.as_bytes()));
    let mut games = Vec::new();
    let mut first_error = None;
    while let Some(game) = reader.read_game(&mut GameBuilder)? {
        match game {
            // Stray text ("A", a lone header) parses as a game without moves: skip it.
            Ok(game) if game.plies.is_empty() => {}
            Ok(game) => games.push(game),
            Err(err) => {
                first_error.get_or_insert(err);
            }
        }
    }
    match first_error {
        Some(err) if games.is_empty() => Err(err),
        _ => Ok(games),
    }
}

fn fen_of(pos: &Chess) -> String {
    Fen::from_position(pos, EnPassantMode::Legal).to_string()
}

/// Tags collected before the moves start.
#[derive(Default)]
struct Tags {
    white: String,
    black: String,
    result: String,
    start: Option<Chess>,
}

/// pgn-reader calls these methods while it walks through the PGN.
struct GameBuilder;

impl Visitor for GameBuilder {
    type Tags = Tags;
    type Movetext = (Chess, Game);
    type Output = Result<Game, BoxError>;

    fn begin_tags(&mut self) -> ControlFlow<Self::Output, Self::Tags> {
        ControlFlow::Continue(Tags::default())
    }

    fn tag(
        &mut self,
        tags: &mut Self::Tags,
        name: &[u8],
        value: RawTag<'_>,
    ) -> ControlFlow<Self::Output> {
        let text = value.decode_utf8_lossy().into_owned();
        match name {
            b"White" => tags.white = text,
            b"Black" => tags.black = text,
            b"Result" => tags.result = text,
            // Only standard chess: Chess960 & co. have different castling rules.
            b"Variant" if !text.eq_ignore_ascii_case("standard") => {
                return ControlFlow::Break(Err(format!("variant not supported: {text}").into()));
            }
            // Games that start from a custom position (e.g. puzzles).
            b"FEN" => match start_position(&text) {
                Ok(pos) => tags.start = Some(pos),
                Err(err) => return ControlFlow::Break(Err(err)),
            },
            _ => {}
        }
        ControlFlow::Continue(())
    }

    fn begin_movetext(&mut self, tags: Self::Tags) -> ControlFlow<Self::Output, Self::Movetext> {
        let game = Game {
            white: tags.white,
            black: tags.black,
            result: tags.result,
            plies: Vec::new(),
        };
        ControlFlow::Continue((tags.start.unwrap_or_default(), game))
    }

    fn san(
        &mut self,
        (pos, game): &mut Self::Movetext,
        san_plus: SanPlus,
    ) -> ControlFlow<Self::Output> {
        let mv = match san_plus.san.to_move(pos) {
            Ok(mv) => mv,
            Err(err) => {
                let msg = format!("illegal move {san_plus} after {} plies", game.plies.len());
                return ControlFlow::Break(Err(format!("{msg}: {err}").into()));
            }
        };
        let fen_before = fen_of(pos);
        pos.play_unchecked(mv);
        game.plies.push(Ply {
            san: san_plus.to_string(),
            uci: mv.to_uci(CastlingMode::Standard).to_string(),
            fen_before,
            fen_after: fen_of(pos),
        });
        ControlFlow::Continue(())
    }

    fn end_game(&mut self, (_, game): Self::Movetext) -> Self::Output {
        Ok(game)
    }
}

fn start_position(fen: &str) -> Result<Chess, BoxError> {
    let fen: Fen = fen.parse()?;
    Ok(fen.into_position(CastlingMode::Standard)?)
}

/// Engine move ("g1f3") → human notation ("Nf3") in the position `fen`.
pub fn uci_to_san(fen: &str, uci: &str) -> Option<String> {
    let pos = start_position(fen).ok()?;
    let mv = uci.parse::<UciMove>().ok()?.to_move(&pos).ok()?;
    Some(SanPlus::from_move(pos, mv).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_engine_moves_to_san() {
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        assert_eq!(uci_to_san(start, "g1f3").as_deref(), Some("Nf3"));
        assert_eq!(uci_to_san(start, "e2e5"), None);
        let mate = "6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1";
        assert_eq!(uci_to_san(mate, "a1a8").as_deref(), Some("Ra8#"));
    }

    const SCHOLARS_MATE: &str = r#"[White "Alice"]
[Black "Bob"]
[Result "1-0"]

1. e4 e5 2. Bc4 Nc6 3. Qh5 Nf6?? 4. Qxf7# 1-0
"#;

    #[test]
    fn reads_players_result_and_moves() {
        let games = parse_pgn(SCHOLARS_MATE).unwrap();
        assert_eq!(games.len(), 1);
        let game = &games[0];
        assert_eq!((game.white.as_str(), game.black.as_str()), ("Alice", "Bob"));
        assert_eq!(game.result, "1-0");
        assert_eq!(game.plies.len(), 7);
        let last = &game.plies[6];
        assert_eq!(last.san, "Qxf7#");
        assert_eq!(last.uci, "h5f7");
    }

    #[test]
    fn records_fen_before_and_after_each_move() {
        let games = parse_pgn(SCHOLARS_MATE).unwrap();
        let first = &games[0].plies[0];
        assert_eq!(
            first.fen_before,
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
        );
        assert_eq!(
            first.fen_after,
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"
        );
        // Each move starts where the previous one ended.
        let plies = &games[0].plies;
        assert_eq!(plies[1].fen_before, plies[0].fen_after);
    }

    #[test]
    fn reads_several_games() {
        let two = format!("{SCHOLARS_MATE}\n{SCHOLARS_MATE}");
        assert_eq!(parse_pgn(&two).unwrap().len(), 2);
    }

    #[test]
    fn text_without_moves_is_not_a_game() {
        assert!(parse_pgn("A").unwrap().is_empty());
        assert!(parse_pgn("hello world").unwrap().is_empty());
        assert!(parse_pgn("[White \"Me\"]\n\n*").unwrap().is_empty());
    }

    #[test]
    fn rejects_illegal_moves() {
        assert!(parse_pgn("1. e4 e5 2. Ke3 *").is_err());
    }

    #[test]
    fn one_bad_game_does_not_hide_the_others() {
        let bad = "1. e4 e5 2. Ke3 *";
        let variant = "[Variant \"Chess960\"]\n\n1. e4 e5 *";
        let pgn = format!("{bad}\n\n{variant}\n\n{SCHOLARS_MATE}");
        let games = parse_pgn(&pgn).unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].white, "Alice");
    }

    #[test]
    fn supports_custom_start_position() {
        let pgn = "[FEN \"6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1\"]\n\n1. Ra8# 1-0";
        let game = &parse_pgn(pgn).unwrap()[0];
        assert_eq!(game.plies[0].uci, "a1a8");
    }
}
