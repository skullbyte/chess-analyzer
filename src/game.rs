//! Turns PGN text into games: players, result and every move with the
//! position (FEN) before and after it, ready to send to the engine.

use std::error::Error;
use std::io;
use std::ops::ControlFlow;

use pgn_reader::{RawTag, Reader, SanPlus, Visitor};
use serde::Serialize;
use shakmaty::fen::Fen;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, EnPassantMode, Outcome, Position};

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
    /// Ratings when the game was played (WhiteElo/BlackElo tags), if known.
    pub white_elo: Option<u32>,
    pub black_elo: Option<u32>,
    /// The clock as the PGN writes it: "180+2" = 3 minutes + 2 s a move.
    pub time_control: Option<String>,
    /// "bullet", "blitz", "rapid", "classical" or "daily".
    pub speed: Option<String>,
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

/// The FEN of a position (en passant square only when a capture is possible).
pub fn fen_of(pos: &Chess) -> String {
    Fen::from_position(pos, EnPassantMode::Legal).to_string()
}

/// Reads a FEN as standard chess; fails on bad text or an illegal position.
pub fn parse_fen(fen: &str) -> Result<Chess, BoxError> {
    let fen: Fen = fen.parse()?;
    Ok(fen.into_position(CastlingMode::Standard)?)
}

/// True if two FENs are the same position for repetition: same board, side
/// to move, castling and en passant (the first four fields).
pub fn same_position(a: &str, b: &str) -> bool {
    a.split_whitespace()
        .take(4)
        .eq(b.split_whitespace().take(4))
}

/// Tags collected before the moves start.
#[derive(Default)]
struct Tags {
    white: String,
    black: String,
    result: String,
    start: Option<Chess>,
    site: String,
    white_elo: Option<u32>,
    black_elo: Option<u32>,
    time_control: Option<String>,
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
            b"Site" => tags.site = text,
            // "?" or empty when unknown: parse() fails and it stays None.
            b"WhiteElo" => tags.white_elo = text.parse().ok(),
            b"BlackElo" => tags.black_elo = text.parse().ok(),
            b"TimeControl" if !text.is_empty() && text != "?" => tags.time_control = Some(text),
            // Only standard chess: Chess960 & co. have different castling rules.
            // Lichess calls a standard game from a custom position "From Position".
            b"Variant"
                if !text.eq_ignore_ascii_case("standard")
                    && !text.eq_ignore_ascii_case("from position") =>
            {
                return ControlFlow::Break(Err(format!("variant not supported: {text}").into()));
            }
            // Games that start from a custom position (e.g. puzzles).
            b"FEN" => match parse_fen(&text) {
                Ok(pos) => tags.start = Some(pos),
                Err(err) => return ControlFlow::Break(Err(err)),
            },
            _ => {}
        }
        ControlFlow::Continue(())
    }

    fn begin_movetext(&mut self, tags: Self::Tags) -> ControlFlow<Self::Output, Self::Movetext> {
        let lichess = tags.site.contains("lichess.org");
        let game = Game {
            white: tags.white,
            black: tags.black,
            result: tags.result,
            white_elo: tags.white_elo,
            black_elo: tags.black_elo,
            speed: tags
                .time_control
                .as_deref()
                .and_then(|tc| speed(tc, lichess))
                .map(str::to_string),
            time_control: tags.time_control,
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
        // The previous move's position after is this one's before: build it once.
        let fen_before = game
            .plies
            .last()
            .map_or_else(|| fen_of(pos), |ply| ply.fen_after.clone());
        pos.play_unchecked(mv);
        game.plies.push(Ply {
            san: san_plus.to_string(),
            uci: mv.to_uci(CastlingMode::Standard).to_string(),
            fen_before,
            fen_after: fen_of(pos),
        });
        ControlFlow::Continue(())
    }

    /// The result after the moves ("1-0", "*"); used when there's no Result tag.
    fn outcome(
        &mut self,
        (_, game): &mut Self::Movetext,
        outcome: Outcome,
    ) -> ControlFlow<Self::Output> {
        if game.result.is_empty() {
            game.result = outcome.to_string();
        }
        ControlFlow::Continue(())
    }

    fn end_game(&mut self, (_, mut game): Self::Movetext) -> Self::Output {
        if game.result.is_empty() {
            game.result = "*".to_string(); // no tag and no result after the moves
        }
        Ok(game)
    }
}

