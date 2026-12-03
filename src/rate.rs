//! Live ratings while you play: each move gets its symbol (Best, Mistake…) a
//! moment after it is played, judged by the same rules as the full review but
//! with a shorter search. The page asks for one move at a time, in order.

#[cfg(feature = "native")]
use std::collections::HashMap;
#[cfg(feature = "native")]
use std::sync::{LazyLock, Mutex, Once};
#[cfg(feature = "native")]
use std::thread;
#[cfg(feature = "native")]
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::classify::{Classification, Openings, PositionEval, classify, move_accuracy};
#[cfg(feature = "native")]
use crate::engine::{self, Engine, Limit};
use crate::game::BoxError;
use crate::uci::side_to_move;

/// Think time per position. Short, so the symbol shows up while you play.
pub const RATE_MS: u64 = 600;
#[cfg(feature = "native")]
/// Threads for the rating engine: the play engine runs at the same time.
const RATE_THREADS: usize = 2;
#[cfg(feature = "native")]
/// Positions remembered, so a position is searched once (it is the "after" of
/// one move and the "before" of the next). Cleared when full.
const CACHE_SIZE: usize = 4096;
#[cfg(feature = "native")]
/// The rating engine closes after this long without work, so no Stockfish is
/// left running (and holding memory) once you stop playing.
const IDLE_CLOSE: Duration = Duration::from_secs(2);

