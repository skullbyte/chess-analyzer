//! Local web server: serves the page and a small JSON API.
//!
//! - `GET  /`              the page (static/index.html, built into the binary)
//! - `GET  /api/games`     `?source=lichess|chesscom&user=NAME` → games as JSON
//! - `POST /api/pgn`       PGN text in the body → games as JSON
//! - `POST /api/analyse`   `{"fens": [...], "depth": null}` → starts the engine
//! - `GET  /api/progress`  evaluations found so far; the page polls this

use std::collections::{BTreeMap, VecDeque};
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{Html, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::assets;
use crate::classify::{Openings, PositionEval};
use crate::engine::{self, Limit};
use crate::game::{self, BoxError, Game};
use crate::import;
use crate::play::{self, Played};
use crate::review::{Eval, Review};

/// Only this PC can open the page. Use "0.0.0.0:8080" to allow the local network.
pub const ADDRESS: &str = "127.0.0.1:8080";
const GAMES_TO_FETCH: usize = 20;

/// State of the current (or last) analysis, shared with the engine thread.
#[derive(Default, Clone, Serialize)]
struct Progress {
    /// Increases with every analysis, so the page can ignore results of an older one.
    job: u64,
    /// Set by `/api/cancel`; the engine thread checks it and stops.
    #[serde(skip)]
    cancel: Arc<AtomicBool>,
    total: usize,
    evals: Vec<Eval>,
    running: bool,
    error: Option<String>,
    /// [White, Black] game accuracy (Lichess method), 0–100.
    game_accuracy: [Option<f64>; 2],
}

type Shared = Arc<Mutex<Progress>>;

/// How many finished reviews are kept, so reopening a game is instant.
const CACHED_REVIEWS: usize = 50;

/// What identifies a review: the same game searched to the same depth.
#[derive(Clone, PartialEq, Eq)]
struct CacheKey {
    fens: Vec<String>,
    moves: Vec<String>,
    depth: u32,
}

/// The result of a finished review.
#[derive(Clone)]
struct Done {
    evals: Vec<Eval>,
    game_accuracy: [Option<f64>; 2],
}

/// The last [`CACHED_REVIEWS`] finished reviews, least recently used first.
struct ReviewCache {
    entries: VecDeque<(CacheKey, Done)>,
}

impl ReviewCache {
    const fn new() -> Self {
        Self {
            entries: VecDeque::new(),
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }

    /// The stored review, which becomes the most recently used.
    fn get(&mut self, key: &CacheKey) -> Option<Done> {
        let i = self.entries.iter().position(|(k, _)| k == key)?;
        let entry = self.entries.remove(i)?;
        let done = entry.1.clone();
        self.entries.push_back(entry);
        Some(done)
    }

    /// Stores a review, replacing an older one of the same game.
    fn put(&mut self, key: CacheKey, done: Done) {
        self.entries.retain(|(k, _)| *k != key);
        self.entries.push_back((key, done));
        while self.entries.len() > CACHED_REVIEWS {
            self.entries.pop_front();
        }
    }
}

static CACHE: Mutex<ReviewCache> = Mutex::new(ReviewCache::new());

fn cache_key(request: &AnalyseRequest) -> CacheKey {
    CacheKey {
        fens: request.fens.clone(),
        moves: request.moves.clone(),
        depth: request.depth.unwrap_or(DEFAULT_DEPTH),
    }
}
type ApiError = (StatusCode, String);

/// Locks the shared state. If a thread panicked while holding it, keep going.
fn lock(shared: &Shared) -> MutexGuard<'_, Progress> {
    shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Starts the server and blocks until it stops.
/// Program and arguments that open `url` in the default browser on `os`
/// (a value of `std::env::consts::OS`).
fn browser_command<'a>(os: &str, url: &'a str) -> (&'static str, Vec<&'a str>) {
    match os {
        "windows" => ("cmd", vec!["/C", "start", "", url]),
        "macos" => ("open", vec![url]),
        _ => ("xdg-open", vec![url]),
    }
}

/// Opens the page in the default browser; if that fails, the address is printed anyway.
fn open_browser(url: &str) {
    let (program, args) = browser_command(std::env::consts::OS, url);
    if let Err(err) = std::process::Command::new(program).args(args).spawn() {
        eprintln!("couldn't open the browser ({err}): open {url} yourself");
    }
}

/// Runs the web app. With `open`, also opens it in the browser once it's ready.
/// Every page and API route, without any networking. The browser version
/// serves it on 127.0.0.1:8080 (see `serve`); the desktop app hands the
/// window's requests to it directly, so it opens no port at all.
pub fn router() -> Router {
    Router::new()
        .route("/", get(page))
        .route("/app.css", get(styles))
        .route("/app.js", get(script))
        .route("/api/games", get(games))
        .route("/api/pgn", post(pgn))
        .route("/api/analyse", post(analyse))
        .route("/api/progress", get(progress))
        .route("/api/cancel", post(cancel))
        .route("/img/{name}", get(image))
        .route("/api/legal", get(legal))
        .route("/api/move", post(player_move))
        .route("/api/engine-move", post(engine_reply))
        .route("/api/rate", post(rate_move))
        .layer(middleware::from_fn(strict_headers))
        .with_state(Shared::default())
}

pub fn serve(open: bool) -> Result<(), BoxError> {
    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(async {
        // Over the network, also refuse requests from other websites.
        let app = router().layer(middleware::from_fn(local_only));
        let listener = tokio::net::TcpListener::bind(ADDRESS).await?;
        println!("chess-analyzer running on http://{ADDRESS}");
        if open {
            open_browser(&format!("http://{ADDRESS}"));
        }
        axum::serve(listener, app).await?;
        Ok::<(), BoxError>(())
    })
}

const ALLOWED_HOSTS: [&str; 2] = ["127.0.0.1:8080", "localhost:8080"];
const ALLOWED_ORIGINS: [&str; 2] = ["http://127.0.0.1:8080", "http://localhost:8080"];

/// Only our own page may use the API. Blocks other websites in your browser
/// from starting analyses here (cross-site requests and DNS rebinding).
async fn local_only(request: Request, next: Next) -> Result<Response, StatusCode> {
    let headers = request.headers();
    let text = |name| {
        headers
            .get(name)
            .and_then(|v: &HeaderValue| v.to_str().ok())
    };
    let host_ok = text(header::HOST).is_some_and(|h| ALLOWED_HOSTS.contains(&h));
    // No Origin header = not a cross-site browser request (e.g. same-page GET, curl).
    let origin_ok = text(header::ORIGIN).is_none_or(|o| ALLOWED_ORIGINS.contains(&o));
    if host_ok && origin_ok {
        Ok(next.run(request).await)
    } else {
        Err(StatusCode::FORBIDDEN)
    }
}

async fn page() -> Html<&'static str> {
    Html(include_str!("../static/index.html"))
}

