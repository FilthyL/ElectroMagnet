// Authentication, sessions, brute-force limits and request hygiene.

import crypto from 'node:crypto'
import fs from 'node:fs/promises'
import net from 'node:net'
import path from 'node:path'

const SESSION_COOKIE = 'al_session'
const SESSION_TTL_MS = 30 * 24 * 60 * 60 * 1000
const PAIR_CODE_TTL_MS = 10 * 60 * 1000
const PAIR_ALPHABET = 'ABCDEFGHJKMNPQRSTUVWXYZ23456789' // no 0/O/1/I/L
const LOGIN_WINDOW_MS = 15 * 60 * 1000
const MAX_FAILS_PER_IP = 10
const MAX_FAILS_TOTAL = 50

const sha256 = value => crypto.createHash('sha256').update(value).digest()

function safeEqual (a, b) {
  const ha = sha256(String(a))
  const hb = sha256(String(b))
  return crypto.timingSafeEqual(ha, hb)
}

export class Auth {
  constructor ({ dataDir, log = console }) {
    this.dataDir = path.resolve(dataDir)
    this.secretPath = path.join(this.dataDir, 'secret.json')
    this.sessionsPath = path.join(this.dataDir, 'sessions.json')
    this.log = log
    this.token = null
    this.sessions = new Map() // sha256(id) hex -> expiry
    this.pairCodes = new Map() // sha256(code) hex -> expiry
    this.fails = new Map() // ip -> [timestamps]
    this.totalFails = []
    this._saveTimer = null
  }

  async init () {
    await fs.mkdir(this.dataDir, { recursive: true, mode: 0o700 })
    try {
      const saved = JSON.parse(await fs.readFile(this.secretPath, 'utf8'))
      if (typeof saved.token === 'string' && saved.token.length >= 32) this.token = saved.token
    } catch {}
    if (!this.token) {
      this.token = crypto.randomBytes(24).toString('base64url') // 192 bits
      await fs.writeFile(this.secretPath, JSON.stringify({ token: this.token }), { mode: 0o600 })
    }
    try {
      const saved = JSON.parse(await fs.readFile(this.sessionsPath, 'utf8'))
      const now = Date.now()
      for (const [hash, expiry] of Object.entries(saved || {})) {
        if (/^[a-f0-9]{64}$/.test(hash) && Number(expiry) > now) this.sessions.set(hash, Number(expiry))
      }
    } catch {}
  }

  async resetToken () {
    this.token = crypto.randomBytes(24).toString('base64url')
    await fs.writeFile(this.secretPath, JSON.stringify({ token: this.token }), { mode: 0o600 })
    this.sessions.clear()
    await this._saveSessions()
    return this.token
  }

  // ----- brute force protection -----

  _prune (now) {
    for (const [ip, list] of this.fails) {
      const kept = list.filter(t => now - t < LOGIN_WINDOW_MS)
      if (kept.length) this.fails.set(ip, kept)
      else this.fails.delete(ip)
    }
    this.totalFails = this.totalFails.filter(t => now - t < LOGIN_WINDOW_MS)
  }

  isLockedOut (ip) {
    const now = Date.now()
    this._prune(now)
    return (this.fails.get(ip)?.length || 0) >= MAX_FAILS_PER_IP || this.totalFails.length >= MAX_FAILS_TOTAL
  }

  _recordFail (ip) {
    const now = Date.now()
    const list = this.fails.get(ip) || []
    list.push(now)
    this.fails.set(ip, list)
    this.totalFails.push(now)
  }

  /** Returns a new session id, or null. Accepts the access key or a pairing code. */
  login (secret, ip) {
    if (typeof secret !== 'string' || secret.length === 0 || secret.length > 200) {
      this._recordFail(ip)
      return null
    }
    const trimmed = secret.trim()
    let ok = safeEqual(trimmed, this.token)
    if (!ok) {
      const code = trimmed.toUpperCase().replace(/[^A-Z0-9]/g, '')
      const hash = sha256(code).toString('hex')
      const expiry = this.pairCodes.get(hash)
      if (code.length === 9 && expiry && expiry > Date.now()) {
        this.pairCodes.delete(hash) // one use only
        ok = true
      }
    }
    if (!ok) {
      this._recordFail(ip)
      return null
    }
    this.fails.delete(ip)
    return this.createSession()
  }

  createSession () {
    const id = crypto.randomBytes(32).toString('base64url')
    this.sessions.set(sha256(id).toString('hex'), Date.now() + SESSION_TTL_MS)
    this._scheduleSave()
    return id
  }

