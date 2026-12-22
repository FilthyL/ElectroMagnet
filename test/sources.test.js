import { test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { Sources, parseFeed, publicHttpsUrl } from '../server/sources.js'

const RSS = `<?xml version="1.0"?><!DOCTYPE rss [<!ENTITY x SYSTEM "file:///etc/passwd">]>
<rss><channel><title>Linux &amp; Friends</title>
<item><title><![CDATA[Debian 13 <b>netinst</b>]]></title><enclosure url="/t/debian.torrent" length="800000000" type="application/x-bittorrent"/></item>
<item><title>Fedora 44 &x; Workstation</title><link>https://feeds.example.com/fedora.torrent?a=1&amp;b=2</link></item>
<item><title>Arch</title><torrent:magnetURI>magnet:?xt=urn:btih:dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c</torrent:magnetURI><size>5</size></item>
<item><title>A blog post</title><link>https://feeds.example.com/post</link><description>magnet:?xt=urn:btih:abc</description></item>
<item><title>Router</title><enclosure url="https://192.168.1.1/x.torrent" type="application/x-bittorrent"/></item>
<item><title>Script</title><enclosure url="javascript:alert(1)" type="application/x-bittorrent"/></item>
</channel></rss>`
const PAGE = '<html><head><link rel="alternate" type="application/rss+xml" href="/feed.xml"></head></html>'
let asked = []
const site = async url => {
  asked.push(url)
  const u = new URL(url)
  if (u.pathname === '/feed.xml') return new Response(RSS)
  if (u.pathname === '/') return new Response(PAGE)
  if (u.pathname === '/plain') return new Response('<html>nothing</html>')
  if (u.pathname === '/inside') return new Response(null, { status: 302, headers: { Location: 'https://10.0.0.1/' } })
  if (u.pathname === '/downgrade') return new Response(null, { status: 302, headers: { Location: 'http://feeds.example.com/feed.xml' } })
  if (u.pathname === '/huge') return new Response(new Uint8Array(5 * 1024 * 1024))
  if (u.pathname === '/t/debian.torrent') return new Response('torrent bytes')
  return new Response('', { status: 404 })
}
const quiet = { error () {} }
const make = async (dataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'em-src-'))) => {
  const s = new Sources({ dataDir, fetch: site, log: quiet })
  await s.init()
  return s
}
const status = code => err => err.status === code

test('feeds give torrents and magnets only, with entities left unexpanded', () => {
  const { title, items } = parseFeed(RSS, 'https://feeds.example.com/feed.xml')
  assert.equal(title, 'Linux & Friends')
  assert.deepEqual(items.map(i => [i.title, i.size, i.link]), [
    ['Debian 13 <b>netinst</b>', 800000000, 'https://feeds.example.com/t/debian.torrent'],
    ['Fedora 44 &x; Workstation', 0, 'https://feeds.example.com/fedora.torrent?a=1&b=2'],
    ['Arch', 5, 'magnet:?xt=urn:btih:dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c']
  ])
})

test('awkward feeds are handled quickly', () => {
  const started = Date.now()
  parseFeed('<item>'.repeat(300_000), 'https://a.example.com')
  parseFeed('<item><title' + ' a'.repeat(1_000_000), 'https://a.example.com')
  parseFeed('<item>' + '<enclosure '.repeat(200_000) + '></item>', 'https://a.example.com')
  assert.ok(Date.now() - started < 3000, `${Date.now() - started} ms`)
})

test('only public https addresses are contacted', async () => {
  for (const bad of ['http://a.com', 'https://localhost', 'https://127.0.0.1', 'https://[::1]/', 'https://192.168.1.1', 'https://nas', 'https://u:p@a.com', 'file:///etc/passwd', 'x']) assert.equal(publicHttpsUrl(bad), null, bad)
  const s = await make()
  asked = []
  for (const bad of ['http://feeds.example.com/feed.xml', 'https://192.168.1.1/feed', 'file:///etc/passwd', '']) await assert.rejects(s.add(bad), status(400))
  assert.equal(asked.length, 0)
  for (const path of ['inside', 'downgrade', 'huge', 'missing']) await assert.rejects(s.add(`https://feeds.example.com/${path}`), status(502))
  await assert.rejects(s.add('https://feeds.example.com/plain'), status(400))
  assert.ok(asked.every(u => u.startsWith('https://feeds.example.com/')))
})

test('a site link finds its feed, which is then searched, saved and removable', async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'em-src-'))
  const s = await make(dir)
  const added = await s.add('feeds.example.com')
  assert.deepEqual([added.name, added.host, added.url], ['Linux & Friends', 'feeds.example.com', undefined])
  await assert.rejects(s.add('https://feeds.example.com/feed.xml'), status(409))
  assert.equal(fs.statSync(path.join(dir, 'sources.json')).mode & 0o077, 0)

  const again = await make(dir)
  const [hit] = await again.search(['debian', '13'])
  assert.equal(hit.sourceName, 'Linux & Friends')
  assert.equal(hit.link, undefined)
  assert.equal(Buffer.from((await again.open(hit.source, hit.id)).bytes).toString(), 'torrent bytes')
  const [arch] = await again.search(['arch'])
  assert.match((await again.open(arch.source, arch.id)).magnet, /^magnet:/)
  await assert.rejects(again.open(hit.source, 'nope'), status(404))
  await again.remove(added.id)
  assert.deepEqual(again.list(), [])
})