async fn styles() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("../static/app.css"),
    )
}

async fn script() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../static/app.js"),
    )
}

/// Sent with every response. The page may only run its own script and style
/// files; images and sounds may also come from Lichess (lichess1.org).
const SECURITY_HEADERS: [(&str, &str); 4] = [
    (
        "content-security-policy",
        "default-src 'self'; script-src 'self'; style-src 'self'; \
         img-src 'self' https://lichess1.org; media-src 'self' https://lichess1.org; \
         connect-src 'self'; object-src 'none'; base-uri 'none'; \
         frame-ancestors 'none'; form-action 'self'",
    ),
    ("x-content-type-options", "nosniff"),
    ("referrer-policy", "no-referrer"),
    ("x-frame-options", "DENY"),
];

async fn strict_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    for (name, value) in SECURITY_HEADERS {
        response.headers_mut().insert(
            header::HeaderName::from_static(name),
            header::HeaderValue::from_static(value),
        );
    }
    response
}

#[derive(Deserialize)]
struct GamesQuery {
    source: String,
    user: String,
}

async fn games(Query(query): Query<GamesQuery>) -> Result<Json<Vec<Game>>, ApiError> {
    run_blocking(move || {
        let pgn = match query.source.as_str() {
            "lichess" => import::lichess(&query.user, GAMES_TO_FETCH)?,
            "chesscom" => import::chesscom(&query.user, GAMES_TO_FETCH)?,
            other => return Err(format!("unknown source: {other}").into()),
        };
        game::parse_pgn(&pgn)
    })
    .await
}

async fn pgn(body: String) -> Result<Json<Vec<Game>>, ApiError> {
    run_blocking(move || game::parse_pgn(&body)).await
}

/// Runs slow, blocking work (network, parsing) off the async threads.
async fn run_blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, BoxError> + Send + 'static,
) -> Result<Json<T>, ApiError> {
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(value)) => Ok(Json(value)),
        Ok(Err(err)) => Err((StatusCode::BAD_REQUEST, err.to_string())),
        Err(err) => Err((StatusCode::INTERNAL_SERVER_ERROR, err.to_string())),
    }
}

#[derive(Deserialize)]
struct AnalyseRequest {
    /// Positions to evaluate: the start position, then the one after each move.
    fens: Vec<String>,
    /// UCI moves: `moves[i]` turns `fens[i]` into `fens[i + 1]`.
    moves: Vec<String>,
    /// Search depth. `None` = [`DEFAULT_DEPTH`].
    depth: Option<u32>,
    /// How much of the computer to use.
    #[serde(default)]
    profile: engine::Profile,
}

