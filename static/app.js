// chess-analyzer: everything the page does (static/index.html).
// Plain JavaScript, no build step and no libraries: what you read here is what runs.
"use strict";

const $ = (id) => document.getElementById(id);

/** An SVG element with the given attributes (built with the DOM, never from HTML text). */
function svgEl(tag, attrs = {}) {
  const node = document.createElementNS("http://www.w3.org/2000/svg", tag);
  for (const [name, value] of Object.entries(attrs)) node.setAttribute(name, value);
  return node;
}

// ---------- languages ----------
const TEXT = {
  en: {
    user: "Username", depthTitle: "Analysis precision", depth20: "Fast · depth 20",
    depth22: "Precise · depth 22", depth26: "Maximum · depth 26",
    depth18: "Fast · depth 18", depth20web: "Balanced · depth 20",
    profileTitle: "How much of the computer to use", light: "Light · 2 threads",
    balanced: "Balanced · ¾ CPU", max: "Full power · all CPU",
    loadGames: "Load games", loadShort: "Load", sound: "Sound", pgnPlaceholder: "Paste one or more PGN games here",
    close: "Close", analyseGame: "Analyse game", newGame: "New game", first: "Start",
    previous: "Previous (←)", next: "Next (→)", last: "End", flip: "Flip board",
    gamesTab: "Games", reportTab: "Report", playTab: "♟ Play", level: "Level",
    level1: "Beginner 1", level2: "Beginner 2", level3: "Intermediate 1", level4: "Intermediate 2",
    level5: "Advanced 1", level6: "Advanced 2", level7: "Expert", level8: "Maximum",
    color: "Color", white: "White", black: "Black", random: "Random",
    analyseThis: "Analyse this game", resign: "🏳 Resign", accuracy: "Accuracy",
    brilliant: "Brilliant", critical: "Great", best: "Best", excellent: "Excellent", okay: "Good",
    theory: "Book", forced: "Forced", inaccuracy: "Inaccuracy", mistake: "Mistake",
    blunder: "Blunder", miss: "Miss",
    loading: "Loading games…", nGames: "{n} games", error: "Error: {msg}",
    nMoves: "{n} moves · {result}", win: "Win", loss: "Loss", draw: "Draw", game: "Game",
    bullet: "Bullet", blitz: "Blitz", rapid: "Rapid", classical: "Classical", daily: "Daily",
    noMoves: "That game has no moves.", preparing: "Preparing the analysis…",
    analyseFailed: "Couldn't analyse: {msg}", busy: "Another tab is analysing a game; this one starts when it's done…", offline: "No connection to the server, retrying…",
    analysing: "Analysing with Stockfish… {done}/{total} positions",
    done: "Analysis complete · average depth {depth}",
    startPosition: "Starting position · use ← → to move", waiting: "{san} · waiting for the engine…",
    moveIs: "{san} is {name}", moveAccuracy: "Accuracy {n}%", depthN: "depth {n}",
    bestWas: "Best was {san}", you: "You", player: "Player",
    youWon: "You won!", youLost: "You lost", by: "by {reason} · {result}",
    welcomeTitle: "Review your chess games for free",
    welcomeText: "Stockfish checks every move and tells you which were brilliant and which were mistakes.",
    welcome1: "Choose chess.com or Lichess at the top and type your username.",
    welcome2: "Press Load games and pick one.",
    welcome3: "Or paste any game as PGN, or play against Stockfish in ♟ Play.",
    welcome4: "Go through the moves with ← → or the buttons under the board. ⚙ changes the board, pieces and more.",
    help: "How it works",
    welcomePrivacy: "Everything runs on your computer: no account, no uploads, no daily limit.",
    settings: "Settings", language: "Language", boardTheme: "Board", pieceSet: "Pieces",
    animations: "Animations", piecesCredit: "Pieces from Lichess (free licences). Without internet, the built-in set is used.",
    board_brown: "Brown", board_green: "Green", board_blue: "Blue", board_grey: "Grey",
    board_purple: "Purple", board_wood: "Wood",
    noUser: "Type your username first.",
    badUser: "Usernames only have letters, numbers, _ and -.",
    noPgn: "Paste a game in PGN format first.",
    userNotFound: "There's no player called “{user}” on that site. Check the spelling, or the site.",
    noGames: "{user} has no games there yet.",
    noPgnGames: "No games found in that text. A PGN looks like: 1. e4 e5 2. Nf3 …",
    badPgn: "That PGN couldn't be read. Copy it again from the site's “Share” or “Export” button.",
    slowSite: "The site took too long to answer. Try again in a moment.",
    noInternet: "Couldn't connect. Check your internet connection.",
    tooMany: "The site asked us to slow down. Wait a minute and try again.",
    summary: "Game summary", keyMoments: "Key moments", opening: "Opening",
    middlegame: "Middlegame", endgame: "Endgame",
    queen: "Queen", knight: "Knight", rook: "Rook", bishop: "Bishop",
    backToLast: "Go back to the last move (⏭) to keep playing", thinking: "Stockfish is thinking…",
    yourMove: "Your move", idle: "Pick a game in the Games tab or play in ♟ Play",
    // Game-end reasons as the server sends them.
    "jaque mate": "checkmate", "ahogado": "stalemate", "material insuficiente": "insufficient material",
    "triple repetición": "threefold repetition", "regla de 50 jugadas": "50-move rule",
    "abandono": "resignation",
  },
  es: {
    user: "Usuario", depthTitle: "Precisión del análisis", depth20: "Rápido · prof. 20",
    depth22: "Preciso · prof. 22", depth26: "Máximo · prof. 26",
    depth18: "Rápido · prof. 18", depth20web: "Equilibrado · prof. 20",
    profileTitle: "Cuánto del ordenador usar", light: "Ligero · 2 hilos",
    balanced: "Equilibrado · ¾ CPU", max: "Máximo · toda la CPU",
    loadGames: "Cargar partidas", loadShort: "Cargar", sound: "Sonido", pgnPlaceholder: "Pega aquí uno o varios PGN",
    close: "Cerrar", analyseGame: "Analizar partida", newGame: "Nueva partida", first: "Inicio",
    previous: "Anterior (←)", next: "Siguiente (→)", last: "Final", flip: "Girar tablero",
    gamesTab: "Partidas", reportTab: "Informe", playTab: "♟ Jugar", level: "Nivel",
    level1: "Principiante 1", level2: "Principiante 2", level3: "Intermedio 1", level4: "Intermedio 2",
    level5: "Avanzado 1", level6: "Avanzado 2", level7: "Experto", level8: "Máximo",
    color: "Color", white: "Blancas", black: "Negras", random: "Al azar",
    analyseThis: "Analizar esta partida", resign: "🏳 Abandonar", accuracy: "Precisión",
    brilliant: "Brillante", critical: "Genial", best: "Mejor", excellent: "Excelente", okay: "Buena",
    theory: "Teoría", forced: "Forzada", inaccuracy: "Imprecisión", mistake: "Error",
    blunder: "Error grave", miss: "Omisión",
    loading: "Cargando partidas…", nGames: "{n} partidas", error: "Error: {msg}",
    nMoves: "{n} jugadas · {result}", win: "Victoria", loss: "Derrota", draw: "Tablas", game: "Partida",
    bullet: "Bullet", blitz: "Blitz", rapid: "Rápida", classical: "Clásica", daily: "Diaria",
    noMoves: "Esa partida no tiene jugadas.", preparing: "Preparando el análisis…",
    analyseFailed: "No se pudo analizar: {msg}", busy: "Otra pestaña está analizando una partida; esta empieza cuando termine…", offline: "Sin conexión con el servidor, reintentando…",
    analysing: "Analizando con Stockfish… {done}/{total} posiciones",
    done: "Análisis completo · profundidad media {depth}",
    startPosition: "Posición inicial · usa ← → para moverte", waiting: "{san} · esperando al motor…",
    moveIs: "{san} es {name}", moveAccuracy: "Precisión {n}%", depthN: "profundidad {n}",
    bestWas: "La mejor era {san}", you: "Tú", player: "Jugador",
    youWon: "¡Has ganado!", youLost: "Has perdido", by: "por {reason} · {result}",
    welcomeTitle: "Revisa tus partidas de ajedrez gratis",
    welcomeText: "Stockfish revisa cada jugada y te dice cuáles fueron brillantes y cuáles fueron errores.",
    welcome1: "Elige chess.com o Lichess arriba y escribe tu usuario.",
    welcome2: "Pulsa Cargar partidas y elige una.",
    welcome3: "O pega cualquier partida en PGN, o juega contra Stockfish en ♟ Jugar.",
    welcome4: "Recorre las jugadas con ← → o los botones bajo el tablero. ⚙ cambia el tablero, las piezas y más.",
    help: "Cómo funciona",
    welcomePrivacy: "Todo funciona en tu ordenador: sin cuenta, sin subir nada y sin límite diario.",
    settings: "Ajustes", language: "Idioma", boardTheme: "Tablero", pieceSet: "Piezas",
    animations: "Animaciones", piecesCredit: "Piezas de Lichess (licencias libres). Sin internet se usan las incluidas.",
    board_brown: "Marrón", board_green: "Verde", board_blue: "Azul", board_grey: "Gris",
    board_purple: "Morado", board_wood: "Madera",
    noUser: "Escribe primero tu usuario.",
    badUser: "Los usuarios solo tienen letras, números, _ y -.",
    noPgn: "Pega primero una partida en formato PGN.",
    userNotFound: "No hay ningún jugador llamado «{user}» en esa web. Revisa cómo se escribe, o la web.",
    noGames: "{user} todavía no tiene partidas ahí.",
    noPgnGames: "No hay partidas en ese texto. Un PGN es así: 1. e4 e5 2. Cf3 …",
    badPgn: "No se pudo leer ese PGN. Cópialo otra vez con el botón «Compartir» o «Exportar» de la web.",
    slowSite: "La web tardó demasiado en responder. Prueba otra vez en un momento.",
    noInternet: "No se pudo conectar. Revisa tu conexión a internet.",
    tooMany: "La web nos pidió ir más despacio. Espera un minuto y vuelve a probar.",
    summary: "Resumen de la partida", keyMoments: "Momentos clave", opening: "Apertura",
    middlegame: "Medio juego", endgame: "Final",
    queen: "Dama", knight: "Caballo", rook: "Torre", bishop: "Alfil",
    backToLast: "Vuelve a la última jugada (⏭) para seguir", thinking: "Stockfish está pensando…",
    yourMove: "Te toca mover", idle: "Elige una partida en la pestaña Partidas o juega en ♟ Jugar",
  },
};
let lang = "en";

