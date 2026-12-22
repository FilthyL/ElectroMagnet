import { test } from 'node:test'
import assert from 'node:assert/strict'
import { coverIndex, mainKind, pieceMap } from '../server/engine.js'

const f = (name, length) => ({ name, length })

test('artwork is a named cover, or the only picture, and never a huge file', () => {
  assert.equal(coverIndex([f('a.mp4', 900), f('screen1.jpg', 5), f('Cover.jpg', 5)]), 2)
  assert.equal(coverIndex([f('a.mp4', 900), f('art.png', 5)]), 1)
  assert.equal(coverIndex([f('1.jpg', 5), f('2.jpg', 5)]), null)
  assert.equal(coverIndex([f('cover.jpg', 50 * 1024 * 1024)]), null)
  assert.equal(coverIndex([f('cover.svg', 5), f('cover.html', 5)]), null)
  assert.equal(coverIndex(null), null)
})

test('a torrent is described by whatever takes up most of it', () => {
  assert.equal(mainKind([f('film.mkv', 900), f('cover.jpg', 5)]), 'video')
  assert.equal(mainKind([f('01.mp3', 9), f('02.mp3', 9), f('clip.mp4', 10)]), 'audio')
  assert.equal(mainKind([f('ubuntu.iso', 9)]), 'disc')
  assert.equal(mainKind(null), 'other')
})

test('the piece map shows which parts have arrived', () => {
  const have = new Set([0, 1, 2, 3, 4])
  const bitfield = { get: i => have.has(i) }
  assert.equal(pieceMap(bitfield, 8, 4), '9940')
  assert.equal(pieceMap(bitfield, 3, 72), '999')
  assert.equal(pieceMap({ get: i => i === 0 }, 100, 1), '1') // a little is never shown as nothing
  assert.equal(pieceMap({ get: i => i > 0 }, 100, 1), '8') // almost is never shown as complete
  assert.equal(pieceMap({ get: () => false }, 5000, 72), '0'.repeat(72))
})
