// Caches the app shell so the Home Screen app opens instantly.
// API calls are never cached. (Service workers only run over HTTPS or on
// localhost; on plain http://192.168.x.x the app simply works without one.)
'use strict'
const CACHE = 'electromagnet-v4'
const SHELL = ['/', '/styles.css', '/look.js', '/app.js', '/manifest.webmanifest', '/icons/icon.svg', '/icons/crystal.webp', '/icons/apple-touch-icon.png']

self.addEventListener('install', event => {
  event.waitUntil(caches.open(CACHE).then(c => c.addAll(SHELL)).then(() => self.skipWaiting()))
})

self.addEventListener('activate', event => {
  event.waitUntil(
    caches.keys()
      .then(keys => Promise.all(keys.filter(k => k !== CACHE).map(k => caches.delete(k))))
      .then(() => self.clients.claim())
  )
})

self.addEventListener('fetch', event => {
  const url = new URL(event.request.url)
  if (event.request.method !== 'GET' || url.origin !== self.location.origin) return
  if (url.pathname.startsWith('/api/')) return
  // Network first, so updates show up straight away; cache as a fallback.
  event.respondWith(
    fetch(event.request)
      .then(res => {
        if (res.ok && SHELL.includes(url.pathname)) {
          const copy = res.clone()
          caches.open(CACHE).then(c => c.put(event.request, copy))
        }
        return res
      })
      .catch(() => caches.match(event.request))
  )
})