/** Text for `key` in the current language, with {name} parts filled in. */
function t(key, vars = {}) {
  const text = TEXT[lang][key] ?? TEXT.en[key] ?? key;
  return text.replace(/\{(\w+)\}/g, (_, name) => vars[name] ?? "");
}

/** The review's status line, kept as text key + values so that a language
 *  switch can draw it again in the new language. */
let statusLine = ["idle", {}];
function setStatus(key, values = {}) {
  statusLine = [key, values];
  $("status").textContent = t(key, values);
}

/** Game-end reason from the server (it sends Spanish) in the current language. */
function reasonText(reason) {
  return lang === "es" ? reason : t(reason);
}

/** Puts every fixed text of the page in the current language. */
function translatePage() {
  $("langToggle").textContent = lang.toUpperCase();
  document.documentElement.lang = lang;
  for (const node of document.querySelectorAll("[data-i18n]")) node.textContent = t(node.dataset.i18n);
  for (const node of document.querySelectorAll("[data-i18n-title]")) node.title = t(node.dataset.i18nTitle);
  for (const node of document.querySelectorAll("[data-i18n-placeholder]")) {
    node.placeholder = t(node.dataset.i18nPlaceholder);
  }
}
const CLASSES = {
  brilliant: { key: "brilliant", color: "#1baaa6", nag: "!!" },
  critical: { key: "critical", color: "#5b8baf", nag: "!" },
  best: { key: "best", color: "#98bc49" },
  excellent: { key: "excellent", color: "#98bc49" },
  okay: { key: "okay", color: "#97af8b" },
  theory: { key: "theory", color: "#a88764" },
  forced: { key: "forced", color: "#97af8b" },
  inaccuracy: { key: "inaccuracy", color: "#f4bf44", nag: "?!" },
  mistake: { key: "mistake", color: "#e28c28", nag: "?" },
  blunder: { key: "blunder", color: "#c93230", nag: "??" },
  miss: { key: "miss", color: "#ff7769", nag: "?" },
};
// Order of the report table: good moves first.
const REPORT_ORDER = ["brilliant", "critical", "best", "excellent", "okay",
                      "inaccuracy", "mistake", "miss", "blunder", "theory"];
// Moments worth a dot on the graph.
const GRAPH_MARKS = ["brilliant", "critical", "inaccuracy", "mistake", "miss", "blunder"];

// Remember the performance profile between visits.
$("profile").value = storage("profile") || "balanced";
$("profile").addEventListener("change", () => storage("profile", $("profile").value));
$("openSettings").onclick = () => $("settings").showModal();
// A click outside a panel lands on the dialog itself (its backdrop): close it.
for (const dialog of document.querySelectorAll("dialog.panel")) {
  dialog.addEventListener("click", (event) => { if (event.target === dialog) dialog.close(); });
}
$("openHelp").onclick = showHelp;
// Top-bar shortcut: flips the language select in Settings.
$("langToggle").onclick = () => {
  $("lang").value = lang === "es" ? "en" : "es";
  $("lang").dispatchEvent(new Event("change"));
};
$("animOn").onchange = () => { animations = $("animOn").checked; storage("animations", animations ? "1" : "0"); };
$("boardTheme").onchange = () => { boardTheme = $("boardTheme").value; storage("board", boardTheme); applyTheme(); };
$("pieceSet").onchange = () => {
  pieceSet = $("pieceSet").value;
  storage("pieces", pieceSet);
  applyTheme();
  if (game) render();
};
// Language: the saved choice, else the browser's (Spanish or English).
lang = new URLSearchParams(location.search).get("lang") || storage("lang") || (navigator.language.toLowerCase().startsWith("es") ? "es" : "en");
if (!TEXT[lang]) lang = "en";
$("lang").value = lang;
translatePage();
$("lang").addEventListener("change", () => {
  lang = $("lang").value;
  storage("lang", lang);
  translatePage();
  fillThemeMenus();
  // Texts drawn earlier (game list, status line) are redrawn in the new language.
  if (games.length) { renderGames(); setMsg(t("nGames", { n: games.length })); }
  setStatus(...statusLine);
  if (idle) showIdle(); else { render(); updatePlayStatus(); }
});

let games = [], game = null, fens = [], evals = [], idx = 0, flipped = false, me = "", total = 0;
let gameAcc = [null, null]; // [White, Black]

function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text; // textContent: names from APIs can't inject HTML
  return e;
}
function img(src, cls) { const i = el("img", cls); i.src = src; i.alt = ""; return i; }
const icon = (c) => img(`img/${c}.svg`);

// Pieces: Lichess's own set (cburnett), loaded by your browser straight from
// lichess1.org like the sounds. Without internet, the free Chessnut set built
// into the app is shown instead.
// ---------- themes ----------
// Board colours, and piece sets from Lichess with free licences (no "non-commercial" ones).
const BOARDS = {
  brown: ["#f0d9b5", "#b58863"], green: ["#eeeed2", "#769656"], blue: ["#dee3e6", "#8ca2ad"],
  grey: ["#dcdcdc", "#a3a3a3"], purple: ["#e8e0f0", "#9a7fb5"], wood: ["#e6c89c", "#a0703c"],
};
const PIECE_SETS = ["cburnett", "merida", "chessnut", "fantasy", "celtic", "spatial", "mpchess", "pixel", "shapes", "mono"];
let pieceSet = PIECE_SETS.includes(storage("pieces")) ? storage("pieces") : "cburnett";
let boardTheme = BOARDS[storage("board")] ? storage("board") : "brown";
let animations = storage("animations") !== "0";
let PIECE_URL = `https://lichess1.org/assets/piece/${pieceSet}/`;
let piecesOffline = false;

