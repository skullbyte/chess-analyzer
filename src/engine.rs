//! Talks to Stockfish over UCI (Universal Chess Interface): we write text
//! commands to its stdin and read `info ...` / `bestmove ...` lines back.

use serde::{Deserialize, Serialize};

use crate::classify::PositionEval;
use shakmaty::fen::Fen;
use shakmaty::{CastlingMode, Chess, Color};
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

/// Engine evaluation, from the point of view of the side to move.
/// Serialized as `{"cp": 32}` or `{"mate": -3}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Score {
    /// Centipawns: 100 = one pawn of advantage.
    Cp(i32),
    /// Forced mate in N moves (negative = we get mated).
    Mate(i32),
}

/// Who moves in `fen` (second field); anything but "b" counts as White.
pub fn side_to_move(fen: &str) -> Color {
    if fen.split_whitespace().nth(1) == Some("b") {
        Color::Black
    } else {
        Color::White
    }
}

/// Engines score for the side to move; this flips it to White's view,
/// so + always means White is better. `fen` is the analysed position.
pub fn white_pov(score: Score, fen: &str) -> Score {
    if side_to_move(fen) == Color::White {
        return score;
    }
    match score {
        Score::Cp(cp) => Score::Cp(-cp),
        Score::Mate(n) => Score::Mate(-n),
    }
}

/// One `info` line from the engine, reduced to what we need.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    /// 1 = best line, 2 = second best… (only above 1 with the MultiPV option).
    pub multipv: u32,
    pub depth: u32,
    pub score: Score,
    /// Principal variation: the line the engine expects, in UCI moves (e2e4).
    pub pv: Vec<String>,
}

/// Parses a UCI `info` line. Returns `None` for lines without depth + score.
pub fn parse_info(line: &str) -> Option<Info> {
    let mut words = line.split_whitespace();
    if words.next()? != "info" {
        return None;
    }
    let (mut depth, mut score, mut pv) = (None, None, Vec::new());
    let mut multipv = 1;
    while let Some(word) = words.next() {
        match word {
            "depth" => depth = words.next()?.parse().ok(),
            "multipv" => multipv = words.next()?.parse().ok()?,
            "score" => {
                let kind = words.next()?;
                let value: i32 = words.next()?.parse().ok()?;
                score = match kind {
                    "cp" => Some(Score::Cp(value)),
                    "mate" => Some(Score::Mate(value)),
                    _ => None,
                };
            }
            // `pv` is always last: the rest of the line is the move list.
            "pv" => pv = words.by_ref().map(String::from).collect(),
            _ => {}
        }
    }
    Some(Info {
        multipv,
        depth: depth?,
        score: score?,
        pv,
    })
}

/// When the engine should stop searching.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    /// Search to this many plies (half-moves). Slow but repeatable.
    Depth(u32),
    /// Think for exactly this many milliseconds.
    MoveTime(u64),
}

/// Maximum time to review one whole game: 3 minutes.
pub const GAME_BUDGET_MS: u64 = 180_000;

/// Name of the Stockfish program shipped next to ours in the downloads (its own
/// name, so it never clashes with a Stockfish the system already has).
const STOCKFISH_FILE: &str = if cfg!(windows) {
    "chess-analyzer-stockfish.exe"
} else {
    "chess-analyzer-stockfish"
};

/// Stockfish binary: `$STOCKFISH` if set, else the one shipped next to this
/// program, else a local build in ~/.local/bin, else `stockfish` from PATH.
pub fn stockfish_path() -> String {
    let setting = std::env::var("STOCKFISH").ok();
    let exe = std::env::current_exe().ok();
    let home = std::env::var("HOME").ok();
    pick_stockfish(
        setting.as_deref(),
        exe.as_deref().and_then(Path::parent),
        home.as_deref(),
        |path| path.is_file(),
    )
}

/// [`stockfish_path`] with its inputs passed in, so it can be tested.
fn pick_stockfish(
    setting: Option<&str>,
    exe_dir: Option<&Path>,
    home: Option<&str>,
    exists: impl Fn(&Path) -> bool,
) -> String {
    if let Some(path) = setting {
        return path.to_string();
    }
    let bundled = exe_dir.map(|dir| dir.join(STOCKFISH_FILE));
    let local = home.map(|home| Path::new(home).join(".local/bin/stockfish"));
    [bundled, local]
        .into_iter()
        .flatten()
        .find(|path| exists(path))
        .map_or_else(
            || "stockfish".to_string(),
            |path| path.to_string_lossy().into_owned(),
        )
}

/// Engine priority when `$ANALYSIS_NICE` isn't set: below normal, so the
/// computer stays responsive while a game is analysed.
const DEFAULT_NICE: u32 = 10;

/// Threads for `cpus` CPUs: a quarter (at least one) stays free for everything else.
fn default_threads(cpus: usize) -> usize {
    cpus.saturating_sub((cpus / 4).max(1)).max(1)
}

