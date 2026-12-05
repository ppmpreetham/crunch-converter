import type { APIRoute } from "astro";
import offline from "../data/offline.json";
import { base } from "../lib/paths";
import { offlineCache, staticCache } from "../lib/site";

function worker(): string {
  const engines = offlineCache;
  const shell = `${staticCache}${offline.version}`;
  const current = offline.files.map((file) => `${base}${file.path}?v=${file.hash}`);
  return `const BASE = ${JSON.stringify(base)};
const ENGINES = ${JSON.stringify(engines)};
const SHELL = ${JSON.stringify(shell)};
const KEEP = [ENGINES, SHELL];
const CURRENT = new Set(${JSON.stringify(current)});

self.addEventListener("install", (event) => {
  event.waitUntil(caches.open(SHELL).then((cache) => cache.add(BASE)).then(() => self.skipWaiting()));
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) => Promise.all(keys.filter((key) => key.startsWith("crunch-") && !KEEP.includes(key)).map((key) => caches.delete(key))))
      .then(() => caches.open(ENGINES))
      .then((cache) => cache.keys().then((requests) => Promise.all(requests.filter((request) => {
        const url = new URL(request.url);
        return !CURRENT.has(url.pathname + url.search);
      }).map((request) => cache.delete(request)))))
      .then(() => self.clients.claim()),
  );
});

async function cacheFirst(request, name) {
  const cache = await caches.open(name);
  const hit = await cache.match(request);
  if (hit) return hit;
  const response = await fetch(request);
  if (response.ok) await cache.put(request, response.clone());
  return response;
}

async function networkFirst(request) {
  const cache = await caches.open(SHELL);
  try {
    const response = await fetch(request);
    if (response.ok) await cache.put(request, response.clone());
    return response;
  } catch (error) {
    const hit = (await cache.match(request)) ?? (await cache.match(BASE));
    if (hit) return hit;
    throw error;
  }
}

async function staleWhileRevalidate(request) {
  const cache = await caches.open(SHELL);
  const hit = await cache.match(request);
  const refresh = fetch(request).then((response) => {
    if (response.ok) cache.put(request, response.clone());
    return response;
  });
  return hit ?? refresh;
}

self.addEventListener("fetch", (event) => {
  const { request } = event;
  const url = new URL(request.url);
  if (request.method !== "GET" || url.origin !== self.location.origin || !url.pathname.startsWith(BASE)) return;
  const path = url.pathname.slice(BASE.length);
  if (path.startsWith("wasm/") || path.startsWith("vendor/")) return;
  if (path.startsWith("_astro/")) return event.respondWith(cacheFirst(request, SHELL));
  if (request.mode === "navigate") return event.respondWith(networkFirst(request));
  event.respondWith(staleWhileRevalidate(request));
});
`;
}

export const GET: APIRoute = () =>
  new Response(worker(), { headers: { "Content-Type": "text/javascript; charset=utf-8" } });
