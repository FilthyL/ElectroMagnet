// The engine as it runs inside the iPhone app: the same server the computer
// version uses, reachable only from this phone. android/engine/main.js is the
// same thing for Android. This one can also recover its connections, because
// iOS takes them away while the app isn't open.
//
// Arguments: data folder, downloads folder, web files, status folder.

import { randomUUID } from 'node:crypto'
import fs from 'node:fs/promises'
import http from 'node:http'
import path from 'node:path'
import { createApp } from '../../server/index.js'

const PORT = 8787
const CHECK_MS = 250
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
    dataDir,
    downloadDir,
    publicDir,
    extraHosts: [],
    trustProxy: false,
    natTraversal: false,
    offline: false,
    // Finding peers on the Wi-Fi needs a permission only Apple can give an app.
    localPeers: false
  })

  let server
  let port = PORT
  async function listen () {
    server = http.createServer(app.handle)
    server.headersTimeout = 20_000
    server.requestTimeout = 120_000
    server.maxHeadersCount = 50
    const on = wanted => new Promise((resolve, reject) => {
      server.once('error', reject)
      server.listen(wanted, '127.0.0.1', () => { server.off('error', reject); resolve() })
    })
    await on(port).catch(() => on(0)) // another app may be using that port
    port = server.address().port
  }

  /** Whether a request to our port still reaches us, and not nobody or some other app. */
  const answers = () => new Promise(resolve => {
    const probe = `/${randomUUID()}`
    const seen = req => { if (req.url === probe) finish(true) }
    const finish = result => {
      clearTimeout(timer)
      server.off('request', seen)
      resolve(result)
    }
    const timer = setTimeout(finish, 3000, false)
    server.on('request', seen)
    http.get({ host: '127.0.0.1', port, path: probe, agent: false }, res => res.resume())
      .on('error', () => finish(false))
  })

  async function reconnect () {
    console.log('[app] the connections were gone, starting new ones')
    server.close()
    server.closeAllConnections()
    // Another app could have taken our port meanwhile, and the page's session with it.
    await app.auth.resetToken()
    await listen()
    // The torrents can follow later. The page should be back first.
    app.engine.reconnect().catch(err => console.error('[engine]', err.message))
  }

  const ready = checked => tell('ready.json', { port, key: app.auth.token, checked })
  await listen()
  await ready()

  // The app leaves a note here when it comes back to the screen.
  const note = path.join(statusDir, 'check')
  async function check () {
    const id = await fs.readFile(note, 'utf8').catch(() => null)
    if (id === null) return
    await fs.rm(note, { force: true })
    if (!await answers()) await reconnect()
    else if (app.engine.client.destroyed) await app.engine.reconnect()
    await ready(id)
  }

  // Whether the screen has to stay on.
  let last = ''
  async function update () {
    const downloading = app.engine.list().filter(t => t.status === 'downloading' || t.status === 'metadata').length
    const text = JSON.stringify({ downloading })
    if (text === last) return
    await tell('status.json', { downloading })
    last = text
  }
  const loop = () => check().then(update)
    .catch(err => console.error('[status]', err.message))
    .then(() => setTimeout(loop, CHECK_MS))
  loop()
  return { app, server: () => server }
}

export const ready = start().catch(err => {
  // Exiting would take the whole app down, so the app is told instead.
  console.error('[start]', err)
  return tell('ready.json', { error: String(err?.message) })
})