function applyTheme() {
  const [light, dark] = BOARDS[boardTheme];
  document.documentElement.style.setProperty("--light", light);
  document.documentElement.style.setProperty("--dark", dark);
  PIECE_URL = `https://lichess1.org/assets/piece/${pieceSet}/`;
  piecesOffline = false;
  const preview = $("themePreview");
  preview.replaceChildren();
  for (const code of ["wK", "wQ", "wN", "bB", "bR", "bP"]) {
    const square = el("div");
    square.append(pieceImg(code, ""));
    preview.append(square);
  }
}

function fillThemeMenus() {
  $("boardTheme").replaceChildren(...Object.keys(BOARDS).map((name) => {
    const option = el("option", "", t("board_" + name)); option.value = name; return option;
  }));
  $("pieceSet").replaceChildren(...PIECE_SETS.map((name) => {
    const option = el("option", "", name[0].toUpperCase() + name.slice(1)); option.value = name; return option;
  }));
  $("boardTheme").value = boardTheme;
  $("pieceSet").value = pieceSet;
}
$("animOn").checked = animations;
fillThemeMenus();
applyTheme();
function pieceImg(code, cls) {
  const i = img(piecesOffline ? `img/${code}.svg` : PIECE_URL + code + ".svg", cls);
  i.onerror = () => {
    if (i.src.startsWith(PIECE_URL)) { piecesOffline = true; i.src = `img/${code}.svg`; }
  };
  return i;
}

/** Turns a server or network error into a sentence anyone understands. */
function friendlyError(msg, user) {
  if (/404|not found/i.test(msg)) return t("userNotFound", { user });
  if (/timed? ?out|timeout/i.test(msg)) return t("slowSite");
  if (/failed to fetch|networkerror|dns|connect/i.test(msg)) return t("noInternet");
  if (/429|too many/i.test(msg)) return t("tooMany");
  if (/pgn|parse|illegal/i.test(msg)) return t("badPgn");
  return t("error", { msg });
}

/** Marks a field red, shakes it, focuses it and explains what's wrong. */
function badInput(id, text) {
  const field = $(id);
  field.classList.remove("bad");
  field.getBoundingClientRect(); // restart the shake if it was already red
  field.classList.add("bad");
  field.focus();
  field.addEventListener("input", () => field.classList.remove("bad"), { once: true });
  setMsg(text, true);
}

function setMsg(text, isError = false) {
  $("msg").textContent = text;
  $("msg").className = isError ? "error" : "";
}

$("source").onchange = () => {
  const pgn = $("source").value === "pgn";
  $("pgn").hidden = !pgn;
  $("user").hidden = pgn;
};


let loadSeq = 0; // only the newest Load may fill the list
$("load").onsubmit = async (event) => {
  event.preventDefault();
  const mySeq = ++loadSeq;
  const source = $("source").value;
  me = source === "pgn" ? "" : $("user").value.trim().toLowerCase();
  const autoLoad = loadingAutomatically;
  loadingAutomatically = false;
  if (source !== "pgn" && !/^[A-Za-z0-9_-]{1,50}$/.test(me)) {
    return badInput("user", t(me ? "badUser" : "noUser"));
  }
  if (source === "pgn" && !$("pgn").value.trim()) return badInput("pgn", t("noPgn"));
  $("user").classList.remove("bad");
  $("pgn").classList.remove("bad");
  setMsg(t("loading"));
  try {
    const loaded = source === "pgn"
      ? await api("/api/pgn", $("pgn").value)
      : await api(`/api/games?source=${source}&user=${encodeURIComponent(me)}`);
    if (mySeq !== loadSeq) return; // a newer Load was sent meanwhile
    if (!loaded.length) {
      return source === "pgn" ? badInput("pgn", t("noPgnGames")) : setMsg(t("noGames", { user: me }), true);
    }
    games = loaded; // a failed load keeps the list you had
    storage("source", source); // remembered only once it worked
    if (source !== "pgn") storage("user", me);
    setMsg(t("nGames", { n: games.length }));
    renderGames();
    // Show the list if you asked for it, or if nothing else is open yet
    // (the automatic load at start must not pull you out of a game).
    if (!autoLoad || idle) setTab("games");
  } catch (err) {
    if (mySeq === loadSeq) setMsg(friendlyError(err.message, me), true);
  }
};

/** "win" / "loss" / "draw" for the user, or "" if we don't know who they are. */
function outcome(g) {
  const color = g.white.toLowerCase() === me ? "w" : g.black.toLowerCase() === me ? "b" : "";
  if (!color || g.result === "*") return "";
  if (g.result === "1/2-1/2") return "draw";
  return (g.result === "1-0") === (color === "w") ? "win" : "loss";
}

/** First visit: what the app does and how to start, instead of an empty list. */
function welcomeBox() {
  const box = el("div", "welcome");
  box.append(el("h2", "", t("welcomeTitle")), el("p", "", t("welcomeText")));
  const steps = el("ol");
  for (const key of ["welcome1", "welcome2", "welcome3", "welcome4"]) steps.append(el("li", "", t(key)));
  box.append(steps, el("p", "muted", t("welcomePrivacy")));
  return box;
}

function renderWelcome() {
  $("games").replaceChildren(welcomeBox());
}

/** The ? button: the same guide, any time, in a panel. */
function showHelp() {
  $("helpBody").replaceChildren(welcomeBox());
  $("help").showModal();
}

/** Rating at the time of the game, "(1520)", or nothing when unknown. */
// ---------- material ----------
const PIECE_VALUE = { q: 9, r: 5, b: 3, n: 3, p: 1 };
/**
 * Material on the board, like Lichess: for each side, the pieces it has more
 * of than the opponent (drawn as the opponent's pieces it won) and its lead in
 * points (0 when behind or even).
 */
function material(fen) {
  const diff = { q: 0, r: 0, b: 0, n: 0, p: 0 }; // white's count minus black's
  for (const c of fen.split(" ")[0]) {
    const type = c.toLowerCase();
    if (type in diff) diff[type] += c === type ? -1 : 1;
  }
  const side = (sign, enemy) => {
    const pieces = [];
    for (const type of Object.keys(diff)) {
      for (let k = 0; k < diff[type] * sign; k++) pieces.push(enemy + type.toUpperCase());
    }
    return { pieces, score: 0 };
  };
  const w = side(1, "b"), b = side(-1, "w");
  const lead = Object.keys(diff).reduce((sum, type) => sum + diff[type] * PIECE_VALUE[type], 0);
  if (lead > 0) w.score = lead; else b.score = -lead;
  return { w, b };
}

/** The pieces a side won and its lead, shown next to its name. */
function materialTag(side) {
  const box = el("span", "mat");
  for (const code of side.pieces) box.append(pieceImg(code, "cap"));
  if (side.score > 0) box.append(el("span", "lead", `+${side.score}`));
  return box;
}

const eloTag = (elo) => (elo ? el("span", "elo", `(${elo})`) : "");

/** "Blitz · 3+2" from the game's speed and clock ("180+2"); "" when unknown. */
function speedText(g) {
  if (!g.speed) return "";
  const [base, inc = "0"] = (g.time_control || "").split("+");
  const mins = Number(base) % 60 === 0 ? Number(base) / 60 : `${base}s`;
  const clock = g.speed !== "daily" && /^\d+(\+\d+)?$/.test(g.time_control || "") ? ` · ${mins}+${inc}` : "";
  return t(g.speed) + clock;
}

function renderGames() {
  const list = $("games");
  list.replaceChildren();
  games.forEach((g, i) => {
    const card = el("div", "game");
    for (const [color, name, elo] of [["w", g.white, g.white_elo], ["b", g.black, g.black_elo]]) {
      const who = el("div", "who");
      who.append(el("span", "dot " + color), el("span", "", name), eloTag(elo));
      card.append(who);
    }
    const meta = el("div", "meta");
    const result = outcome(g);
    const speed = speedText(g);
    meta.append(el("span", "", (speed ? speed + " · " : "") + t("nMoves", { n: Math.ceil(g.plies.length / 2), result: g.result })),
                el("span", "chip " + result, t({ win: "win", loss: "loss", draw: "draw" }[result] || "game")));
    card.append(meta);
    card.onclick = () => openGame(games[i]);
    list.append(card);
  });
}

