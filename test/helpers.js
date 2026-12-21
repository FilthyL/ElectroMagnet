import crypto from 'node:crypto'
import bencode from 'bencode'

export function makeTorrent ({ name = 'demo', files = [{ length: 5, path: ['a.txt'] }] } = {}) {
  const info = {
    name: Buffer.from(name),
    'piece length': 16384,
    pieces: crypto.randomBytes(20),
    files: files.map(f => ({ length: f.length, path: f.path.map(p => Buffer.from(p)) }))
  }
  return new Uint8Array(bencode.encode({ announce: Buffer.from('udp://tracker.example.org:1337'), info }))
}