/// Search threads. `$ANALYSIS_THREADS` overrides the default (e.g. to use every CPU).
pub fn analysis_threads() -> usize {
    let allowed = std::thread::available_parallelism().map_or(1, |n| n.get());
    threads_from(env_number("ANALYSIS_THREADS"), allowed)
}

/// Threads from an optional setting, kept between 1 and the `allowed` CPUs.
fn threads_from(setting: Option<u32>, allowed: usize) -> usize {
    setting.map_or(default_threads(allowed), |n| (n as usize).clamp(1, allowed))
}

/// Engine priority from a `$ANALYSIS_NICE` value: 0 = normal … 19 = lowest.
fn nice_level(setting: Option<&str>) -> u32 {
    setting
        .and_then(|s| s.trim().parse::<u32>().ok())
        .map_or(DEFAULT_NICE, |n| n.min(19))
}

/// Starts the engine process below normal priority (unless `$ANALYSIS_NICE=0`).
#[cfg(unix)]
fn spawn_engine(path: &str) -> io::Result<Child> {
    let nice = nice_level(std::env::var("ANALYSIS_NICE").ok().as_deref());
    let piped =
        |command: &mut Command| command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn();
    if nice > 0 {
        let lowered = piped(
            Command::new("nice")
                .arg("-n")
                .arg(nice.to_string())
                .arg(path),
        );
        // No `nice` program on this system: run at normal priority instead.
        if !matches!(&lowered, Err(e) if e.kind() == io::ErrorKind::NotFound) {
            return lowered;
        }
    }
    piped(&mut Command::new(path))
}

/// Starts the engine process below normal priority (unless `$ANALYSIS_NICE=0`).
#[cfg(windows)]
fn spawn_engine(path: &str) -> io::Result<Child> {
    use std::os::windows::process::CommandExt;
    const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
    // Stockfish is a console program: without this, Windows opens a black
    // console window for every engine the analysis starts.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut flags = CREATE_NO_WINDOW;
    if nice_level(std::env::var("ANALYSIS_NICE").ok().as_deref()) > 0 {
        flags |= BELOW_NORMAL_PRIORITY_CLASS;
    }
    let mut command = Command::new(path);
    command.creation_flags(flags);
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()
}

/// Memory for all analysis engines together when `$ANALYSIS_MEMORY_MB` isn't set.
const DEFAULT_MEMORY_MB: u32 = 4096;
/// What one analysis engine takes: its neural network (~250 MB) plus its hash.
const ENGINE_MEMORY_MB: u32 = 300;
/// Hash per analysis engine: each search starts fresh, so a small one is enough.
pub const ENGINE_HASH_MB: u32 = 32;

/// Analysis memory from a `$ANALYSIS_MEMORY_MB` value (at least one engine's worth).
fn memory_setting(setting: Option<&str>) -> u32 {
    setting
        .and_then(|s| s.trim().parse::<u32>().ok())
        .map_or(DEFAULT_MEMORY_MB, |n| n.max(ENGINE_MEMORY_MB))
}

/// Memory the analysis engines may use together, in MB.
pub fn analysis_memory_mb() -> u32 {
    memory_setting(std::env::var("ANALYSIS_MEMORY_MB").ok().as_deref())
}

fn env_number(name: &str) -> Option<u32> {
    std::env::var(name).ok()?.trim().parse().ok()
}

/// How much of the computer an analysis may use, picked in the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    /// Two engines and ~600 MB: for older or busy computers.
    Light,
    /// The settings (three quarters of the threads, 4 GB, or the env variables).
    #[default]
    Balanced,
    /// Every thread, with memory for one engine on each.
    Max,
}

/// Processor threads and memory an analysis may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    pub threads: usize,
    pub memory_mb: u32,
}

/// The budget for `profile` on a computer with `cpus` threads.
/// `balanced` is what the settings allow.
pub fn profile_budget(profile: Profile, cpus: usize, balanced: Budget) -> Budget {
    let cpus = cpus.max(1);
    match profile {
        Profile::Light => Budget {
            threads: cpus.min(2),
            memory_mb: 2 * ENGINE_MEMORY_MB,
        },
        Profile::Balanced => balanced,
        Profile::Max => Budget {
            threads: cpus,
            memory_mb: balanced.memory_mb.max(cpus as u32 * ENGINE_MEMORY_MB),
        },
    }
}

/// The budget for `profile` on this computer.
pub fn analysis_budget(profile: Profile) -> Budget {
    let cpus = std::thread::available_parallelism().map_or(1, |n| n.get());
    let balanced = Budget {
        threads: analysis_threads(),
        memory_mb: analysis_memory_mb(),
    };
    profile_budget(profile, cpus, balanced)
}

/// How a game's analysis is split between engines running at the same time.
/// One thread per engine is fastest: Stockfish wastes time coordinating threads
/// on short searches, and a single-threaded search always gives the same result.
#[derive(Debug, Clone, Copy)]
pub struct EngineLayout {
    pub engines: usize,
    pub threads_each: usize,
    pub hash_each_mb: u32,
}

