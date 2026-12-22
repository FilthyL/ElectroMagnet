import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs/promises'
import os from 'node:os'
import path from 'node:path'
import { Engine } from '../server/engine.js'
import { makeTorrent } from './helpers.js'

test('torrents carry on after the connections were lost', async t => {
  const dir = await fs.mkdtemp(path.join(os.tmpdir(), 'electromagnet-'))
  const engine = new Engine({ downloadDir: path.join(dir, 'down'), dataDir: path.join(dir, 'data'), offline: true })
  await engine.init()
  t.after(async () => {
    await engine.close()
    await fs.rm(dir, { recursive: true, force: true })
  })
  const running = await engine.addTorrentFile(makeTorrent({ name: 'one' }))
  const stopped = await engine.addTorrentFile(makeTorrent({ name: 'two' }))
  engine.pause(stopped.infoHash)
  const before = engine.client

  await engine.reconnect()

  assert.notEqual(engine.client, before)
  assert.ok(before.destroyed)
  assert.equal(engine.list().length, 2)
  assert.deepEqual(engine.client.torrents.map(x => x.infoHash), [running.infoHash])

  // Also when the old client already gave up by itself.
  await new Promise(resolve => engine.client.destroy(resolve))
  await engine.reconnect()
  assert.deepEqual(engine.client.torrents.map(x => x.infoHash), [running.infoHash])
})
