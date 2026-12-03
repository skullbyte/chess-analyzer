//! chess-analyzer: chess game review with Stockfish.
//!
//! The rules (labels, accuracy, PGN, legal moves, reading Stockfish's output)
//! build anywhere, also for the browser (WebAssembly). Everything that starts
//! processes, opens ports or uses the network is behind the `native` feature
//! (on by default).

pub mod classify;
pub mod game;
pub mod import;
pub mod play;
pub mod rate;
pub mod review;
pub mod uci;

#[cfg(feature = "native")]
pub mod assets;
#[cfg(feature = "desktop")]
pub mod desktop;
#[cfg(feature = "native")]
pub mod engine;
#[cfg(feature = "native")]
pub mod web;

#[cfg(test)]
mod golden;
