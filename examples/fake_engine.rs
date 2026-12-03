//! A pretend UCI chess engine for tests: it answers at once and in known,
//! sometimes awkward ways, so the engine handling can be tested without
//! Stockfish and without waiting. Built by `cargo test`; never shipped.
//!
//! Pick a behaviour with `setoption name FakeMode value <mode>`:
//! - `normal` (default): bestmove e2e4, depth = the depth asked for, score in
//!   centipawns = the position's ply number (fullmove × 2, +1 if Black moves),
//!   so a test can tell which position an answer belongs to. A position whose
//!   halfmove clock is 77 makes the engine exit, like a crash.
//! - `limits`: its line of moves is the limits it was given ("depth 7 nodes …"),
//!   so a test sees the exact `go` command.
//! - `two`: also a second-best line (MultiPV 2) one pawn worse.
//! - `over`: the game is over: `info depth 0 score mate 0`, `bestmove (none)`.
//! - `silent`: says nothing until `stop`, then answers.
//! - `chatty`: prints info lines without a pause until `stop`.
//! - `crash`: exits as soon as it is asked to search.

use std::io::{self, BufRead};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

const OPTIONS: [&str; 5] = ["Threads", "Hash", "MultiPV", "Skill Level", "FakeMode"];

fn main() {
    let (sender, commands) = mpsc::channel::<String>();
    // Read stdin on its own thread, so "stop" arrives while we are printing.
    thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    let mut mode = String::from("normal");
    let mut fen = String::new();
    while let Ok(command) = commands.recv() {
        let words: Vec<&str> = command.split_whitespace().collect();
        match words.as_slice() {
            ["uci"] => {
                println!("id name FakeEngine");
                println!("option name FakeMode type string default normal");
                println!("uciok");
            }
            ["isready"] => println!("readyok"),
            ["quit"] => return,
            ["setoption", "name", rest @ ..] => {
                let value_at = rest
                    .iter()
                    .position(|w| *w == "value")
                    .unwrap_or(rest.len());
                let name = rest[..value_at].join(" ");
                let value = rest.get(value_at + 1..).unwrap_or_default().join(" ");
                if !OPTIONS.contains(&name.as_str()) {
                    println!("No such option: {name}");
                } else if name == "FakeMode" {
                    mode = value;
                }
            }
            ["position", "fen", rest @ ..] => fen = rest.join(" "),
            ["go", limits @ ..] => {
                let keep_running = search(&mode, &fen, limits, &commands);
                if !keep_running {
                    return;
                }
            }
            _ => {} // ucinewgame, stop with no search running, ...
        }
    }
}

/// Answers one `go`. Returns false when the engine should exit.
fn search(mode: &str, fen: &str, limits: &[&str], commands: &mpsc::Receiver<String>) -> bool {
    let asked = |name: &str| {
        let at = limits.iter().position(|w| *w == name)?;
        limits.get(at + 1)?.parse::<i64>().ok()
    };
    let depth = asked("depth").unwrap_or(1);
    let fields: Vec<&str> = fen.split_whitespace().collect();
    let ply = fields
        .get(5)
        .and_then(|n| n.parse::<i64>().ok())
        .unwrap_or(1)
        * 2
        + i64::from(fields.get(1) == Some(&"b"));
    match mode {
        "crash" => return false,
        _ if fields.get(4) == Some(&"77") => return false,
        "over" => {
            println!("info depth 0 score mate 0");
            println!("bestmove (none)");
        }
        "limits" => {
            println!(
                "info depth {depth} multipv 1 score cp 0 pv {}",
                limits.join(" ")
            );
            println!("bestmove e2e4");
        }
        "two" => {
            println!("info depth {depth} multipv 1 score cp {ply} pv e2e4");
            println!(
                "info depth {depth} multipv 2 score cp {} pv d2d4",
                ply - 100
            );
            println!("bestmove e2e4");
        }
        "silent" => {
            wait_for_stop(commands, || {});
            println!("info depth 1 score cp 0 pv e2e4");
            println!("bestmove e2e4");
        }
        "chatty" => {
            wait_for_stop(commands, || {
                println!("info depth 1 multipv 1 score cp 0 nodes 1 pv e2e4");
                thread::sleep(Duration::from_millis(1));
            });
            println!("bestmove e2e4");
        }
        _ => {
            println!("info depth {depth} multipv 1 score cp {ply} pv e2e4");
            println!("bestmove e2e4");
        }
    }
    true
}

/// Runs `between` over and over until a `stop` command arrives.
fn wait_for_stop(commands: &mpsc::Receiver<String>, mut between: impl FnMut()) {
    loop {
        match commands.try_recv() {
            Ok(command) if command.trim() == "stop" => return,
            Ok(_) => {}
            Err(mpsc::TryRecvError::Disconnected) => return,
            Err(mpsc::TryRecvError::Empty) => {
                between();
                thread::sleep(Duration::from_millis(1));
            }
        }
    }
}