/// Longest game we analyse (positions), and deepest search allowed.
const MAX_POSITIONS: usize = 600;
const MAX_DEPTH: u32 = 40;

/// The first four FEN fields (board, turn, castling, en passant).
fn position_key(fen: &str) -> String {
    fen.split_whitespace().take(4).collect::<Vec<_>>().join(" ")
}

/// Checks the whole request before any engine starts: sizes, every FEN, and
/// that `moves[i]` really turns `fens[i]` into `fens[i + 1]`.
fn validate(request: &AnalyseRequest) -> Result<(), String> {
    let n = request.fens.len();
    if n == 0 || n > MAX_POSITIONS {
        return Err(format!("need 1–{MAX_POSITIONS} positions, got {n}"));
    }
    if request.moves.len() + 1 != n {
        return Err("need exactly one move between each pair of positions".into());
    }
    if request.depth.is_some_and(|d| d == 0 || d > MAX_DEPTH) {
        return Err(format!("depth must be 1–{MAX_DEPTH}"));
    }
    // Every FEN, not only the first: a bad one must fail now, not mid-run.
    for fen in &request.fens {
        engine::check_fen(fen).map_err(|e| e.to_string())?;
    }
    for (i, uci) in request.moves.iter().enumerate() {
        let played = play::apply_move(&request.fens[i], uci, &[]).map_err(|e| e.to_string())?;
        if position_key(&played.played.fen_after) != position_key(&request.fens[i + 1]) {
            return Err(format!("move {uci} does not lead to position {}", i + 1));
        }
    }
    Ok(())
}

async fn analyse(
    State(shared): State<Shared>,
    Json(request): Json<AnalyseRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    validate(&request).map_err(|msg| (StatusCode::BAD_REQUEST, msg))?;
    let key = cache_key(&request); // built before locking: it copies every FEN
    let (job, cancel) = {
        let mut progress = lock(&shared);
        if progress.running {
            let msg = "an analysis is already running".to_string();
            return Err((StatusCode::CONFLICT, msg));
        }
        let job = progress.job + 1;
        let cached = CACHE.lock().unwrap_or_else(|e| e.into_inner()).get(&key);
        if let Some(done) = cached {
            *progress = Progress {
                job,
                total: request.fens.len(),
                evals: done.evals,
                game_accuracy: done.game_accuracy,
                ..Progress::default()
            };
            eprintln!("analysis {job}: from the cache");
            return Ok(Json(serde_json::json!({ "job": job })));
        }
        *progress = Progress {
            job,
            total: request.fens.len(),
            running: true,
            ..Progress::default()
        };
        (job, progress.cancel.clone())
    };
    // The engine talks over blocking pipes, so it gets its own thread.
    thread::spawn(move || {
        // Logged to the journal: `journalctl --user -u chess-analyzer`.
        let started = std::time::Instant::now();
        let layout = layout_for(&request);
        eprintln!(
            "analysis {job} started: {} positions, depth {:?}, {} engines x {} threads",
            request.fens.len(),
            request.depth,
            layout.engines,
            layout.threads_each
        );
        // catch_unwind: even if something panics, `running` goes back to false
        // and the next analysis can start (otherwise every request gets 409).
        let result = panic::catch_unwind(AssertUnwindSafe(|| {
            run_analysis(
                &shared,
                &request,
                &engine::stockfish_path(),
                layout,
                &cancel,
            )
        }))
        .unwrap_or_else(|_| Err("internal error (panic) during analysis".into()));
        let mut progress = lock(&shared);
        progress.running = false;
        match result {
            Ok(()) => {
                eprintln!("analysis {job} finished in {:.1?}", started.elapsed());
                let done = Done {
                    evals: progress.evals.clone(),
                    game_accuracy: progress.game_accuracy,
                };
                CACHE
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .put(key, done);
            }
            Err(err) => {
                eprintln!(
                    "analysis {job} stopped after {:.1?}: {err}",
                    started.elapsed()
                );
                progress.error = Some(err.to_string());
            }
        }
    });
    Ok(Json(serde_json::json!({ "job": job })))
}

/// Stops the running analysis (the engine gets `stop` within ~0.1 s).
#[derive(Deserialize)]
struct CancelQuery {
    /// The page's own analysis. Without it, whatever is running stops.
    job: Option<u64>,
}

async fn cancel(State(shared): State<Shared>, Query(query): Query<CancelQuery>) -> StatusCode {
    let progress = lock(&shared);
    if cancels(&progress, query.job) {
        progress.cancel.store(true, Ordering::Relaxed);
    }
    StatusCode::NO_CONTENT
}