// `view` changes every time the board shows something else (another game,
// a new play game…). Slow replies that belong to an older view are ignored,
// so results of one game can never land on another.
let view = 0;
// Review: true while Stockfish is still rating this game's moves.
let analysisRunning = false;
/** Furthest position you may step to: while the review runs, only rated moves. */
function lastReady() {
  if (mode !== "review" || !analysisRunning) return fens.length - 1;
  return Math.max(0, evals.length - 1);
}
// Play mode: rating of the move that led to fens[i], filled in as each one arrives.
let playRatings = [];
const ratingAt = (i) => evals[i] || playRatings[i];
// The analysis this page started, so it never stops another tab's.
// Kept per tab (sessionStorage) so a reload can still stop it.
let myJob = (() => { try { return Number(sessionStorage.getItem("job")) || null; } catch { return null; } })();
let idle = true; // true until you open a game or start playing
let loadingAutomatically = false; // the start-up load, not a click on "Cargar partidas"

/** Stops the server's running analysis (if any) and waits until it's gone. */
async function stopAnalysis() {
  if (myJob === null) return;
  try {
    await api(`/api/cancel?job=${myJob}`, "");
    for (let i = 0; i < 50; i++) {
      const progress = await api("/api/progress");
      if (!progress.running) return;
      await new Promise((r) => setTimeout(r, 100));
    }
  } catch { /* server unreachable: the analyse request below will report it */ }
}

/** Opens `g` in the review and analyses it. `asBlack` forces the board's side. */
async function openGame(g, asBlack) {
  if (!g.plies.length) return setMsg(t("noMoves"), true); // nothing to show: keep what is open
  const myView = ++view;
  idle = false;
  hideGameOver();
  game = g;
  mode = "review";
  thinking = false; busy = false; promotion = null;
  $("review").classList.remove("playing");
  setTab("report");
  analysisRunning = true; // until the first progress says otherwise
  fens = [game.plies[0].fen_before, ...game.plies.map((p) => p.fen_after)];
  evals = []; playRatings = []; idx = 0; total = fens.length; gameAcc = [null, null];
  flipped = asBlack ?? game.black.toLowerCase() === me;
  $("whiteName").textContent = game.white;
  $("blackName").textContent = game.black;
  setStatus("preparing");
  render();
  await stopAnalysis(); // only one analysis at a time: drop the previous game's
  if (myView !== view) return;
  const depth = $("depth").value ? Number($("depth").value) : null;
  const request = { fens, moves: game.plies.map((p) => p.uci), depth, profile: $("profile").value };
  for (;;) {
    let job;
    try {
      ({ job } = await api("/api/analyse", request));
    } catch (err) {
      if (myView !== view) return;
      // 409: another tab is analysing. Wait for it instead of stopping it.
      if (err.status === 409) {
        setStatus("busy");
        await new Promise((r) => setTimeout(r, 2000));
        if (myView !== view) return;
        continue;
      }
      analysisRunning = false; // nothing more is coming: the whole game stays browsable
      render();
      return setMsg(t("analyseFailed", { msg: err.message }), true);
    }
    if (myView !== view) {
      // Another game was opened while this one was starting: stop this job,
      // or it would keep the engines busy with nobody watching.
      api(`/api/cancel?job=${job}`, "").catch(() => {});
      return;
    }
    myJob = job;
    try { sessionStorage.setItem("job", job); } catch { /* private window */ }
    setMsg("");
    return poll(myView, job);
  }
}

async function poll(myView, job) {
  if (myView !== view) return; // the user opened something else: stop this loop
  let progress;
  try {
    progress = await api("/api/progress");
  } catch {
    // No answer: don't keep the game locked while we wait. Back online, the
    // next progress locks unrated moves again if the review is still running.
    if (myView === view) { analysisRunning = false; render(); }
    setStatus("offline");
    setTimeout(() => poll(myView, job), 2000);
    return;
  }
  if (myView !== view) return;
  if (progress.job !== job) {
    // Our review is gone (the service restarted, or another tab took over):
    // nothing more will arrive, so every move can be browsed again.
    analysisRunning = false;
    render();
    return;
  }
  const changed = progress.evals.length !== evals.length || analysisRunning !== (!!progress.running && !progress.error)
    || String(progress.game_accuracy) !== String(gameAcc);
  evals = progress.evals.slice(0, fens.length);
  analysisRunning = !!progress.running && !progress.error;
  gameAcc = progress.game_accuracy || [null, null];
  total = progress.total || total;
  $("progress").style.width = (100 * evals.length / total) + "%";
  if (progress.error) setStatus("error", { msg: progress.error });
  else if (progress.running) setStatus("analysing", { done: evals.length, total });
  else setStatus("done", { depth: avgDepth() });
  if (changed) render(); // nothing new: leave the page alone
  if (progress.running) setTimeout(() => poll(myView, job), 500);
}

function avgDepth() {
  if (!evals.length) return 0;
  return Math.round(evals.reduce((s, e) => s + e.depth, 0) / evals.length);
}

// ---------- evaluation helpers ----------
const sideToMove = (fen) => fen.split(" ")[1];

/** White's winning chances 0–100 (same curve as Lichess). */
function winPct(ev, fen) {
  if (!ev) return 50;
  if (ev.score.mate !== undefined) {
    const m = ev.score.mate;
    if (m === 0) return sideToMove(fen) === "w" ? 0 : 100; // side to move is mated
    return m > 0 ? 100 : 0;
  }
  return 50 + 50 * (2 / (1 + Math.exp(-0.00368208 * ev.score.cp)) - 1);
}

/** Short text like "+1.2" or "M3", from White's view. */
function evalText(ev, fen) {
  if (!ev) return "";
  if (ev.score.mate !== undefined) {
    if (ev.score.mate === 0) return sideToMove(fen) === "w" ? "0-1" : "1-0";
    return "M" + Math.abs(ev.score.mate);
  }
  return Math.abs(ev.score.cp / 100).toFixed(1);
}
const whiteAhead = (ev, fen) => winPct(ev, fen) >= 50;

// ---------- board ----------
function squareName(file, rank) { return "abcdefgh"[file] + (rank + 1); }
function squareXY(sq) {
  const x = "abcdefgh".indexOf(sq[0]) + 0.5, y = 8 - Number(sq[1]) + 0.5;
  return flipped ? [8 - x, 8 - y] : [x, y];
}

/** One FEN board row ("3p4") as 8 cells: a piece letter or "" for empty. */
const expandRow = (row) => [...row].flatMap((c) => /\d/.test(c) ? Array(+c).fill("") : [c]);

