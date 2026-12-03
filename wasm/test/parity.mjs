// The browser build must give exactly what the desktop gives: every fixture
// game goes through the WebAssembly build (target/pwa, made by `just pwa`) and
// is compared with the desktop's golden files (tests/golden).
// Run: just pwa-test
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import vm from "node:vm";

const root = new URL("../../", import.meta.url);
const pkg = new URL("target/pwa/pkg/", root);
// The exact files the page loads (a plain script defining `wasm_bindgen`).
vm.runInThisContext(`${readFileSync(new URL("chess_analyzer_wasm.js", pkg), "utf8")}
globalThis.wasm_bindgen = wasm_bindgen;`);
const wasm = globalThis.wasm_bindgen;
wasm.initSync({ module: readFileSync(new URL("chess_analyzer_wasm_bg.wasm", pkg)) });

const FIXTURES = ["opera", "special", "black_first", "repetition", "scholar"];
const fixture = (name) => readFileSync(new URL(`tests/fixtures/${name}`, root), "utf8");
const golden = (name) => JSON.parse(readFileSync(new URL(`tests/golden/${name}`, root), "utf8"));
const game = (name) => JSON.parse(wasm.parse_pgn(fixture(`${name}.pgn`)))[0];
const fens = (g) => [g.plies[0].fen_before, ...g.plies.map((p) => p.fen_after)];
const moves = (g) => g.plies.map((p) => p.uci);
// Numbers to 9 decimals: WebAssembly's exp()/ln() round the last bit
// differently from the desktop's (as Windows and macOS do). Labels, moves and
// every other field must match exactly.
const r9 = (value) => JSON.parse(JSON.stringify(value), (_, x) => (typeof x === "number" ? Math.round(x * 1e9) / 1e9 : x));
const same = (actual, expected) => assert.deepEqual(r9(actual), r9(expected));
const thrown = (f) => { try { f(); } catch (err) { return String(err); } return null; };

// The recorded evals are from White's side; Stockfish prints the side to move's.
const forMover = (score, fen) => {
  const flip = fen.split(" ")[1] === "b" ? -1 : 1;
  return "cp" in score ? `cp ${flip * score.cp}` : `mate ${flip * score.mate}`;
};

// What Stockfish would have printed for a recorded eval.
function lines(e) {
  const out = [`info depth ${e.depth} multipv 1 score ${forMover(e.score, e.fen)}${e.pv?.length ? " pv " + e.pv.join(" ") : ""}`];
  if (e.second) out.push(`info depth ${e.depth} multipv 2 score ${forMover(e.second, e.fen)}`);
  out.push(`bestmove ${e.best_move}`);
  return JSON.stringify(out);
}

const evals = (name) => JSON.parse(fixture(`${name}.evals.json`));

for (const name of FIXTURES) {
  test(`${name}: PGN reading matches the desktop`, () => {
    assert.deepEqual(JSON.parse(wasm.parse_pgn(fixture(`${name}.pgn`))), golden(`pgn_${name}.json`));
  });

  test(`${name}: the review matches the desktop`, () => {
    const g = game(name);
    const review = new wasm.GameReview(JSON.stringify(fens(g)), JSON.stringify(moves(g)));
    const out = evals(name).map((e) => JSON.parse(review.push(lines(e))));
    const want = golden(`review_${name}.json`);
    same(out, want.evals);
    same(JSON.parse(review.game_accuracy()), want.game_accuracy);
    assert.match(thrown(() => review.push(lines(evals(name)[0]))), /every position/);
  });

  test(`${name}: playing it move by move matches the desktop`, () => {
    const g = game(name);
    const f = fens(g);
    const result = (call) => { try { return JSON.parse(call()); } catch (err) { return { error: String(err) }; } };
    const steps = moves(g).map((uci, i) => ({
      legal: result(() => wasm.legal_moves(f[i])),
      played: result(() => wasm.apply_move(f[i], uci, JSON.stringify(f.slice(0, i)))),
    }));
    steps.push({ legal: result(() => wasm.legal_moves(f.at(-1))) });
    assert.deepEqual(steps, golden(`play_${name}.json`));
  });

  test(`${name}: live ratings match the desktop`, () => {
    const g = game(name);
    const f = fens(g);
    const searches = Object.fromEntries(evals(name).map((e, i) => [f[i], JSON.parse(lines(e))]));
    const out = moves(g).map((uci, i) => {
      const request = { fen_before: f[i], fen_after: f[i + 1], uci, earlier_fen: i > 0 ? f[i - 1] : null };
      try {
        return { move: uci, rating: JSON.parse(wasm.rate(JSON.stringify(request), JSON.stringify(searches))) };
      } catch (err) {
        return { move: uci, error: String(err) };
      }
    });
    same(out, golden(`rate_${name}.json`));
  });
}

test("bad input gives the same errors as the desktop", () => {
  assert.match(thrown(() => wasm.legal_moves("not a fen")), /./);
  assert.match(thrown(() => wasm.apply_move(golden("pgn_opera.json")[0].plies[0].fen_before, "e2e5", "[]")), /illegal move: e2e5/);
  assert.match(thrown(() => wasm.check_fen("8/8/8/8/8/8/8/8 w - - 0 1")), /invalid FEN/);
  assert.match(thrown(() => wasm.check_request("[]", "[]", undefined)), /need 1–600 positions, got 0/);
  assert.match(thrown(() => wasm.check_request(JSON.stringify(fens(game("opera"))), JSON.stringify(moves(game("opera"))), 41)), /depth must be 1–40/);
  assert.equal(wasm.check_request(JSON.stringify(fens(game("opera"))), JSON.stringify(moves(game("opera"))), 22), undefined);
});

test("search commands and level settings are the desktop's", () => {
  assert.equal(wasm.go_depth(22), "go depth 22 nodes 15000000 movetime 60000");
  assert.equal(wasm.go_movetime(600), "go movetime 600");
  assert.deepEqual(JSON.parse(wasm.level_settings(1)), [0, 100]);
  assert.deepEqual(JSON.parse(wasm.level_settings(8)), [20, 1500]);
  assert.deepEqual(JSON.parse(wasm.level_settings(99)), [20, 1500]);
  assert.equal(wasm.best_move(JSON.stringify(["info depth 1 score cp 5 pv e2e4", "bestmove e2e4 ponder e7e5"])), "e2e4");
});

test("import helpers are the desktop's", () => {
  assert.equal(wasm.lichess_url("someone", 20), "https://lichess.org/api/games/user/someone?max=20");
  assert.equal(wasm.chesscom_archives_url("SomeOne", 20), "https://api.chess.com/pub/player/someone/games/archives");
  assert.match(thrown(() => wasm.lichess_url("bad/name", 20)), /./);
  const months = { archives: ["https://api.chess.com/pub/player/a/games/2026/11", "https://api.chess.com/pub/player/a/games/2026/12"] };
  assert.deepEqual(JSON.parse(wasm.chesscom_months(JSON.stringify(months))), [...months.archives].reverse());
  assert.match(thrown(() => wasm.chesscom_months(JSON.stringify({ archives: ["https://evil.example/x"] }))), /./);
});
