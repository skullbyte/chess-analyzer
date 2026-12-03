//! Golden files: the exact output of the pure logic (PGN reading, move review,
//! legal moves, rating…) saved in `tests/golden/` and compared byte for byte,
//! so a refactor that changes any label, number or field fails a test.
//!
//! Inputs live in `tests/fixtures/`: PGN games plus the engine evaluations of
//! every position, recorded once from real Stockfish so no engine runs here.
//!
//! - New or intended change: `UPDATE_GOLDEN=1 cargo test`, then read the diff.
//! - Re-record evals (needs Stockfish): `cargo test record_fixture_evals -- --ignored`.

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::classify::PositionEval;
use crate::engine::Score;
use crate::game::{self, Game};

/// The usual starting position.
pub const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

/// Every fixture game, by file stem in `tests/fixtures/`.
pub const FIXTURES: [&str; 5] = ["opera", "special", "black_first", "repetition", "scholar"];

/// Famous games with famous sacrifices (moves are public domain), in
/// `tests/fixtures/classics/`, with the moves known as brilliant ("9. Qd8+").
/// Independent of any benchmark: used to develop and check the Brilliant rule.
pub const CLASSICS: [(&str, &[&str]); 8] = [
    ("opera", &["13. Rxd7", "16. Qb8+"]),
    ("classics/reti_tartakower", &["9. Qd8+"]),
    ("classics/legal", &["5. Nxe5"]),
    ("classics/immortal", &["18. Bd6", "22. Qf6+"]),
    (
        "classics/evergreen",
        &["19. Rad1", "20. Rxe7+", "21. Qxd7+"],
    ),
    ("classics/game_of_the_century", &["11... Na4", "17... Be6"]),
    ("classics/kasparov_topalov", &["24. Rxd4"]),
    ("classics/lasker_thomas", &["11. Qxh7+"]),
];

/// Plies of the engine's expected line kept in the recorded evals.
pub const RECORDED_PV_PLIES: usize = 8;

fn dir(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(name)
}

/// Path of the fake UCI engine (`examples/fake_engine.rs`); `cargo test`
/// builds it into target/<profile>/examples. The test binary sits somewhere
/// below target/<profile> (deps/ before Rust 1.100, build/…/out/ after), so
/// look in every folder above it.
pub fn fake_engine() -> String {
    let exe = std::env::current_exe().unwrap();
    let name = format!("fake_engine{}", std::env::consts::EXE_SUFFIX);
    let path = exe
        .ancestors()
        .map(|dir| dir.join("examples").join(&name))
        .find(|path| path.exists())
        .expect("fake engine missing: `cargo test` builds it");
    path.to_string_lossy().into_owned()
}

/// Fails unless `actual` is exactly the content of `tests/golden/<name>`.
pub fn check(name: &str, actual: &str) {
    let path = dir("golden").join(name);
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        fs::create_dir_all(dir("golden")).unwrap();
        fs::write(&path, actual).unwrap();
        return;
    }
    let expected = fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("no golden file {name}: run with UPDATE_GOLDEN=1"));
    if expected != actual {
        let first_diff = expected
            .lines()
            .zip(actual.lines())
            .position(|(e, a)| e != a)
            .unwrap_or_else(|| expected.lines().count().min(actual.lines().count()));
        panic!(
            "golden {name} differs from line {}:\n  expected: {:?}\n  actual:   {:?}",
            first_diff + 1,
            expected.lines().nth(first_diff),
            actual.lines().nth(first_diff),
        );
    }
}

/// Pretty JSON with a final newline: one value per line gives readable diffs.
pub fn pretty(value: &impl serde::Serialize) -> String {
    serde_json::to_string_pretty(value).unwrap() + "\n"
}

pub fn fixture_text(file: &str) -> String {
    fs::read_to_string(dir("fixtures").join(file)).unwrap()
}

/// The one game in `tests/fixtures/<name>.pgn`.
pub fn fixture_game(name: &str) -> Game {
    let mut games = game::parse_pgn(&fixture_text(&format!("{name}.pgn"))).unwrap();
    assert_eq!(games.len(), 1, "{name}.pgn must hold one game");
    games.remove(0)
}