/// True if a cancel request for `job` should stop the analysis in `progress`:
/// a page may only stop its own, so two open tabs don't stop each other.
fn cancels(progress: &Progress, job: Option<u64>) -> bool {
    progress.running && job.is_none_or(|job| job == progress.job)
}

/// Results that may arrive in any order, released strictly in order.
struct InOrder<T> {
    waiting: BTreeMap<usize, T>,
    next: usize,
}

impl<T> Default for InOrder<T> {
    fn default() -> Self {
        Self {
            waiting: BTreeMap::new(),
            next: 0,
        }
    }
}

impl<T> InOrder<T> {
    /// Stores item `i` and returns every item that is now next in line.
    fn push(&mut self, i: usize, item: T) -> Vec<(usize, T)> {
        self.waiting.insert(i, item);
        let mut ready = Vec::new();
        while let Some(item) = self.waiting.remove(&self.next) {
            ready.push((self.next, item));
            self.next += 1;
        }
        ready
    }

    /// How many items have been released.
    fn done(&self) -> usize {
        self.next
    }
}

/// One analysed position: its evaluation and the depth reached.
type Searched = (PositionEval, u32);

/// Depth when the page doesn't ask for one: about what chess.com's Game Review uses.
const DEFAULT_DEPTH: u32 = 22;

/// How many engines and threads each a request gets (its profile, this PC).
fn layout_for(request: &AnalyseRequest) -> engine::EngineLayout {
    let budget = engine::analysis_budget(request.profile);
    engine::engine_layout(budget.threads, budget.memory_mb, request.fens.len())
}

/// Every position is searched to a fixed depth (the default, or the one asked for).
fn search_limit(depth: Option<u32>) -> Limit {
    Limit::Depth(depth.unwrap_or(DEFAULT_DEPTH))
}

/// Analyses every position with several engines at once (each takes the next
/// position nobody has started yet), then reviews the moves in game order.
fn run_analysis(
    shared: &Shared,
    request: &AnalyseRequest,
    engine_path: &str,
    layout: engine::EngineLayout,
    cancel: &Arc<AtomicBool>,
) -> Result<(), BoxError> {
    let openings = Openings::shared()?;
    let n = request.fens.len();
    let limit = search_limit(request.depth);
    let next = AtomicUsize::new(0);
    let (sender, results) = mpsc::channel::<(usize, Result<Searched, String>)>();
    thread::scope(|scope| {
        for _ in 0..layout.engines {
            let sender = sender.clone();
            let next = &next;
            scope.spawn(move || {
                engine_worker(
                    engine_path,
                    &request.fens,
                    layout,
                    limit,
                    next,
                    cancel,
                    &sender,
                )
            });
        }
        drop(sender);
        let mut review = Review::new(&request.fens, &request.moves, openings);
        let mut in_order = InOrder::default();
        for (i, searched) in results {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let searched = match searched {
                Ok(searched) => searched,
                Err(err) => {
                    cancel.store(true, Ordering::Relaxed); // stop the other engines too
                    return Err(err.into());
                }
            };
            for (_, (current, depth)) in in_order.push(i, searched) {
                publish(shared, &mut review, current, depth);
            }
        }
        if cancel.load(Ordering::Relaxed) || in_order.done() < n {
            return Err("cancelled".into());
        }
        Ok(())
    })
}

/// One engine's loop: starts Stockfish, then searches the next position
/// nobody has taken until none are left, the run is cancelled or a search fails.
fn engine_worker(
    engine_path: &str,
    fens: &[String],
    layout: engine::EngineLayout,
    limit: Limit,
    next: &AtomicUsize,
    cancel: &Arc<AtomicBool>,
    sender: &mpsc::Sender<(usize, Result<Searched, String>)>,
) {
    let mut engine = match engine::start_analysis_engine(
        engine_path,
        layout.threads_each,
        layout.hash_each_mb,
    ) {
        Ok(engine) => engine,
        Err(err) => {
            let _ = sender.send((0, Err(err.to_string())));
            return;
        }
    };
    engine.set_stop_flag(cancel.clone());
    loop {
        let i = next.fetch_add(1, Ordering::Relaxed);
        if i >= fens.len() || cancel.load(Ordering::Relaxed) {
            break;
        }
        let fen = &fens[i];
        let searched = engine
            .new_search()
            .and_then(|()| engine.analyse(fen, limit))
            .map(|analysis| {
                let depth = analysis.info.depth;
                (analysis.into_eval(fen), depth)
            })
            .map_err(|e| e.to_string());
        let failed = searched.is_err();
        if sender.send((i, searched)).is_err() || failed {
            break;
        }
    }
}

