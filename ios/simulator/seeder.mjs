// Only for testing: shares two random files as torrents on this computer.
// Usage: node seeder.mjs <folder> <port>
// Writes the magnet links and .torrent files into that folder.

import crypto from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'
import WebTorrent from 'webtorrent'

const [dir, port] = process.argv.slice(2)
const client = new WebTorrent({ dht: false, lsd: false, tracker: false, natUpnp: false, natPmp: false, utp: false, torrentPort: Number(port) })
client.on('error', err => { console.error(err); process.exit(1) })

for (const [name, megabytes] of [['first test file', 24], ['second test file', 8]]) {
  const file = path.join(dir, 'shared', `${name}.bin`)
  fs.mkdirSync(path.dirname(file), { recursive: true })
  fs.writeFileSync(file, crypto.randomBytes(megabytes * 1024 * 1024))
  const torrent = await new Promise(resolve => client.seed(file, { announce: [] }, resolve))
  fs.writeFileSync(path.join(dir, `${name}.torrent`), torrent.torrentFile)
  fs.writeFileSync(path.join(dir, `${name}.magnet`), torrent.magnetURI)
  console.log(torrent.magnetURI)
}
console.log('ready')
