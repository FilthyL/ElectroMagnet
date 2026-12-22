import { test, before, after } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import http from 'node:http'
import os from 'node:os'
import path from 'node:path'
import { createApp } from '../server/index.js'
import { ArchiveSearch, isArchiveUrl, isItemId, searchWords } from '../server/search.js'
import { makeTorrent } from './helpers.js'

const PNG = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0])
const docs = [
  { identifier: 'night_of_the_living_dead', title: 'Night of the Living Dead', year: '1968', mediatype: 'movies', item_size: 5000000000, downloads: 4200000 },
  { identifier: 'evil', title: '<img src=x onerror=alert(1)>\u202egpj', mediatype: '__proto__', item_size: 'x' },
  { identifier: '../../etc/passwd', title: 'bad id' }
]
let asked = []
// A stand-in for archive.org.
async function fakeFetch (url) {
  asked.push(url)
  const u = new URL(url)
  const redirect = to => new Response(null, { status: 302, headers: { Location: to } })
  if (u.pathname === '/advancedsearch.php') return Response.json({ response: { docs } })
  if (u.pathname === '/services/img/page') return new Response('<script>alert(1)</script>', { headers: { 'Content-Type': 'image/png' } })
  if (u.pathname.startsWith('/services/img/')) return new Response(PNG, { headers: { 'Content-Type': 'text/html' } })
  if (u.pathname.startsWith('/download/away/')) return redirect('https://archive.org.evil.com/x.torrent')
  if (u.pathname.startsWith('/download/downgrade/')) return redirect('http://archive.org/x.torrent')
  if (u.pathname.startsWith('/download/loop/')) return redirect(url)
  if (u.pathname.startsWith('/download/missing/')) return new Response('', { status: 404 })
  if (u.pathname.startsWith('/download/huge/')) return new Response(new Uint8Array(11 * 1024 * 1024))
  if (u.hostname === 'archive.org') return redirect('https://ia800500.us.archive.org/1/items/film.torrent')
  return new Response(makeTorrent({ name: 'film', files: [{ length: 5, path: ['film.mp4'] }] }))
}
const archive = new ArchiveSearch({ fetch: fakeFetch })
const status = code => err => err.status === code

test('typed text cannot become query syntax', async () => {
  assert.deepEqual(searchWords('Night OR title:(x) "y" \\ *'), ['night', 'or', 'title', 'x', 'y'])
  assert.deepEqual(searchWords('Amélie 東京'), ['amélie', '東京'])
  asked = []
  await archive.search('foo) OR mediatype:(web', 'constructor')
  const q = new URL(asked[0]).searchParams.get('q')
  const words = '("foo" AND "or" AND "mediatype" AND "web")'
  assert.ok(q.startsWith(`(title:${words} OR creator:${words}) AND mediatype:(movies OR `), q)
  await assert.rejects(archive.search(' "*" '), status(400))
})

test('results are cleaned and bad ones dropped', async () => {
  const results = await archive.search('dead')
  assert.equal(results.length, 2)
  assert.deepEqual(results[0], { id: 'night_of_the_living_dead', title: 'Night of the Living Dead', year: 1968, kind: 'video', size: 5000000000, downloads: 4200000 })
  assert.equal(results[1].kind, 'other')
  assert.equal(results[1].size, 0)
  assert.ok(!results[1].title.includes('\u202e'))
})

test('exact titles come first, then popularity', async () => {
  const titles = ['Making of Metropolis', 'Metropolis Trailer', 'The Metropolis', 'Metropolis (1927)', 'Metropolis Part 2']
  const one = new ArchiveSearch({ fetch: async () => Response.json({ response: { docs: titles.map((title, i) => ({ identifier: `m${i}`, title, mediatype: 'movies' })) } }) })
  assert.deepEqual((await one.search('metropolis')).map(r => r.title),
    ['Metropolis (1927)', 'The Metropolis', 'Making of Metropolis', 'Metropolis Trailer', 'Metropolis Part 2'])
})

