// Everything that comes from outside (magnet links, .torrent files, file
// names inside torrents) is treated as hostile until it has passed through here.

import net from 'node:net'
import path from 'node:path'
import parseTorrent, { toMagnetURI } from 'parse-torrent'

export const MAX_MAGNET_LENGTH = 8 * 1024
export const MAX_TORRENT_BYTES = 10 * 1024 * 1024
export const MAX_FILES_PER_TORRENT = 100_000
const MAX_TRACKERS = 60
const MAX_WEB_SEEDS = 10
const MAX_PIECE_LENGTH = 64 * 1024 * 1024
const MAX_TOTAL_LENGTH = 2 ** 50 // 1 PiB; anything larger is nonsense

const INFO_HASH_RE = /^[a-f0-9]{40}$/
const BARE_HASH_RE = /^(?:[a-f0-9]{40}|[a-z2-7]{32})$/i
const CONTROL_CHARS_RE = /[\u0000-\u001f\u007f]/

const TRACKER_PROTOCOLS = new Set(['http:', 'https:', 'udp:', 'ws:', 'wss:'])
const WEB_SEED_PROTOCOLS = new Set(['http:', 'https:'])

/** Error whose message is safe to show to the user. */
export class InputError extends Error {
  constructor (message, status = 400) {
    super(message)
    this.name = 'InputError'
    this.status = status
  }
}

export function isInfoHash (value) {
  return typeof value === 'string' && INFO_HASH_RE.test(value)
}

function ipv4ToInt (ip) {
  return ip.split('.').reduce((acc, part) => (acc << 8n) + BigInt(Number(part)), 0n)
}

const PRIVATE_V4 = [
  ['0.0.0.0', 8], ['10.0.0.0', 8], ['100.64.0.0', 10], ['127.0.0.0', 8],
  ['169.254.0.0', 16], ['172.16.0.0', 12], ['192.0.0.0', 24], ['192.168.0.0', 16],
  ['198.18.0.0', 15], ['224.0.0.0', 4], ['240.0.0.0', 4]
].map(([base, bits]) => [ipv4ToInt(base), bits])

function isPrivateV4 (ip) {
  const value = ipv4ToInt(ip)
  return PRIVATE_V4.some(([base, bits]) => {
    const shift = BigInt(32 - bits)
    return (value >> shift) === (base >> shift)
  })
}

function isPrivateV6 (ip) {
  const lower = ip.toLowerCase()
  if (lower === '::' || lower === '::1') return true
  const mapped = lower.match(/^::ffff:(\d+\.\d+\.\d+\.\d+)$/)
  if (mapped) return isPrivateV4(mapped[1])
  if (lower.startsWith('::ffff:')) return true // other mapped forms: refuse
  const first = parseInt(lower.split(':')[0] || '0', 16)
  if ((first & 0xfe00) === 0xfc00) return true // fc00::/7 unique local
  if ((first & 0xffc0) === 0xfe80) return true // fe80::/10 link local
  if ((first & 0xff00) === 0xff00) return true // multicast
  return false
}

/**
 * True when a hostname points at this machine or the local network.
 * Torrents can list "trackers" and "web seeds" at any URL, so without this a
 * malicious torrent could make the server send requests to your router or
 * other devices at home (server-side request forgery).
 */
export function isLocalOrPrivateHost (hostname) {
  if (typeof hostname !== 'string' || hostname.length === 0) return true
  let host = hostname.toLowerCase()
  if (host.startsWith('[') && host.endsWith(']')) host = host.slice(1, -1)
  if (host.endsWith('.')) host = host.slice(0, -1)
  if (host === 'localhost' || host.endsWith('.localhost') || host.endsWith('.local') ||
      host.endsWith('.internal') || host.endsWith('.lan') || host.endsWith('.home.arpa')) {
    return true
  }
  if (net.isIPv4(host)) return isPrivateV4(host)
  if (net.isIPv6(host)) return isPrivateV6(host)
  // Numeric forms such as 2130706433 or 0x7f.1 that some resolvers turn into IPs.
  if (/^(?:0x[0-9a-f]+|\d+)(?:\.(?:0x[0-9a-f]+|\d+)){0,3}$/i.test(host)) return true
  // Hostname must look like a hostname.
  if (!/^[a-z0-9.-]+$/.test(host)) return true
  return false
}

function safeUrl (value, allowedProtocols) {
  if (typeof value !== 'string' || value.length > 2048 || CONTROL_CHARS_RE.test(value)) return null
  let url
  try {
    url = new URL(value)
  } catch {
    return null
  }
  if (!allowedProtocols.has(url.protocol)) return null
  if (url.username || url.password) return null
  if (isLocalOrPrivateHost(url.hostname)) return null
  return url.toString()
}

export function filterTrackers (list) {
  const out = []
  for (const item of Array.isArray(list) ? list : []) {
    const url = safeUrl(item, TRACKER_PROTOCOLS)
    if (url && !out.includes(url)) out.push(url)
    if (out.length >= MAX_TRACKERS) break
  }
  return out
}

