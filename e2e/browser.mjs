// End-to-end test: drives a real (headless) Firefox through WebDriver BiDi and
// uses the page like a person would: clicks, drags, plays, resigns, analyses.
// Run with `just e2e` while the service is running. Screenshots go to $SHOTS
// (default: /tmp/chess-analyzer-e2e). Exit code 1 if any check fails.
import { spawn, execSync } from "node:child_process";
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const APP = process.env.APP_URL || "http://127.0.0.1:8080/";
const SHOTS = process.env.SHOTS || "/tmp/chess-analyzer-e2e";
const PORT = 9333;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
/** Running Stockfish processes (pgrep exits 1 when there are none). */
function stockfishCount() {
  try { return Number(execSync("pgrep -c -x stockfish").toString().trim()); } catch { return 0; }
}
const enginesBefore = stockfishCount();

mkdirSync(SHOTS, { recursive: true });
const profile = mkdtempSync(join(tmpdir(), "ca-e2e-profile-"));
const firefox = spawn("firefox", ["--headless", "--remote-debugging-port", String(PORT),
  "--profile", profile, "-no-remote", "--window-size=1600,1000"], { stdio: "ignore" });

// ---------- tiny WebDriver BiDi client ----------
let ws;
let nextId = 1;
const pending = new Map();
const consoleErrors = [];

async function connect() {
  for (let i = 0; i < 150; i++) {
    try {
      ws = new WebSocket(`ws://127.0.0.1:${PORT}/session`);
      await new Promise((ok, fail) => { ws.onopen = ok; ws.onerror = fail; });
      break;
    } catch { await sleep(200); }
  }
  ws.onmessage = (message) => {
    const msg = JSON.parse(message.data);
    if (msg.id && pending.has(msg.id)) { pending.get(msg.id)(msg); pending.delete(msg.id); }
    if (msg.method === "log.entryAdded" && msg.params.level === "error") consoleErrors.push(msg.params.text);
  };
}

// Longer than any wait inside a check (2 min): a hung browser fails the run instead of freezing it.
const SEND_TIMEOUT_MS = 180_000;
function send(method, params = {}) {
  const id = nextId++;
  ws.send(JSON.stringify({ id, method, params }));
  return new Promise((ok, fail) => {
    const timer = setTimeout(() => { pending.delete(id); fail(new Error(`${method}: no answer in 3 min`)); }, SEND_TIMEOUT_MS);
    pending.set(id, (msg) => {
      clearTimeout(timer);
      msg.type === "error" ? fail(new Error(`${method}: ${msg.error} ${msg.message}`)) : ok(msg.result);
    });
  });
}

let context;
/** Runs async JS in the page and returns its JSON result. */
async function page(code) {
  const result = await send("script.evaluate", {
    expression: `(async () => JSON.stringify(await (async () => { ${code} })()))()`,
    target: { context }, awaitPromise: true, resultOwnership: "none",
  });
  if (result.type === "exception") throw new Error(result.exceptionDetails.text);
  const value = result.result.value;
  return value === undefined ? undefined : JSON.parse(value);
}

async function screenshot(name) {
  const { data } = await send("browsingContext.captureScreenshot", { context });
  writeFileSync(join(SHOTS, name + ".png"), Buffer.from(data, "base64"));
}

// ---------- checks ----------
const results = [];
async function check(name, code) {
  try {
    const out = await page(code);
    const ok = out === true || (out && out.ok === true);
    results.push({ name, ok, detail: ok ? "" : JSON.stringify(out) });
  } catch (err) {
    results.push({ name, ok: false, detail: err.message });
  }
  const last = results[results.length - 1];
  console.log(`${last.ok ? "✅" : "❌"} ${name}${last.detail ? "  → " + last.detail : ""}`);
}

// Helpers injected into the page: real pointer events at real square centres.
const HELPERS = `
window.__t = {
  sleep: (ms) => new Promise((r) => setTimeout(r, ms)),
  async until(fn, ms = 20000) {
    const end = Date.now() + ms;
    while (Date.now() < end) { try { if (fn()) return true; } catch {} await __t.sleep(50); }
    return false;
  },
  sq: (name) => document.querySelector('#board [data-square="' + name + '"]'),
  centre(name) { const r = __t.sq(name).getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; },
  fire(type, name, target) {
    const [x, y] = __t.centre(name);
    (target || document.elementFromPoint(x, y)).dispatchEvent(
      new PointerEvent(type, { bubbles: true, button: 0, clientX: x, clientY: y, pointerId: 1 }));
  },
  down(name) { __t.fire("pointerdown", name, __t.sq(name)); },
  move(name) { __t.fire("pointermove", name, window); },
  up(name) { __t.fire("pointerup", name); },
  click(name) { __t.down(name); __t.up(name); },
  // A real key press lands on the focused element (the page body), not on document.
  key(init) {
    // Like clicking the board first: arrows typed into a text box belong to the box.
    if (document.activeElement && document.activeElement.matches("input, textarea, select")) document.activeElement.blur();
    document.body.dispatchEvent(new KeyboardEvent("keydown", { ...init, bubbles: true }));
  },
  plies: () => game.plies.length,
  // Holds back the answer to the next request whose URL contains \`part\`
  // (\`delay\` ms), or makes it fail like a dropped connection: recreates races.
  // Returns a function that puts the real fetch back.
  hold(part, { delay = 0, fail = false } = {}) {
    const real = window.fetch;
    let used = false;
    window.fetch = async (url, init) => {
      if (used || !String(url).includes(part)) return real(url, init);
      used = true;
      if (fail) throw new TypeError("NetworkError (e2e)");
      const answer = await real(url, init);
      await __t.sleep(delay);
      return answer;
    };
    return () => { window.fetch = real; };
  },
  pgn: async (text) => (await fetch("/api/pgn", { method: "POST", body: text })).json(),
  // A game the server has not reviewed yet (it keeps finished reviews), so a
  // check really sees an analysis running: the knights go out and back a
  // different number of times on each call.
  fresh: async () => {
    __t.calls = (__t.calls || 0) + 1;
    let moves = "1. e4 e5", n = 2;
    for (let i = 0; i < 2 + ((Date.now() + __t.calls * 7919) % 30); i++) moves += \` \${n++}. Nf3 Nf6 \${n++}. Ng1 Ng8\`;
    return (await __t.pgn(moves + " *"))[0];
  },
};
return true;`;