test('only archive.org is ever contacted', async () => {
  assert.ok(isArchiveUrl(new URL('https://ia8.us.archive.org/x')))
  for (const bad of ['http://archive.org', 'https://evilarchive.org', 'https://archive.org.evil.com', 'https://archive.org:8443', 'https://a@archive.org']) {
    assert.equal(isArchiveUrl(new URL(bad)), false, bad)
  }
  for (const id of ['../x', '', 'a/b', '.hidden', 'a?b', 'x'.repeat(101), null, 5]) assert.equal(isItemId(id), false)
  asked = []
  await assert.rejects(archive.torrent('away'), status(502))
  await assert.rejects(archive.torrent('downgrade'), status(502))
  await assert.rejects(archive.torrent('loop'), status(502))
  await assert.rejects(archive.torrent('huge'), status(502))
  await assert.rejects(archive.torrent('missing'), status(404))
  await assert.rejects(archive.torrent('../../x'), status(404))
  assert.ok(asked.every(u => u.startsWith('https://archive.org/')))
})

test('pictures are judged by their contents', async () => {
  assert.equal((await archive.cover('film')).type, 'image/png')
  await assert.rejects(archive.cover('page'), status(404))
})

let app, server, base, dir
before(async () => {
  dir = fs.mkdtempSync(path.join(os.tmpdir(), 'al-search-'))
  app = await createApp({ port: 0, host: '127.0.0.1', downloadDir: path.join(dir, 'd'), dataDir: path.join(dir, 's'), offline: true, natTraversal: false, extraHosts: [], trustProxy: false, quiet: true, fetch: fakeFetch })
  server = http.createServer(app.handle)
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve))
  base = `http://127.0.0.1:${server.address().port}`
})
after(async () => {
  server.close()
  await app.engine.close()
  await app.auth.close()
})

// node:http, because the app blocks fetch from reaching private addresses.
function req (pathname, { method = 'GET', headers = {}, json } = {}) {
  return new Promise((resolve, reject) => {
    const r = http.request(base + pathname, { method, headers: { ...headers, ...(json ? { 'Content-Type': 'application/json' } : {}) } }, res => {
      const chunks = []
      res.on('data', c => chunks.push(c))
      res.on('end', () => resolve({ status: res.statusCode, headers: res.headers, body: Buffer.concat(chunks) }))
    })
    r.on('error', reject)
    r.end(json ? JSON.stringify(json) : undefined)
  })
}

test('search over the API needs a session, and adds a torrent', async () => {
  assert.equal((await req('/api/search?q=dead')).status, 401)
  assert.equal((await req('/api/search/cover?id=film')).status, 401)
  const mine = { 'X-Electromagnet': '1' }
  const login = await req('/api/login', { method: 'POST', headers: mine, json: { secret: app.auth.token } })
  const Cookie = login.headers['set-cookie'][0].split(';')[0]
  const found = await req('/api/search?q=dead', { headers: { Cookie } })
  assert.equal(JSON.parse(found.body).results.length, 2)
  assert.equal((await req('/api/search', { method: 'POST', headers: { Cookie }, json: { id: 'film' } })).status, 403)
  const added = await req('/api/search', { method: 'POST', headers: { Cookie, ...mine }, json: { id: 'film', title: 'A \u202eReal Title' } })
  assert.equal(added.status, 201)
  assert.equal(JSON.parse(added.body).name, 'A Real Title')
  const detail = JSON.parse((await req(`/api/torrents/${JSON.parse(added.body).infoHash}`, { headers: { Cookie } })).body)
  assert.equal(detail.torrentName, 'film')
  const cover = await req('/api/search/cover?id=film', { headers: { Cookie } })
  assert.equal(cover.headers['content-type'], 'image/png')
  assert.match(cover.headers['content-security-policy'], /sandbox/)
})
