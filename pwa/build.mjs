// Assembles the browser version (PWA) into target/pwa, after `wasm-bindgen`
// has put the rules in target/pwa/pkg (see `just pwa`):
// - the page (static/) with a CSP <meta> tag, the manifest and browser-api.js;
// - every image and the check sound, flat in img/ (the server's /img/<name>);
// - Stockfish.js (GPL-3.0, single-threaded "lite" build), downloaded at a
//   pinned version and checked against its SHA-256 before use;
// - sw.js, the service worker that keeps all of it for offline use.
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, unlinkSync, writeFileSync } from "node:fs";
import { gunzipSync } from "node:zlib";

const root = new URL("../", import.meta.url);
const at = (path) => new URL(path, root);
const out = at("target/pwa/");
const version = readFileSync(at("Cargo.toml"), "utf8").match(/^version = "(.+)"/m)[1];

// stockfish.js 19.0.1 (npm "stockfish", by Nathan Rugg / Chess.com, GPL-3.0).
const STOCKFISH = {
  url: "https://registry.npmjs.org/stockfish/-/stockfish-19.0.1.tgz",
  sha256: "c3695e2a3afbc61c6439c689cb8b95cec4627bcda407193f6b7c3a5702fac839",
  files: {
    "package/bin/stockfish-19-lite-single.js": "engine/stockfish-19-lite-single.js",
    "package/bin/stockfish-19-lite-single.wasm": "engine/stockfish-19-lite-single.wasm",
    "package/Copying.txt": "engine/COPYING.txt",
  },
};

if (!existsSync(new URL("pkg/chess_analyzer_wasm_bg.wasm", out))) {
  throw new Error("target/pwa/pkg is missing: run `just pwa` (it runs wasm-bindgen first)");
}
for (const dir of ["img", "engine"]) mkdirSync(new URL(dir, out), { recursive: true });
const copy = (from, to) => copyFileSync(at(from), new URL(to, out));

// ---------- the page ----------

// Pages can't send headers, so the policy is a <meta> tag. Like the desktop's,
// plus: WebAssembly, workers, and the two sites games are imported from.
const CSP = [
  "default-src 'self'",
  "script-src 'self' 'wasm-unsafe-eval'",
  "style-src 'self'",
  "img-src 'self' https://lichess1.org",
  "media-src 'self' https://lichess1.org",
  "connect-src 'self' https://lichess.org https://api.chess.com",
  "worker-src 'self'",
  "object-src 'none'",
  "base-uri 'none'",
  "form-action 'self'",
].join("; ");

let html = readFileSync(at("static/index.html"), "utf8");
const replace = (from, to) => {
  if (!html.includes(from)) throw new Error(`index.html: "${from}" not found`);
  html = html.replace(from, to);
};
replace('<meta charset="utf-8">', `<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="${CSP}">`);
replace('<link rel="stylesheet" href="app.css">', `<link rel="stylesheet" href="app.css">
<link rel="manifest" href="manifest.webmanifest">
<meta name="theme-color" content="#262421">
<link rel="apple-touch-icon" href="icons/icon-192.png">`);
replace('<script src="app.js"></script>', `<p class="credit">Runs on your device · engine:
  <a href="https://github.com/nmrugg/stockfish.js" rel="noopener">Stockfish.js</a> (GPL-3.0) ·
  <a href="https://github.com/skullbyte/chess-analyzer" rel="noopener">source</a></p>
<script src="pkg/chess_analyzer_wasm.js"></script>
<script src="browser-api.js"></script>
<script src="app.js"></script>`);
// Depth: Stockfish.js lite is slower, so 18 by default (browser-api.js), up to 22.
replace(`        <option value="20" data-i18n="depth20"></option>
        <option value="" selected data-i18n="depth22"></option>
        <option value="26" data-i18n="depth26"></option>`, `        <option value="" selected data-i18n="depth18"></option>
        <option value="20" data-i18n="depth20web"></option>
        <option value="22" data-i18n="depth22"></option>`);
writeFileSync(new URL("index.html", out), html);

for (const file of ["app.js", "app.css"]) copy(`static/${file}`, file);
copy("pwa/browser-api.js", "browser-api.js");
copy("pwa/manifest.webmanifest", "manifest.webmanifest");
mkdirSync(new URL("icons", out), { recursive: true });
for (const icon of readdirSync(at("pwa/icons"))) copy(`pwa/icons/${icon}`, `icons/${icon}`);
for (const dir of ["pieces", "classifications", "sounds"]) {
  for (const file of readdirSync(at(`static/img/${dir}`))) copy(`static/img/${dir}/${file}`, `img/${file}`);
}

// ---------- Stockfish.js ----------

const cache = at("target/pwa-download/");
mkdirSync(cache, { recursive: true });
const tgz = new URL("stockfish.tgz", cache);
if (!existsSync(tgz)) {
  const res = await fetch(STOCKFISH.url);
  if (!res.ok) throw new Error(`${STOCKFISH.url}: ${res.status}`);
  writeFileSync(tgz, Buffer.from(await res.arrayBuffer()));
}
const packed = readFileSync(tgz);
const sum = createHash("sha256").update(packed).digest("hex");
if (sum !== STOCKFISH.sha256) {
  unlinkSync(tgz); // a broken or changed download is fetched again next time
  throw new Error(`stockfish.js download changed: sha256 ${sum}`);
}

// A .tgz is a gzipped tar: 512-byte headers (name at 0, octal size at 124).
const tar = gunzipSync(packed);
const wanted = new Map(Object.entries(STOCKFISH.files));
for (let pos = 0; pos + 512 <= tar.length && tar[pos] !== 0; ) {
  const name = tar.subarray(pos, pos + 100).toString().replace(/\0.*$/s, "");
  const size = parseInt(tar.subarray(pos + 124, pos + 136).toString().replace(/\0.*$/s, "").trim(), 8);
  const to = wanted.get(name);
  if (to) {
    writeFileSync(new URL(to, out), tar.subarray(pos + 512, pos + 512 + size));
    wanted.delete(name);
  }
  pos += 512 + Math.ceil(size / 512) * 512;
}
if (wanted.size) throw new Error(`not in the stockfish.js package: ${[...wanted.keys()]}`);

// ---------- service worker ----------

const files = [];
const walk = (dir) => {
  for (const entry of readdirSync(new URL(dir, out), { withFileTypes: true })) {
    const path = dir + entry.name;
    if (entry.isDirectory()) walk(`${path}/`);
    else if (path !== "sw.js") files.push(path);
  }
};
walk("");
files.sort();
const hash = createHash("sha256");
for (const file of files) hash.update(file).update(readFileSync(new URL(file, out)));
const cacheName = `chess-analyzer-${version}-${hash.digest("hex").slice(0, 12)}`;
const sw = readFileSync(at("pwa/sw.js"), "utf8")
  .replace('"CACHE_NAME"', JSON.stringify(cacheName))
  .replace("FILES = []", `FILES = ${JSON.stringify(["./", ...files])}`);
writeFileSync(new URL("sw.js", out), sw);
console.log(`target/pwa: ${files.length + 1} files, cache ${cacheName}`);