/// Game speed from a PGN TimeControl ("180+2"), with the limits of the site
/// it comes from. Both estimate the length as base + 40 × increment seconds.
/// chess.com: bullet under 3 min, blitz under 10, then rapid. Lichess: bullet
/// under 3 min, blitz under 8, rapid under 25, then classical. "-" (Lichess)
/// and "1/86400" (chess.com, a day per move) are daily games.
fn speed(time_control: &str, lichess: bool) -> Option<&'static str> {
    if time_control == "-" {
        return Some("daily");
    }
    // "1/86400": one move per day. Other "/" forms are tournament clocks
    // ("40/7200:3600"), which have no speed name.
    if let Some(per_move) = time_control.strip_prefix("1/") {
        return (per_move.parse::<u32>().ok()? >= 86_400).then_some("daily");
    }
    let (base, increment) = time_control.split_once('+').unwrap_or((time_control, "0"));
    // Checked: a PGN is untrusted text, and absurd numbers must not overflow.
    let seconds = increment
        .parse::<u32>()
        .ok()?
        .checked_mul(40)?
        .checked_add(base.parse::<u32>().ok()?)?;
    let limits: &[(u32, &str)] = if lichess {
        &[(180, "bullet"), (480, "blitz"), (1500, "rapid")]
    } else {
        &[(180, "bullet"), (600, "blitz")]
    };
    let slower = if lichess { "classical" } else { "rapid" };
    Some(
        limits
            .iter()
            .find(|(limit, _)| seconds < *limit)
            .map_or(slower, |(_, name)| name),
    )
}

