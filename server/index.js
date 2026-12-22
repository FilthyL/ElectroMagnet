#!/usr/bin/env node
// ElectroMagnet — run this on your computer, open it on your phone.

import crypto from 'node:crypto'
import fs from 'node:fs'
import http from 'node:http'
import https from 'node:https'
import os from 'node:os'
import path from 'node:path'
import { pipeline } from 'node:stream/promises'
import { fileURLToPath } from 'node:url'
import qrcode from 'qrcode-terminal'
import { Engine } from './engine.js'
import { installEgressGuard } from './egress.js'
import { Auth, SECURITY_HEADERS, hostAllowed, sameOriginWrite } from './security.js'
import { InputError, MAX_TORRENT_BYTES } from './sanitize.js'
import { ArchiveSearch, exactFirst, searchWords } from './search.js'
import { Sources } from './sources.js'

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const PUBLIC_DIR = path.join(ROOT, 'public')
const MAX_JSON_BYTES = 64 * 1024

const STATIC_TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.webmanifest': 'application/manifest+json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.txt': 'text/plain; charset=utf-8'
}

// Files that may be shown inside the app (audio, video, images). Everything
// else is only ever offered as a download.
const INLINE_TYPES = {
  '.mp4': 'video/mp4',
  '.m4v': 'video/mp4',
  '.mov': 'video/quicktime',
  '.webm': 'video/webm',
  '.mp3': 'audio/mpeg',
  '.m4a': 'audio/mp4',
  '.aac': 'audio/aac',
  '.flac': 'audio/flac',
  '.wav': 'audio/wav',
  '.ogg': 'audio/ogg',
  '.opus': 'audio/ogg',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.png': 'image/png',
  '.gif': 'image/gif',
  '.webp': 'image/webp'
}

function loadConfig (env = process.env) {
  const extraHosts = (env.ALLOWED_HOSTS || '')
    .split(',').map(h => h.trim().toLowerCase()).filter(Boolean)
  return {
    port: Number(env.PORT) || 8787,
    host: env.HOST || '0.0.0.0',
    downloadDir: path.resolve(env.DOWNLOAD_DIR || path.join(ROOT, 'downloads')),
    dataDir: path.resolve(env.DATA_DIR || path.join(ROOT, 'data')),
    tlsCert: env.TLS_CERT || null,
    tlsKey: env.TLS_KEY || null,
    trustProxy: env.TRUST_PROXY === '1',
    natTraversal: env.NAT_TRAVERSAL === '1',
    offline: env.ELECTROMAGNET_OFFLINE === '1',
    extraHosts,
    quiet: env.ELECTROMAGNET_QUIET === '1'
  }
}

function loadStatic (publicDir = PUBLIC_DIR) {
  const files = new Map()
  const walk = dir => {
    for (const name of fs.readdirSync(dir)) {
      const full = path.join(dir, name)
      if (fs.statSync(full).isDirectory()) { walk(full); continue }
      const type = STATIC_TYPES[path.extname(name)]
      if (!type) continue
      const body = fs.readFileSync(full)
      const urlPath = '/' + path.relative(publicDir, full).split(path.sep).join('/')
      const etag = '"' + crypto.createHash('sha1').update(body).digest('base64url') + '"'
      files.set(urlPath, { body, type, etag })
    }
  }
  walk(publicDir)
  files.set('/', files.get('/index.html'))
  return files
}

