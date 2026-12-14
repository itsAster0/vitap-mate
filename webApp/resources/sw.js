// The app shell offline. One cache per build: deploy/railway/pwa/Dockerfile stamps BUILD with the
// bundle's hash, so a new deploy is a new worker that waits until the student taps "Restart".
const BUILD = '__VITAPMATE_BUILD__';
const CACHE = `vitapmate-${BUILD}`;
const SHELL = [
  '/index.html',
  '/styles.css',
  '/manifest.webmanifest',
  '/icons/favicon.svg',
  '/icons/icon-192.png',
  '/icons/icon-512.png',
  '/icons/apple-touch-icon.png',
];
// Live data and the VTOP session: never cached, never answered by the worker.
const BYPASS = ['/_vtop/', '/api/', '/proof/', '/v1/', '/guides/', '/healthz', '/version', '/.well-known/'];
// Within one build these never change, so the cached copy is served first.
const STATIC = /\.(?:js|mjs|wasm|css|woff2?|ttf|otf|png|svg|webp|ico|json|webmanifest)$/;

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches.open(CACHE).then(async (cache) => {
      await cache.addAll(SHELL.map((url) => new Request(url, { cache: 'reload' })));
      // The Kotlin scripts index.html loads; the .wasm they fetch arrive with CACHE_URLS.
      const html = await (await cache.match('/index.html')).text();
      const scripts = [...html.matchAll(/<script[^>]+src="([^"]+)"/g)].map((m) => new URL(m[1], self.location.origin));
      await Promise.all(scripts.filter((u) => u.origin === self.location.origin).map((u) => fill(cache, u.pathname)));
    }),
  );
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches.keys()
      .then((keys) => Promise.all(keys.filter((k) => k.startsWith('vitapmate-') && k !== CACHE).map((k) => caches.delete(k))))
      .then(() => self.clients.claim()),
  );
});

self.addEventListener('message', (event) => {
  const data = event.data || {};
  if (data.type === 'SKIP_WAITING') self.skipWaiting();
  // The page lists what it loaded once drawn, so the first visit's .wasm and fonts work offline too.
  if (data.type === 'CACHE_URLS' && Array.isArray(data.urls)) {
    event.waitUntil(caches.open(CACHE).then((cache) => Promise.all(data.urls.filter(cacheable).map((p) => fill(cache, p)))));
  }
});

self.addEventListener('fetch', (event) => {
  const request = event.request;
  if (request.method !== 'GET' || request.headers.has('range')) return;
  const url = new URL(request.url);
  if (url.origin !== self.location.origin || BYPASS.some((p) => url.pathname.startsWith(p))) return;
  if (request.mode === 'navigate') {
    event.respondWith(navigate(request));
  } else if (STATIC.test(url.pathname)) {
    event.respondWith(cacheFirst(request, url.pathname));
  }
});

/** The newest page when online; this build's copy when not. */
async function navigate(request) {
  try {
    return await fetch(request);
  } catch {
    const cached = await caches.match('/index.html', { cacheName: CACHE });
    return cached || Response.error();
  }
}

async function cacheFirst(request, path) {
  const cache = await caches.open(CACHE);
  const cached = await cache.match(path);
  if (cached) return cached;
  const response = await fetch(request);
  if (response.ok && response.type === 'basic') cache.put(path, response.clone());
  return response;
}

function cacheable(path) {
  return typeof path === 'string' && path.startsWith('/') && STATIC.test(path) && !BYPASS.some((p) => path.startsWith(p));
}

/** Revalidates past the HTTP cache, so a build never keeps a file from the one before. */
async function fill(cache, path) {
  if (await cache.match(path)) return;
  try {
    const response = await fetch(path, { cache: 'no-cache' });
    if (response.ok) await cache.put(path, response);
  } catch {
    // Offline mid-install: the file is fetched (and cached) when the page asks for it.
  }
}