/// Every position of a game: the start, then the one after each move.
pub fn fens(game: &Game) -> Vec<String> {
    let mut fens = vec![game.plies[0].fen_before.clone()];
    fens.extend(game.plies.iter().map(|ply| ply.fen_after.clone()));
    fens
}

pub fn moves(game: &Game) -> Vec<String> {
    game.plies.iter().map(|ply| ply.uci.clone()).collect()
}

fn score_from(value: &Value) -> Score {
    match (value.get("cp"), value.get("mate")) {
        (Some(cp), None) => Score::Cp(cp.as_i64().unwrap().try_into().unwrap()),
        (None, Some(mate)) => Score::Mate(mate.as_i64().unwrap().try_into().unwrap()),
        _ => panic!("bad score {value}"),
    }
}

/// Recorded evaluation (White's point of view) and depth of every position.
pub fn fixture_evals(name: &str) -> Vec<(PositionEval, u32)> {
    let text = fixture_text(&format!("{name}.evals.json"));
    let values: Vec<Value> = serde_json::from_str(&text).unwrap();
    let evals: Vec<_> = values
        .iter()
        .map(|v| {
            let eval = PositionEval {
                score: score_from(&v["score"]),
                second: (!v["second"].is_null()).then(|| score_from(&v["second"])),
                best_move: v["best_move"].as_str().unwrap().to_string(),
                pv: v["pv"].as_array().map_or_else(Vec::new, |moves| {
                    moves
                        .iter()
                        .map(|m| m.as_str().unwrap().to_string())
                        .collect()
                }),
            };
            (eval, u32::try_from(v["depth"].as_u64().unwrap()).unwrap())
        })
        .collect();
    let positions = fixture_game(name).plies.len() + 1;
    assert_eq!(evals.len(), positions, "{name}: one eval per position");
    evals
}

/// Searches every position of each game with real Stockfish (two lines, one
/// thread: the same result on every run) and writes
/// `tests/fixtures/<name>.evals.json`. One engine per game, all at once.
fn record_evals(names: &[&str], depth: u32) {
    use crate::engine::{self, Limit, white_pov};
    std::thread::scope(|scope| {
        for &name in names {
            scope.spawn(move || {
                let mut engine = engine::start_analysis_engine("stockfish", 1, 64).unwrap();
                let mut recorded = Vec::new();
                for fen in fens(&fixture_game(name)) {
                    engine.new_search().unwrap();
                    let analysis = engine.analyse(&fen, Limit::Depth(depth)).unwrap();
                    let pv: Vec<_> = analysis.info.pv.iter().take(RECORDED_PV_PLIES).collect();
                    recorded.push(json!({
                        "fen": fen,
                        "score": white_pov(analysis.info.score, &fen),
                        "second": analysis.second.map(|s| white_pov(s.score, &fen)),
                        "best_move": analysis.best_move,
                        "pv": pv,
                        "depth": analysis.info.depth,
                    }));
                }
                let path = dir("fixtures").join(format!("{name}.evals.json"));
                fs::write(path, pretty(&recorded)).unwrap();
            });
        }
    });
}

/// Run by hand only: `cargo test record_fixture_evals -- --ignored`.
#[test]
#[ignore = "needs Stockfish; rewrites the recorded evals"]
fn record_fixture_evals() {
    record_evals(&FIXTURES, 16);
}

/// Depth 20, the app's lightest setting. Run by hand only (a few minutes).
#[test]
#[ignore = "needs Stockfish; rewrites the recorded evals of the classics"]
fn record_classic_evals() {
    let names: Vec<&str> = CLASSICS
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| name.starts_with("classics/"))
        .collect();
    record_evals(&names, 20);
}

#[test]
fn recorded_evals_belong_to_their_positions() {
    let classics = CLASSICS.iter().map(|(name, _)| *name);
    for name in FIXTURES.into_iter().chain(classics) {
        let text = fixture_text(&format!("{name}.evals.json"));
        let values: Vec<Value> = serde_json::from_str(&text).unwrap();
        let recorded: Vec<&str> = values.iter().map(|v| v["fen"].as_str().unwrap()).collect();
        assert_eq!(recorded, fens(&fixture_game(name)), "{name}");
    }
}