export async function createApp (config = loadConfig()) {
  const log = config.quiet ? { error () {}, log () {} } : console
  installEgressGuard()
  const auth = new Auth({ dataDir: config.dataDir, log })
  await auth.init()
  const engine = new Engine({
    downloadDir: config.downloadDir,
    dataDir: config.dataDir,
    offline: config.offline,
    natTraversal: config.natTraversal,
    localPeers: config.localPeers,
    log
  })
  await engine.init()
  const staticFiles = loadStatic(config.publicDir)
  const archive = new ArchiveSearch({ fetch: config.fetch }) // config.fetch is only set by tests
  const sources = new Sources({ dataDir: config.dataDir, fetch: config.fetch, log })
  await sources.init()

  const isSecure = req => Boolean(req.socket.encrypted) ||
    (config.trustProxy && req.headers['x-forwarded-proto'] === 'https')

  function send (res, status, body, headers = {}) {
    const payload = typeof body === 'string' || Buffer.isBuffer(body) ? body : JSON.stringify(body)
    res.writeHead(status, {
      'Content-Type': 'application/json; charset=utf-8',
      'Cache-Control': 'no-store',
      ...headers,
      'Content-Length': Buffer.byteLength(payload)
    })
    res.end(payload)
  }

  function readBody (req, limit) {
    return new Promise((resolve, reject) => {
      const declared = Number(req.headers['content-length'])
      if (Number.isFinite(declared) && declared > limit) {
        return reject(new InputError('That upload is too large.', 413))
      }
      const chunks = []
      let size = 0
      let tooBig = false
      req.on('data', chunk => {
        if (tooBig) return // keep draining so the error response can be delivered
        size += chunk.length
        if (size > limit) {
          tooBig = true
          chunks.length = 0
          reject(new InputError('That upload is too large.', 413))
          return
        }
        chunks.push(chunk)
      })
      req.on('end', () => { if (!tooBig) resolve(Buffer.concat(chunks)) })
      req.on('error', reject)
    })
  }

  async function readJson (req) {
    const type = String(req.headers['content-type'] || '')
    if (!type.startsWith('application/json')) throw new InputError('Expected JSON.', 415)
    const raw = await readBody(req, MAX_JSON_BYTES)
    try {
      const value = JSON.parse(raw.toString('utf8') || '{}')
      if (value === null || typeof value !== 'object' || Array.isArray(value)) throw new Error()
      return value
    } catch {
      throw new InputError('Invalid JSON.')
    }
  }

  function serveStatic (req, res, pathname) {
    const file = staticFiles.get(pathname)
    if (!file) return send(res, 404, { error: 'Not found' })
    const headers = {
      'Content-Type': file.type,
      'Cache-Control': 'no-cache',
      ETag: file.etag
    }
    if (pathname === '/sw.js') headers['Service-Worker-Allowed'] = '/'
    if (req.headers['if-none-match'] === file.etag) {
      res.writeHead(304, headers)
      return res.end()
    }
    res.writeHead(200, { ...headers, 'Content-Length': file.body.length })
    res.end(req.method === 'HEAD' ? undefined : file.body)
  }

  async function serveFile (req, res, infoHash, indexText, query) {
    if (!/^\d{1,6}$/.test(indexText)) throw new InputError('No such file.', 404)
    const file = engine.liveFile(infoHash, Number(indexText))
    const ext = path.extname(file.name).toLowerCase()
    const inlineType = INLINE_TYPES[ext]
    const asDownload = query.get('download') === '1' || !inlineType
    const asciiName = file.name.replace(/[^\x20-\x7e]/g, '_').replace(/["\\]/g, '_').slice(0, 150) || 'file'
    const disposition = `${asDownload ? 'attachment' : 'inline'}; filename="${asciiName}"; filename*=UTF-8''${encodeURIComponent(file.name).slice(0, 600)}`

    const total = file.length
    let start = 0
    let end = total - 1
    let status = 200
    const range = req.headers.range
    if (typeof range === 'string' && total > 0) {
      const m = /^bytes=(\d*)-(\d*)$/.exec(range.trim())
      if (!m || (m[1] === '' && m[2] === '')) {
        res.writeHead(416, { 'Content-Range': `bytes */${total}` })
        return res.end()
      }
      if (m[1] === '') {
        const suffix = Math.min(Number(m[2]), total)
        start = total - suffix
      } else {
        start = Number(m[1])
        if (m[2] !== '') end = Math.min(Number(m[2]), total - 1)
      }
      if (!Number.isSafeInteger(start) || start > end || start >= total) {
        res.writeHead(416, { 'Content-Range': `bytes */${total}` })
        return res.end()
      }
      status = 206
    }

    const headers = {
      'Content-Type': asDownload ? 'application/octet-stream' : inlineType,
      'Content-Disposition': disposition,
      'Accept-Ranges': 'bytes',
      'Cache-Control': 'no-store',
      // Even if something tries to open this as a page, it gets no powers.
      'Content-Security-Policy': "default-src 'none'; img-src 'self'; media-src 'self'; style-src 'unsafe-inline'; sandbox",
      'Content-Length': total === 0 ? 0 : end - start + 1
    }
    if (status === 206) headers['Content-Range'] = `bytes ${start}-${end}/${total}`
    res.writeHead(status, headers)
    if (req.method === 'HEAD' || total === 0) return res.end()
    try {
      await pipeline(file[Symbol.asyncIterator]({ start, end }), res)
    } catch {
      res.destroy()
    }
  }

  async function api (req, res, pathname, query) {
    const method = req.method
    const ip = req.socket.remoteAddress || 'unknown'

    if (method !== 'GET' && method !== 'HEAD' && !sameOriginWrite(req)) {
      return send(res, 403, { error: 'Blocked cross-site request.' })
    }

    if (pathname === '/api/login' && method === 'POST') {
      if (auth.isLockedOut(ip)) {
        return send(res, 429, { error: 'Too many wrong attempts. Wait 15 minutes and try again.' })
      }
      const body = await readJson(req)
      const session = auth.login(body.secret, ip)
      if (!session) {
        await new Promise(resolve => setTimeout(resolve, 400 + Math.random() * 400))
        return send(res, 401, { error: 'That key or code is not right.' })
      }
      return send(res, 200, { ok: true }, { 'Set-Cookie': auth.sessionCookie(session, isSecure(req)) })
    }

    if (pathname === '/api/session' && method === 'GET') {
      return send(res, 200, { authenticated: Boolean(auth.sessionFrom(req)) })
    }

    // Everything below needs a signed-in session.
    if (!auth.sessionFrom(req)) return send(res, 401, { error: 'Please sign in.' })

    if (pathname === '/api/logout' && method === 'POST') {
      auth.logout(req)
      return send(res, 200, { ok: true }, { 'Set-Cookie': auth.clearCookie(isSecure(req)) })
    }

    if (pathname === '/api/pair' && method === 'POST') {
      return send(res, 200, auth.createPairCode())
    }

    if (pathname === '/api/settings') {
      if (method === 'GET') return send(res, 200, { ...engine.settings, downloadDir: engine.downloadDir })
      if (method === 'POST') return send(res, 200, engine.applySettings(await readJson(req)))
    }

    if (pathname === '/api/search') {
      if (method === 'GET') {
        const kind = query.get('kind') || 'all'
        const words = searchWords(query.get('q'))
        // Feeds don't say what kind of thing they list, so they only join "All".
        const [found, extra] = await Promise.allSettled([archive.search(query.get('q'), kind), kind === 'all' && words.length ? sources.search(words) : []])
        const results = [...(extra.value || []), ...(found.value || [])]
        if (found.status === 'rejected' && results.length === 0) throw found.reason
        return send(res, 200, { results: exactFirst(results, words) })
      }
      if (method === 'POST') {
        const { id, title, source } = await readJson(req)
        if (source) {
          const item = await sources.open(source, id)
          return send(res, 201, item.magnet ? await engine.addMagnet(item.magnet) : await engine.addTorrentFile(item.bytes, item.title))
        }
        return send(res, 201, await engine.addTorrentFile(await archive.torrent(id), title))
      }
    }
    if (pathname === '/api/search/cover' && method === 'GET') {
      const { body, type } = await archive.cover(query.get('id'))
      return send(res, 200, body, {
        'Content-Type': type,
        'Cache-Control': 'private, max-age=86400',
        'Content-Security-Policy': "default-src 'none'; sandbox"
      })
    }

    if (pathname === '/api/sources') {
      if (method === 'GET') return send(res, 200, { sources: sources.list() })
      if (method === 'POST') return send(res, 201, await sources.add((await readJson(req)).url))
    }
    const src = /^\/api\/sources\/([a-f0-9]{24})$/.exec(pathname)
    if (src && method === 'DELETE') {
      await sources.remove(src[1])
      return send(res, 200, { ok: true })
    }

    if (pathname === '/api/torrents') {
      if (method === 'GET') return send(res, 200, { torrents: engine.list(), stats: engine.stats() })
      if (method === 'POST') {
        const type = String(req.headers['content-type'] || '')
        if (type.startsWith('application/x-bittorrent') || type.startsWith('application/octet-stream')) {
          const bytes = await readBody(req, MAX_TORRENT_BYTES)
          return send(res, 201, await engine.addTorrentFile(new Uint8Array(bytes)))
        }
        const body = await readJson(req)
        return send(res, 201, await engine.addMagnet(body.magnet))
      }
    }

    const m = /^\/api\/torrents\/([a-f0-9]{40})(?:\/(pause|resume|files)(?:\/(\d+))?)?$/.exec(pathname)
    if (m) {
      const [, infoHash, action, index] = m
      if (!action && method === 'GET') return send(res, 200, engine.detail(infoHash))
      if (!action && method === 'DELETE') {
        await engine.remove(infoHash, query.get('deleteFiles') === '1')
        return send(res, 200, { ok: true })
      }
      if (action === 'pause' && method === 'POST' && !index) return send(res, 200, engine.pause(infoHash))
      if (action === 'resume' && method === 'POST' && !index) return send(res, 200, await engine.resume(infoHash))
      if (action === 'files' && index !== undefined && (method === 'GET' || method === 'HEAD')) {
        return serveFile(req, res, infoHash, index, query)
      }
    }

    return send(res, 404, { error: 'Not found' })
  }

  async function handle (req, res) {
    for (const [k, v] of Object.entries(SECURITY_HEADERS)) res.setHeader(k, v)
    if (isSecure(req)) res.setHeader('Strict-Transport-Security', 'max-age=15552000')

    if (!hostAllowed(req.headers.host, config.extraHosts)) {
      return send(res, 421, { error: 'Unknown host name. Add it to ALLOWED_HOSTS if this is intended.' })
    }
    if (typeof req.url !== 'string' || req.url.length > 4096 || !req.url.startsWith('/')) {
      return send(res, 400, { error: 'Bad request' })
    }
    let url
    try {
      url = new URL(req.url, 'http://localhost')
    } catch {
      return send(res, 400, { error: 'Bad request' })
    }
    const pathname = url.pathname

    try {
      if (pathname.startsWith('/api/')) return await api(req, res, pathname, url.searchParams)
      if (req.method !== 'GET' && req.method !== 'HEAD') return send(res, 405, { error: 'Method not allowed' })
      return serveStatic(req, res, pathname)
    } catch (err) {
      if (res.headersSent) return res.destroy()
      if (err instanceof InputError) return send(res, err.status, { error: err.message })
      log.error('[http]', err)
      return send(res, 500, { error: 'Something went wrong.' })
    }
  }

  return { config, auth, engine, handle }
}

function lanAddresses () {
  const out = []
  for (const list of Object.values(os.networkInterfaces())) {
    for (const a of list || []) {
      if (a.family === 'IPv4' && !a.internal) out.push(a.address)
    }
  }
  return out
}

async function main () {
  const config = loadConfig()
  const app = await createApp(config)
  if (process.argv.includes('--reset-key')) {
    await app.auth.resetToken()
    console.log('\n  A new access key was created and every device was signed out.')
  }

  const useTls = config.tlsCert && config.tlsKey
  const server = useTls
    ? https.createServer({ cert: fs.readFileSync(config.tlsCert), key: fs.readFileSync(config.tlsKey) }, app.handle)
    : http.createServer(app.handle)
  server.headersTimeout = 20_000
  server.requestTimeout = 120_000
  server.maxHeadersCount = 50

  server.listen(config.port, config.host, () => {
    const scheme = useTls ? 'https' : 'http'
    const ips = config.host === '0.0.0.0' ? lanAddresses() : [config.host]
    const first = ips[0] || 'localhost'
    const pairUrl = `${scheme}://${first}:${config.port}/#key=${app.auth.token}`
    console.log('\n  🧲  ElectroMagnet is running\n')
    console.log(`  On this computer:  ${scheme}://localhost:${config.port}`)
    for (const ip of ips) console.log(`  On your phone:     ${scheme}://${ip}:${config.port}`)
    console.log(`\n  Access key:        ${app.auth.token}`)
    console.log(`  Downloads go to:   ${app.engine.downloadDir}\n`)
    console.log('  Scan this with your iPhone camera to open and sign in (same Wi-Fi):\n')
    qrcode.generate(pairUrl, { small: true }, code => console.log(code.replace(/^/gm, '  ')))
    console.log('  Keep the access key private. Do not port-forward this app to the internet.\n')
  })

  let closing = false
  const shutdown = async () => {
    if (closing) return
    closing = true
    console.log('\n  Saving and shutting down…')
    server.close()
    await app.engine.close()
    await app.auth.close()
    process.exit(0)
  }
  process.on('SIGINT', shutdown)
  process.on('SIGTERM', shutdown)
  process.on('unhandledRejection', err => console.error('[unhandled]', err?.message || err))
  process.on('uncaughtException', err => console.error('[uncaught]', err?.message || err))

}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch(err => {
    console.error('Failed to start:', err.message)
    process.exit(1)
  })
}