/// One engine per thread, as many as `memory_mb` allows and never more than
/// `positions`. Leftover threads stay unused (`threads / engines`, rounded down):
/// changing that would change the search, and so the results.
pub fn engine_layout(threads: usize, memory_mb: u32, positions: usize) -> EngineLayout {
    let threads = threads.max(1);
    let by_memory = (memory_mb / ENGINE_MEMORY_MB) as usize;
    let engines = threads.min(by_memory).min(positions).max(1);
    EngineLayout {
        engines,
        // Never more: a search on several threads differs from run to run.
        threads_each: 1,
        hash_each_mb: ENGINE_HASH_MB,
    }
}

/// Starts the engine at `path` for analysis, with `threads` threads and
/// `hash_mb` of memory.
pub fn start_analysis_engine(path: &str, threads: usize, hash_mb: u32) -> io::Result<Engine> {
    let mut engine = Engine::start(path)?;
    engine.set_option("Threads", &threads.to_string())?;
    engine.set_option("Hash", &hash_mb.to_string())?;
    // The second-best line tells us if a move was the only good one.
    engine.set_option("MultiPV", "2")?;
    Ok(engine)
}

/// Starts one Stockfish with every analysis thread (terminal mode). Fast, but
/// unlike the app's review its numbers can vary slightly from run to run.
pub fn start_full_power() -> io::Result<Engine> {
    let hash_mb = (analysis_memory_mb() / 2).min(1024);
    start_analysis_engine(&stockfish_path(), analysis_threads(), hash_mb)
}

/// Shortest think time per position, so long games still get a real search.
pub const MIN_MOVETIME_MS: u64 = 500;
/// Cap for depth searches: a few sharp positions take a minute to reach depth 22
/// and would hold up the whole review; the deepest result so far is used. A
/// node count (about 10 s on one modern thread), not a time: it stops at the
/// same point on every run and every machine, so a review never changes.
pub const DEPTH_CAP_NODES: u64 = 15_000_000;
/// Time guard for depth searches, only for very slow machines (the node cap
/// comes first on anything at least 4× slower than a 2022 desktop thread).
pub const DEPTH_SAFETY_MS: u64 = 60_000;

/// Splits a whole-game time budget evenly between its positions.
pub fn time_per_position(budget_ms: u64, positions: u64) -> u64 {
    if positions == 0 {
        return budget_ms;
    }
    (budget_ms / positions).max(MIN_MOVETIME_MS)
}

/// Result of analysing one position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Analysis {
    /// The deepest best line the engine sent.
    pub info: Info,
    /// The deepest second-best line, if MultiPV ≥ 2 and there was another legal move.
    pub second: Option<Info>,
    pub best_move: String,
}

impl Analysis {
    /// The eval as the classifier wants it: every score from White's side.
    pub fn into_eval(self, fen: &str) -> PositionEval {
        PositionEval {
            score: white_pov(self.info.score, fen),
            second: self.second.map(|s| white_pov(s.score, fen)),
            best_move: self.best_move,
            pv: self.info.pv,
        }
    }
}

/// How long the UCI handshake and `setoption` may take.
const SETUP_TIMEOUT: Duration = Duration::from_secs(30);
/// Extra time on top of a search limit before we give up on the engine.
const SEARCH_GRACE: Duration = Duration::from_secs(30);

/// Rejects anything that is not a legal chess position. This also blocks
/// newlines, which could otherwise smuggle extra UCI commands to the engine.
pub fn check_fen(fen: &str) -> io::Result<()> {
    let legal = !fen.contains(['\n', '\r'])
        && fen
            .parse::<Fen>()
            .is_ok_and(|f| f.into_position::<Chess>(CastlingMode::Standard).is_ok());
    if legal {
        Ok(())
    } else {
        Err(io::Error::other(format!("invalid FEN: {fen:?}")))
    }
}

/// A running Stockfish process. Its output is read on a separate thread and
/// handed over through a channel, so every wait can have a timeout.
pub struct Engine {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    /// When set to true (e.g. by a "cancel" request), the running search is stopped.
    stop: Option<Arc<AtomicBool>>,
}

