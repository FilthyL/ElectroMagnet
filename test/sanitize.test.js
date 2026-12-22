import { test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import {
  isLocalOrPrivateHost, filterTrackers, filterWebSeeds, findUnsafePath,
  parseMagnetInput, parseTorrentFileInput, displayName,
  diskPath
} from '../server/sanitize.js'
import { createSafeStoreClass } from '../server/store.js'
import { makeTorrent } from './helpers.js'

const ROOT = fs.mkdtempSync(path.join(os.tmpdir(), 'al-sanitize-'))
const HASH = 'c9e15763f722f23e98a29decdfae341b98d53056'


test('private and local hosts are recognised', () => {
  for (const host of ['localhost', '127.0.0.1', '10.1.2.3', '192.168.1.1', '172.20.0.1', '169.254.169.254',
    '100.64.1.1', '0.0.0.0', '::1', '[::1]', 'fe80::1', 'fd00::1', '::ffff:127.0.0.1', 'router.local',
    'printer.lan', '2130706433', '0x7f000001', '0177.0.0.1', 'evil host', '']) {
    assert.equal(isLocalOrPrivateHost(host), true, host)
  }
  for (const host of ['tracker.example.org', '8.8.8.8', '2606:4700::1111', 'open.tracker.cl']) {
    assert.equal(isLocalOrPrivateHost(host), false, host)
  }
})

test('trackers pointing at the local network or using odd schemes are dropped', () => {
  const out = filterTrackers([
    'udp://tracker.example.org:1337/announce',
    'http://192.168.1.1/admin?x=1',
    'http://localhost:8787/api/torrents',
    'http://[::1]/',
    'http://2130706433/',
    'file:///etc/passwd',
    'javascript:alert(1)',
    'http://user:pass@tracker.example.org/',
    'wss://tracker.example.org',
    'udp://tracker.example.org:1337/announce'
  ])
  assert.deepEqual(out, ['udp://tracker.example.org:1337/announce', 'wss://tracker.example.org/'])
  assert.deepEqual(filterWebSeeds(['https://cdn.example.org/x', 'udp://cdn.example.org', 'http://10.0.0.1/']),
    ['https://cdn.example.org/x'])
})

test('paths that escape the downloads folder are detected', () => {
  assert.equal(findUnsafePath([{ path: 'ok/file.txt' }], ROOT), null)
  assert.notEqual(findUnsafePath([{ path: '../evil.txt' }], ROOT), null)
  assert.notEqual(findUnsafePath([{ path: 'a/../../evil.txt' }], ROOT), null)
  assert.notEqual(findUnsafePath([{ path: '/etc/passwd' }], ROOT), null)
  assert.notEqual(findUnsafePath([{ path: 'C:\\Windows\\x' }], ROOT), null)
  assert.notEqual(findUnsafePath([{ path: 'a\0b' }], ROOT), null)
  assert.notEqual(findUnsafePath([{ path: '.' }], ROOT), null)
})

test('magnet input is validated', async () => {
  const ok = await parseMagnetInput(`magnet:?xt=urn:btih:${HASH}&dn=Hello&tr=udp%3A%2F%2Ftracker.example.org%3A1337&tr=http%3A%2F%2F192.168.0.1%2F&x.pe=10.0.0.2:6881&xs=http%3A%2F%2F127.0.0.1%2Fa.torrent`, ROOT)
  assert.equal(ok.infoHash, HASH)
  assert.deepEqual(ok.announce, ['udp://tracker.example.org:1337'])
  assert.equal(ok.peerAddresses, undefined)
  assert.equal(ok.xs, undefined)

  const bare = await parseMagnetInput(HASH.toUpperCase(), ROOT)
  assert.equal(bare.infoHash, HASH)

  for (const bad of ['', 'http://example.com/a.torrent', '/etc/passwd', 'magnet:?dn=nohash',
    'magnet:?xt=urn:btih:zz', `magnet:?xt=urn:btih:${HASH}&dn=a b`, 'magnet:?' + 'a'.repeat(9000), 42, null]) {
    await assert.rejects(parseMagnetInput(bad, ROOT), { name: 'InputError' }, String(bad).slice(0, 40))
  }
})

test('.torrent files are validated and their paths stay inside the folder', async () => {
  const good = await parseTorrentFileInput(makeTorrent(), ROOT)
  assert.equal(good.files.length, 1)

  // parse-torrent flattens "../" so the file still lands inside the folder.
  const sneaky = await parseTorrentFileInput(makeTorrent({ files: [{ length: 5, path: ['..', '..', 'etc', 'x'] }] }), ROOT)
  assert.equal(findUnsafePath(sneaky.files, ROOT), null)
  for (const f of sneaky.files) assert.ok(path.resolve(ROOT, f.path).startsWith(ROOT + path.sep))

  const nameEscape = await parseTorrentFileInput(makeTorrent({ name: '..' }), ROOT).catch(e => e)
  if (!(nameEscape instanceof Error)) {
    for (const f of nameEscape.files) assert.ok(path.resolve(ROOT, f.path).startsWith(ROOT + path.sep))
  }

  await assert.rejects(parseTorrentFileInput(new Uint8Array([1, 2, 3]), ROOT), { name: 'InputError' })
  await assert.rejects(parseTorrentFileInput(new TextEncoder().encode('d4:spam4:eggse'), ROOT), { name: 'InputError' })
  await assert.rejects(parseTorrentFileInput(new Uint8Array(11 * 1024 * 1024).fill(0x64), ROOT), { name: 'InputError' })
})

test('display names lose control and direction-override characters', () => {
  assert.equal(displayName('movie\u202Egpj.exe', 'x'), 'moviegpj.exe')
  assert.equal(displayName('a\u0000b\nc', 'x'), 'abc')
  assert.equal(displayName('', 'fallback'), 'fallback')
  assert.equal(displayName('x'.repeat(1000), 'f').length, 300)
})

test('the safe store refuses to touch files outside the folder', async () => {
  let blockedFor = null
  const Store = createSafeStoreClass(ROOT, hash => { blockedFor = hash })
  const outside = path.join(path.dirname(ROOT), `al-escape-${process.pid}.txt`)
  const store = new Store(16384, {
    path: ROOT,
    files: [{ path: path.relative(ROOT, outside), length: 5 }],
    length: 5,
    torrent: { infoHash: HASH }
  })
  await new Promise(resolve => setTimeout(resolve, 10))
  assert.equal(blockedFor, HASH)
  const err = await new Promise(resolve => store.put(0, Buffer.from('owned'), resolve))
  assert.ok(err instanceof Error)
  assert.equal(fs.existsSync(outside), false)

  // A normal torrent works.
  const fine = new Store(16384, { path: ROOT, files: [{ path: 'demo/a.txt', length: 5 }], length: 5, torrent: { infoHash: HASH } })
  assert.equal(fine.blocked, undefined)
  await new Promise((resolve, reject) => fine.put(0, Buffer.from('hello'), e => (e ? reject(e) : resolve())))
  assert.equal(fs.readFileSync(path.join(ROOT, 'demo/a.txt'), 'utf8'), 'hello')
  await new Promise(resolve => fine.close(resolve))
})

test('names on disk avoid characters Android and Windows refuse, and never climb out', () => {
  assert.equal(diskPath('Pixel Quest: What? A Game/disc: 1/game "gold"?.iso'), 'Pixel Quest What A Game/disc 1/game gold.iso')
  assert.equal(diskPath('../..\\x/???/a.txt'), '_/_/x/_/a.txt')
  assert.equal(diskPath('東京/été.mp3'), '東京/été.mp3')
})