function renderBoard() {
  const board = $("board");
  board.replaceChildren();
  const grid = fens[idx].split(" ")[0].split("/").map(expandRow); // grid[0] = rank 8
  // Play mode: the squares the selected piece can go to get a dot.
  const targets = new Set(mode === "play" && selected
    ? playLegal.filter((m) => m.startsWith(selected)).map((m) => m.slice(2, 4)) : []);
  const ply = idx > 0 ? game.plies[idx - 1] : null;
  const cls = idx > 0 && ratingAt(idx) ? ratingAt(idx).classification : null;
  const color = cls ? CLASSES[cls].color : "#f6f669";
  const from = ply ? ply.uci.slice(0, 2) : "", to = ply ? ply.uci.slice(2, 4) : "";
  // Like Lichess: the king in check glows red ("K" white, "k" black).
  const checkedKing = ply && /[+#]$/.test(ply.san) ? (fens[idx].split(" ")[1] === "w" ? "K" : "k") : null;
  for (let r = 0; r < 8; r++) {
    for (let f = 0; f < 8; f++) {
      const file = flipped ? 7 - f : f, rank = flipped ? r : 7 - r;
      const name = squareName(file, rank);
      const sq = el("div", "sq " + ((file + rank) % 2 ? "l" : "d"));
      sq.dataset.square = name;
      if (mode === "play" && name === selected) sq.classList.add("sel");
      if (name === from || name === to) {
        const hl = el("div", "hl"); hl.style.background = color; sq.append(hl);
      }
      const p = grid[7 - rank][file];
      if (p && p === checkedKing) sq.append(el("div", "check"));
      if (p) sq.append(pieceImg(`${p === p.toUpperCase() ? "w" : "b"}${p.toUpperCase()}`, "piece"));
      if (f === 0) sq.append(el("span", "coord rank", rank + 1));
      if (r === 7) sq.append(el("span", "coord file", "abcdefgh"[file]));
      if (name === to && cls) sq.append(img(`img/${cls}.svg`, "badge"));
      if (targets.has(name)) sq.append(el("div", p ? "target take" : "target"));
      board.append(sq);
    }
  }
  drawArrows();
  renderPromotion();
  // A redraw mid-drag (a rating arrived) keeps the lifted piece hidden.
  if (drag) board.querySelector(`[data-square="${drag.from}"] .piece`)?.classList.add("lifted");
}

/** Animates the piece now on `to` as if it slid there from `from`. */
function slidePiece(from, to) {
  if (!animations || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  const square = (name) => $("board").querySelector(`[data-square="${name}"]`);
  const start = square(from), end = square(to);
  const piece = end && end.querySelector(".piece");
  if (!start || !piece) return;
  const a = start.getBoundingClientRect(), b = end.getBoundingClientRect();
  piece.style.transition = "none";
  piece.style.transform = `translate(${a.left - b.left}px, ${a.top - b.top}px)`;
  piece.style.zIndex = "3";
  piece.getBoundingClientRect(); // apply the start position before animating
  piece.style.transition = "transform 160ms ease-out";
  piece.style.transform = "";
  piece.addEventListener("transitionend", () => { piece.style.zIndex = ""; }, { once: true });
}

/** Hint: if the played move wasn't the best, show what was. */
function drawArrows() {
  if (idx === 0) return;
  const before = evals[idx - 1], cur = evals[idx], ply = game.plies[idx - 1];
  if (!before || !cur || ply.uci === before.best_move) return;
  if (["best", "brilliant", "critical", "theory", "forced"].includes(cur.classification)) return;
  const uci = before.best_move;
  if (!uci || uci.length < 4) return;
  const [x1, y1] = squareXY(uci.slice(0, 2)), [x2, y2] = squareXY(uci.slice(2, 4));
  const svg = svgEl("svg", { id: "arrows", viewBox: "0 0 8 8" });
  // Stop the shaft short so the arrow head lands on the square centre.
  const len = Math.hypot(x2 - x1, y2 - y1), k = (len - 0.3) / len;
  const green = "rgba(152,188,73,.9)";
  const marker = svgEl("marker", { id: "head", markerWidth: 4, markerHeight: 4, refX: 1, refY: 2, orient: "auto" });
  marker.append(svgEl("path", { d: "M0,0 L4,2 L0,4 z", fill: green }));
  const defs = svgEl("defs");
  defs.append(marker);
  svg.append(defs, svgEl("line", {
    x1, y1, x2: x1 + (x2 - x1) * k, y2: y1 + (y2 - y1) * k,
    stroke: green, "stroke-width": 0.2, "stroke-linecap": "round", "marker-end": "url(#head)",
  }));
  $("board").append(svg);
}

function renderEvalBar() {
  const ev = evals[idx], fen = fens[idx], pct = winPct(ev, fen);
  $("evalfill").style.height = (flipped ? 100 - pct : pct) + "%";
  // Text sits on the side that is ahead.
  const ahead = whiteAhead(ev, fen) !== flipped; // true = bottom side is ahead
  $("evalBottom").textContent = ahead ? evalText(ev, fen) : "";
  $("evalTop").textContent = ahead ? "" : evalText(ev, fen);
  $("evalBottom").style.color = flipped ? "#fff" : "#403d39";
  $("evalTop").style.color = flipped ? "#403d39" : "#fff";
  $("evalbar").style.background = flipped ? "#fff" : "#403d39";
  $("evalfill").style.background = flipped ? "#403d39" : "#fff";
}

// ---------- report ----------
function playerStats(colorIndex) {
  // The review of ply i sits on evals[i + 1]. Who moved comes from the FEN,
  // so games that start with Black to move are counted right too.
  const accs = [], counts = {};
  game.plies.forEach((ply, i) => {
    if ((sideToMove(ply.fen_before) === "w" ? 0 : 1) !== colorIndex) return;
    const ev = evals[i + 1];
    if (!ev) return;
    if (ev.accuracy != null) accs.push(ev.accuracy);
    if (ev.classification) counts[ev.classification] = (counts[ev.classification] || 0) + 1;
  });
  const acc = accs.length ? accs.reduce((a, b) => a + b, 0) / accs.length : null;
  return { acc, counts };
}

// ---------- end-of-game summary ----------
/** "opening" (first 10 moves), "endgame" (6 or fewer pieces besides kings and
 *  pawns) or "middlegame", for the position a move was played from. */
function phaseOf(plyIndex, fen) {
  const pieces = (fen.split(" ")[0].match(/[nbrqNBRQ]/g) || []).length;
  if (pieces <= 6) return "endgame";
  return plyIndex < 20 ? "opening" : "middlegame";
}

/** Colour for an accuracy: green when great, then yellow, orange, red. */
function accuracyColor(acc) {
  return acc >= 90 ? CLASSES.best.color : acc >= 75 ? CLASSES.okay.color
    : acc >= 60 ? CLASSES.inaccuracy.color : acc >= 45 ? CLASSES.mistake.color : CLASSES.blunder.color;
}

const PHASES = ["opening", "middlegame", "endgame"];
const MOMENT_CLASSES = ["brilliant", "critical", "miss", "blunder", "mistake"];

function renderSummary() {
  const box = $("summary");
  const done = game && game.plies.length && evals.length === fens.length && evals.every((e) => e);
  box.hidden = !done;
  if (!done) return;
  // Mean move accuracy per phase and side.
  const sums = {};
  game.plies.forEach((ply, i) => {
    const ev = evals[i + 1];
    if (!ev || ev.accuracy == null) return;
    const key = phaseOf(i, ply.fen_before) + sideToMove(ply.fen_before);
    sums[key] = sums[key] || [0, 0];
    sums[key][0] += ev.accuracy;
    sums[key][1] += 1;
  });
  const phases = el("div", "phases");
  phases.append(el("span"), el("span", "head", t("white")), el("span", "head", t("black")));
  for (const phase of PHASES) {
    phases.append(el("span", "", t(phase)));
    for (const side of ["w", "b"]) {
      const sum = sums[phase + side];
      const cell = el("span", "v", sum ? (sum[0] / sum[1]).toFixed(0) : "–");
      if (sum) cell.style.color = accuracyColor(sum[0] / sum[1]);
      phases.append(cell);
    }
  }
  // Key moments: brilliant and great moves, then the costliest errors.
  const rank = (ev) => ev.classification === "brilliant" ? 200
    : ev.classification === "critical" ? 150 : 100 - (ev.accuracy ?? 100);
  const moments = game.plies
    .map((ply, i) => ({ ply, i, ev: evals[i + 1] }))
    .filter(({ ev }) => MOMENT_CLASSES.includes(ev.classification))
    .sort((a, b) => rank(b.ev) - rank(a.ev))
    .slice(0, 4)
    .sort((a, b) => a.i - b.i);
  const list = el("div", "moments");
  for (const { ply, i, ev } of moments) {
    const number = ply.fen_before.split(" ")[5] + (sideToMove(ply.fen_before) === "w" ? "." : "...");
    const button = el("button", "moment");
    button.type = "button";
    button.append(icon(ev.classification), el("span", "", `${number} ${ply.san}`),
                  el("span", "cname", t(ev.classification)));
    button.lastChild.style.color = CLASSES[ev.classification].color;
    button.onclick = () => go(i + 1);
    list.append(button);
  }
  box.replaceChildren(el("h3", "", t("summary")), phases);
  if (moments.length) box.append(el("h3", "", t("keyMoments")), list);
  list.style.marginTop = "0";
}

function renderReport() {
  const w = playerStats(0), b = playerStats(1);
  // Game accuracy comes from the server (Lichess method), not a plain average.
  w.acc = gameAcc[0];
  b.acc = gameAcc[1];
  $("whiteAcc").textContent = w.acc == null ? "–" : w.acc.toFixed(1);
  $("blackAcc").textContent = b.acc == null ? "–" : b.acc.toFixed(1);
  renderSummary();
  const counts = $("counts");
  counts.replaceChildren();
  for (const c of REPORT_ORDER) {
    const name = el("span", "cname", t(c));
    name.style.color = CLASSES[c].color;
    const nw = el("span", "n", w.counts[c] || 0), nb = el("span", "n", b.counts[c] || 0);
    nw.style.color = nb.style.color = CLASSES[c].color;
    counts.append(name, nw, icon(c), nb);
  }
  const label = (color, name, elo, acc, mat) => {
    const box = document.createDocumentFragment();
    box.append(el("span", "dot " + color), el("span", "", name), eloTag(elo), materialTag(mat),
               el("span", "acc", acc == null ? "" : acc.toFixed(1) + "%"));
    return box;
  };
  const mat = material(fens[idx]);
  const white = ["w", game.white, game.white_elo, w.acc, mat.w], black = ["b", game.black, game.black_elo, b.acc, mat.b];
  const top = flipped ? white : black;
  const bottom = flipped ? black : white;
  $("topPlayer").replaceChildren(label(...top));
  $("bottomPlayer").replaceChildren(label(...bottom));
}

function renderMoveCard() {
  const card = $("moveCard");
  card.replaceChildren();
  const opening = [...evals.slice(0, idx + 1)].reverse().find((e) => e && e.opening);
  $("opening").textContent = opening ? "📖 " + opening.opening : "";
  if (idx === 0) {
    card.append(el("div", "sub", t("startPosition")));
    return;
  }
  const ply = game.plies[idx - 1], before = evals[idx - 1], cur = evals[idx];
  if (!cur || !cur.classification) {
    card.append(img("img/best.svg"), el("div", "sub", t("waiting", { san: ply.san })));
    card.firstChild.style.opacity = .3;
    return;
  }
  const c = CLASSES[cur.classification];
  const text = el("div");
  const title = el("div", "title", t("moveIs", { san: ply.san, name: t(c.key).toLowerCase() }));
  title.style.color = c.color;
  text.append(title);
  const sub = [t("moveAccuracy", { n: cur.accuracy.toFixed(0) }), t("depthN", { n: before.depth })];
  if (before.best_move !== ply.uci && before.best_move_san) sub.unshift(t("bestWas", { san: before.best_move_san }));
  text.append(el("div", "sub", sub.join(" · ")));
  card.append(icon(cur.classification), text);
}

/** Scrolls `box` (only it, never the page) just enough to show `item`.
 *  scrollIntoView would also scroll the window: during an analysis the page
 *  redraws every half second and kept jumping back to the move list. */
function keepInView(box, item) {
  const b = box.getBoundingClientRect(), i = item.getBoundingClientRect();
  if (i.top < b.top) box.scrollTop -= b.top - i.top;
  else if (i.bottom > b.bottom) box.scrollTop += i.bottom - b.bottom;
}

function renderMoves() {
  const moves = $("moves");
  moves.replaceChildren();
  game.plies.forEach((ply, i) => {
    // Move number from the FEN; a game starting with Black gets an empty White cell.
    const [, side, , , , number] = ply.fen_before.split(" ");
    if (side === "w") moves.append(el("span", "num", `${number}.`));
    else if (i === 0) moves.append(el("span", "num", `${number}.`), el("span", "mv", "…"));
    const mv = el("span", "mv" + (idx === i + 1 ? " cur" : "") + (i + 1 > lastReady() ? " pending" : ""));
    const ev = ratingAt(i + 1);
    if (ev && ev.classification) mv.append(icon(ev.classification));
    const san = el("span", "", ply.san);
    if (ev && ev.classification && CLASSES[ev.classification].nag) san.style.color = CLASSES[ev.classification].color;
    mv.append(san);
    mv.onclick = () => go(i + 1);
    moves.append(mv);
  });
  const cur = moves.querySelector(".cur");
  if (cur) keepInView(moves, cur);
}

function renderGraph() {
  // Draw in real pixels (viewBox = element size) so dots stay round, not stretched.
  const graph = $("graph");
  const w = graph.clientWidth || 300, h = graph.clientHeight || 130;
  graph.setAttribute("viewBox", `0 0 ${w} ${h}`);
  const n = fens.length - 1 || 1;
  const pad = 6; // keep dots at the edges fully visible
  const x = (i) => (i / n) * w;
  const y = (i) => pad + (1 - winPct(evals[i], fens[i]) / 100) * (h - 2 * pad);
  const parts = [];
  if (evals.length) {
    const pts = evals.map((_, i) => `${x(i)},${y(i)}`).join(" ");
    parts.push(svgEl("polygon", { points: `0,${h} ${pts} ${x(evals.length - 1)},${h}`, fill: "#fff" }));
  }
  parts.push(svgEl("line", { x1: 0, y1: h / 2, x2: w, y2: h / 2, stroke: "#6b6966", "stroke-width": 2 }));
  parts.push(svgEl("line", { x1: x(idx), y1: 0, x2: x(idx), y2: h, stroke: "#81b64c", "stroke-width": 3 }));
  evals.forEach((ev, i) => {
    if (!GRAPH_MARKS.includes(ev.classification)) return;
    parts.push(svgEl("circle", { cx: x(i), cy: y(i), r: 4.5, fill: CLASSES[ev.classification].color }));
  });
  if (evals[idx]) parts.push(svgEl("circle", { cx: x(idx), cy: y(idx), r: 6, fill: "#81b64c" }));
  graph.replaceChildren(...parts);
}
window.addEventListener("resize", () => game && renderGraph());

$("graph").onclick = (event) => {
  const rect = $("graph").getBoundingClientRect();
  go(Math.round(((event.clientX - rect.left) / rect.width) * (fens.length - 1)));
};

/** Flashes the "Analysing… n/total" line: the next move isn't rated yet. */
function nudgeStatus() {
  const status = $("status");
  status.classList.remove("nudge");
  void status.offsetWidth; // restart the animation
  status.classList.add("nudge");
}

/** ▶ and ⏭ are greyed out while the next move is still being rated. */
function renderNavButtons() {
  const waiting = idx >= lastReady() && lastReady() < fens.length - 1;
  document.querySelectorAll('[data-go="1"], [data-go="end"]').forEach((b) => { b.disabled = waiting; });
}

function render() {
  if (!game) return;
  renderNavButtons();
  renderBoard(); renderEvalBar(); renderReport(); renderMoveCard(); renderMoves(); renderGraph();
}

/** The end-of-game sound is only for a finished game, never mid-game. */
function gameIsOver() {
  return mode === "play" ? !!playOver : !!game.result && game.result !== "*";
}

function go(to) {
  if (!game) return;
  const ready = lastReady();
  if (to > ready && idx >= ready) nudgeStatus(); // asked for a move that isn't rated yet
  const next = Math.max(0, Math.min(ready, to));
  // One step forward or back: play the sound of the move on the board.
  if (Math.abs(next - idx) === 1) {
    const ply = game.plies[Math.max(next, idx) - 1];
    playMoveSound(ply.san, next === fens.length - 1 && gameIsOver());
  }
  // One step: slide the piece that moved (forward) or moves back (backward).
  const step = next - idx;
  const slid = Math.abs(step) === 1 ? game.plies[Math.max(next, idx) - 1].uci : null;
  idx = next;
  selected = null;
  promotion = null;
  render();
  if (slid) slidePiece(step > 0 ? slid.slice(0, 2) : slid.slice(2, 4), step > 0 ? slid.slice(2, 4) : slid.slice(0, 2));
  updatePlayStatus();
}

// ---------- sounds ----------
// Lichess's own sounds, loaded by your browser straight from lichess1.org
// (they are not free to redistribute, so they are not stored in this repo).
const SOUND_URL = "https://lichess1.org/assets/sound/standard/";
const SOUNDS = {}; // created on first use: nothing is downloaded until a sound plays
let muted = storage("muted") === "1";
$("soundOn").checked = !muted;
$("soundOn").onchange = () => {
  muted = !$("soundOn").checked;
  storage("muted", muted ? "1" : "0");
};

function play(name) {
  // "check" is our own sound, built into the app (Lichess's standard set has none).
  const url = name === "check" ? "img/check.mp3" : SOUND_URL + name + ".mp3";
  const sound = SOUNDS[name] ??= new Audio(url);
  sound.currentTime = 0; // restart if the previous move is still playing
  sound.play().catch(() => {}); // offline or blocked: stay silent
}

function playMoveSound(san, last) {
  if (muted) return;
  if (san.includes("+") || san.includes("#")) play("check"); // like chess.com: replaces the move sound
  else if (san.includes("x")) play("Capture");
  else play("Move");
  if (last) play("GenericNotify");
}

/** localStorage that never throws (private windows can block it). */
function storage(key, value) {
  try {
    if (value === undefined) return localStorage.getItem(key);
    localStorage.setItem(key, value);
  } catch { return null; }
}

// ---------- play against Stockfish ----------
const START_FEN = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
let mode = "review", playColor = "w", playLevel = 4, playLegal = [], selected = null;
let playOver = null, thinking = false, busy = false;
let promotion = null; // "e7e8" while the promotion menu is open

let drag = null;    // { from, ghost } while a piece is being dragged

/** The page's one door to the server. No `body`: GET. A string body is sent
 * as it is (PGN text), anything else as JSON. A refused request throws an
 * Error carrying the HTTP `status`; an empty answer (204) gives null. */
async function api(url, body) {
  const init = body === undefined ? {} : typeof body === "string"
    ? { method: "POST", body }
    : { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) };
  const res = await fetch(url, init);
  if (!res.ok) throw Object.assign(new Error(await res.text()), { status: res.status });
  return res.status === 204 ? null : res.json();
}

const lastFen = () => fens[fens.length - 1];
const pastFens = () => fens.slice(0, -1); // earlier positions, for threefold repetition
/** A game is on and we're looking at its latest position. */
const playActive = () => mode === "play" && !playOver && idx === fens.length - 1;
const myTurn = () => playActive() && !thinking && !busy && sideToMove(lastFen()) === playColor;

/** Piece letter on `square` in `fen` ("P", "n"…) or "". */
function pieceAt(fen, square) {
  const rows = fen.split(" ")[0].split("/");
  return expandRow(rows[8 - Number(square[1])])["abcdefgh".indexOf(square[0])] || "";
}
const isMine = (piece) => piece && (piece === piece.toUpperCase() ? "w" : "b") === playColor;

function newPlayGame() {
  view++;
  analysisRunning = false;
  idle = false;
  hideGameOver();
  stopAnalysis(); // free the CPU: no review analysis while you play
  mode = "play";
  thinking = false; busy = false; promotion = null;
  const choice = $("playColor").value;
  playColor = choice === "random" ? (Math.random() < 0.5 ? "w" : "b") : choice;
  playLevel = Number($("playLevel").value);
  // Always "Player": the username box belongs to the review (it may be someone else).
  const you = t("player"), bot = `Stockfish · ${t("level" + playLevel)}`;
  game = { white: playColor === "w" ? you : bot, black: playColor === "b" ? you : bot, result: "*", plies: [] };
  fens = [START_FEN]; evals = []; playRatings = []; idx = 0; gameAcc = [null, null];
  flipped = playColor === "b"; selected = null; playOver = null; playLegal = [];
  $("review").classList.add("playing");
  setTab("play");
  render();
  if (playColor === "b") engineTurn(); else loadLegal();
}

async function loadLegal() {
  const myView = view;
  playLegal = []; // no moves from the old position while we wait
  try {
    const legal = await api(`/api/legal?fen=${encodeURIComponent(lastFen())}`);
    if (myView === view) playLegal = legal; // else: a new game started meanwhile
  } catch (err) {
    if (myView === view) setMsg(t("error", { msg: err.message }), true);
  }
  if (myView === view) updatePlayStatus();
}

function addPly(p) {
  game.plies.push({ san: p.san, uci: p.uci, fen_before: p.fen_before, fen_after: p.fen_after });
  fens.push(p.fen_after);
  idx = fens.length - 1;
  playMoveSound(p.san, !!p.result);
  ratePly(fens.length - 1);
  render();
  if (p.result) endPlayGame(p.result, p.reason);
  updatePlayStatus();
}

// Each move is rated in turn, in the background: playing on never skips one.
// A new game (view changes) drops the old game's pending ratings.
// Off for now (user, 2026-12-04: you shouldn't see the analysis mid-game);
// a setting will turn it on later.
let liveRatings = false;
let rateChain = Promise.resolve();
function ratePly(i) {
  if (!liveRatings) return;
  const myView = view, ply = game.plies[i - 1];
  const earlier = i >= 2 ? fens[i - 2] : null;
  rateChain = rateChain.then(async () => {
    if (myView !== view) return;
    try {
      const rating = await api("/api/rate", { fen_before: ply.fen_before, fen_after: ply.fen_after, uci: ply.uci, earlier_fen: earlier });
      if (myView !== view) return;
      playRatings[i] = rating;
      renderBoard(); renderMoves();
    } catch { /* a rating is extra: the game goes on without it */ }
  });
}

/** The game is over: remember why and show the result card. */
function endPlayGame(result, reason) {
  playOver = { result, reason };
  game.result = result;
  selected = null; promotion = null;
  renderBoard();
  updatePlayStatus();
  const won = result !== "1/2-1/2" && (result === "1-0") === (playColor === "w");
  $("goTitle").textContent = t(result === "1/2-1/2" ? "draw" : won ? "youWon" : "youLost");
  $("goTitle").style.color = result === "1/2-1/2" ? "var(--text)" : won ? "var(--accent)" : "#e05d5d";
  $("goIcon").src = result === "1/2-1/2" ? "img/okay.svg" : won ? "img/best.svg" : "img/blunder.svg";
  $("goReason").textContent = t("by", { reason: reasonText(reason), result });
  $("gameOver").hidden = false;
}

function hideGameOver() { $("gameOver").hidden = true; }

/** Opens the game just played in the review, from the player's side. */
function analysePlayedGame() {
  if (!game || !game.plies.length) return;
  hideGameOver();
  openGame({ ...game, plies: [...game.plies] }, playColor === "b");
}

/** "e7e8" is a pawn reaching the last rank: legal as e7e8q / r / b / n. */
const isPromotion = (uci) => uci.length === 4 && playLegal.includes(uci + "q");

/** `uci` if it can be played (a promotion still needs its piece), else null. */
function legalVersion(uci) {
  return playLegal.includes(uci) || isPromotion(uci) ? uci : null;
}

/** Draws the promotion menu: 4 pieces in the target square's column. */
function renderPromotion() {
  if (!promotion) return;
  const board = $("board");
  const backdrop = el("div", "promo-backdrop");
  backdrop.onclick = () => { promotion = null; renderBoard(); }; // click outside = cancel
  const [col, row] = squareXY(promotion.slice(2, 4)).map(Math.floor);
  const menu = el("div", "promo");
  menu.style.left = `${col * 12.5}%`;
  // Grow away from the edge the pawn reached.
  if (row === 0) menu.style.top = "0"; else menu.style.bottom = "0";
  const color = sideToMove(lastFen());
  for (const piece of ["q", "n", "r", "b"]) {
    const button = el("button");
    button.type = "button";
    button.title = t({ q: "queen", n: "knight", r: "rook", b: "bishop" }[piece]);
    button.append(pieceImg(`${color}${piece.toUpperCase()}`));
    button.onclick = () => {
      const uci = promotion + piece;
      promotion = null;
      tryMove(uci);
    };
    menu.append(button);
  }
  board.append(backdrop, menu);
}

async function tryMove(uci) {
  const move = legalVersion(uci);
  selected = null;
  if (move && isPromotion(move) && !busy) {
    promotion = move; // ask which piece; the menu calls tryMove again
    renderBoard();
    return;
  }
  if (!move || busy) { renderBoard(); return; }
  busy = true; // blocks double clicks until the server answered
  const myView = view;
  try {
    const played = await api("/api/move", { fen: lastFen(), uci: move, history: pastFens() });
    if (myView !== view || playOver) return; // a new game started, or you resigned
    addPly(played);
    if (!playOver) await engineTurn();
  } catch (err) {
    if (myView === view) setMsg(t("error", { msg: err.message }), true);
  } finally {
    if (myView === view) busy = false;
  }
}

async function engineTurn() {
  const myView = view;
  thinking = true;
  updatePlayStatus();
  try {
    const ask = () => api("/api/engine-move", { fen: lastFen(), level: playLevel, history: pastFens() });
    // One retry: a dropped answer (Wi-Fi blip) must not leave the game stuck.
    const reply = await ask().catch((err) => {
      if (err.status !== undefined || myView !== view || playOver) throw err;
      return ask();
    });
    if (myView !== view) return;
    thinking = false;
    if (playOver) return updatePlayStatus(); // you resigned while it was thinking
    addPly(reply);
    if (!playOver) await loadLegal();
  } catch (err) {
    if (myView !== view) return;
    thinking = false;
    updatePlayStatus();
    if (!playOver) setMsg(t("error", { msg: err.message }), true);
  }
}

function updatePlayStatus() {
  if (mode !== "play") return;
  const status = $("playStatus");
  if (playOver) {
    const youWon = (playOver.result === "1-0") === (playColor === "w") && playOver.result !== "1/2-1/2";
    const how = t(playOver.result === "1/2-1/2" ? "draw" : youWon ? "youWon" : "youLost");
    status.textContent = `${how} · ${reasonText(playOver.reason)} · ${playOver.result}`;
  } else if (idx !== fens.length - 1) status.textContent = t("backToLast");
  else if (thinking) status.textContent = t("thinking");
  else status.textContent = t("yourMove");
}

/** A click (or drop) on `square` on your turn: select a piece or move it. */
function handleSquare(square) {
  if (!myTurn()) return;
  if (selected && selected !== square && legalVersion(selected + square)) return tryMove(selected + square);
  selected = playLegal.some((m) => m.startsWith(square)) ? square : null;
  renderBoard();
}

// Pointer events cover mouse and touch: press on a piece starts a drag,
// releasing over another square makes the move; a press without moving is a click.
/** Removes the dragged piece and puts the board back as it was. */
function endDrag() {
  if (!drag) return;
  drag.ghost.remove();
  drag = null;
  renderBoard();
}

$("board").addEventListener("pointerdown", (event) => {
  if (event.button !== 0 || promotion) return; // left button only; menu handles its own clicks
  endDrag();
  const sq = event.target.closest(".sq");
  if (!sq || !myTurn()) return;
  const square = sq.dataset.square;
  const piece = pieceAt(lastFen(), square);
  const dropTarget = selected && selected !== square && !isMine(piece);
  handleSquare(square);
  if (dropTarget || !isMine(piece) || selected !== square) return;
  event.preventDefault();
  const lifted = $("board").querySelector(`[data-square="${square}"] .piece`);
  if (!lifted) return;
  const ghost = img(lifted.src, "drag-ghost");
  // Exactly the size the piece has on the board: no bigger, no smaller.
  const box = lifted.getBoundingClientRect();
  ghost.style.width = box.width + "px";
  ghost.style.height = box.height + "px";
  ghost.style.left = event.clientX + "px";
  ghost.style.top = event.clientY + "px";
  document.body.append(ghost);
  lifted.classList.add("lifted");
  drag = { from: square, ghost, pointer: event.pointerId };
});

window.addEventListener("pointermove", (event) => {
  if (!drag || event.pointerId !== drag.pointer) return; // another finger
  drag.ghost.style.left = event.clientX + "px";
  drag.ghost.style.top = event.clientY + "px";
});

window.addEventListener("pointerup", (event) => {
  if (!drag || event.pointerId !== drag.pointer) return; // another finger
  const { from, ghost } = drag;
  drag = null;
  ghost.remove();
  const target = document.elementFromPoint(event.clientX, event.clientY);
  const sq = target && target.closest("#board .sq");
  if (sq && sq.dataset.square !== from) handleSquare(sq.dataset.square);
  else renderBoard(); // dropped back home or off the board: keep the piece selected
});
// Touch scroll, context menu or alt-tab cancel the drag without a pointerup.
window.addEventListener("pointercancel", endDrag);
window.addEventListener("blur", endDrag);

$("newGame").onclick = newPlayGame;
$("analysePlayed").onclick = analysePlayedGame;
$("goAnalyse").onclick = analysePlayedGame;
$("goNew").onclick = () => { hideGameOver(); newPlayGame(); };
$("goClose").onclick = hideGameOver;
$("resign").onclick = () => {
  if (mode !== "play" || playOver || !game.plies.length) return;
  if (!muted) play("GenericNotify");
  endPlayGame(playColor === "w" ? "0-1" : "1-0", "abandono");
};

// ---------- side panel tabs ----------
function setTab(tab) {
  document.querySelectorAll("[data-tab]").forEach((el) => {
    el.hidden = !el.dataset.tab.split(" ").includes(tab);
  });
  document.querySelectorAll(".tabs button").forEach((b) => b.classList.toggle("on", b.dataset.show === tab));
  if (tab === "report") renderGraph(); // the graph needs to be visible to measure its size
}
document.querySelectorAll(".tabs button").forEach((b) => { b.onclick = () => setTab(b.dataset.show); });

/** On phones the move card goes under the board (the side panel is below the
 *  fold there); on wider screens it stays in the report panel. */
const phone = matchMedia("(max-width: 600px)");
const cardHome = $("moveCard").parentElement;
function placeMoveCard() {
  (phone.matches ? $("moveSlot") : cardHome).prepend($("moveCard"));
}
phone.addEventListener("change", placeMoveCard);
placeMoveCard();

/** Board in the start position, so the page never opens empty. */
function showIdle() {
  view++;
  analysisRunning = false;
  idle = true;
  game = { white: t("white"), black: t("black"), result: "*", plies: [] };
  fens = [START_FEN]; evals = []; playRatings = []; idx = 0;
  setStatus("idle");
  if (!games.length) renderWelcome();
  setTab("games");
  render();
}
showIdle();

// ---------- start: load your games right away ----------
$("source").value = storage("source") || "chesscom";
$("user").value = storage("user") || "";
$("source").onchange();
// Your games load by themselves once you have typed your username before.
// Marks the start-up load as automatic, so it never switches your tab.
if ($("source").value !== "pgn" && $("user").value) {
  loadingAutomatically = true;
  $("load").requestSubmit();
}

document.querySelectorAll("[data-go]").forEach((b) => {
  b.onclick = () => {
    const g = b.dataset.go;
    go(g === "start" ? 0 : g === "end" ? fens.length - 1 : idx + Number(g));
  };
});
$("flip").onclick = () => { flipped = !flipped; render(); };
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    hideGameOver();
    if (promotion) { promotion = null; renderBoard(); }
    return;
  }
  // Arrow keys inside a form field belong to the field, not the board;
  // Alt/Ctrl/Cmd + arrow is the browser's (Back, Forward…); an open dialog owns the keys.
  if (event.target.matches("input, textarea, select")) return;
  if (event.altKey || event.ctrlKey || event.metaKey || document.querySelector("dialog[open]")) return;
  const keys = { ArrowLeft: idx - 1, ArrowRight: idx + 1, Home: 0, End: fens.length - 1 };
  if (event.key in keys) { event.preventDefault(); go(keys[event.key]); }
});
