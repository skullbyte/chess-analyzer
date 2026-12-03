// The desktop app on Windows shouldn't open a console window next to its own.
#![cfg_attr(all(windows, feature = "desktop"), windows_subsystem = "windows")]

mod assets;
mod classify;
#[cfg(feature = "desktop")]
mod desktop;
mod engine;
mod game;
#[cfg(test)]
mod golden;
mod import;
mod play;
mod rate;
mod review;
mod web;

use engine::{GAME_BUDGET_MS, Limit, Score, time_per_position, white_pov};
use game::{BoxError, Game};

/// How many recent games to download in the terminal mode.
const GAMES_TO_FETCH: usize = 5;

const USAGE: &str = "usage: chess-analyzer            (opens the app in your browser)
       chess-analyzer serve
       chess-analyzer (lichess <user> | chesscom <user> | pgn <file>) [depth]";

fn main() -> Result<(), BoxError> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // No arguments (double-clicked): start the app in its own window (desktop
    // build) or in the browser.
    if args.is_empty() {
        #[cfg(feature = "desktop")]
        return desktop::run();
        #[cfg(not(feature = "desktop"))]
        return web::serve(true);
    }
    if args.first().map(String::as_str) == Some("serve") {
        return web::serve(false);
    }
    let (Some(source), Some(target)) = (args.first(), args.get(1)) else {
        return Err(USAGE.into());
    };
    // Optional depth: slow, deep review instead of the 3-minute budget.
    // Checked before any download, so a typo fails at once.
    let depth: Option<u32> = match args.get(2) {
        Some(arg) => Some(
            arg.parse()
                .map_err(|_| format!("depth must be a whole number, got {arg:?}"))?,
        ),
        None => None,
    };
    let pgn = match source.as_str() {
        "lichess" => import::lichess(target, GAMES_TO_FETCH)?,
        "chesscom" => import::chesscom(target, GAMES_TO_FETCH)?,
        "pgn" => std::fs::read_to_string(target)?,
        _ => return Err(USAGE.into()),
    };

    let games = game::parse_pgn(&pgn)?;
    for (i, game) in games.iter().enumerate() {
        println!(
            "{}. {} vs {}  {}  ({} plies)",
            i + 1,
            game.white,
            game.black,
            game.result,
            game.plies.len()
        );
    }
    let Some(game) = games.first() else {
        return Err("no games found".into());
    };
    let limit = match depth {
        Some(depth) => Limit::Depth(depth),
        None => Limit::MoveTime(time_per_position(GAME_BUDGET_MS, game.plies.len() as u64)),
    };
    analyse_game(game, limit)
}

/// Prints the engine evaluation after every move of `game`.
fn analyse_game(game: &Game, limit: Limit) -> Result<(), BoxError> {
    let mut engine = engine::start_full_power()?;
    println!("\nAnalysing game 1: {limit:?} per move");
    for (i, ply) in game.plies.iter().enumerate() {
        engine.new_search()?; // like the web review: no memory of other positions
        let result = engine.analyse(&ply.fen_after, limit)?;
        let eval = match white_pov(result.info.score, &ply.fen_after) {
            Score::Cp(cp) => format!("{:+.2}", f64::from(cp) / 100.0),
            Score::Mate(n) => format!("#{n}"),
        };
        let number = if i % 2 == 0 {
            format!("{}.", i / 2 + 1)
        } else {
            "...".to_string()
        };
        println!(
            "{number:>4} {:<8} {eval:>7}  depth {}",
            ply.san, result.info.depth
        );
    }
    Ok(())
}
