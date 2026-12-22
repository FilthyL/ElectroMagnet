// The engine as it runs inside the Android app: the same server the computer
// version uses, reachable only from this phone.
//
// Arguments: data folder, downloads folder, web files, status folder.

import fs from 'node:fs/promises'
import http from 'node:http'
import path from 'node:path'
import { createApp } from '../../server/index.js'

const PORT = 8787
const [dataDir, downloadDir, publicDir, statusDir] = process.argv.slice(2)

process.on('unhandledRejection', err => console.error('[unhandled]', err?.message || err))
process.on('uncaughtException', err => console.error('[uncaught]', err?.message || err))

/** The app reads these files. They are in its private storage. */
async function tell (name, value) {
  const file = path.join(statusDir, name)
  await fs.writeFile(file + '.tmp', JSON.stringify(value), { mode: 0o600 })
  await fs.rename(file + '.tmp', file)
}

async function start () {
  const app = await createApp({
    dataDir, downloadDir, publicDir, extraHosts: [], trustProxy: false, natTraversal: false, offline: false
  })
  const server = http.createServer(app.handle)
  server.headersTimeout = 20_000
  server.requestTimeout = 120_000
  server.maxHeadersCount = 50
  const listen = port => new Promise((resolve, reject) => {
    server.once('error', reject)
    server.listen(port, '127.0.0.1', () => { server.off('error', reject); resolve() })
  })
  await listen(PORT).catch(() => listen(0)) // another app may be using that port
  await tell('ready.json', { port: server.address().port, key: app.auth.token })

  // What the notification shows, and whether the phone has to stay awake.
  let last = ''
  const update = async () => {
    const list = app.engine.list()
    const busy = list.filter(t => t.status === 'downloading' || t.status === 'metadata')
    const done = list.filter(t => t.completedAt).sort((a, b) => b.completedAt - a.completedAt)[0]
    const status = {
      downloading: busy.length,
      speed: busy.reduce((sum, t) => sum + t.downloadSpeed, 0),
      done: done ? { id: done.infoHash, name: done.name, at: done.completedAt } : null
    }
    const text = JSON.stringify(status)
    if (text === last) return
    await tell('status.json', status)
    last = text
  }
  const loop = () => update()
    .catch(err => console.error('[status]', err.message))
    .then(() => setTimeout(loop, 2000))
  loop()
  return app
}

export const ready = start().catch(err => {
  // Exiting would take the whole app down, so the app is told instead.
  console.error('[start]', err)
  return tell('ready.json', { error: String(err?.message) })
})