/// Engine move ("g1f3") → human notation ("Nf3") in the position `fen`.
pub fn uci_to_san(fen: &str, uci: &str) -> Option<String> {
    let pos = parse_fen(fen).ok()?;
    let mv = uci.parse::<UciMove>().ok()?.to_move(&pos).ok()?;
    Some(SanPlus::from_move(pos, mv).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ratings_and_clock_from_the_tags() {
        let pgn = r#"[Site "Chess.com"]
[White "Alice"]
[Black "Bob"]
[WhiteElo "1520"]
[BlackElo "?"]
[TimeControl "180+2"]

1. e4 e5 *
"#;
        let game = &parse_pgn(pgn).unwrap()[0];
        assert_eq!((game.white_elo, game.black_elo), (Some(1520), None));
        assert_eq!(game.time_control.as_deref(), Some("180+2"));
        assert_eq!(game.speed.as_deref(), Some("blitz"));
        // No tags at all: nothing made up.
        let game = &parse_pgn("1. e4 e5 *").unwrap()[0];
        assert_eq!(
            (
                game.white_elo,
                game.time_control.clone(),
                game.speed.clone()
            ),
            (None, None, None)
        );
    }

    #[test]
    fn speed_follows_each_sites_own_limits() {
        // Estimated length = base + 40 × increment, in seconds.
        let chesscom = |tc| speed(tc, false);
        assert_eq!(chesscom("60"), Some("bullet"));
        assert_eq!(chesscom("120+1"), Some("bullet")); // 160 s
        assert_eq!(chesscom("180"), Some("blitz"));
        assert_eq!(chesscom("300+5"), Some("blitz")); // 500 s
        assert_eq!(chesscom("600"), Some("rapid"));
        assert_eq!(chesscom("3600"), Some("rapid"));
        assert_eq!(chesscom("1/86400"), Some("daily"));
        // Lichess: blitz under 8 minutes, classical from 25.
        let lichess = |tc| speed(tc, true);
        assert_eq!(lichess("15"), Some("bullet"));
        assert_eq!(lichess("300+5"), Some("rapid"));
        assert_eq!(lichess("1500"), Some("classical"));
        assert_eq!(lichess("-"), Some("daily"));
        // Unreadable, missing, absurd or not a single clock: unknown.
        assert_eq!(chesscom("?"), None);
        assert_eq!(chesscom(""), None);
        assert_eq!(chesscom("4000000000+200000000"), None);
        assert_eq!(chesscom("40/7200:3600"), None); // 40 moves in 2 h, then 1 h
        assert_eq!(chesscom("1/3600"), None); // "per move" but not a daily game
    }

    #[test]
    fn a_lichess_game_uses_lichess_limits() {
        let pgn = "[Site \"https://lichess.org/abcd1234\"]\n[TimeControl \"300+5\"]\n\n1. e4 e5 *";
        let game = &parse_pgn(pgn).unwrap()[0];
        assert_eq!(game.speed.as_deref(), Some("rapid")); // blitz on chess.com
    }

    #[test]
    fn converts_engine_moves_to_san() {
        let start = crate::golden::START_FEN;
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
        assert_eq!(first.fen_before, crate::golden::START_FEN);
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

    #[test]
    fn lichess_from_position_games_are_standard_chess() {
        let pgn = "[Variant \"From Position\"]\n[FEN \"6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1\"]\n\n1. Ra8# 1-0";
        let games = parse_pgn(pgn).unwrap();
        assert_eq!(games[0].plies[0].san, "Ra8#");
        let other = parse_pgn("[Variant \"Atomic\"]\n\n1. e4 *").unwrap_err();
        assert_eq!(other.to_string(), "variant not supported: Atomic");
    }

    #[test]
    fn result_comes_from_the_moves_when_the_tag_is_missing() {
        let result = |pgn: &str| parse_pgn(pgn).unwrap()[0].result.clone();
        assert_eq!(result("1. e4 e5 0-1"), "0-1");
        assert_eq!(result("1. e4 e5 1/2-1/2"), "1/2-1/2");
        assert_eq!(result("1. e4 e5"), "*");
        // The tag wins when both are there.
        assert_eq!(result("[Result \"1-0\"]\n\n1. e4 e5 *"), "1-0");
    }
}

/// Exact output frozen in `tests/golden/` (see `golden.rs`).
#[cfg(test)]
mod golden_tests {
    use super::*;
    use crate::golden::{self, FIXTURES, check, fixture_text, pretty};

    #[test]
    fn golden_parse_pgn_fixtures() {
        for name in FIXTURES.into_iter().chain(["mixed"]) {
            let games = parse_pgn(&fixture_text(&format!("{name}.pgn"))).unwrap();
            check(&format!("pgn_{name}.json"), &pretty(&games));
        }
    }

    #[test]
    fn golden_parse_pgn_errors_and_edge_text() {
        let cases = [
            ("empty", ""),
            ("spaces", "  \n\n "),
            ("stray_text", "A"),
            ("only_tags", "[White \"x\"]\n\n*"),
            ("illegal_first_move", "1. e5 *"),
            ("illegal_later", "1. e4 e5 2. Ke3 *"),
            ("variant", "[Variant \"Atomic\"]\n\n1. e4 *"),
            ("bad_fen", "[FEN \"8/8/8 w\"]\n\n1. e4 *"),
            ("two_good_games", "1. e4 *\n\n1. d4 d5 *"),
            ("no_result", "1. e4 e5 2. Nf3"),
            ("move_numbers_only", "1. 2. 3."),
            ("null_move", "1. e4 -- 2. d4 *"),
            (
                "castling_with_zeros",
                "1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. 0-0 *",
            ),
            ("lowercase_piece", "1. e4 e5 2. nf3 *"),
            (
                "unicode_names",
                "[White \"Ñandú ♞\"]\n[Black \"李\"]\n\n1. e4 *",
            ),
        ];
        let mut out = serde_json::Map::new();
        for (label, pgn) in cases {
            let value = match parse_pgn(pgn) {
                Ok(games) => serde_json::to_value(games).unwrap(),
                Err(err) => serde_json::json!({ "error": err.to_string() }),
            };
            out.insert(label.to_string(), value);
        }
        check("pgn_edge_cases.json", &pretty(&out));
    }

    #[test]
    fn golden_uci_to_san_for_every_recorded_best_move() {
        let mut out = Vec::new();
        for name in FIXTURES {
            let game = golden::fixture_game(name);
            for (fen, (eval, _)) in golden::fens(&game).iter().zip(golden::fixture_evals(name)) {
                out.push(format!(
                    "{fen} | {} => {:?}",
                    eval.best_move,
                    uci_to_san(fen, &eval.best_move)
                ));
            }
        }
        for (fen, uci) in [
            (crate::golden::START_FEN, "e2e5"),
            (crate::golden::START_FEN, "zz"),
            ("not a fen", "e2e4"),
            ("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1", "e1c1"),
            ("r3k2r/8/8/8/8/8/8/R3K2R b KQkq - 0 1", "e8g8"),
            ("8/P7/8/8/8/8/8/k6K w - - 0 1", "a7a8n"),
            ("8/P7/8/8/8/8/8/k6K w - - 0 1", "a7a8"),
        ] {
            out.push(format!("{fen} | {uci} => {:?}", uci_to_san(fen, uci)));
        }
        check("uci_to_san.txt", &(out.join("\n") + "\n"));
    }
}
