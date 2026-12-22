// Only for testing: shares two random files and a sound as torrents on this computer.
// Usage: node seeder.mjs <folder> <port>
// Writes the magnet links and .torrent files into that folder.

import crypto from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'
import WebTorrent from 'webtorrent'

const [dir, port] = process.argv.slice(2)
const client = new WebTorrent({ dht: false, lsd: false, tracker: false, natUpnp: false, natPmp: false, utp: false, torrentPort: Number(port) })
client.on('error', err => { console.error(err); process.exit(1) })

/** A steady tone of 20 seconds, as a WAV file. */
function tone () {
  const rate = 8000
  const samples = Buffer.alloc(rate * 20 * 2)
  for (let i = 0; i < samples.length / 2; i++) samples.writeInt16LE(Math.round(Math.sin(i / rate * 440 * 2 * Math.PI) * 8000), i * 2)
  const head = Buffer.alloc(44)
  head.write('RIFF')
  head.writeUInt32LE(36 + samples.length, 4)
  head.write('WAVEfmt ', 8)
  head.writeUInt32LE(16, 16)
  head.writeUInt16LE(1, 20) // plain samples
  head.writeUInt16LE(1, 22) // one channel
  head.writeUInt32LE(rate, 24)
  head.writeUInt32LE(rate * 2, 28)
  head.writeUInt16LE(2, 32)
  head.writeUInt16LE(16, 34)
  head.write('data', 36)
  head.writeUInt32LE(samples.length, 40)
  return Buffer.concat([head, samples])
}

const MB = 1024 * 1024
for (const [name, type, contents] of [
  ['first test file', 'bin', crypto.randomBytes(24 * MB)],
  ['second test file', 'bin', crypto.randomBytes(8 * MB)],
  ['test tone', 'wav', tone()]
]) {
  const file = path.join(dir, 'shared', `${name}.${type}`)
  fs.mkdirSync(path.dirname(file), { recursive: true })
  fs.writeFileSync(file, contents)
  const torrent = await new Promise(resolve => client.seed(file, { announce: [] }, resolve))
  fs.writeFileSync(path.join(dir, `${name}.torrent`), torrent.torrentFile)
  fs.writeFileSync(path.join(dir, `${name}.magnet`), torrent.magnetURI)
  console.log(torrent.magnetURI)
}
console.log('ready')