  /** One-time code for signing in another device (e.g. the home-screen app). */
  createPairCode () {
    const now = Date.now()
    for (const [hash, expiry] of this.pairCodes) if (expiry <= now) this.pairCodes.delete(hash)
    if (this.pairCodes.size >= 5) {
      const oldest = [...this.pairCodes.entries()].sort((a, b) => a[1] - b[1])[0]
      this.pairCodes.delete(oldest[0])
    }
    const bytes = crypto.randomBytes(9)
    let code = ''
    for (const b of bytes) code += PAIR_ALPHABET[b % PAIR_ALPHABET.length]
    const expiresAt = now + PAIR_CODE_TTL_MS
    this.pairCodes.set(sha256(code).toString('hex'), expiresAt)
    return { code: `${code.slice(0, 3)}-${code.slice(3, 6)}-${code.slice(6)}`, expiresAt }
  }

  sessionFrom (req) {
    const id = readCookie(req, SESSION_COOKIE)
    if (!id || id.length > 100) return null
    const hash = sha256(id).toString('hex')
    const expiry = this.sessions.get(hash)
    if (!expiry) return null
    if (expiry <= Date.now()) {
      this.sessions.delete(hash)
      this._scheduleSave()
      return null
    }
    return hash
  }

  logout (req) {
    const hash = this.sessionFrom(req)
    if (hash) {
      this.sessions.delete(hash)
      this._scheduleSave()
    }
  }

  sessionCookie (id, secure) {
    return `${SESSION_COOKIE}=${id}; Path=/; HttpOnly; SameSite=Strict; Max-Age=${SESSION_TTL_MS / 1000}${secure ? '; Secure' : ''}`
  }

  clearCookie (secure) {
    return `${SESSION_COOKIE}=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0${secure ? '; Secure' : ''}`
  }

  _scheduleSave () {
    if (this._saveTimer) return
    this._saveTimer = setTimeout(() => {
      this._saveTimer = null
      this._saveSessions().catch(err => this.log.error('[auth] save failed:', err.message))
    }, 300)
  }

  async _saveSessions () {
    const tmp = `${this.sessionsPath}.${crypto.randomBytes(6).toString('hex')}.tmp`
    await fs.writeFile(tmp, JSON.stringify(Object.fromEntries(this.sessions)), { mode: 0o600 })
    await fs.rename(tmp, this.sessionsPath)
  }

  async close () {
    clearTimeout(this._saveTimer)
    await this._saveSessions().catch(() => {})
  }
}

export function readCookie (req, name) {
  const header = req.headers.cookie
  if (typeof header !== 'string') return null
  for (const part of header.split(';')) {
    const idx = part.indexOf('=')
    if (idx === -1) continue
    if (part.slice(0, idx).trim() === name) return part.slice(idx + 1).trim()
  }
  return null
}

/**
 * Only answer to hostnames we expect. This defeats DNS-rebinding attacks,
 * where a web page you visit points its own domain at your LAN address.
 */
export function hostAllowed (hostHeader, extraHosts = []) {
  if (typeof hostHeader !== 'string' || hostHeader.length === 0 || hostHeader.length > 255) return false
  let host = hostHeader.toLowerCase()
  if (host.startsWith('[')) {
    const end = host.indexOf(']')
    if (end === -1) return false
    host = host.slice(1, end)
  } else {
    host = host.replace(/:\d+$/, '')
  }
  if (net.isIP(host)) return true
  if (host === 'localhost') return true
  if (/^[a-z0-9-]+(\.[a-z0-9-]+)*\.(local|ts\.net)$/.test(host)) return true
  return extraHosts.includes(host)
}

/**
 * State-changing requests must come from our own page: they need a custom
 * header (which other websites cannot send without a CORS preflight we never
 * approve) and, when the browser sends an Origin, it must be ours.
 */
export function sameOriginWrite (req) {
  if (req.headers['x-electromagnet'] !== '1') return false
  const origin = req.headers.origin
  if (origin === undefined) return true
  try {
    const url = new URL(origin)
    return url.host === req.headers.host
  } catch {
    return false
  }
}

export const SECURITY_HEADERS = {
  'Content-Security-Policy': [
    "default-src 'self'",
    "script-src 'self'",
    "style-src 'self'",
    "img-src 'self' data: blob:",
    "media-src 'self' blob:",
    "connect-src 'self'",
    "font-src 'self'",
    "manifest-src 'self'",
    "worker-src 'self'",
    "object-src 'none'",
    "base-uri 'none'",
    "form-action 'self'",
    "frame-ancestors 'none'"
  ].join('; '),
  'X-Content-Type-Options': 'nosniff',
  'X-Frame-Options': 'DENY',
  'Referrer-Policy': 'no-referrer',
  'Permissions-Policy': 'camera=(), microphone=(), geolocation=(), payment=(), usb=(), interest-cohort=()',
  'Cross-Origin-Opener-Policy': 'same-origin',
  'Cross-Origin-Resource-Policy': 'same-origin',
  'X-DNS-Prefetch-Control': 'off'
}