impl Engine {
    /// Starts the engine binary (e.g. "stockfish") and does the UCI handshake.
    pub fn start(path: &str) -> io::Result<Self> {
        let mut child = spawn_engine(path)?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("no stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("no stdout"))?;
        let (sender, lines) = mpsc::channel();
        // Ends by itself when the engine exits (EOF) or the Engine is dropped.
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        let mut engine = Engine {
            child,
            stdin,
            lines,
            stop: None,
        };
        // A wrong path behind `nice` still starts (nice itself runs), then
        // exits at once: name the program so the error says what failed.
        let handshake = (|| {
            engine.send("uci")?;
            engine.read_until("uciok", SETUP_TIMEOUT)?;
            engine.send("isready")?;
            engine.read_until("readyok", SETUP_TIMEOUT)
        })();
        handshake.map_err(|e| io::Error::new(e.kind(), format!("{path}: {e}")))?;
        Ok(engine)
    }

    /// Analyses the position given as FEN until `limit` is reached.
    pub fn analyse(&mut self, fen: &str, limit: Limit) -> io::Result<Analysis> {
        check_fen(fen)?;
        self.send(&format!("position fen {fen}"))?;
        let search_ms = match limit {
            // UCI stops at whichever limit comes first.
            Limit::Depth(depth) => {
                self.send(&format!(
                    "go depth {depth} nodes {DEPTH_CAP_NODES} movetime {DEPTH_SAFETY_MS}"
                ))?;
                DEPTH_SAFETY_MS
            }
            Limit::MoveTime(ms) => {
                self.send(&format!("go movetime {ms}"))?;
                ms
            }
        };
        let lines = self.read_until("bestmove", Duration::from_millis(search_ms) + SEARCH_GRACE)?;
        // Newest lines are the deepest, so search from the end. "lowerbound" /
        // "upperbound" lines are provisional scores, so skip them.
        let deepest = |multipv: u32| {
            lines
                .iter()
                .rev()
                .filter(|line| !line.contains("bound"))
                .filter_map(|line| parse_info(line))
                .find(|info| info.multipv == multipv)
        };
        let info = deepest(1).ok_or_else(|| io::Error::other("engine sent no score"))?;
        let second = deepest(2);
        let best_move = lines
            .last()
            .and_then(|line| line.split_whitespace().nth(1))
            .unwrap_or("(none)")
            .to_string();
        Ok(Analysis {
            info,
            second,
            best_move,
        })
    }

    /// Lets another thread stop searches by setting `flag` to true.
    pub fn set_stop_flag(&mut self, flag: Arc<AtomicBool>) {
        self.stop = Some(flag);
    }

    /// Sets a UCI option (e.g. "Threads", "Hash") and waits until the engine applied it.
    pub fn set_option(&mut self, name: &str, value: &str) -> io::Result<()> {
        self.send(&format!("setoption name {name} value {value}"))?;
        self.send("isready")?;
        let lines = self.read_until("readyok", SETUP_TIMEOUT)?;
        // Stockfish answers unknown options with "No such option: ...".
        match lines.iter().find(|line| line.contains("No such option")) {
            Some(line) => Err(io::Error::other(line.clone())),
            None => Ok(()),
        }
    }

    /// Forgets everything from earlier searches, so the next one depends only on
    /// its position (with one thread, the same position then gives the same result).
    pub fn new_search(&mut self) -> io::Result<()> {
        self.send("ucinewgame")?;
        self.send("isready")?;
        self.read_until("readyok", SETUP_TIMEOUT).map(|_| ())
    }

    fn send(&mut self, command: &str) -> io::Result<()> {
        writeln!(self.stdin, "{command}")?;
        self.stdin.flush()
    }

    /// Reads lines until one starts with `prefix`; returns all of them.
    /// Fails if that takes longer than `timeout` or the engine exits.
    fn read_until(&mut self, prefix: &str, timeout: Duration) -> io::Result<Vec<String>> {
        let deadline = Instant::now() + timeout;
        let mut lines = Vec::new();
        let mut stop_sent = false;
        loop {
            // Checked before every line, so a busy engine (many info lines)
            // still stops at once; it answers "stop" with its bestmove.
            if !stop_sent
                && self
                    .stop
                    .as_ref()
                    .is_some_and(|f| f.load(Ordering::Relaxed))
            {
                self.send("stop")?;
                stop_sent = true;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            // Wake up every 0.1 s to check the stop flag.
            let line = match self
                .lines
                .recv_timeout(left.min(Duration::from_millis(100)))
            {
                Ok(line) => line,
                Err(RecvTimeoutError::Timeout) if !left.is_zero() => continue,
                Err(RecvTimeoutError::Timeout) => {
                    return Err(io::Error::other(format!(
                        "engine timed out waiting for {prefix}"
                    )));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(io::Error::other("engine closed its output"));
                }
            };
            let done = line.starts_with(prefix);
            lines.push(line);
            if done {
                return Ok(lines);
            }
        }
    }
}

impl Drop for Engine {
    /// Asks the engine to quit; kills it if it hasn't exited after 2 s,
    /// so a stuck Stockfish can never outlive its analysis.
    fn drop(&mut self) {
        let _ = self.send("stop");
        let _ = self.send("quit");
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_flag_ends_a_long_search_quickly() {
        let start = crate::golden::START_FEN;
        let mut engine = Engine::start("stockfish").unwrap();
        let flag = Arc::new(AtomicBool::new(false));
        engine.set_stop_flag(flag.clone());
        let setter = thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            flag.store(true, Ordering::Relaxed);
        });
        let begun = Instant::now();
        let result = engine.analyse(start, Limit::MoveTime(20_000));
        setter.join().unwrap();
        assert!(result.is_ok(), "stopped search still returns a move");
        assert!(
            begun.elapsed() < Duration::from_secs(3),
            "took {:?}",
            begun.elapsed()
        );
    }

    #[test]
    fn rejects_fens_that_could_inject_commands() {
        let start = crate::golden::START_FEN;
        assert!(check_fen(start).is_ok());
        assert!(check_fen(&format!("{start}\ngo infinite")).is_err());
        assert!(check_fen("not a fen").is_err());
        let mut engine = Engine::start("stockfish").unwrap();
        let evil = format!("{start}\nsetoption name Hash value 900000");
        assert!(engine.analyse(&evil, Limit::Depth(1)).is_err());
    }

    #[test]
    fn engine_layout_always_one_thread_per_engine() {
        let l = |threads, memory, positions| {
            let x = engine_layout(threads, memory, positions);
            (x.engines, x.threads_each)
        };
        // Enough memory: one single-threaded engine per thread.
        assert_eq!(l(24, 8192, 100), (24, 1));
        assert_eq!(l(6, 4096, 100), (6, 1));
        assert_eq!(l(1, 4096, 100), (1, 1));
        assert_eq!(l(0, 4096, 100), (1, 1));
        // Memory caps the engines (300 MB each). Spare threads stay unused: a
        // search on several threads gives a different result on every run.
        assert_eq!(l(18, 4096, 100), (13, 1));
        assert_eq!(l(24, 1200, 100), (4, 1));
        assert_eq!(l(24, 100, 100), (1, 1));
        // Never more engines than positions, and still one thread each.
        assert_eq!(l(24, 8192, 2), (2, 1));
        assert_eq!(l(24, 8192, 1), (1, 1));
        assert_eq!(l(24, 8192, 0), (1, 1));
        assert_eq!(engine_layout(24, 8192, 100).hash_each_mb, ENGINE_HASH_MB);
    }

    #[test]
    fn analysis_memory_reads_the_setting() {
        assert_eq!(memory_setting(None), 4096);
        assert_eq!(memory_setting(Some("8192")), 8192);
        assert_eq!(memory_setting(Some("10")), 300);
        assert_eq!(memory_setting(Some("abc")), 4096);
    }

    /// Needs the real `stockfish` binary in PATH.
    #[test]
    fn single_thread_fresh_searches_are_repeatable() {
        let fen = "2kr2nr/ppp3p1/2nq3p/1Nb1p3/3p4/3P1N1P/PPPBQPP1/2KR3R w - - 2 13";
        let mut engine = start_analysis_engine("stockfish", 1, ENGINE_HASH_MB).unwrap();
        let search = |engine: &mut Engine| {
            engine.new_search().unwrap();
            let a = engine.analyse(fen, Limit::Depth(12)).unwrap();
            (
                a.info.score,
                a.info.depth,
                a.best_move,
                a.second.map(|s| s.score),
            )
        };
        let first = search(&mut engine);
        engine
            .analyse("8/8/8/8/8/8/8/K6k w - - 0 1", Limit::Depth(8))
            .unwrap();
        assert_eq!(search(&mut engine), first);
    }

    #[test]
    fn light_profile_uses_two_engines_and_little_memory() {
        let balanced = Budget {
            threads: 18,
            memory_mb: 4096,
        };
        assert_eq!(
            profile_budget(Profile::Light, 24, balanced),
            Budget {
                threads: 2,
                memory_mb: 600
            }
        );
        // A one-thread machine still gets one.
        let tiny = Budget {
            threads: 1,
            memory_mb: 4096,
        };
        assert_eq!(
            profile_budget(Profile::Light, 1, tiny),
            Budget {
                threads: 1,
                memory_mb: 600
            }
        );
    }

    #[test]
    fn balanced_profile_keeps_the_settings() {
        let balanced = Budget {
            threads: 6,
            memory_mb: 4096,
        };
        assert_eq!(profile_budget(Profile::Balanced, 8, balanced), balanced);
    }

    #[test]
    fn max_profile_uses_every_thread_with_room_for_each_engine() {
        let balanced = Budget {
            threads: 18,
            memory_mb: 4096,
        };
        // 24 threads x 300 MB = 7200 MB, more than the 4096 setting.
        assert_eq!(
            profile_budget(Profile::Max, 24, balanced),
            Budget {
                threads: 24,
                memory_mb: 7200
            }
        );
        // Never less memory than the setting already allows.
        let roomy = Budget {
            threads: 6,
            memory_mb: 8192,
        };
        assert_eq!(
            profile_budget(Profile::Max, 8, roomy),
            Budget {
                threads: 8,
                memory_mb: 8192
            }
        );
        // With the max budget every thread gets its own engine.
        let max = profile_budget(Profile::Max, 24, balanced);
        assert_eq!(engine_layout(max.threads, max.memory_mb, 100).engines, 24);
    }

    #[test]
    fn profile_reads_from_json_names() {
        let p: Profile = serde_json::from_str("\"light\"").unwrap();
        assert_eq!(p, Profile::Light);
        let p: Profile = serde_json::from_str("\"max\"").unwrap();
        assert_eq!(p, Profile::Max);
        assert_eq!(Profile::default(), Profile::Balanced);
    }

    #[test]
    fn stockfish_setting_wins() {
        let everything = |_: &Path| true;
        let found = pick_stockfish(
            Some("/opt/sf"),
            Some(Path::new("/app")),
            Some("/home/u"),
            everything,
        );
        assert_eq!(found, "/opt/sf");
    }

    #[test]
    fn stockfish_next_to_the_app_comes_next() {
        let only_bundled = |p: &Path| p.starts_with("/app");
        let found = pick_stockfish(None, Some(Path::new("/app")), Some("/home/u"), only_bundled);
        assert_eq!(
            found,
            Path::new("/app").join(STOCKFISH_FILE).to_string_lossy()
        );
        // Bundled one present but also a local build: the bundled one is used.
        let both = |_: &Path| true;
        let found = pick_stockfish(None, Some(Path::new("/app")), Some("/home/u"), both);
        assert_eq!(
            found,
            Path::new("/app").join(STOCKFISH_FILE).to_string_lossy()
        );
    }

    #[test]
    fn stockfish_falls_back_to_local_build_then_path() {
        let only_local = |p: &Path| p.starts_with("/home/u");
        let found = pick_stockfish(None, Some(Path::new("/app")), Some("/home/u"), only_local);
        let expected = Path::new("/home/u").join(".local/bin/stockfish");
        assert_eq!(found, expected.to_string_lossy());
        let nothing = |_: &Path| false;
        assert_eq!(
            pick_stockfish(None, Some(Path::new("/app")), Some("/home/u"), nothing),
            "stockfish"
        );
        assert_eq!(pick_stockfish(None, None, None, nothing), "stockfish");
    }

    #[test]
    fn default_threads_leave_a_quarter_free() {
        assert_eq!(default_threads(24), 18);
        assert_eq!(default_threads(16), 12);
        assert_eq!(default_threads(8), 6);
        assert_eq!(default_threads(4), 3);
        assert_eq!(default_threads(3), 2);
        assert_eq!(default_threads(2), 1);
        assert_eq!(default_threads(1), 1);
        assert_eq!(default_threads(0), 1);
    }

    #[test]
    fn thread_setting_overrides_the_default_within_the_cpus() {
        assert_eq!(threads_from(None, 16), 12); // default: a quarter free
        assert_eq!(threads_from(Some(16), 16), 16); // every CPU, on purpose
        assert_eq!(threads_from(Some(64), 16), 16); // never more than there are
        assert_eq!(threads_from(Some(0), 16), 1); // never zero
        assert_eq!(threads_from(Some(3), 1), 1);
    }

    #[test]
    fn nice_level_reads_the_setting() {
        assert_eq!(nice_level(None), 10);
        assert_eq!(nice_level(Some("0")), 0);
        assert_eq!(nice_level(Some("5")), 5);
        assert_eq!(nice_level(Some(" 7 ")), 7);
        assert_eq!(nice_level(Some("40")), 19);
        assert_eq!(nice_level(Some("-3")), 10);
        assert_eq!(nice_level(Some("abc")), 10);
    }

    /// Needs the real `stockfish` binary in PATH.
    #[test]
    #[cfg(target_os = "linux")]
    fn engine_runs_at_low_priority() {
        if std::env::var("ANALYSIS_NICE").is_ok() {
            return; // an explicit override wins
        }
        // Field 19 of /proc/<pid>/stat is the nice value (index 16 after the name).
        let nice_of = |pid: &str| -> i32 {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
            let after_name = stat.rsplit_once(')').unwrap().1;
            after_name
                .split_whitespace()
                .nth(16)
                .unwrap()
                .parse()
                .unwrap()
        };
        let engine = Engine::start("stockfish").unwrap();
        let ours = nice_of("self");
        let engine_nice = nice_of(&engine.child.id().to_string());
        // `nice` adds to our own priority (the OS caps it at 19).
        assert_eq!(engine_nice, (ours + 10).min(19), "ours {ours}");
    }

    #[test]
    fn white_pov_flips_only_when_black_to_move() {
        let white = "8/8/8/8/8/8/8/K6k w - - 0 1";
        let black = "8/8/8/8/8/8/8/K6k b - - 0 1";
        assert_eq!(white_pov(Score::Cp(50), white), Score::Cp(50));
        assert_eq!(white_pov(Score::Cp(50), black), Score::Cp(-50));
        assert_eq!(white_pov(Score::Mate(2), black), Score::Mate(-2));
    }

    #[test]
    fn score_serializes_as_small_json() {
        let cp = serde_json::to_string(&Score::Cp(32)).unwrap();
        assert_eq!(cp, r#"{"cp":32}"#);
        let mate = serde_json::to_string(&Score::Mate(-3)).unwrap();
        assert_eq!(mate, r#"{"mate":-3}"#);
    }

    #[test]
    fn parses_centipawn_line() {
        let line = "info depth 12 seldepth 16 multipv 1 score cp 32 nodes 19250 \
                    nps 111271 hashfull 6 tbhits 0 time 173 pv e2e4 c7c5 g1f3";
        let info = parse_info(line).unwrap();
        assert_eq!(info.depth, 12);
        assert_eq!(info.score, Score::Cp(32));
        assert_eq!(info.pv, vec!["e2e4", "c7c5", "g1f3"]);
    }

    #[test]
    fn reads_multipv_number() {
        let line = "info depth 10 multipv 2 score cp -15 pv d2d4";
        assert_eq!(parse_info(line).unwrap().multipv, 2);
        let single = "info depth 10 score cp 5 pv e2e4";
        assert_eq!(parse_info(single).unwrap().multipv, 1);
    }

    #[test]
    fn full_power_returns_two_lines() {
        let mut engine = Engine::start("stockfish").unwrap();
        engine.set_option("MultiPV", "2").unwrap();
        let start = crate::golden::START_FEN;
        let result = engine.analyse(start, Limit::Depth(8)).unwrap();
        let second = result.second.unwrap();
        assert_ne!(second.pv[0], result.info.pv[0]);
    }

    #[test]
    fn parses_mate_line() {
        let info = parse_info("info depth 20 score mate -3 pv h7h8").unwrap();
        assert_eq!(info.score, Score::Mate(-3));
    }

    #[test]
    fn ignores_lines_without_score() {
        assert_eq!(parse_info("info depth 1 currmove e2e4"), None);
        assert_eq!(parse_info("bestmove e2e4"), None);
    }

    /// Needs the real `stockfish` binary in PATH.
    #[test]
    fn stockfish_finds_mate_in_one() {
        let mut engine = Engine::start("stockfish").unwrap();
        engine.set_option("Threads", "2").unwrap();
        engine.set_option("Hash", "64").unwrap();
        let result = engine
            .analyse("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1", Limit::Depth(10))
            .unwrap();
        assert_eq!(result.best_move, "a1a8");
        assert_eq!(result.info.score, Score::Mate(1));
    }

    #[test]
    fn splits_game_budget_between_positions() {
        // 3 minutes over 80 positions = 2.25 s each.
        assert_eq!(time_per_position(180_000, 80), 2250);
        // Never below the floor, even for very long games.
        assert_eq!(time_per_position(180_000, 10_000), MIN_MOVETIME_MS);
        assert_eq!(time_per_position(180_000, 0), 180_000);
    }

    /// The fake-engine test checks the command; this one checks real Stockfish.
    #[test]
    #[ignore = "slow: two real searches of ~10 s"]
    fn a_capped_search_gives_the_same_result_every_time() {
        // Depth 60 would take hours: the node cap stops it, at the same point
        // on every run (a time cap would stop wherever the clock says).
        let search = || {
            let mut engine = start_analysis_engine("stockfish", 1, ENGINE_HASH_MB).unwrap();
            let started = Instant::now();
            let result = engine
                .analyse(crate::golden::START_FEN, Limit::Depth(60))
                .unwrap();
            (result, started.elapsed())
        };
        let (first, took) = search();
        let (second, _) = search();
        assert!(took < Duration::from_millis(DEPTH_SAFETY_MS), "{took:?}");
        assert!(
            first.info.depth > 10 && first.info.depth < 60,
            "depth {}",
            first.info.depth
        );
        assert_eq!(first.info, second.info);
        assert_eq!(first.second, second.second);
        assert_eq!(first.best_move, second.best_move);
    }

    #[test]
    fn movetime_search_finds_mate() {
        let mut engine = Engine::start("stockfish").unwrap();
        let result = engine
            .analyse("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1", Limit::MoveTime(200))
            .unwrap();
        assert_eq!(result.best_move, "a1a8");
    }
}

/// Engine handling against `examples/fake_engine.rs`: exact, instant, and
/// able to misbehave on purpose (silent, never pausing, crashing).
#[cfg(test)]
mod fake_engine_tests {
    use super::*;
    use crate::golden::fake_engine;

    const START: &str = crate::golden::START_FEN;

    fn fake(mode: &str) -> Engine {
        let mut engine = Engine::start(&fake_engine()).unwrap();
        engine.set_option("FakeMode", mode).unwrap();
        engine
    }

    #[test]
    fn searches_send_exactly_their_limits() {
        let mut engine = fake("limits");
        // "limits" echoes the limits it was given as its line of moves: a node
        // cap (the same on every machine) and a far time limit only as a guard.
        let deep = engine.analyse(START, Limit::Depth(7)).unwrap();
        assert_eq!(deep.info.depth, 7);
        assert_eq!(
            deep.info.pv.join(" "),
            "depth 7 nodes 15000000 movetime 60000"
        );
        let timed = engine.analyse(START, Limit::MoveTime(1234)).unwrap();
        assert_eq!(timed.info.pv.join(" "), "movetime 1234");
    }

    #[test]
    fn answers_belong_to_the_position_asked() {
        let mut engine = fake("normal");
        for (fen, ply) in [
            (START, 2),
            (
                "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
                3,
            ),
            ("8/8/8/4k3/8/8/4P3/4K3 b - - 0 40", 81),
        ] {
            let analysis = engine.analyse(fen, Limit::Depth(3)).unwrap();
            assert_eq!(analysis.info.score, Score::Cp(ply), "{fen}");
            assert_eq!(analysis.best_move, "e2e4");
            assert_eq!(analysis.second, None);
        }
    }

    #[test]
    fn second_line_comes_from_multipv_2() {
        let analysis = fake("two").analyse(START, Limit::Depth(4)).unwrap();
        assert_eq!(analysis.info.score, Score::Cp(2));
        let second = analysis.second.unwrap();
        assert_eq!((second.multipv, second.score), (2, Score::Cp(-98)));
        assert_eq!(second.pv, ["d2d4"]);
    }

    #[test]
    fn finished_game_has_no_best_move() {
        let analysis = fake("over").analyse(START, Limit::Depth(4)).unwrap();
        assert_eq!(analysis.best_move, "(none)");
        assert_eq!(analysis.info.score, Score::Mate(0));
    }

    /// Runs `search` with the stop flag raised after `delay`; returns how long it took.
    fn stopped_after(mut engine: Engine, delay: Duration) -> Duration {
        let flag = Arc::new(AtomicBool::new(false));
        engine.set_stop_flag(flag.clone());
        let raiser = thread::spawn(move || {
            thread::sleep(delay);
            flag.store(true, Ordering::Relaxed);
        });
        let started = Instant::now();
        let analysis = engine.analyse(START, Limit::Depth(30)).unwrap();
        assert_eq!(analysis.best_move, "e2e4");
        raiser.join().unwrap();
        started.elapsed()
    }

    #[test]
    fn stop_flag_stops_a_silent_engine() {
        let took = stopped_after(fake("silent"), Duration::from_millis(50));
        assert!(took < Duration::from_secs(2), "{took:?}");
    }

    /// An engine that never pauses between lines must still be stopped
    /// (the flag used to be read only during pauses).
    #[test]
    fn stop_flag_stops_an_engine_that_never_pauses() {
        let took = stopped_after(fake("chatty"), Duration::from_millis(50));
        assert!(took < Duration::from_secs(2), "{took:?}");
    }

    #[test]
    fn a_crashing_engine_is_an_error_not_a_hang() {
        let started = Instant::now();
        let err = fake("crash").analyse(START, Limit::Depth(4)).unwrap_err();
        assert_eq!(err.to_string(), "engine closed its output");
        assert!(started.elapsed() < Duration::from_secs(2));
        // The normal mode crashes on a position with halfmove clock 77.
        let marked = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 77 50";
        assert!(fake("normal").analyse(marked, Limit::Depth(4)).is_err());
    }

    #[test]
    fn unknown_options_are_errors() {
        let mut engine = fake("normal");
        let err = engine.set_option("NotARealOption", "1").unwrap_err();
        assert_eq!(err.to_string(), "No such option: NotARealOption");
        assert!(engine.set_option("Threads", "2").is_ok());
    }

    /// A program that exits at once (not an engine) is named in the error.
    #[cfg(unix)]
    #[test]
    fn a_program_that_is_not_an_engine_is_named() {
        let err = Engine::start("true").err().unwrap().to_string();
        // It may exit before we write (broken pipe) or after (no output):
        // either way the error names it.
        assert!(
            err == "true: engine closed its output" || err == "true: Broken pipe (os error 32)",
            "{err}"
        );
    }
}

/// Exact output frozen in `tests/golden/` (see `golden.rs`).
#[cfg(test)]
mod golden_tests {
    use super::*;
    use crate::golden::{check, fixture_text};

    /// Real Stockfish 19 lines plus odd ones: every line → what we read from it.
    #[test]
    fn golden_parse_info_lines() {
        let out: String = fixture_text("uci_lines.txt")
            .lines()
            .map(|line| format!("{line:?}\n  => {:?}\n", parse_info(line)))
            .collect();
        check("parse_info.txt", &out);
    }

    #[test]
    fn golden_white_pov() {
        let mut out = String::new();
        for fen in [
            "8/8/8/8/8/8/8/k6K w - - 0 1",
            "8/8/8/8/8/8/8/k6K b - - 0 1",
            "8/8/8/8/8/8/8/k6K",
            "",
            "8/8/8/8/8/8/8/k6K x - - 0 1",
        ] {
            for score in [
                Score::Cp(35),
                Score::Cp(-7),
                Score::Cp(0),
                Score::Mate(3),
                Score::Mate(-1),
                Score::Mate(0),
            ] {
                out += &format!("{fen:?} {score:?} => {:?}\n", white_pov(score, fen));
            }
        }
        check("white_pov.txt", &out);
    }
}
