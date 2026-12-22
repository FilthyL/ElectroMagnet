// Only for testing, never in a released app. The real engine, plus:
// - a torrent peer to download from, standing in for the public network
// - optionally losing its connections, the way iOS takes them away
// - a note of every request for a file
// - a log file, to see afterwards what happened

import fs from 'node:fs'
import path from 'node:path'

const log = path.join(process.argv[5], 'engine.log')
for (const name of ['log', 'error']) {
  console[name] = (...parts) => fs.appendFileSync(log, parts.map(p => p?.stack || String(p)).join(' ') + '\n')
}
console.log(`[test] Node.js ${process.version} on ${process.platform} ${process.arch}, WebAssembly is ${typeof WebAssembly}`)

const { ready } = await import('../engine/main.js')
const { app, server } = await ready

// What the player asks for, and what it gets.
server().on('request', (req, res) => {
  if (!req.url.includes('/files/')) return
  const asked = `${req.method} ${req.headers.range || 'everything'}, ${req.headers.cookie ? 'signed in' : 'not signed in'}, by ${req.headers['user-agent']}`
  res.on('close', () => console.log(`[test] file: ${asked}: ${res.statusCode}, ${res.writableFinished ? 'finished' : 'broken off'}`))
})

if (process.env.TEST_PEER) {
  setInterval(() => {
    for (const { torrent } of app.engine.entries.values()) {
      if (torrent && !torrent.destroyed && !torrent.numPeers) torrent.addPeer(process.env.TEST_PEER)
    }
  }, 500)
}

if (process.env.TEST_LOSE_CONNECTIONS) {
  setTimeout(() => {
    // Closed behind the server's back, so nothing in the app notices.
    server()._handle.close()
    server().closeAllConnections()
    app.engine.client._connPool.tcpServer._handle.close()
    console.log('[test] the connections are gone')
  }, Number(process.env.TEST_LOSE_CONNECTIONS) * 1000)
}
