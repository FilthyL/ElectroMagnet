import test from 'node:test'
import assert from 'node:assert/strict'
import { licences } from '../android/engine/licenses.mjs'

test('the Android app lists its own licence and those of its libraries', () => {
  const text = licences(['node_modules/webtorrent/index.js', 'node_modules/webtorrent/lib/torrent.js', 'server/index.js'])
  for (const title of ['ElectroMagnet', 'Node.js for Android (nodejs-mobile)', 'LLVM libc++']) assert.ok(text.includes(title + '\n==='), title)
  assert.equal(text.match(/^webtorrent [\d.]+$/gm).length, 1)
  assert.ok(text.includes('WebTorrent, LLC'))
})

test('the iPhone app lists what is inside it', () => {
  const text = licences(['node_modules/webtorrent/index.js'], 'ios')
  assert.ok(text.includes('Node.js for iPhone (nodejs-mobile)\n==='))
  assert.ok(!text.includes('LLVM libc++\n==='))
})
