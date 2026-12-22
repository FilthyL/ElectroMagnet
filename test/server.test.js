import { test, before, after } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import http from 'node:http'
import os from 'node:os'
import path from 'node:path'
import { createApp } from '../server/index.js'
import { hostAllowed } from '../server/security.js'
import { makeTorrent } from './helpers.js'

const HASH = 'c9e15763f722f23e98a29decdfae341b98d53056'
let app, server, base, dir

before(async () => {
  dir = fs.mkdtempSync(path.join(os.tmpdir(), 'al-server-'))
  app = await createApp({
    port: 0,
    host: '127.0.0.1',
    downloadDir: path.join(dir, 'downloads'),
    dataDir: path.join(dir, 'data'),
    offline: true,
    natTraversal: false,
    extraHosts: [],
    trustProxy: false,
    quiet: true
  })
  server = http.createServer(app.handle)
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve))
  base = `http://127.0.0.1:${server.address().port}`
})

after(async () => {
  server.close()
  await app.engine.close()
  await app.auth.close()
})

function req (pathname, { method = 'GET', headers = {}, body, cookie } = {}) {
  return new Promise((resolve, reject) => {
    const r = http.request(base + pathname, {
      method,
      headers: { ...(cookie ? { Cookie: cookie } : {}), ...headers }
    }, res => {
      const chunks = []
      res.on('data', c => chunks.push(c))
      res.on('end', () => {
        const text = Buffer.concat(chunks).toString('utf8')
        let json = null
        try { json = JSON.parse(text) } catch {}
        resolve({ status: res.statusCode, headers: res.headers, text, json })
      })
    })
    r.on('error', reject)
    if (body) r.write(body)
    r.end()
  })
}

const write = { 'X-Electromagnet': '1', 'Content-Type': 'application/json' }
let cookie

