//! chess-analyzer's rules for the browser (WebAssembly). Thin wrappers: JSON
//! text in and out, so the page gets exactly what the desktop server sends.
//! Errors come back as a thrown string, like the server's error text.

use std::collections::HashMap;

use chess_analyzer::classify::Openings;
use chess_analyzer::rate::{RateRequest, rate_with};
use chess_analyzer::review::Review;
use chess_analyzer::uci::{self, Limit, analysis_from_lines};
use chess_analyzer::{game, import, play, review};
use serde::Serialize;
use serde::de::DeserializeOwned;
use wasm_bindgen::prelude::*;

type Answer = Result<String, String>;

fn json(value: &impl Serialize) -> Answer {
    serde_json::to_string(value).map_err(|e| e.to_string())
}

fn read<T: DeserializeOwned>(text: &str) -> Result<T, String> {
    serde_json::from_str(text).map_err(|e| e.to_string())
}

fn text(err: impl ToString) -> String {
    err.to_string()
}

/// PGN text → games (`POST /api/pgn`).
#[wasm_bindgen]
pub fn parse_pgn(pgn: &str) -> Answer {
    json(&game::parse_pgn(pgn).map_err(text)?)
}

/// Legal moves in UCI (`GET /api/legal`).
#[wasm_bindgen]
pub fn legal_moves(fen: &str) -> Answer {
    json(&play::legal_moves(fen).map_err(text)?)
}

/// Plays a move (`POST /api/move`); `history_json` = earlier FENs.
#[wasm_bindgen]
pub fn apply_move(fen: &str, uci: &str, history_json: &str) -> Answer {
    let history: Vec<String> = read(history_json)?;
    json(&play::apply_move(fen, uci, &history).map_err(text)?)
}

/// `[skill level, think time ms]` for a Play difficulty (1–8).
#[wasm_bindgen]
pub fn level_settings(level: u8) -> Answer {
    json(&play::level_settings(level))
}

/// The `go` command of a depth search (with the same node cap as the desktop).
#[wasm_bindgen]
pub fn go_depth(depth: u32) -> String {
    uci::go_command(Limit::Depth(depth)).0
}

/// The `go` command of a timed search.
#[wasm_bindgen]
pub fn go_movetime(ms: u32) -> String {
    uci::go_command(Limit::MoveTime(u64::from(ms))).0
}

/// The engine's chosen move from everything it printed (`lines_json`).
#[wasm_bindgen]
pub fn best_move(lines_json: &str) -> Answer {
    let lines: Vec<String> = read(lines_json)?;
    Ok(analysis_from_lines(&lines).map_err(text)?.best_move)
}

/// Fails unless `fen` is a legal position.
#[wasm_bindgen]
pub fn check_fen(fen: &str) -> Result<(), String> {
    uci::check_fen(fen).map_err(text)
}

/// Checks an analysis request like the server does (`POST /api/analyse`).
#[wasm_bindgen]
pub fn check_request(fens_json: &str, moves_json: &str, depth: Option<u32>) -> Result<(), String> {
    review::check_request(
        &read::<Vec<String>>(fens_json)?,
        &read::<Vec<String>>(moves_json)?,
        depth,
    )
}

/// A game review, fed one engine search at a time, in game order.
#[wasm_bindgen]
pub struct GameReview {
    review: Review<'static>,
    fens: Vec<String>,
    next: usize,
}

#[wasm_bindgen]
impl GameReview {
    /// `fens_json`: every position; `moves_json`: the UCI move between each pair.
    #[wasm_bindgen(constructor)]
    pub fn new(fens_json: &str, moves_json: &str) -> Result<GameReview, String> {
        let fens: Vec<String> = read(fens_json)?;
        let moves: Vec<String> = read(moves_json)?;
        let openings = Openings::shared()?;
        Ok(Self {
            review: Review::new(fens.clone(), moves, openings),
            fens,
            next: 0,
        })
    }

    /// Adds the next position's search (everything the engine printed, up to
    /// `bestmove`) and returns its eval as the page receives it.
    pub fn push(&mut self, lines_json: &str) -> Answer {
        let lines: Vec<String> = read(lines_json)?;
        let fen = self
            .fens
            .get(self.next)
            .ok_or("every position is reviewed")?;
        let analysis = analysis_from_lines(&lines).map_err(text)?;
        let depth = analysis.info.depth;
        let eval = analysis.into_eval(fen);
        let out = self
            .review
            .push(eval, depth)
            .ok_or("every position is reviewed")?;
        self.next += 1;
        json(&out)
    }

    /// `[White, Black]` game accuracy so far.
    pub fn game_accuracy(&self) -> Answer {
        json(&self.review.game_accuracy())
    }
}

/// Rates one Play move (`POST /api/rate`). `searches_json` maps each FEN of
/// the request to everything the engine printed for it.
#[wasm_bindgen]
pub fn rate(request_json: &str, searches_json: &str) -> Answer {
    let request: RateRequest = read(request_json)?;
    let searches: HashMap<String, Vec<String>> = read(searches_json)?;
    let openings = Openings::shared()?;
    let rating = rate_with(&request, openings, |fen| {
        let lines = searches
            .get(fen)
            .ok_or_else(|| format!("no search for {fen}"))?;
        Ok(analysis_from_lines(lines)?.into_eval(fen))
    })
    .map_err(text)?;
    json(&rating)
}

/// Lichess games URL for `user` (checks the name like the server).
#[wasm_bindgen]
pub fn lichess_url(user: &str, max: usize) -> Answer {
    import::lichess_url(user, max).map_err(text)
}

/// chess.com list-of-months URL for `user`.
#[wasm_bindgen]
pub fn chesscom_archives_url(user: &str, max: usize) -> Answer {
    import::chesscom_archives_url(user, max).map_err(text)
}

/// Month URLs (newest first) from chess.com's list of months.
#[wasm_bindgen]
pub fn chesscom_months(archives_json: &str) -> Answer {
    json(&import::chesscom_months(archives_json).map_err(text)?)
}

/// PGN texts (newest first) from one chess.com month.
#[wasm_bindgen]
pub fn chesscom_month_pgns(month_json: &str) -> Answer {
    json(&import::chesscom_month_pgns(month_json).map_err(text)?)
}
