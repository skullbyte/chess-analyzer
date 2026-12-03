// End-to-end test: drives a real (headless) Firefox through WebDriver BiDi and
// uses the page like a person would: clicks, drags, plays, resigns, analyses.
// Run with `just e2e` while the service is running. Screenshots go to $SHOTS
// (default: /tmp/chess-analyzer-e2e). Exit code 1 if any check fails.
import { spawn, execSync } from "node:child_process";
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const APP = process.env.APP_URL || "http://127.0.0.1:8080/";
const SHOTS = process.env.SHOTS || "/tmp/chess-analyzer-e2e";
const PORT = 9333;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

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

function send(method, params = {}) {
  const id = nextId++;
  ws.send(JSON.stringify({ id, method, params }));
  return new Promise((ok, fail) => pending.set(id, (msg) =>
    msg.type === "error" ? fail(new Error(`${method}: ${msg.error} ${msg.message}`)) : ok(msg.result)));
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
  plies: () => game.plies.length,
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
    const res = await fetch("/");
    const csp = res.headers.get("content-security-policy") || "";
    return csp.includes("script-src 'self'") && res.headers.get("x-content-type-options") === "nosniff";`);
  await check("board is drawn on load (64 squares)", `return document.querySelectorAll("#board .sq").length === 64;`);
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
    openGame(games[0]); await __t.sleep(400); openGame(games[1]);
    const done = await __t.until(() => $("status").textContent.startsWith("Análisis completo"), 120000);
    return { ok: done && game === games[1] && evals.length === fens.length, evals: evals.length, fens: fens.length };`);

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
  await check("no JavaScript errors in the console", `return true;`);
  if (consoleErrors.length) results[results.length - 1] = { name: "no JavaScript errors in the console", ok: false, detail: consoleErrors.join(" | ") };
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
let engines = 0;
try { engines = Number(execSync("pgrep -c -x stockfish").toString().trim()); } catch { engines = 0; }
const enginesOk = engines === 0;
console.log(`${enginesOk ? "✅" : "❌"} no Stockfish left running afterwards (${engines})`);
const failed = results.filter((r) => !r.ok).length + (enginesOk ? 0 : 1);
console.log(`\n${results.length + 1 - failed}/${results.length + 1} checks passed · screenshots in ${SHOTS}`);
process.exit(failed ? 1 : 0);