test('the app page is served with strict security headers', async () => {
  const res = await req('/')
  assert.equal(res.status, 200)
  assert.match(res.headers['content-security-policy'], /script-src 'self'/)
  assert.match(res.headers['content-security-policy'], /frame-ancestors 'none'/)
  assert.equal(res.headers['x-content-type-options'], 'nosniff')
  assert.equal(res.headers['x-frame-options'], 'DENY')
  assert.equal(res.headers['referrer-policy'], 'no-referrer')
  assert.doesNotMatch(res.text, /<script>|onclick=|style="/)
})

test('only known static files can be fetched', async () => {
  for (const p of ['/../server/index.js', '/..%2fserver%2findex.js', '/%2e%2e/package.json', '/data/secret.json', '/server/index.js']) {
    const res = await req(p)
    assert.equal(res.status, 404, p)
  }
})

test('unknown host names are refused (DNS rebinding)', async () => {
  const res = await req('/api/session', { headers: { Host: 'evil.example.com' } })
  assert.equal(res.status, 421)
  assert.equal(hostAllowed('192.168.1.20:8787'), true)
  assert.equal(hostAllowed('[::1]:8787'), true)
  assert.equal(hostAllowed('mypc.local:8787'), true)
  assert.equal(hostAllowed('box.tail1234.ts.net'), true)
  assert.equal(hostAllowed('attacker.com'), false)
  assert.equal(hostAllowed('local'), false)
  assert.equal(hostAllowed('mypc.lan', ['mypc.lan']), true)
})

test('API needs a session', async () => {
  assert.equal((await req('/api/torrents')).status, 401)
  assert.equal((await req('/api/session')).json.authenticated, false)
})

test('writes without our header or from another origin are blocked (CSRF)', async () => {
  let res = await req('/api/login', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}' })
  assert.equal(res.status, 403)
  res = await req('/api/login', { method: 'POST', headers: { ...write, Origin: 'https://evil.example.com' }, body: '{}' })
  assert.equal(res.status, 403)
})

test('wrong keys are rejected and real keys give an HttpOnly, SameSite=Strict cookie', async () => {
  let res = await req('/api/login', { method: 'POST', headers: write, body: JSON.stringify({ secret: 'nope' }) })
  assert.equal(res.status, 401)
  assert.equal(res.headers['set-cookie'], undefined)

  res = await req('/api/login', { method: 'POST', headers: write, body: JSON.stringify({ secret: app.auth.token }) })
  assert.equal(res.status, 200)
  const set = res.headers['set-cookie'][0]
  assert.match(set, /HttpOnly/)
  assert.match(set, /SameSite=Strict/)
  cookie = set.split(';')[0]
  assert.equal((await req('/api/session', { cookie })).json.authenticated, true)

  // forged cookie
  assert.equal((await req('/api/torrents', { cookie: 'al_session=forged' })).status, 401)
})

test('pairing codes work once', async () => {
  const { json } = await req('/api/pair', { method: 'POST', headers: write, cookie })
  assert.match(json.code, /^[A-Z2-9]{3}-[A-Z2-9]{3}-[A-Z2-9]{3}$/)
  let res = await req('/api/login', { method: 'POST', headers: write, body: JSON.stringify({ secret: json.code.toLowerCase() }) })
  assert.equal(res.status, 200)
  res = await req('/api/login', { method: 'POST', headers: write, body: JSON.stringify({ secret: json.code }) })
  assert.equal(res.status, 401)
})

test('adding torrents validates input', async () => {
  let res = await req('/api/torrents', { method: 'POST', headers: write, cookie, body: JSON.stringify({ magnet: `magnet:?xt=urn:btih:${HASH}&dn=Big%20Buck%20Bunny` }) })
  assert.equal(res.status, 201)
  assert.equal(res.json.name, 'Big Buck Bunny')

  res = await req('/api/torrents', { method: 'POST', headers: write, cookie, body: JSON.stringify({ magnet: `magnet:?xt=urn:btih:${HASH}` }) })
  assert.equal(res.status, 409)

  for (const magnet of ['http://127.0.0.1/evil.torrent', '/etc/passwd', '../../x', { a: 1 }]) {
    res = await req('/api/torrents', { method: 'POST', headers: write, cookie, body: JSON.stringify({ magnet }) })
    assert.equal(res.status, 400, JSON.stringify(magnet))
  }

  res = await req('/api/torrents', { method: 'POST', headers: write, cookie, body: '{not json' })
  assert.equal(res.status, 400)

  res = await req('/api/torrents', {
    method: 'POST',
    headers: { 'X-Electromagnet': '1', 'Content-Type': 'application/x-bittorrent' },
    cookie,
    body: Buffer.from(makeTorrent({ name: '<img src=x onerror=alert(1)>' }))
  })
  assert.equal(res.status, 201)
  assert.equal(res.json.name, '<img src=x onerror=alert(1)>') // returned as data; UI renders it as text

  res = await req('/api/torrents', {
    method: 'POST',
    headers: { 'X-Electromagnet': '1', 'Content-Type': 'application/x-bittorrent' },
    cookie,
    body: Buffer.alloc(11 * 1024 * 1024, 0x64)
  })
  assert.equal(res.status, 413)

  const list = await req('/api/torrents', { cookie })
  assert.equal(list.json.torrents.length, 2)
})

test('torrent controls and file access', async () => {
  let res = await req(`/api/torrents/${HASH}`, { cookie })
  assert.equal(res.status, 200)
  assert.match(res.json.magnet, /^magnet:\?xt=urn:btih:/)

  res = await req(`/api/torrents/${HASH}/pause`, { method: 'POST', headers: write, cookie })
  assert.equal(res.json.status, 'paused')
  res = await req(`/api/torrents/${HASH}/files/0`, { cookie })
  assert.equal(res.status, 409)
  res = await req(`/api/torrents/${HASH}/resume`, { method: 'POST', headers: write, cookie })
  assert.equal(res.json.status, 'metadata')

  for (const p of [`/api/torrents/${HASH}/files/-1`, `/api/torrents/${HASH}/files/..%2f..%2fetc`, '/api/torrents/xyz', `/api/torrents/${HASH}/files/99999999`]) {
    res = await req(p, { cookie })
    assert.ok([404, 409].includes(res.status), `${p} -> ${res.status}`)
  }

  res = await req(`/api/torrents/${HASH}?deleteFiles=1`, { method: 'DELETE', headers: write, cookie })
  assert.equal(res.status, 200)
  res = await req(`/api/torrents/${HASH}`, { cookie })
  assert.equal(res.status, 404)
})

test('settings are clamped', async () => {
  const res = await req('/api/settings', { method: 'POST', headers: write, cookie, body: JSON.stringify({ downloadLimit: -50, uploadLimit: 'lots' }) })
  assert.equal(res.json.downloadLimit, -1)
  assert.equal(res.json.uploadLimit, -1)
})

test('sign out ends the session', async () => {
  await req('/api/logout', { method: 'POST', headers: write, cookie })
  assert.equal((await req('/api/torrents', { cookie })).status, 401)
})

test('repeated wrong guesses lock the address out', async () => {
  let last
  for (let i = 0; i < 12; i++) {
    last = await req('/api/login', { method: 'POST', headers: write, body: JSON.stringify({ secret: `guess-${i}` }) })
  }
  assert.equal(last.status, 429)
  // Even the right key is refused while locked out.
  const res = await req('/api/login', { method: 'POST', headers: write, body: JSON.stringify({ secret: app.auth.token }) })
  assert.equal(res.status, 429)
})

test('state files are private to the user', () => {
  if (process.platform === 'win32') return
  const mode = fs.statSync(path.join(dir, 'data', 'secret.json')).mode & 0o777
  assert.equal(mode, 0o600)
})