try {
  await connect();
  await send("session.new", { capabilities: {} });
  await send("session.subscribe", { events: ["log.entryAdded"] });
  context = (await send("browsingContext.getTree", {})).contexts[0].context;
  await send("browsingContext.navigate", { context, url: APP, wait: "complete" });
  await page(HELPERS);

  // 1. Start-up
  await check("page is sent with a strict security policy", `
    const res = await fetch(location.href);
    const header = res.headers.get("content-security-policy");
    // The browser version (GitHub Pages can't send headers) has it as a <meta> tag.
    const meta = document.querySelector('meta[http-equiv="Content-Security-Policy"]')?.content;
    const csp = header || meta || "";
    return csp.includes("script-src 'self'") && !csp.includes("unsafe-inline")
      && (meta ? !header : res.headers.get("x-content-type-options") === "nosniff");`);
  await check("board is drawn on load (64 squares)", `return document.querySelectorAll("#board .sq").length === 64;`);
  await check("no sound file is downloaded before a sound plays", `
    return !performance.getEntriesByType("resource").some((e) => e.name.includes("/assets/sound/"))
      || { ok: false, why: "sounds fetched at page load" };`);
  await check("first visit: no username, nothing loads by itself", `
    await __t.sleep(1500);
    return $("user").value === "" && !document.querySelector("#games .game")
      && !!document.querySelector("#games .welcome");`);
  await check("top-bar EN/ES button switches the language both ways", `
    const start = lang; $("langToggle").click(); const flipped = lang !== start && $("langToggle").textContent === lang.toUpperCase();
    $("langToggle").click(); return flipped && lang === start && $("lang").value === start;`);
  await check("page text can't be selected, text boxes can", `
    return getComputedStyle(document.body).userSelect === "none" && getComputedStyle($("user")).userSelect === "text";`);
  await check("switching language doesn't move the top-bar buttons", `
    const x = () => $("langToggle").getBoundingClientRect().left;
    const before = x(); $("langToggle").click(); const after = x(); $("langToggle").click();
    return Math.abs(before - after) < 1;`);
  await check("? button shows the guide again, even with games loaded", `
    $("openHelp").click();
    const ok = $("help").open && !!$("helpBody").querySelector(".welcome li");
    $("help").dispatchEvent(new MouseEvent("click", { bubbles: true }));
    return ok && !$("help").open;`);
  await check("nonsense PGN text is refused with a clear message", `
    const before = games;
    $("source").value = "pgn"; $("source").onchange(); $("pgn").value = "A"; $("load").requestSubmit();
    const ok = await __t.until(() => $("pgn").classList.contains("bad"), 5000) && games === before;
    $("pgn").value = ""; $("source").value = "chesscom"; $("source").onchange();
    return ok && $("msg").className === "error";`);
  await check("clicking outside Settings closes it", `
    $("openSettings").click();
    $("settings").dispatchEvent(new MouseEvent("click", { bubbles: true }));
    return !$("settings").open;`);
  await check("empty username explains itself instead of calling the server", `
    $("user").value = ""; $("load").requestSubmit();
    return $("msg").className === "error" && $("user").classList.contains("bad")
      && !$("msg").textContent.includes('""');`);
  await check("settings open, and a new piece set and board colour apply", `
    $("openSettings").click();
    const open = $("settings").open;
    $("pieceSet").value = "merida"; $("pieceSet").dispatchEvent(new Event("change"));
    $("boardTheme").value = "green"; $("boardTheme").dispatchEvent(new Event("change"));
    const ok = open && document.querySelector("#board .piece").src.includes("/merida/")
      && getComputedStyle(document.documentElement).getPropertyValue("--dark").trim() === "#769656";
    $("pieceSet").value = "cburnett"; $("pieceSet").dispatchEvent(new Event("change"));
    $("boardTheme").value = "brown"; $("boardTheme").dispatchEvent(new Event("change"));
    $("settings").close();
    return ok;`);
  await check("games load for a username (a public account)", `
    $("user").value = "hikaru"; loadingAutomatically = true; $("load").requestSubmit();
    return await __t.until(() => document.querySelectorAll("#games .game").length > 0, 30000);`);
  await check("games tab is shown after auto-load", `return document.querySelector('.tabs .on').dataset.show === "games";`);
  await check("language switch translates the page (English <-> Spanish)", `
    const pick = (value) => { $("lang").value = value; $("lang").dispatchEvent(new Event("change")); };
    pick("en");
    const en = document.querySelector('[data-show="games"]').textContent === "Games"
      && $("user").placeholder === "Username" && t("miss") === "Miss";
    pick("es");
    const es = document.querySelector('[data-show="games"]').textContent === "Partidas"
      && document.querySelector("#games .game .meta").textContent.includes("jugadas")
      && $("user").placeholder === "Usuario" && document.documentElement.lang === "es";
    // The rest of the checks read the Spanish texts.
    return { ok: en && es, en, es };`);
  await screenshot("1-start");

  // 2. Play: click-click, drag, double-click race
  await check("new play game (level 1, white)", `
    $("playLevel").value = "1"; $("playColor").value = "w"; $("newGame").click();
    return document.querySelector('.tabs .on').dataset.show === "play" && await __t.until(() => playLegal.length === 20);`);
  await check("auto-load did not steal the play tab", `
    loadingAutomatically = true; $("load").requestSubmit(); await __t.sleep(3000);
    return document.querySelector('.tabs .on').dataset.show === "play";`);
  await check("click e2 selects it and shows 2 targets", `
    __t.click("e2"); return __t.sq("e2").classList.contains("sel") && document.querySelectorAll("#board .target").length === 2;`);
  await check("click e4 plays e4 and Stockfish answers", `
    __t.down("e4"); return await __t.until(() => __t.plies() === 2 && myTurn());`);
  await check("dragged piece has exactly the board piece size", `
    const piece = __t.sq("g1").querySelector(".piece").getBoundingClientRect();
    __t.down("g1"); __t.move("f3");
    const ghost = document.querySelector(".drag-ghost");
    const ok = ghost && Math.abs(ghost.getBoundingClientRect().width - piece.width) < 0.5;
    window.__ghostOk = ok; return ok;`);
  await screenshot("2-dragging");
  await check("dropping on f3 plays Nf3, ghost is removed", `
    __t.up("f3"); return await __t.until(() => __t.plies() === 4 && myTurn()) && !document.querySelector(".drag-ghost") && game.plies[2].san === "Nf3";`);
  await check("double click sends the move only once", `
    const before = __t.plies(); __t.click("d2"); __t.down("d4"); __t.down("d4"); tryMove("d2d4");
    await __t.until(() => __t.plies() === before + 2 && myTurn());
    await __t.sleep(1500);
    return { ok: __t.plies() === before + 2, plies: __t.plies() };`);
  await check("right click does not start a drag", `
    const [x, y] = __t.centre("c1");
    __t.sq("c1").dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, button: 2, clientX: x, clientY: y }));
    return !document.querySelector(".drag-ghost");`);

  await check("by default, playing shows no analysis (no symbols, no ratings)", `
    await __t.sleep(3000);
    return { ok: playRatings.filter(Boolean).length === 0 && !document.querySelector("#moves .mv img") && !document.querySelector("#board .badge"),
      rated: playRatings.filter(Boolean).length };`);
  await check("stepping back to the current move mid-game plays no end-of-game sound", `
    await __t.until(() => myTurn());
    const saved = window.play, heard = [], wasMuted = muted;
    muted = false; window.play = (name) => heard.push(name);
    go(idx - 1); go(idx + 1);
    window.play = saved; muted = wasMuted;
    return { ok: heard.length === 2 && !heard.includes("GenericNotify"), heard };`);
  // Live ratings are off by default (a setting will turn them on later); the
  // code stays, so check it with the switch on: rate the moves played so far.
  await page(`liveRatings = true; for (let i = 1; i <= __t.plies(); i++) ratePly(i); return true;`);
  // Live ratings while playing: every move gets its symbol, in order, never skipped.
  await check("every move played so far gets its rating", `
    const n = __t.plies();
    const done = await __t.until(() => playRatings.filter(Boolean).length === n, 30000);
    const known = playRatings.slice(1).every((r) => r && CLASSES[r.classification] && r.accuracy >= 0 && r.accuracy <= 100);
    return { ok: done && known && n >= 6, n, rated: playRatings.filter(Boolean).length };`);
  await check("move list shows one symbol per move", `
    return { ok: document.querySelectorAll("#moves .mv img").length === __t.plies(), icons: document.querySelectorAll("#moves .mv img").length, plies: __t.plies() };`);
  await check("board shows the last move's symbol", `
    const last = game.plies.at(-1).uci.slice(2, 4);
    const badge = __t.sq(last).querySelector(".badge");
    return { ok: !!badge && badge.src.endsWith("/img/" + playRatings[__t.plies()].classification + ".svg"), last };`);
  await check("playing fast before the ratings arrive skips none", `
    const start = __t.plies();
    for (let k = 0; k < 3; k++) {            // move the moment it's our turn, 3 times
      await __t.until(() => myTurn());
      await tryMove(playLegal[0]);
    }
    await __t.until(() => myTurn());
    const n = __t.plies();
    const pending = playRatings.filter(Boolean).length < n;   // we really did outrun the ratings
    const done = await __t.until(() => playRatings.filter(Boolean).length === n, 40000);
    const noHoles = playRatings.slice(1, n + 1).every(Boolean);
    return { ok: n >= start + 6 && done && noHoles, pending, n, rated: playRatings.filter(Boolean).length };`);
  await check("ratings match the review's rules (spot check: 1.e4 is book)", `
    return { ok: playRatings[1].classification === "theory", got: playRatings[1].classification };`);
  await check("the server refuses a rating for a move that doesn't fit", `
    const r = await fetch("/api/rate", { method: "POST", headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ fen_before: START_FEN, fen_after: game.plies[0].fen_after, uci: "d2d4" }) });
    return { ok: r.status === 400, status: r.status };`);
  await check("a new game drops the old game's pending ratings", `
    await __t.until(() => myTurn());
    await tryMove(playLegal[0]);              // ratings for this move are still on their way…
    window.__userBefore = $("user").value;
    $("user").value = "Hikaru";               // a username loaded for the review…
    $("newGame").click();                     // …when a new game starts
    await __t.until(() => playLegal.length === 20);
    await __t.sleep(4000);
    return { ok: playRatings.length === 0 && document.querySelectorAll("#moves .mv").length === 0 && !document.querySelector("#board .badge"),
             ratings: playRatings.length };`);
  await check("Play names you 'Player', not the username loaded for the review", `
    const names = [game.white, game.black];
    $("user").value = window.__userBefore;
    return { ok: names.includes(t("player")) && !names.some((n) => n.includes("Hikaru")), names };`);
  await check("the first move of the new game is rated again", `
    __t.click("e2"); __t.down("e4");
    await __t.until(() => __t.plies() === 2 && myTurn());
    return await __t.until(() => playRatings[1] && playRatings[2], 20000);`);

  // 3. Resign → result card → analyse
  await check("resign shows 'Has perdido' card", `
    $("resign").click();
    return !$("gameOver").hidden && $("goTitle").textContent === "Has perdido" && $("goReason").textContent.includes("abandono");`);
  await screenshot("3-game-over");
  await check("Escape closes the result card", `
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    return $("gameOver").hidden;`);
  await check("'Analizar partida' analyses the game just played", `
    const opt = document.createElement("option"); opt.value = "8"; $("depth").append(opt); $("depth").value = "8";
    $("analysePlayed").click();
    const done = await __t.until(() => $("status").textContent.startsWith("Análisis completo"), 60000);
    return { ok: done && evals.length === fens.length && document.querySelector('.tabs .on').dataset.show === "report"
             && $("whiteAcc").textContent !== "–", status: $("status").textContent, evals: evals.length, fens: fens.length };`);
  await check("finished analysis shows the game summary with phases", `
    return !$("summary").hidden && $("summary").textContent.includes("Resumen de la partida")
      && $("summary").querySelectorAll(".phases .v").length === 6;`);
  await screenshot("4-report");

  // 4. Switching games while an analysis runs
  await check("switching game mid-analysis keeps results on the right game", `
    const first = await __t.fresh(), second = await __t.fresh();
    openGame(first); await __t.until(() => evals.length >= 1, 30000); openGame(second);
    const done = await __t.until(() => $("status").textContent.startsWith("Análisis completo"), 120000);
    return { ok: done && game === second && evals.length === fens.length, evals: evals.length, fens: fens.length };`);

  // 4b. While the review runs you can only step to moves that are already rated.
  await check("while analysing, → never goes past the last rated move", `
    // Needs an analysis that is really running: the server answers games it has
    // already analysed from its cache at once, so try game + depth pairs until one runs.
    const pool = games.filter((g) => g.plies.length >= 24).sort((a, b) => a.plies.length - b.plies.length).slice(0, 6);
    const tries = pool.flatMap((g) => [23, 24, 25, 26].map((d) => [g, d])).sort(() => Math.random() - 0.5);
    let started = false;
    for (const [g, d] of tries) {
      const opt = document.createElement("option"); opt.value = String(d); $("depth").append(opt); $("depth").value = opt.value;
      openGame(g);
      await __t.until(() => evals.length >= 2, 30000);
      if (analysisRunning && evals.length < fens.length - 4) { started = true; break; }
    }
    // Hold → down: every press, the board may only be on a move that is already rated.
    let ok = true, reachedLimit = false;
    for (let k = 0; k < 60 && analysisRunning; k++) {
      __t.key({ key: "ArrowRight" });
      if (idx > evals.length - 1) ok = false;
      if (idx === evals.length - 1) reachedLimit = true;
      await __t.sleep(15);
    }
    return { ok: started && ok && reachedLimit && analysisRunning, started, running: analysisRunning, idx, rated: evals.length, fens: fens.length };`);
  await check("the status line flashes when → is pressed at the limit", `
    __t.key({ key: "ArrowRight" });
    return $("status").classList.contains("nudge");`);
  await check("▶ and ⏭ are greyed out while the next move is being rated", `
    go(evals.length - 1); renderNavButtons();
    return { ok: !analysisRunning || (document.querySelector('[data-go="1"]').disabled && document.querySelector('[data-go="end"]').disabled
                && !document.querySelector('[data-go="-1"]').disabled), running: analysisRunning };`);
  await check("End, ⏭ and a direct jump all stop at the last rated move", `
    if (!analysisRunning) return { ok: false, why: "analysis already finished" };
    __t.key({ key: "End" });
    const a = idx <= evals.length - 1;
    document.querySelector('[data-go="end"]').click();
    const b = idx <= evals.length - 1;
    go(fens.length - 1);
    const c = idx <= evals.length - 1;
    return { ok: a && b && c, idx, rated: evals.length };`);
  await check("moves not rated yet are dimmed and clicking one does nothing", `
    if (!analysisRunning) return { ok: false, why: "analysis already finished" };
    const pending = document.querySelector("#moves .mv.pending");
    const before = idx;
    pending && pending.click();
    const ratedLooksNormal = !document.querySelector("#moves .mv:not(.pending)") || getComputedStyle(document.querySelector("#moves .mv:not(.pending)")).opacity === "1";
    return { ok: !!pending && idx === before && getComputedStyle(pending).opacity < 0.5 && ratedLooksNormal, idx, before };`);
  await check("← still works while analysing", `
    const before = idx;
    __t.key({ key: "ArrowLeft" });
    return { ok: idx === before - 1, idx, before };`);
  await check("the current move always has its symbol while stepping mid-analysis", `
    for (let k = 0; k < 10; k++) {
      __t.key({ key: "ArrowRight" });
      if (analysisRunning && idx > 0 && !evals[idx]) return { ok: false, idx };
      await __t.sleep(200);
    }
    return true;`);
  await check("once the analysis is done, every move can be reached", `
    // A review takes at most ~3 minutes (the game budget); more when the machine is busy.
    const done = await __t.until(() => !analysisRunning && $("status").textContent.startsWith("Análisis completo"), 480000);
    __t.key({ key: "End" });
    return { ok: done && idx === fens.length - 1 && !document.querySelector("#moves .mv.pending")
             && !document.querySelector('[data-go="end"]').disabled, done, idx, fens: fens.length };`);
  await check("if the review vanishes (service restart, other tab), the game unlocks", `
    $("depth").value = "8";
    openGame(games[0]); await __t.until(() => evals.length >= 1, 30000);
    analysisRunning = true;                    // as if it were still running…
    await poll(view, -1);                      // …when the server reports a different job
    renderNavButtons();
    go(fens.length - 1);
    return { ok: !analysisRunning && idx === fens.length - 1 && !document.querySelector('[data-go="end"]').disabled, idx, fens: fens.length };`);
  await check("a game with no moves never leaves navigation locked", `
    openGame({ white: "A", black: "B", result: "*", plies: [] });
    return { ok: analysisRunning === false, analysisRunning };`);
  await check("a new play game is never limited by the old review", `
    $("depth").value = "8";
    $("playColor").value = "w"; $("newGame").click(); await __t.until(() => playLegal.length === 20);
    __t.click("e2"); __t.down("e4"); await __t.until(() => __t.plies() === 2 && myTurn());
    go(0); go(2);
    return { ok: idx === 2 && !document.querySelector('[data-go="1"]').disabled, idx };`);

  // 5. Playing Black: board flipped, analysis from Black's side
  await check("playing Black flips the board and Stockfish moves first", `
    $("playColor").value = "b"; $("newGame").click();
    return flipped === true && await __t.until(() => __t.plies() === 1 && myTurn());`);
  await check("analysing a game played as Black keeps the board flipped", `
    $("resign").click(); $("goAnalyse").click(); await __t.sleep(300);
    const ok = flipped === true; await stopAnalysis(); return ok;`);

  // 6. Promotion picker
  await check("promotion menu offers 4 pieces and knight promotion works", `
    $("playColor").value = "w"; $("newGame").click(); await __t.until(() => playLegal.length === 20);
    fens = ["8/4P1k1/8/8/8/8/8/4K3 w - - 0 1"]; idx = 0; game.plies = []; await loadLegal(); render();
    __t.click("e7"); __t.down("e8");
    const buttons = document.querySelectorAll(".promo button").length;
    window.__promoButtons = buttons;
    return buttons === 4;`);
  await screenshot("5-promotion");
  await check("choosing the knight plays e8=N+", `
    document.querySelectorAll(".promo button")[1].click();
    return await __t.until(() => game.plies[0] && game.plies[0].san === "e8=N+");`);

  // 7. Hygiene
  // 6. A short window (a laptop) while a review runs: the page must not jump by itself.
  await send("browsingContext.setViewport", { context, viewport: { width: 1280, height: 520 } });
  await check("while analysing, the page doesn't scroll by itself (short window)", `
    const pool = games.filter((g) => g.plies.length >= 24).sort((a, b) => a.plies.length - b.plies.length).slice(0, 6);
    const tries = pool.flatMap((g) => [20, 21, 22].map((d) => [g, d])).sort(() => Math.random() - 0.5);
    let running = false;
    for (const [g, d] of tries) {
      const opt = document.createElement("option"); opt.value = String(d); $("depth").append(opt); $("depth").value = opt.value;
      openGame(g);
      await __t.until(() => evals.length >= 2, 30000);
      if (analysisRunning && evals.length < fens.length - 4) { running = true; break; }
    }
    setTab("report");
    go(evals.length - 1);                       // the current move is in the list, below the fold
    const listBelowFold = $("moves").getBoundingClientRect().top > innerHeight;
    window.scrollTo(0, 0);                      // the user scrolls back up to look at the board
    await __t.sleep(1600);                      // three progress updates
    return { ok: running && window.scrollY === 0, running, scrollY: window.scrollY, listBelowFold };`);
  await check("the move list still follows the current move inside its own box", `
    go(Math.max(1, evals.length - 1));
    const cur = document.querySelector("#moves .cur"), box = $("moves").getBoundingClientRect();
    if (!cur) return { ok: false, why: "no current move" };
    const r = cur.getBoundingClientRect();
    await stopAnalysis();                       // leave no Stockfish running behind
    return { ok: r.top >= box.top - 1 && r.bottom <= box.bottom + 1, top: r.top, boxTop: box.top, bottom: r.bottom, boxBottom: box.bottom };`);
  await send("browsingContext.setViewport", { context, viewport: { width: 390, height: 844 } });
  await check("phone: the current move's label shows under the board without scrolling", `
    await __t.sleep(300);
    setTab("report");
    window.scrollTo(0, 0);
    go(1);
    const card = $("moveCard").getBoundingClientRect(), board = $("board").getBoundingClientRect();
    const text = $("moveCard").textContent;
    setTab("play");                             // the review's card belongs to the report tab only
    const hiddenInPlay = $("moveSlot").hidden;
    setTab("report");
    return { ok: !!text && card.top >= board.bottom && card.bottom <= innerHeight && window.scrollY === 0 && hiddenInPlay,
      text, cardTop: card.top, cardBottom: card.bottom, boardBottom: board.bottom, innerHeight, hiddenInPlay };`);
  // A phone picture for the README: Morphy's Opera Game (public domain), in
  // English, fully reviewed, on the brilliant 16.Qb8+.
  const opera = readFileSync(new URL("../tests/fixtures/opera.pgn", import.meta.url), "utf8");
  const before = await page(`
    const spanish = lang !== "en", user = $("user").value;
    $("user").value = "";                       // no real person's username in the picture
    if (spanish) $("langToggle").click();
    const g = (await __t.pgn(${JSON.stringify(opera)}))[0];
    $("depth").value = "20";
    openGame(g);
    await __t.until(() => !analysisRunning && evals.length === fens.length && evals.every(Boolean), 120000);
    setTab("report");
    go(game.plies.findIndex((p) => p.san === "Qb8+") + 1);
    window.scrollTo(0, 0);
    return { spanish, user };`);
  await check("a king in check gets a red square (only while in check)", `
    const inCheck = [...$("board").querySelectorAll(".check")].map((e) => e.closest(".sq").dataset.square);
    go(idx - 1);
    const before = $("board").querySelectorAll(".check").length;
    go(idx + 1);
    return { ok: inCheck.join() === "e8" && before === 0, inCheck, before };`);
  await check("material: the side ahead shows the pieces it won and +N", `
    const knightDown = material("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKB1R w KQkq - 0 1");
    const traded = material("rnbqkb1r/pppppppp/8/8/8/8/PPPPPPPP/RNBQK1NR w KQkq - 0 1"); // White won a N, Black a B: even
    const promoted = material("4k3/8/8/8/8/8/8/Q3K3 w - - 0 1");                      // lone queen vs king
    const m = material(fens[idx]);
    const ahead = m.w.score > 0 ? "w" : m.b.score > 0 ? "b" : null;
    const bar = ahead && $((ahead === "w") !== flipped ? "bottomPlayer" : "topPlayer").querySelector(".mat");
    return { ok: knightDown.b.score === 3 && knightDown.b.pieces.join() === "wN" && knightDown.w.pieces.length === 0
        && traded.w.score === 0 && traded.b.score === 0 && traded.w.pieces.join() === "bN" && traded.b.pieces.join() === "wB"
        && promoted.w.score === 9 && promoted.w.pieces.join() === "bQ"
        && !!bar && bar.textContent.includes("+" + m[ahead].score),
      knightDown, traded, promoted, ahead, bar: bar && bar.textContent };`);
  await check("a check plays our own check sound (not the move sound); the file loads", `
    const saved = window.play, wasMuted = muted, heard = [];
    muted = false;
    window.play = (name) => heard.push(name);
    playMoveSound("Qb8+", false); const check = heard.join();
    heard.length = 0; playMoveSound("Nxd7", false); const capture = heard.join();
    window.play = saved; muted = wasMuted;
    const file = await fetch("img/check.mp3");
    return { ok: check === "check" && capture === "Capture" && file.ok && file.headers.get("content-type") === "audio/mpeg",
      check, capture, status: file.status, type: file.headers.get("content-type") };`);
  await check("switching language redraws the review's status line", `
    const before = $("status").textContent;
    $("langToggle").click();
    const after = $("status").textContent;
    $("langToggle").click();
    return { ok: before !== after && after !== "", before, after };`);
  // Sharp like a real phone screen (3 pixels per CSS pixel), in both languages.
  await send("browsingContext.setViewport", { context, viewport: { width: 390, height: 844 }, devicePixelRatio: 3 });
  await sleep(800);
  await screenshot("6-phone");
  await page(`$("langToggle").click(); setMsg("");`); // now Spanish; no "20 games" line
  await sleep(800);
  await screenshot("6-phone-es");
  await send("browsingContext.setViewport", { context, viewport: { width: 390, height: 844 }, devicePixelRatio: null });
  await page(`$("user").value = ${JSON.stringify(before.user)};
    if (${!before.spanish}) $("langToggle").click();`);
  await send("browsingContext.setViewport", { context, viewport: null });
  // In-app browsers (WhatsApp, X) open links in a short window: the sticky
  // buttons must never cover the board.
  // Never sticky: X's in-app browser reports a short viewport to sticky
  // positioning even when media queries see a tall one.
  for (const height of [460, 860]) {
    await send("browsingContext.setViewport", { context, viewport: { width: 390, height } });
    await check(`phone window 390×${height}: the buttons don't cover the board`, `
      await __t.sleep(300);
      window.scrollTo(0, 0);
      const board = $("board").getBoundingClientRect(), dock = document.querySelector(".dock");
      const top = dock.getBoundingClientRect().top;
      return { ok: top >= board.bottom - 1 && getComputedStyle(dock).position === "static", boardBottom: board.bottom, dockTop: top };`);
  }
  await send("browsingContext.setViewport", { context, viewport: null });
  await check("wide screen: the move card is back in the report panel", `
    await __t.sleep(300);
    return { ok: !!$("moveCard").closest(".side") };`);

  await check("ratings at the time of the game and the speed are shown", `
    const pgn = '[White "Ann"]\\n[Black "Bo"]\\n[WhiteElo "1520"]\\n[BlackElo "1488"]\\n[TimeControl "180+2"]\\n\\n1. e4 e5 *';
    const g = (await __t.pgn(pgn))[0], saved = games;
    games = [g]; renderGames();
    const card = $("games").textContent;
    openGame(g);
    const bars = $("topPlayer").textContent + " | " + $("bottomPlayer").textContent;
    await stopAnalysis();
    games = saved; renderGames();
    return { ok: card.includes("(1520)") && card.includes("(1488)") && card.includes("Blitz · 3+2")
      && bars.includes("Bo(1488)") && bars.includes("Ann(1520)"), card, bars };`);

  // 8. Races and edge cases found in the 2026-12 audit.
  await check("an engine reply lost once is asked again (no stuck game)", `
    $("playLevel").value = "1"; $("playColor").value = "w"; $("newGame").click();
    await __t.until(() => playLegal.length === 20);
    const restore = __t.hold("/api/engine-move", { fail: true });
    await tryMove("e2e4");
    const ok = await __t.until(() => game.plies.length === 2, 15000);
    restore();
    return { ok, plies: game.plies.length, msg: $("msg").textContent };`);
  await check("a second finger lifting doesn't drop the dragged piece", `
    await __t.until(() => myTurn());
    __t.down("d2"); __t.move("d4");
    const [x, y] = __t.centre("d4");
    window.dispatchEvent(new PointerEvent("pointerup", { bubbles: true, clientX: x, clientY: y, pointerId: 2 }));
    const stillDragging = drag !== null;
    __t.up("d4");
    const played = await __t.until(() => game.plies.length >= 3);
    return { ok: stillDragging && played, stillDragging, plies: game.plies.length };`);
  await check("switching language updates the play status line", `
    await __t.until(() => myTurn());
    const before = $("playStatus").textContent;
    $("lang").value = $("lang").value === "es" ? "en" : "es"; $("lang").dispatchEvent(new Event("change"));
    const after = $("playStatus").textContent;
    $("lang").value = $("lang").value === "es" ? "en" : "es"; $("lang").dispatchEvent(new Event("change"));
    return { ok: before !== after && after !== "", before, after };`);
  await check("resigning while Stockfish thinks adds no move after the result", `
    await __t.until(() => myTurn());
    const restore = __t.hold("/api/engine-move", { delay: 1500 });
    const n = game.plies.length;
    // Nf3 unless the engine's last move made it illegal (a check like ...Bb4+).
    tryMove(playLegal.includes("g1f3") ? "g1f3" : playLegal.find((m) => m.length === 4));
    await __t.until(() => thinking);
    $("resign").click();
    await __t.sleep(2500);
    restore();
    return { ok: playOver && game.plies.length === n + 1, plies: game.plies.length, expected: n + 1 };`);
  await check("Alt+← (browser Back) and open dialogs don't move the board", `
    hideGameOver();
    go(1);
    const press = (init) => {
      const e = new KeyboardEvent("keydown", { ...init, bubbles: true, cancelable: true });
      document.body.dispatchEvent(e);
      return e.defaultPrevented;
    };
    const altBlocked = press({ key: "ArrowLeft", altKey: true });
    const afterAlt = idx;
    $("settings").showModal();
    press({ key: "ArrowLeft" });
    const afterDialog = idx;
    $("settings").close();
    return { ok: !altBlocked && afterAlt === 1 && afterDialog === 1, altBlocked, afterAlt, afterDialog };`);
  await check("a game with no moves can't be opened and breaks nothing", `
    const before = game;
    await openGame({ white: "A", black: "B", result: "*", plies: [] });
    __t.key({ key: "ArrowRight" });
    return { ok: game === before && document.querySelectorAll("#board .sq").length === 64 };`);
  await check("a typo in the username is not remembered", `
    const saved = localStorage.getItem("user");
    $("source").value = "chesscom"; $("source").onchange();
    $("user").value = "not a user!";
    $("load").requestSubmit();
    await __t.sleep(200);
    return { ok: localStorage.getItem("user") === saved, saved, now: localStorage.getItem("user") };`);
  await check("a slow earlier Load can't replace a newer one", `
    $("source").value = "pgn"; $("source").onchange();
    const restore = __t.hold("/api/pgn", { delay: 1500 });
    $("pgn").value = '[White "First"]\\n\\n1. e4 *';
    $("load").requestSubmit();
    await __t.sleep(200);
    restore();
    $("pgn").value = '[White "Second"]\\n\\n1. d4 *';
    $("load").requestSubmit();
    await __t.until(() => games[0] && games[0].white === "Second");
    await __t.sleep(2000); // the slow first answer arrives now
    return { ok: games[0].white === "Second", white: games[0].white };`);
  await check("player names with HTML are shown as plain text", `
    $("pgn").value = '[White "<img src=x onerror=window.__pwned=1>"]\\n[Black "<b>bold</b>"]\\n\\n1. e4 *';
    $("load").requestSubmit();
    await __t.until(() => games[0] && games[0].white.startsWith("<img"));
    await __t.sleep(300);
    const list = $("games");
    return { ok: !window.__pwned && !list.querySelector("img[src='x'], b") && list.textContent.includes("<img src=x") };`);
  await check("opening another game while the first one's analysis is starting leaves no orphan", `
    const slow = await __t.fresh();
    const [quick] = await __t.pgn("1. d4 d5 *");
    $("depth").value = "26";
    const restore = __t.hold("/api/analyse", { delay: 800 });
    openGame(slow);                  // its job starts, but the answer comes late
    await __t.sleep(150);
    restore();
    $("depth").value = "20";
    const started = Date.now();
    await openGame(quick);
    const tookMs = Date.now() - started;
    const done = await __t.until(() => !analysisRunning, 60000);
    $("depth").value = "";
    // The slow game's job is cancelled once its late answer arrives: the quick
    // one starts after a single 2 s "busy" wait, not after a whole deep review.
    return { ok: game === quick && done && tookMs < 5000 && evals.length === fens.length, tookMs, done };`);
  if (process.env.PWA_SERVER_PID) {
    // Browser version only (`just e2e-pwa`): installable, a phone screen, and no connection at all.
    await check("installable: manifest, icons, and a service worker in control", `
      const manifest = await (await fetch(document.querySelector('link[rel="manifest"]').href)).json();
      const sizes = manifest.icons.map((i) => i.sizes);
      const controlled = await __t.until(() => !!navigator.serviceWorker.controller, 15000);
      return { ok: manifest.display === "standalone" && sizes.includes("192x192") && sizes.includes("512x512")
        && manifest.icons.some((i) => i.purpose === "maskable") && controlled, sizes, controlled };`);
    await send("browsingContext.setViewport", { context, viewport: { width: 390, height: 844 } });
    await check("phone screen (390×844): no sideways scroll, the board fits", `
      await __t.sleep(500);
      const board = $("board").getBoundingClientRect();
      return { ok: document.documentElement.scrollWidth <= innerWidth && board.width >= 300 && board.right <= innerWidth,
        scrollWidth: document.documentElement.scrollWidth, innerWidth, board: board.width };`);
    await check("web version: depth 18 by default, 20 and 22 to choose", `
      // Only the page's own three: earlier checks add test depths at the end.
      const values = [...$("depth").options].slice(0, 3).map((o) => o.value).join();
      return { ok: $("depth").value === "" && $("depth").selectedOptions[0].textContent.includes("18") && values === ",20,22",
        values, text: $("depth").selectedOptions[0].textContent };`);
    process.kill(Number(process.env.PWA_SERVER_PID)); // the site is gone: only the service worker's copy is left
    await sleep(1000);
    await send("browsingContext.reload", { context, wait: "complete" });
    await page(HELPERS);
    await check("offline: the app opens and reviews a whole game with no server", `
      const g = (await __t.pgn("1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 *"))[0];
      $("depth").value = "20";
      openGame(g);
      const done = await __t.until(() => !analysisRunning && evals.length === fens.length, 120000);
      $("depth").value = "";
      return { ok: done && document.querySelectorAll("#board .sq").length === 64 && evals.length === 9
        && evals[1].classification === "theory", rated: evals.length };`);
  }
  const consoleOk = consoleErrors.length === 0;
  results.push({ name: "no JavaScript errors in the console", ok: consoleOk, detail: consoleErrors.join(" | ") });
  console.log(`${consoleOk ? "✅" : "❌"} no JavaScript errors in the console${consoleOk ? "" : "  → " + consoleErrors.join(" | ")}`);
} catch (err) {
  results.push({ name: "test run", ok: false, detail: err.message });
  console.log("❌ test run → " + err.message);
} finally {
  try { await send("session.end"); } catch {}
  firefox.kill();
  await sleep(500);
  rmSync(profile, { recursive: true, force: true });
}

await sleep(3000);
const engines = stockfishCount();
const enginesOk = engines <= enginesBefore; // others may run their own Stockfish
console.log(`${enginesOk ? "✅" : "❌"} no Stockfish left running afterwards (${engines}, ${enginesBefore} before)`);
const failed = results.filter((r) => !r.ok).length + (enginesOk ? 0 : 1);
console.log(`\n${results.length + 1 - failed}/${results.length + 1} checks passed · screenshots in ${SHOTS}`);
process.exit(failed ? 1 : 0);
