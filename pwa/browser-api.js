// The browser version (PWA): answers the page's /api/* requests inside the
// browser, as real fetch() responses with the same JSON as the desktop server
// (src/web.rs), so the page itself (static/app.js) is the desktop's, unchanged. The rules
// are the desktop's own Rust code compiled to WebAssembly (wasm/); Stockfish
// runs as stockfish.js in Web Workers (background threads), one per position
// at a time, single-threaded, so the same game always gets the same review.
"use strict";

(() => {
  const ENGINE_URL = "engine/stockfish-19-lite-single.js";
  const ready = wasm_bindgen({ module_or_path: "pkg/chess_analyzer_wasm_bg.wasm" });
  let wasm = null;
  ready.then(() => { wasm = wasm_bindgen; });
  // The network, for game imports (the page's own fetch is answered below).
  const network = window.fetch.bind(window);

  // Same values as the desktop (src/web.rs, src/rate.rs, src/engine.rs).
  // Depth 18: about 3× faster than 22 with Stockfish.js lite (0.9 s against
  // 2.8 s a position on one desktop core, 2026-12-04), so a phone reviews a
  // game in about half a minute. 20 and 22 stay in the settings.
  const DEFAULT_DEPTH = 18;
  const GAMES_TO_FETCH = 20;
  const RATE_MS = 600;
  const SETUP_MS = 30_000;
  const GRACE_MS = 30_000;
  const DEPTH_SAFETY_MS = 60_000;
  const CACHED_REVIEWS = 50;
  const RATE_CACHE_SIZE = 4096;
  const IDLE_CLOSE_MS = 2000;
  const ENGINE_HASH_MB = 32;

  /** An error the page reads like a refused server request. */
  const fail = (message, status = 400) => Object.assign(new Error(String(message)), { status });

  /** Runs `work` with wasm errors (thrown strings) as 400 answers. */
  const rules = (work) => {
    try { return work(); } catch (err) { throw err instanceof Error ? err : fail(err); }
  };

  // ---------- Stockfish in a Web Worker ----------

  class Engine {
    constructor() {
      this.worker = new Worker(ENGINE_URL);
      this.lines = [];
      this.waiter = null;
      this.dead = null;
      this.worker.onmessage = (e) => this.line(String(e.data));
      this.worker.onerror = (e) => this.crash(`engine crashed: ${e.message || "error"}`);
    }

    /** Starts an engine with these UCI options (name → value). */
    static async start(options) {
      const engine = new Engine();
      try {
        engine.send("uci");
        await engine.until("uciok", SETUP_MS);
        for (const [name, value] of Object.entries(options)) engine.send(`setoption name ${name} value ${value}`);
        engine.send("isready");
        await engine.until("readyok", SETUP_MS);
        return engine;
      } catch (err) {
        engine.quit();
        throw err;
      }
    }

    send(command) { this.worker.postMessage(command); }

    line(text) {
      this.lines.push(text);
      const w = this.waiter;
      if (w && text.split(" ")[0] === w.word) {
        this.waiter = null;
        clearTimeout(w.timer);
        const lines = this.lines;
        this.lines = [];
        w.resolve(lines);
      }
    }

    crash(message) {
      this.dead = message;
      const w = this.waiter;
      this.waiter = null;
      if (w) { clearTimeout(w.timer); w.reject(fail(message, 500)); }
    }

    /** Every line up to and including the next one starting with `word`. */
    until(word, ms) {
      if (this.dead) return Promise.reject(fail(this.dead, 500));
      return new Promise((resolve, reject) => {
        const timer = setTimeout(() => this.crash(`engine did not answer "${word}" in time`), ms);
        this.lines = [];
        this.waiter = { word, resolve, reject, timer };
      });
    }

    /** A fresh search of `fen` (like the desktop's new_search + analyse).
     * `cancelled()` is asked again just before `go`: a stop sent while the
     * engine was getting ready must not be lost. Then it answers null. */
    async search(fen, go, ms, { fresh = true, cancelled = () => false } = {}) {
      rules(() => wasm.check_fen(fen)); // also blocks newlines (extra commands)
      if (fresh) {
        this.send("ucinewgame");
        this.send("isready");
        await this.until("readyok", SETUP_MS);
      }
      if (cancelled()) return null;
      this.send(`position fen ${fen}`);
      const lines = this.until("bestmove", ms + GRACE_MS);
      this.send(go);
      return lines;
    }

    stop() { if (!this.dead) this.send("stop"); }
    /** Closes the engine; a request still waiting on it fails at once. */
    quit() { this.crash(this.dead ?? "engine closed"); this.worker.terminate(); }
  }

  /** Engines for an analysis: one per thread the profile allows. */
  function engineCount(profile) {
    const cpus = Math.max(1, navigator.hardwareConcurrency || 2);
    const balanced = Math.max(1, cpus - Math.max(1, Math.floor(cpus / 4)));
    const n = profile === "light" ? Math.min(cpus, 2) : profile === "max" ? cpus : balanced;
    return Math.min(n, 16);
  }

  // ---------- full game review ----------

  let progress = { job: 0, total: 0, evals: [], running: false, error: null, game_accuracy: [null, null] };
  let current = null; // { job, cancelled, engines }
  const reviewCache = new Map(); // finished reviews, least recently used first

  function analyse(request) {
    const fens = request.fens ?? [], moves = request.moves ?? [];
    const depth = request.depth ?? undefined;
    rules(() => wasm.check_request(JSON.stringify(fens), JSON.stringify(moves), depth));
    if (progress.running) throw fail("an analysis is already running", 409);
    const job = progress.job + 1;
    const key = JSON.stringify([fens, moves, depth ?? DEFAULT_DEPTH]);
    const cached = reviewCache.get(key);
    if (cached) {
      reviewCache.delete(key);
      reviewCache.set(key, cached);
      progress = { job, total: fens.length, evals: cached.evals, running: false, error: null, game_accuracy: cached.game_accuracy };
      return { job };
    }
    progress = { job, total: fens.length, evals: [], running: true, error: null, game_accuracy: [null, null] };
    const run = { job, cancelled: false, engines: [] };
    current = run;
    review(run, fens, moves, depth ?? DEFAULT_DEPTH, engineCount(request.profile))
      .then(() => {
        if (run.cancelled || progress.evals.length < fens.length) throw new Error("cancelled");
        reviewCache.set(key, { evals: progress.evals, game_accuracy: progress.game_accuracy });
        while (reviewCache.size > CACHED_REVIEWS) reviewCache.delete(reviewCache.keys().next().value);
      })
      .catch((err) => { progress.error = err.message; })
      .finally(() => {
        progress.running = false;
        if (current === run) current = null;
      });
    return { job };
  }

  /** Searches every position with `count` engines; publishes in game order. */
  async function review(run, fens, moves, depth, count) {
    const game = new wasm.GameReview(JSON.stringify(fens), JSON.stringify(moves));
    const go = wasm.go_depth(depth);
    const results = new Map();
    let next = 0, published = 0;
    const publish = () => {
      while (results.has(published) && !run.cancelled) {
        const lines = results.get(published);
        results.delete(published++);
        progress.evals = [...progress.evals, JSON.parse(rules(() => game.push(JSON.stringify(lines))))];
        progress.game_accuracy = JSON.parse(game.game_accuracy());
      }
    };
    const worker = async () => {
      const engine = await Engine.start({ Threads: 1, Hash: ENGINE_HASH_MB, MultiPV: 2 });
      run.engines.push(engine);
      try {
        while (!run.cancelled && next < fens.length) {
          const i = next++;
          const lines = await engine.search(fens[i], go, DEPTH_SAFETY_MS, { cancelled: () => run.cancelled });
          if (!lines) break;
          results.set(i, lines);
          publish();
        }
      } catch (err) {
        stop(run); // one engine failed: stop the others too
        throw err;
      } finally {
        engine.quit();
      }
    };
    // Every worker has finished (and closed its engine) before the run ends,
    // even when one failed early: none is left starting in the background.
    const outcomes = await Promise.allSettled(Array.from({ length: Math.min(count, fens.length) }, worker));
    game.free();
    const failed = outcomes.find((o) => o.status === "rejected");
    if (failed) throw failed.reason;
  }

  function stop(run) {
    run.cancelled = true;
    for (const engine of run.engines) engine.stop();
  }

  function cancel(job) {
    // A page may only stop its own analysis (two tabs don't stop each other).
    if (current && progress.running && (job === null || job === current.job)) stop(current);
    return null;
  }

  // ---------- playing against Stockfish ----------

  let playQueue = Promise.resolve();

  /** Stockfish's move at a difficulty level, one play engine at a time. */
  function engineMove({ fen, level, history = [] }) {
    const turn = playQueue.then(async () => {
      if (JSON.parse(rules(() => wasm.legal_moves(fen))).length === 0) throw fail("the game is over");
      const [skill, ms] = JSON.parse(wasm.level_settings(level));
      const engine = await Engine.start({ Threads: 1, Hash: 64, "Skill Level": skill });
      try {
        const lines = await engine.search(fen, wasm.go_movetime(ms), ms, { fresh: false });
        const best = rules(() => wasm.best_move(JSON.stringify(lines)));
        return JSON.parse(rules(() => wasm.apply_move(fen, best, JSON.stringify(history))));
      } finally {
        engine.quit();
      }
    });
    playQueue = turn.catch(() => {});
    return turn;
  }

  // ---------- live ratings while playing ----------

  const rateCache = new Map();
  let rater = null; // { engine, lastUsed }
  let rateQueue = Promise.resolve();

  async function rateSearch(fen) {
    if (rateCache.has(fen)) return rateCache.get(fen);
    if (!rater) rater = { engine: await Engine.start({ Threads: 1, Hash: 64, MultiPV: 2 }), busy: false, lastUsed: Date.now() };
    const r = rater;
    r.busy = true;
    try {
      const lines = await r.engine.search(fen, wasm.go_movetime(RATE_MS), RATE_MS);
      if (rateCache.size >= RATE_CACHE_SIZE) rateCache.clear();
      rateCache.set(fen, lines);
      return lines;
    } catch (err) {
      if (r.engine.dead && rater === r) rater = null; // a broken engine is replaced on the next request
      throw err;
    } finally {
      r.busy = false;
      r.lastUsed = Date.now();
    }
  }

  // The rating engine closes when idle, so no Stockfish keeps running.
  setInterval(() => {
    if (rater && !rater.busy && Date.now() - rater.lastUsed >= IDLE_CLOSE_MS) { rater.engine.quit(); rater = null; }
  }, IDLE_CLOSE_MS / 4);

  function rate(request) {
    const turn = rateQueue.then(async () => {
      const fens = [request.earlier_fen, request.fen_before, request.fen_after].filter(Boolean);
      for (const fen of fens) rules(() => wasm.check_fen(fen)); // before any engine starts
      const searches = {};
      for (const fen of fens) searches[fen] = await rateSearch(fen);
      return JSON.parse(rules(() => wasm.rate(JSON.stringify(request), JSON.stringify(searches))));
    });
    rateQueue = turn.catch(() => {});
    return turn;
  }

  // ---------- importing games ----------

  async function download(url) {
    let res;
    try {
      res = await network(url);
    } catch (err) {
      throw fail(`could not reach ${new URL(url).host}: ${err.message}`);
    }
    if (!res.ok) throw fail(`${url}: status code ${res.status}`);
    return res.text();
  }

  async function games(source, user) {
    let pgn;
    if (source === "lichess") {
      pgn = await download(rules(() => wasm.lichess_url(user, GAMES_TO_FETCH)));
    } else if (source === "chesscom") {
      const archives = await download(rules(() => wasm.chesscom_archives_url(user, GAMES_TO_FETCH)));
      const months = JSON.parse(rules(() => wasm.chesscom_months(archives)));
      const pgns = [];
      for (const month of months) {
        const games = await download(month);
        pgns.push(...JSON.parse(rules(() => wasm.chesscom_month_pgns(games))));
        if (pgns.length >= GAMES_TO_FETCH) break;
      }
      pgn = pgns.slice(0, GAMES_TO_FETCH).join("\n\n");
    } else {
      throw fail(`unknown source: ${source}`);
    }
    return JSON.parse(rules(() => wasm.parse_pgn(pgn)));
  }

  // ---------- the API door ----------

  async function answer(u, body) {
    await ready;
    const q = (name) => u.searchParams.get(name);
    const json = () => JSON.parse(body || "{}");
    switch (u.pathname.replace(/^.*\/api\//, "")) {
      case "games": return games(q("source"), q("user") ?? "");
      case "pgn": return JSON.parse(rules(() => wasm.parse_pgn(body ?? "")));
      case "analyse": return analyse(json());
      case "progress": return structuredClone(progress);
      case "cancel": return cancel(q("job") === null ? null : Number(q("job")));
      case "legal": return JSON.parse(rules(() => wasm.legal_moves(q("fen") ?? "")));
      case "move": {
        const { fen, uci, history = [] } = json();
        return JSON.parse(rules(() => wasm.apply_move(fen, uci, JSON.stringify(history))));
      }
      case "engine-move": return engineMove(json());
      case "rate": return rate(json());
      default: throw fail("not found", 404);
    }
  }

  /** A request to /api/* on this site, answered like the desktop server. */
  async function localFetch(u, init) {
    try {
      const body = init?.body === undefined ? undefined : String(init.body);
      const value = await answer(u, body);
      return value === null
        ? new Response(null, { status: 204 })
        : new Response(JSON.stringify(value), { headers: { "Content-Type": "application/json" } });
    } catch (err) {
      return new Response(err.message ?? String(err), { status: err.status ?? 400 });
    }
  }

  window.fetch = (input, init) => {
    const u = new URL(input instanceof Request ? input.url : String(input), location.href);
    const local = u.origin === location.origin && /\/api\/[^/]+$/.test(u.pathname);
    return local ? localFetch(u, init) : network(input, init);
  };

  // Offline use: the service worker keeps every file of the app.
  if ("serviceWorker" in navigator) {
    addEventListener("load", () => navigator.serviceWorker.register("sw.js").catch(() => {}));
  }
})();