/// Reviews the next position and shows it to the page.
fn publish(shared: &Shared, review: &mut Review, current: PositionEval, depth: u32) {
    let Some(eval) = review.push(current, depth) else {
        return;
    };
    let game_accuracy = review.game_accuracy();
    let mut progress = lock(shared);
    progress.game_accuracy = game_accuracy;
    progress.evals.push(eval);
}

/// Images built into the binary: piece SVGs and classification icons.
async fn image(
    Path(name): Path<String>,
) -> Result<([(header::HeaderName, &'static str); 2], &'static [u8]), StatusCode> {
    let (bytes, kind) = assets::get(&name).ok_or(StatusCode::NOT_FOUND)?;
    Ok((
        [
            (header::CONTENT_TYPE, kind),
            (header::CACHE_CONTROL, "max-age=86400"),
        ],
        bytes,
    ))
}

async fn progress(State(shared): State<Shared>) -> Json<Progress> {
    Json(lock(&shared).clone())
}

// ---------- playing against Stockfish ----------

#[derive(Deserialize)]
struct FenQuery {
    fen: String,
}

async fn legal(Query(query): Query<FenQuery>) -> Result<Json<Vec<String>>, ApiError> {
    run_blocking(move || play::legal_moves(&query.fen)).await
}

#[derive(Deserialize)]
struct MoveRequest {
    fen: String,
    uci: String,
    /// Earlier positions of the game, for threefold repetition.
    #[serde(default)]
    history: Vec<String>,
}

async fn player_move(Json(request): Json<MoveRequest>) -> Result<Json<Played>, ApiError> {
    run_blocking(move || play::apply_move(&request.fen, &request.uci, &request.history)).await
}

#[derive(Deserialize)]
struct EngineRequest {
    fen: String,
    /// 1 (easiest) to 8 (full strength).
    level: u8,
    #[serde(default)]
    history: Vec<String>,
}

async fn engine_reply(Json(request): Json<EngineRequest>) -> Result<Json<Played>, ApiError> {
    run_blocking(move || play::engine_move(&request.fen, request.level, &request.history)).await
}

/// Rates one move of a Play game (the page asks for each move in turn).
async fn rate_move(
    Json(request): Json<crate::rate::RateRequest>,
) -> Result<Json<crate::rate::Rating>, ApiError> {
    run_blocking(move || crate::rate::rate(&request)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sends one request straight to the router, the way the desktop app does: no port.
    fn ask(uri: &str, host: &str) -> axum::response::Response {
        use tower::ServiceExt;
        let request = axum::http::Request::get(uri)
            .header(header::HOST, host)
            .body(axum::body::Body::empty())
            .unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(router().oneshot(request)).unwrap()
    }

    #[test]
    fn router_serves_the_page_without_a_network_port() {
        let page = ask("/", "localhost");
        assert_eq!(page.status(), StatusCode::OK);
        assert!(page.headers().contains_key("content-security-policy"));
        assert_eq!(ask("/app.js", "localhost").status(), StatusCode::OK);
        assert_eq!(
            ask("/img/brilliant.svg", "localhost").status(),
            StatusCode::OK
        );
    }

    #[test]
    fn router_reads_posted_games_without_a_network_port() {
        use tower::ServiceExt;
        let request = axum::http::Request::post("/api/pgn")
            .header(header::HOST, "localhost")
            .body(axum::body::Body::from("1. e4 e5 2. Nf3 *"))
            .unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let response = runtime.block_on(router().oneshot(request)).unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = runtime
            .block_on(axum::body::to_bytes(response.into_body(), usize::MAX))
            .unwrap();
        assert!(String::from_utf8_lossy(&body).contains("Nf3"));
    }

    fn post(uri: &str, json: &str) -> (StatusCode, String) {
        use tower::ServiceExt;
        let request = axum::http::Request::post(uri)
            .header(header::HOST, "localhost")
            .header(header::CONTENT_TYPE, "application/json")
            .body(axum::body::Body::from(json.to_string()))
            .unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let response = runtime.block_on(router().oneshot(request)).unwrap();
        let status = response.status();
        let body = runtime
            .block_on(axum::body::to_bytes(response.into_body(), usize::MAX))
            .unwrap();
        (status, String::from_utf8_lossy(&body).into_owned())
    }

    #[test]
    fn rate_endpoint_answers_a_book_move_and_refuses_nonsense() {
        // 1.e4 is opening theory: answered without needing the engine's verdict.
        if crate::engine::Engine::start(&crate::engine::stockfish_path()).is_err() {
            eprintln!("no Stockfish here: skipping");
            return;
        }
        let (status, body) = post(
            "/api/rate",
            r#"{"fen_before":"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
                "fen_after":"rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
                "uci":"e2e4","earlier_fen":null}"#,
        );
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(body.contains(r#""classification":"theory""#), "{body}");
        // A move that doesn't fit the positions is a 400 with a message, not a crash.
        let (status, body) = post(
            "/api/rate",
            r#"{"fen_before":"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
                "fen_after":"rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
                "uci":"d2d4"}"#,
        );
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        // Missing fields are refused by the JSON reader.
        let (status, _) = post("/api/rate", r#"{"uci":"e2e4"}"#);
        assert!(status.is_client_error());
    }

    #[test]
    fn page_runs_only_its_own_code() {
        let csp = SECURITY_HEADERS
            .iter()
            .find(|(name, _)| *name == "content-security-policy")
            .map(|(_, value)| *value)
            .unwrap();
        assert!(csp.contains("default-src 'self'"));
        assert!(csp.contains("script-src 'self';"));
        assert!(!csp.contains("unsafe-inline") && !csp.contains("unsafe-eval"));
        assert!(csp.contains("frame-ancestors 'none'"));
        // The only outside site: Lichess's piece images and sounds.
        let outside: Vec<&str> = csp
            .split_whitespace()
            .filter(|w| w.starts_with("https://"))
            .map(|w| w.trim_end_matches(';'))
            .collect();
        assert!(
            outside.iter().all(|w| *w == "https://lichess1.org"),
            "{outside:?}"
        );
    }

    #[test]
    fn every_response_tells_the_browser_to_be_strict() {
        let names: Vec<&str> = SECURITY_HEADERS.iter().map(|(name, _)| *name).collect();
        for needed in [
            "content-security-policy",
            "x-content-type-options",
            "referrer-policy",
        ] {
            assert!(names.contains(&needed), "missing {needed}");
        }
    }

    fn key(name: &str) -> CacheKey {
        CacheKey {
            fens: vec![name.to_string()],
            moves: vec![],
            depth: 22,
        }
    }

    fn done(accuracy: f64) -> Done {
        Done {
            evals: vec![],
            game_accuracy: [Some(accuracy), None],
        }
    }

    fn cached_accuracy(cache: &mut ReviewCache, name: &str) -> Option<f64> {
        cache.get(&key(name)).and_then(|d| d.game_accuracy[0])
    }

    #[test]
    fn cache_returns_only_what_was_stored() {
        let mut cache = ReviewCache::new();
        assert!(cache.get(&key("a")).is_none());
        cache.put(key("a"), done(80.0));
        assert_eq!(cached_accuracy(&mut cache, "a"), Some(80.0));
        assert!(cache.get(&key("b")).is_none());
        // Same game at another depth is a different review.
        let deeper = CacheKey {
            depth: 26,
            ..key("a")
        };
        assert!(cache.get(&deeper).is_none());
    }

    #[test]
    fn cache_replaces_a_review_of_the_same_game() {
        let mut cache = ReviewCache::new();
        cache.put(key("a"), done(80.0));
        cache.put(key("a"), done(90.0));
        assert_eq!(cache.len(), 1);
        assert_eq!(cached_accuracy(&mut cache, "a"), Some(90.0));
    }

    #[test]
    fn cache_forgets_the_least_recently_used_review() {
        let mut cache = ReviewCache::new();
        for i in 0..CACHED_REVIEWS {
            cache.put(key(&i.to_string()), done(i as f64));
        }
        // Opening "0" again makes "1" the oldest.
        assert!(cache.get(&key("0")).is_some());
        cache.put(key("new"), done(1.0));
        assert_eq!(cache.len(), CACHED_REVIEWS);
        assert!(cache.get(&key("1")).is_none());
        assert!(cache.get(&key("0")).is_some());
        assert!(cache.get(&key("new")).is_some());
    }

    #[test]
    fn browser_is_opened_with_the_system_tool() {
        let url = "http://127.0.0.1:8080";
        assert_eq!(browser_command("linux", url), ("xdg-open", vec![url]));
        assert_eq!(browser_command("macos", url), ("open", vec![url]));
        // `start` is built into cmd; the empty "" is the window title.
        assert_eq!(
            browser_command("windows", url),
            ("cmd", vec!["/C", "start", "", url])
        );
    }

    #[test]
    fn a_page_only_cancels_its_own_analysis() {
        let running = Progress {
            job: 7,
            running: true,
            ..Progress::default()
        };
        assert!(cancels(&running, Some(7)));
        assert!(!cancels(&running, Some(6))); // another tab's job
        assert!(cancels(&running, None)); // no job given: stop whatever runs
        let idle = Progress {
            job: 7,
            ..Progress::default()
        };
        assert!(!cancels(&idle, Some(7)));
        assert!(!cancels(&idle, None));
    }

    #[test]
    fn default_search_is_depth_22() {
        assert_eq!(search_limit(None), Limit::Depth(22));
        assert_eq!(search_limit(Some(20)), Limit::Depth(20));
        assert_eq!(search_limit(Some(26)), Limit::Depth(26));
    }

    #[test]
    fn in_order_releases_only_the_next_items() {
        let mut buffer = InOrder::default();
        assert!(buffer.push(2, 'c').is_empty());
        assert!(buffer.push(1, 'b').is_empty());
        assert_eq!(buffer.push(0, 'a'), vec![(0, 'a'), (1, 'b'), (2, 'c')]);
        assert_eq!(buffer.push(3, 'd'), vec![(3, 'd')]);
        assert!(buffer.push(5, 'f').is_empty());
        assert_eq!(buffer.done(), 4);
    }

    /// Needs the real `stockfish` binary in PATH.
    #[test]
    fn parallel_analysis_keeps_every_eval_on_its_position() {
        let request = ruy_lopez_request();
        let shared = Shared::default();
        let cancel = Arc::new(AtomicBool::new(false));
        let fake = crate::golden::fake_engine();
        run_analysis(&shared, &request, &fake, FOUR_ENGINES, &cancel).unwrap();
        let progress = lock(&shared);
        assert_eq!(progress.evals.len(), request.fens.len());
        // The fake engine scores each position with its own ply number, so
        // every eval must sit exactly on the position it was searched for,
        // whichever of the four engines finished first.
        for (i, eval) in progress.evals.iter().enumerate() {
            // Ply number as the engine said it (side to move), then turned
            // to White's view like every eval the page gets.
            let ply = i32::try_from(i).unwrap() + 2;
            let white_view = match engine::side_to_move(&request.fens[i]) {
                shakmaty::Color::White => ply,
                shakmaty::Color::Black => -ply,
            };
            assert_eq!(eval.score, engine::Score::Cp(white_view), "position {i}");
            assert_eq!(eval.depth, 10);
        }
        assert!(progress.evals[0].classification.is_none());
        assert!(
            progress.evals[1..]
                .iter()
                .all(|e| e.classification.is_some())
        );
        assert!(progress.game_accuracy.iter().all(Option::is_some));
    }

    const FOUR_ENGINES: engine::EngineLayout = engine::EngineLayout {
        engines: 4,
        threads_each: 1,
        hash_each_mb: 16,
    };

    /// 1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Bxc6 dxc6 5. Nxe5 Qd4, depth 10.
    fn ruy_lopez_request() -> AnalyseRequest {
        let moves = [
            "e2e4", "e7e5", "g1f3", "b8c6", "f1b5", "a7a6", "b5c6", "d7c6", "f3e5", "d8d4",
        ];
        let mut fens = vec![crate::golden::START_FEN.to_string()];
        for uci in moves {
            let next = play::apply_move(fens.last().unwrap(), uci, &[]).unwrap();
            fens.push(next.played.fen_after);
        }
        AnalyseRequest {
            fens,
            moves: moves.iter().map(|m| m.to_string()).collect(),
            depth: Some(10),
            profile: engine::Profile::Balanced,
        }
    }

    #[test]
    fn an_engine_crash_mid_game_stops_the_whole_run() {
        let mut request = ruy_lopez_request();
        // The fake engine crashes on a position whose halfmove clock is 77.
        let fen = request.fens[6].clone();
        let mut fields: Vec<&str> = fen.split_whitespace().collect();
        fields[4] = "77";
        request.fens[6] = fields.join(" ");
        let shared = Shared::default();
        let cancel = Arc::new(AtomicBool::new(false));
        let fake = crate::golden::fake_engine();
        let err = run_analysis(&shared, &request, &fake, FOUR_ENGINES, &cancel).unwrap_err();
        assert_eq!(err.to_string(), "engine closed its output");
        assert!(
            cancel.load(Ordering::Relaxed),
            "the other engines are told to stop"
        );
        // Positions before the crash may be shown; never one past a gap.
        assert!(lock(&shared).evals.len() <= 6);
    }

    #[test]
    fn cancelled_analysis_reports_cancelled() {
        let request = AnalyseRequest {
            fens: vec![crate::golden::START_FEN.to_string()],
            moves: vec![],
            depth: Some(30),
            profile: engine::Profile::Balanced,
        };
        let shared = Shared::default();
        let cancel = Arc::new(AtomicBool::new(true));
        let err = run_analysis(
            &shared,
            &request,
            "stockfish",
            layout_for(&request),
            &cancel,
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "cancelled");
        assert!(lock(&shared).evals.is_empty());
    }

    /// Every rule of `validate`, with its exact message.
    #[test]
    fn analysis_requests_are_checked_rule_by_rule() {
        let start = crate::golden::START_FEN.to_string();
        let after = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1".to_string();
        let ask = |fens: Vec<String>, moves: &[&str], depth: Option<u32>| {
            validate(&AnalyseRequest {
                fens,
                moves: moves.iter().map(|m| m.to_string()).collect(),
                depth,
                profile: engine::Profile::default(),
            })
        };
        let good = || vec![start.clone(), after.clone()];
        assert_eq!(ask(good(), &["e2e4"], None), Ok(()));
        assert_eq!(ask(good(), &["e2e4"], Some(1)), Ok(()));
        assert_eq!(ask(good(), &["e2e4"], Some(MAX_DEPTH)), Ok(()));
        let cases = [
            (
                ask(vec![], &[], None),
                "need 1–600 positions, got 0".to_string(),
            ),
            (
                ask(vec![start.clone(); MAX_POSITIONS + 1], &[], None),
                "need 1–600 positions, got 601".to_string(),
            ),
            (
                ask(good(), &[], None),
                "need exactly one move between each pair of positions".to_string(),
            ),
            (
                ask(good(), &["e2e4"], Some(0)),
                "depth must be 1–40".to_string(),
            ),
            (
                ask(good(), &["e2e4"], Some(MAX_DEPTH + 1)),
                "depth must be 1–40".to_string(),
            ),
            (
                ask(good(), &["d2d4"], None),
                "move d2d4 does not lead to position 1".to_string(),
            ),
            (
                ask(good(), &["e2e5"], None),
                "illegal move: e2e5".to_string(),
            ),
        ];
        for (got, message) in cases {
            assert_eq!(got, Err(message));
        }
    }

    #[test]
    fn analyse_endpoint_refuses_a_bad_request_before_any_engine() {
        let body = r#"{"fens": [], "moves": []}"#;
        let (status, text) = post("/api/analyse", body);
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(text, "need 1–600 positions, got 0");
    }

    #[test]
    fn every_fen_is_checked_before_any_engine_starts() {
        let start = crate::golden::START_FEN;
        let after = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
        let request = |second: &str| AnalyseRequest {
            fens: vec![start.into(), second.into()],
            moves: vec!["e2e4".into()],
            depth: None,
            profile: engine::Profile::default(),
        };
        assert!(validate(&request(after)).is_ok());
        // Same first four fields, then a smuggled engine command or junk.
        for bad in [
            format!("{after}\ngo infinite"),
            format!("{} - 0 1 junk", &after[..after.len() - 6]),
        ] {
            assert!(validate(&request(&bad)).is_err(), "{bad:?}");
        }
    }
}

/// Exact output frozen in `tests/golden/` (see `golden.rs`).
#[cfg(test)]
mod golden_tests {
    use super::*;
    use crate::classify::Classification;
    use crate::golden::{self, FIXTURES, check, pretty};

    /// The whole review of a game (labels, accuracies, openings, best moves)
    /// from recorded evals, exactly as the page receives it in `/api/progress`.
    fn review(fens: Vec<String>, moves: Vec<String>, evals: Vec<(PositionEval, u32)>) -> String {
        let request = AnalyseRequest {
            fens,
            moves,
            depth: None,
            profile: engine::Profile::default(),
        };
        let shared: Shared = Arc::default();
        let mut review = Review::new(&request.fens, &request.moves, Openings::shared().unwrap());
        for (eval, depth) in evals {
            publish(&shared, &mut review, eval, depth);
        }
        pretty(&*lock(&shared))
    }

    #[test]
    fn golden_review_of_every_fixture() {
        for name in FIXTURES {
            let game = golden::fixture_game(name);
            let out = review(
                golden::fens(&game),
                golden::moves(&game),
                golden::fixture_evals(name),
            );
            check(&format!("review_{name}.json"), &out);
        }
    }

    /// Every label the app can give must appear somewhere in the golden
    /// reviews, so no label's rules can change without a golden failing.
    #[test]
    fn golden_reviews_cover_every_label() {
        let mut seen = std::collections::BTreeSet::new();
        for name in FIXTURES.iter().map(|n| format!("review_{n}.json")) {
            let text = golden::fixture_text(&format!("../golden/{name}"));
            let value: serde_json::Value = serde_json::from_str(&text).unwrap();
            let mut stack = vec![&value];
            while let Some(v) = stack.pop() {
                match v {
                    serde_json::Value::Object(map) => {
                        if let Some(serde_json::Value::String(label)) = map.get("classification") {
                            seen.insert(label.clone());
                        }
                        stack.extend(map.values());
                    }
                    serde_json::Value::Array(items) => stack.extend(items),
                    _ => {}
                }
            }
        }
        let all: std::collections::BTreeSet<String> =
            Classification::ALL.iter().map(|c| c.name()).collect();
        let missing: Vec<_> = all.difference(&seen).collect();
        assert!(
            missing.is_empty(),
            "labels never produced by a golden: {missing:?}"
        );
    }
}
