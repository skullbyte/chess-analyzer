// Service worker of the browser version: keeps every file of the app so it
// opens and reviews games with no connection. pwa/build.mjs fills in the cache
// name (version + content hash) and the file list.
"use strict";

const CACHE = "CACHE_NAME";
const FILES = [];

// "reload": straight from the site, never from the browser's HTTP cache (a
// new version must not store the old one's files). A new version waits until
// every open copy of the app is closed, so a page never mixes two versions.
self.addEventListener("install", (event) => {
  const fresh = FILES.map((file) => new Request(file, { cache: "reload" }));
  event.waitUntil(caches.open(CACHE).then((cache) => cache.addAll(fresh)));
});

// A new version deletes the old one's files.
self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches.keys()
      .then((names) => Promise.all(names.filter((n) => n !== CACHE).map((n) => caches.delete(n))))
      .then(() => self.clients.claim()),
  );
});

// The app's own files come from the cache; anything else (game imports from
// Lichess or chess.com, piece images from lichess1.org) goes to the network.
self.addEventListener("fetch", (event) => {
  const url = new URL(event.request.url);
  if (event.request.method !== "GET" || url.origin !== location.origin) return;
  event.respondWith(
    caches.match(event.request, { ignoreSearch: true }).then((hit) => hit || fetch(event.request)),
  );
});