#[derive(Debug, Deserialize)]
pub struct RateRequest {
    pub fen_before: String,
    pub fen_after: String,
    pub uci: String,
    /// The position before the opponent's last move, to spot a Miss.
    #[serde(default)]
    pub earlier_fen: Option<String>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Rating {
    pub classification: Classification,
    pub accuracy: f64,
}

/// Rates one move; `eval` searches a position (or answers from a cache).
pub fn rate_with(
    request: &RateRequest,
    openings: &Openings,
    mut eval: impl FnMut(&str) -> Result<PositionEval, BoxError>,
) -> Result<Rating, BoxError> {
    let earlier = match &request.earlier_fen {
        Some(fen) => Some(eval(fen)?.score),
        None => None,
    };
    let before = eval(&request.fen_before)?;
    let after = eval(&request.fen_after)?;
    let classification = classify(
        &request.fen_before,
        &request.fen_after,
        &request.uci,
        &before,
        &after,
        earlier,
        openings,
    )
    .ok_or("the move does not lead from the first position to the second")?;
    Ok(Rating {
        classification,
        accuracy: move_accuracy(before.score, after.score, side_to_move(&request.fen_before)),
    })
}

#[cfg(feature = "native")]
/// `fen`'s evaluation from `cache`, or from `search` (then remembered).
fn cached(
    cache: &Mutex<HashMap<String, PositionEval>>,
    fen: &str,
    search: impl FnOnce() -> Result<PositionEval, BoxError>,
) -> Result<PositionEval, BoxError> {
    if let Some(hit) = cache.lock().unwrap_or_else(|p| p.into_inner()).get(fen) {
        return Ok(hit.clone());
    }
    let found = search()?;
    let mut cache = cache.lock().unwrap_or_else(|p| p.into_inner());
    if cache.len() >= CACHE_SIZE {
        cache.clear();
    }
    cache.insert(fen.to_string(), found.clone());
    Ok(found)
}

#[cfg(feature = "native")]
static CACHE: LazyLock<Mutex<HashMap<String, PositionEval>>> = LazyLock::new(Mutex::default);
#[cfg(feature = "native")]
/// The rating engine and when it last finished a search: kept running between
/// quick moves; `None` until needed, after it failed, or once idle.
struct Rater {
    engine: Engine,
    last_used: Instant,
}
#[cfg(feature = "native")]
static ENGINE: Mutex<Option<Rater>> = Mutex::new(None);
#[cfg(feature = "native")]
static CLOSER: Once = Once::new();

#[cfg(feature = "native")]
fn is_idle(last_used: Instant, now: Instant) -> bool {
    now.saturating_duration_since(last_used) >= IDLE_CLOSE
}

#[cfg(feature = "native")]
/// Starts (once) a small thread that closes the rating engine when it is idle.
fn start_idle_closer() {
    CLOSER.call_once(|| {
        thread::spawn(|| {
            loop {
                thread::sleep(IDLE_CLOSE / 4);
                let idle = {
                    let mut slot = ENGINE.lock().unwrap_or_else(|p| p.into_inner());
                    let idle = slot
                        .as_ref()
                        .is_some_and(|r| is_idle(r.last_used, Instant::now()));
                    if idle { slot.take() } else { None }
                };
                // Dropping stops Stockfish (up to 2 s): done after unlocking, so
                // a rating request never waits for it.
                drop(idle);
            }
        });
    });
}

#[cfg(feature = "native")]
fn search(fen: &str) -> Result<PositionEval, BoxError> {
    engine::check_fen(fen)?;
    start_idle_closer();
    let mut slot = ENGINE.lock().unwrap_or_else(|p| p.into_inner());
    // Another request may have searched this position while we waited.
    if let Some(hit) = CACHE.lock().unwrap_or_else(|p| p.into_inner()).get(fen) {
        return Ok(hit.clone());
    }
    if slot.is_none() {
        *slot = Some(Rater {
            engine: engine::start_analysis_engine(&engine::stockfish_path(), RATE_THREADS, 64)?,
            last_used: Instant::now(),
        });
    }
    let Some(rater) = slot.as_mut() else {
        return Err("the rating engine did not start".into());
    };
    let analysis = rater
        .engine
        .new_search()
        .and_then(|()| rater.engine.analyse(fen, Limit::MoveTime(RATE_MS)));
    rater.last_used = Instant::now();
    match analysis {
        Ok(analysis) => Ok(analysis.into_eval(fen)),
        Err(err) => {
            // A broken engine is replaced on the next request; it is stopped
            // after unlocking.
            let broken = slot.take();
            drop(slot);
            drop(broken);
            Err(err.into())
        }
    }
}

#[cfg(feature = "native")]
/// Rates one move with Stockfish.
pub fn rate(request: &RateRequest) -> Result<Rating, BoxError> {
    let openings = Openings::shared()?;
    rate_with(request, openings, |fen| cached(&CACHE, fen, || search(fen)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Score;
    use Classification::*;

    fn ev(cp: i32, best: &str) -> PositionEval {
        PositionEval {
            score: Score::Cp(cp),
            second: None,
            best_move: best.to_string(),
            pv: Vec::new(),
        }
    }

    fn request(before: &str, after: &str, uci: &str) -> RateRequest {
        RateRequest {
            fen_before: before.into(),
            fen_after: after.into(),
            uci: uci.into(),
            earlier_fen: None,
        }
    }

    // White queen d2 vs lone king e8. Qd5 keeps the queen; Qd7+?? hangs it.
    const QUEEN: &str = "4k3/8/8/8/8/8/3Q4/4K3 w - - 0 1";
    const QUEEN_SAFE: &str = "4k3/8/8/3Q4/8/8/8/4K3 b - - 1 1";
    const QUEEN_HUNG: &str = "4k3/3Q4/8/8/8/8/8/4K3 b - - 1 1";

    fn openings() -> &'static Openings {
        Openings::shared().unwrap()
    }

    #[test]
    fn the_engines_move_is_best() {
        let evals = HashMap::from([(QUEEN, ev(900, "d2d5")), (QUEEN_SAFE, ev(900, "e8e7"))]);
        let r = rate_with(&request(QUEEN, QUEEN_SAFE, "d2d5"), openings(), |f| {
            Ok(evals[f].clone())
        });
        let r = r.unwrap();
        assert_eq!(r.classification, Best);
        assert!(r.accuracy > 99.0, "accuracy {}", r.accuracy);
    }

    #[test]
    fn hanging_the_queen_is_a_blunder() {
        let evals = HashMap::from([(QUEEN, ev(900, "d2d5")), (QUEEN_HUNG, ev(0, "e8d7"))]);
        let r = rate_with(&request(QUEEN, QUEEN_HUNG, "d2d7"), openings(), |f| {
            Ok(evals[f].clone())
        });
        let r = r.unwrap();
        assert_eq!(r.classification, Blunder);
        assert!(r.accuracy < 30.0, "accuracy {}", r.accuracy);
    }

    #[test]
    fn a_black_move_is_judged_from_blacks_side() {
        // Mirror of the blunder: Black hangs the queen, White's view goes from -900 to 0.
        let before = "4k3/3q4/8/8/8/8/8/4K3 b - - 0 1";
        let after = "4k3/8/8/8/8/8/3q4/4K3 w - - 1 2";
        let evals = HashMap::from([(before, ev(-900, "d7d5")), (after, ev(0, "e1d2"))]);
        let r = rate_with(&request(before, after, "d7d2"), openings(), |f| {
            Ok(evals[f].clone())
        });
        assert_eq!(r.unwrap().classification, Blunder);
    }

    #[test]
    fn the_only_legal_move_is_forced() {
        // Black king a8: b7 and b8 are covered by the rook on b2, so Ka7 is all there is.
        let before = "k7/8/8/8/8/8/1R6/K6R b - - 0 1";
        let after = "8/k7/8/8/8/8/1R6/K6R w - - 1 2";
        let r = rate_with(&request(before, after, "a8a7"), openings(), |_| {
            Ok(ev(0, "a8a7"))
        });
        assert_eq!(r.unwrap().classification, Forced);
    }

    #[test]
    fn a_book_move_is_theory() {
        let start = crate::golden::START_FEN;
        let e4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
        let r = rate_with(&request(start, e4, "e2e4"), openings(), |_| {
            Ok(ev(30, "e2e4"))
        });
        assert_eq!(r.unwrap().classification, Theory);
    }

    #[test]
    fn a_move_that_does_not_match_the_positions_is_refused() {
        // Says d2d5 but the board after shows the queen on d7.
        let r = rate_with(&request(QUEEN, QUEEN_HUNG, "d2d5"), openings(), |_| {
            Ok(ev(0, "d2d5"))
        });
        assert!(r.is_err());
        // An illegal move is refused too.
        let r = rate_with(&request(QUEEN, QUEEN_HUNG, "d2h8"), openings(), |_| {
            Ok(ev(0, "d2d5"))
        });
        assert!(r.is_err());
    }

    #[test]
    fn a_failed_search_is_reported_not_rated() {
        let r = rate_with(&request(QUEEN, QUEEN_SAFE, "d2d5"), openings(), |_| {
            Err("engine died".into())
        });
        assert_eq!(r.unwrap_err().to_string(), "engine died");
    }

    #[test]
    fn the_earlier_position_is_searched_for_a_miss() {
        let mut asked = Vec::new();
        let mut req = request(QUEEN, QUEEN_SAFE, "d2d5");
        req.earlier_fen = Some("4k3/8/8/8/8/8/3Q4/3K4 b - - 0 1".into());
        let _ = rate_with(&req, openings(), |f| {
            asked.push(f.to_string());
            Ok(ev(900, "d2d5"))
        });
        assert_eq!(
            asked,
            ["4k3/8/8/8/8/8/3Q4/3K4 b - - 0 1", QUEEN, QUEEN_SAFE]
        );
    }

    #[test]
    fn a_position_is_searched_once() {
        let cache = Mutex::default();
        let mut searches = 0;
        for _ in 0..3 {
            let got = cached(&cache, QUEEN, || {
                searches += 1;
                Ok(ev(900, "d2d5"))
            });
            assert_eq!(got.unwrap().best_move, "d2d5");
        }
        assert_eq!(searches, 1);
    }

    #[test]
    fn a_failed_search_is_not_remembered() {
        let cache = Mutex::default();
        assert!(cached(&cache, QUEEN, || Err("boom".into())).is_err());
        assert_eq!(
            cached(&cache, QUEEN, || Ok(ev(5, "d2d5"))).unwrap().score,
            Score::Cp(5)
        );
    }

    #[test]
    fn the_engine_closes_only_after_being_idle() {
        let t = Instant::now();
        assert!(!is_idle(t, t));
        assert!(!is_idle(t, t + IDLE_CLOSE - Duration::from_millis(1)));
        assert!(is_idle(t, t + IDLE_CLOSE));
        // A clock that seems to go backwards never closes it mid-game.
        assert!(!is_idle(t + IDLE_CLOSE, t));
    }

    /// Tests that use the one global rating engine take turns: run together,
    /// one could close or reuse the engine under the other.
    static REAL_ENGINE_TESTS: Mutex<()> = Mutex::new(());

    /// The real engine is closed once idle: no Stockfish left running.
    #[test]
    fn stockfish_closes_when_idle() {
        let _turn = REAL_ENGINE_TESTS.lock().unwrap_or_else(|p| p.into_inner());
        if Engine::start(&engine::stockfish_path()).is_err() {
            eprintln!("no Stockfish here: skipping");
            return;
        }
        // Its own position, so the answer can't come from the cache.
        let before = "4k3/8/8/8/8/8/2Q5/4K3 w - - 0 1";
        let after = "4k3/8/8/2Q5/8/8/8/4K3 b - - 1 1";
        rate(&request(before, after, "c2c5")).unwrap();
        assert!(
            ENGINE.lock().unwrap().is_some(),
            "the engine should be running right after a rating"
        );
        let waited = Instant::now();
        while ENGINE.lock().unwrap().is_some() {
            assert!(waited.elapsed() < IDLE_CLOSE * 3, "engine still running");
            thread::sleep(Duration::from_millis(100));
        }
    }

    #[test]
    fn a_full_cache_starts_over() {
        let cache = Mutex::default();
        for i in 0..CACHE_SIZE + 1 {
            cached(&cache, &format!("fen {i}"), || Ok(ev(0, "a1a2"))).unwrap();
        }
        assert_eq!(cache.lock().unwrap().len(), 1);
    }

    /// The real thing: Stockfish rates a hung queen as a blunder and a safe
    /// queen move as good. Skipped (with a note) where Stockfish is missing.
    #[test]
    fn stockfish_rates_real_moves() {
        let _turn = REAL_ENGINE_TESTS.lock().unwrap_or_else(|p| p.into_inner());
        if Engine::start(&engine::stockfish_path()).is_err() {
            eprintln!("no Stockfish here: skipping");
            return;
        }
        // Queen against a lone king is a forced mate, so giving the queen away
        // throws the mate away: chess.com's rules call that a Miss.
        let hung = rate(&request(QUEEN, QUEEN_HUNG, "d2d7")).unwrap();
        assert!(
            matches!(hung.classification, Miss | Blunder),
            "{:?}",
            hung.classification
        );
        assert!(hung.accuracy < 30.0, "accuracy {}", hung.accuracy);
        let safe = rate(&request(QUEEN, QUEEN_SAFE, "d2d5")).unwrap();
        assert!(
            matches!(safe.classification, Best | Excellent | Okay),
            "{:?}",
            safe.classification
        );
        // Garbage is refused before it reaches the engine.
        assert!(rate(&request("not a fen\nquit", QUEEN_SAFE, "d2d5")).is_err());
    }
}

/// Exact output frozen in `tests/golden/` (see `golden.rs`).
#[cfg(test)]
mod golden_tests {
    use super::*;
    use crate::golden::{self, FIXTURES, check, pretty};
    use serde_json::json;

    /// Rates every move of every fixture game as the Play tab does, with the
    /// recorded evals instead of a live engine.
    #[test]
    fn golden_rate_every_fixture_move() {
        let openings = Openings::shared().unwrap();
        for name in FIXTURES {
            let game = golden::fixture_game(name);
            let fens = golden::fens(&game);
            let evals: HashMap<String, PositionEval> = fens
                .iter()
                .cloned()
                .zip(golden::fixture_evals(name).into_iter().map(|(e, _)| e))
                .collect();
            let mut out = Vec::new();
            for (i, uci) in golden::moves(&game).iter().enumerate() {
                let request = RateRequest {
                    fen_before: fens[i].clone(),
                    fen_after: fens[i + 1].clone(),
                    uci: uci.clone(),
                    earlier_fen: i.checked_sub(1).map(|e| fens[e].clone()),
                };
                let lookup = |fen: &str| -> Result<PositionEval, BoxError> {
                    evals.get(fen).cloned().ok_or_else(|| "no eval".into())
                };
                out.push(match rate_with(&request, openings, lookup) {
                    Ok(rating) => json!({ "move": uci, "rating": rating }),
                    Err(err) => json!({ "move": uci, "error": err.to_string() }),
                });
            }
            check(&format!("rate_{name}.json"), &pretty(&out));
        }
    }

    #[test]
    fn golden_rate_mismatched_requests() {
        let openings = Openings::shared().unwrap();
        let game = golden::fixture_game("opera");
        let fens = golden::fens(&game);
        let any = |_: &str| -> Result<PositionEval, BoxError> {
            Ok(PositionEval {
                score: crate::engine::Score::Cp(0),
                second: None,
                best_move: "e2e4".into(),
                pv: Vec::new(),
            })
        };
        let failing = |_: &str| -> Result<PositionEval, BoxError> { Err("engine died".into()) };
        let ask = |before: &str, after: &str, uci: &str| RateRequest {
            fen_before: before.into(),
            fen_after: after.into(),
            uci: uci.into(),
            earlier_fen: None,
        };
        let cases = [
            ("wrong_move", ask(&fens[0], &fens[1], "d2d4"), true),
            (
                "positions_not_adjacent",
                ask(&fens[0], &fens[2], "e2e4"),
                true,
            ),
            ("not_uci", ask(&fens[0], &fens[1], "e4"), true),
            ("bad_fen", ask("x", &fens[1], "e2e4"), true),
            ("engine_error", ask(&fens[0], &fens[1], "e2e4"), false),
        ];
        let mut out = serde_json::Map::new();
        for (label, request, engine_works) in cases {
            let result = if engine_works {
                rate_with(&request, openings, any)
            } else {
                rate_with(&request, openings, failing)
            };
            let value = match result {
                Ok(rating) => json!(rating),
                Err(err) => json!({ "error": err.to_string() }),
            };
            out.insert(label.into(), value);
        }
        check("rate_mismatched.json", &pretty(&out));
    }
}