export function filterWebSeeds (list) {
  const out = []
  for (const item of Array.isArray(list) ? list : []) {
    const url = safeUrl(item, WEB_SEED_PROTOCOLS)
    if (url && !out.includes(url)) out.push(url)
    if (out.length >= MAX_WEB_SEEDS) break
  }
  return out
}

/**
 * Returns the first file path that would land outside `root`, or null.
 * `files` are the torrent's relative file paths.
 */
export function findUnsafePath (files, root) {
  const base = path.resolve(root)
  for (const file of files || []) {
    const rel = typeof file === 'string' ? file : file?.path
    if (typeof rel !== 'string' || rel.length === 0 || rel.includes('\0')) return String(rel)
    if (path.isAbsolute(rel) || /^[a-zA-Z]:/.test(rel)) return rel
    const full = path.resolve(base, rel)
    if (full !== base && !full.startsWith(base + path.sep)) return rel
    if (full === base) return rel
  }
  return null
}

/**
 * Where a file goes on disk. Android and Windows refuse some characters that
 * are common in torrent names, so they are left out everywhere.
 */
export function diskPath (rel) {
  return String(rel).split(/[\\/]/).filter(Boolean)
    .map(part => part.replace(/[<>:"|?*\u0000-\u001f\u007f]/g, '').replace(/[. ]+$/, '') || '_')
    .join('/')
}

function cleanParsed (parsed, downloadRoot) {
  if (!parsed || !isInfoHash(parsed.infoHash)) {
    throw new InputError('This does not look like a valid torrent.')
  }
  parsed.announce = filterTrackers(parsed.announce)
  parsed.urlList = filterWebSeeds(parsed.urlList)
  // "Exact source" links make the client download a .torrent over HTTP: keep
  // only public http(s) ones. Peer addresses hard-coded in a magnet (x.pe) are
  // dropped entirely: they are a way to point the client at arbitrary hosts.
  const xs = filterWebSeeds([].concat(parsed.xs || [])).slice(0, 3)
  if (xs.length) parsed.xs = xs
  else delete parsed.xs
  delete parsed.peerAddresses
  delete parsed.as
  delete parsed.kt
  delete parsed.mt

  if (parsed.info) {
    if (!Array.isArray(parsed.files) || parsed.files.length === 0) {
      throw new InputError('This torrent has no files.')
    }
    if (parsed.files.length > MAX_FILES_PER_TORRENT) {
      throw new InputError('This torrent has too many files.')
    }
    if (!Number.isSafeInteger(parsed.length) || parsed.length <= 0 || parsed.length > MAX_TOTAL_LENGTH) {
      throw new InputError('This torrent reports an impossible size.')
    }
    if (!Number.isSafeInteger(parsed.pieceLength) || parsed.pieceLength <= 0 || parsed.pieceLength > MAX_PIECE_LENGTH) {
      throw new InputError('This torrent has an unsupported piece size.')
    }
    if (findUnsafePath(parsed.files, downloadRoot)) {
      throw new InputError('This torrent tries to write files outside the downloads folder, so it was blocked.')
    }
  }
  return parsed
}

/** Accepts a magnet link (or a bare info hash) typed or pasted by the user. */
export async function parseMagnetInput (input, downloadRoot) {
  if (typeof input !== 'string') throw new InputError('Paste a magnet link.')
  let text = input.trim()
  if (text.length === 0) throw new InputError('Paste a magnet link.')
  if (text.length > MAX_MAGNET_LENGTH) throw new InputError('That magnet link is too long.')
  if (CONTROL_CHARS_RE.test(text) || /\s/.test(text)) throw new InputError('That magnet link contains invalid characters.')
  if (BARE_HASH_RE.test(text)) text = `magnet:?xt=urn:btih:${text}`
  if (!/^magnet:\?/i.test(text)) {
    throw new InputError('Only magnet links are accepted here (they start with “magnet:?”).')
  }
  let parsed
  try {
    parsed = await parseTorrent(text)
  } catch {
    throw new InputError('That magnet link could not be read.')
  }
  return cleanParsed(parsed, downloadRoot)
}

/** Accepts the raw bytes of an uploaded .torrent file. */
export async function parseTorrentFileInput (bytes, downloadRoot) {
  if (!(bytes instanceof Uint8Array) || bytes.length === 0) throw new InputError('That file is empty.')
  if (bytes.length > MAX_TORRENT_BYTES) throw new InputError('That .torrent file is too large.', 413)
  // Bencoded torrents always start with a dictionary.
  if (bytes[0] !== 0x64 /* 'd' */) throw new InputError('That is not a .torrent file.')
  let parsed
  try {
    parsed = await parseTorrent(bytes)
  } catch {
    throw new InputError('That .torrent file could not be read.')
  }
  if (!parsed.info) throw new InputError('That .torrent file could not be read.')
  return cleanParsed(parsed, downloadRoot)
}

export function magnetFor (parsed) {
  return toMagnetURI({
    infoHash: parsed.infoHash,
    name: parsed.name,
    announce: parsed.announce || [],
    urlList: parsed.urlList || []
  })
}

/** Display-safe name: no control characters, bounded length. */
export function displayName (name, fallback) {
  if (typeof name !== 'string' || name.length === 0) return fallback
  const clean = name.replace(/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/g, '').trim()
  return clean ? clean.slice(0, 300) : fallback
}
