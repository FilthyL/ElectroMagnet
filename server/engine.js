// Owns the WebTorrent client and the list of torrents, and keeps that list on
// disk so it survives restarts. Pausing a torrent fully stops it (it is taken
// out of the client); resuming adds it back and re-checks what is on disk.

import fs from 'node:fs/promises'
import crypto from 'node:crypto'
import path from 'node:path'
import WebTorrent from 'webtorrent'
import { rarestFirst } from './rarest.js'
import { createSafeStoreClass } from './store.js'
import {
  InputError, isInfoHash, parseMagnetInput, parseTorrentFileInput,
  magnetFor, displayName, diskPath, findUnsafePath
} from './sanitize.js'

const MAX_TORRENTS = 500
const MAX_RATE = 10 * 1024 * 1024 * 1024 // bytes/s; anything above is "unlimited"
const HISTORY_LENGTH = 90 // seconds of download speed kept for the graph
const MAP_CELLS = 336 // squares in the piece map on the detail screen
const MAX_COVER_BYTES = 4 * 1024 * 1024

const KINDS = {
  video: ['mp4', 'm4v', 'mov', 'mkv', 'avi', 'webm', 'mpg', 'mpeg', 'ts', 'wmv'],
  audio: ['mp3', 'm4a', 'm4b', 'aac', 'flac', 'wav', 'ogg', 'opus'],
  image: ['jpg', 'jpeg', 'png', 'gif', 'webp', 'tif', 'tiff'],
  book: ['pdf', 'epub', 'mobi', 'azw3', 'cbz', 'cbr', 'txt'],
  game: ['nes', 'sfc', 'smc', 'gb', 'gbc', 'gba', 'nds', '3ds', 'n64', 'z64', 'v64', 'gen', 'smd', 'sms', 'gg', 'chd', 'cso', 'pbp', 'rvz', 'wbfs', 'xci', 'nsp', 'pak', 'wad', 'd64', 'adf'],
  disc: ['iso', 'img', 'dmg']
}
const COVER_TYPES = ['jpg', 'jpeg', 'png', 'webp']

export class Engine {
  constructor ({ downloadDir, dataDir, offline = false, natTraversal = false, localPeers = true, log = console }) {
    this.downloadDir = path.resolve(downloadDir)
    this.dataDir = path.resolve(dataDir)
    this.torrentDir = path.join(this.dataDir, 'torrents')
    this.statePath = path.join(this.dataDir, 'state.json')
    this.offline = offline
    this.natTraversal = natTraversal
    this.localPeers = localPeers
    this.log = log
    this.entries = new Map()
    this.settings = { downloadLimit: -1, uploadLimit: -1 }
    this._saveTimer = null
    this.history = new Array(HISTORY_LENGTH).fill(0)
    this.Store = createSafeStoreClass(this.downloadDir, (infoHash, err) => this._onBlocked(infoHash, err))
  }

  _connect () {
    this.client = new WebTorrent({
      dht: !this.offline,
      lsd: !this.offline && this.localPeers,
      tracker: this.offline ? false : {},
      utPex: !this.offline,
      natUpnp: this.natTraversal,
      natPmp: this.natTraversal,
      webSeeds: !this.offline
    })
    this.client.on('error', err => this.log.error('[engine]', err.message))
  }

  async init () {
    await fs.mkdir(this.downloadDir, { recursive: true })
    await fs.mkdir(this.torrentDir, { recursive: true, mode: 0o700 })
    // Resolve symlinks once so the "inside the downloads folder" checks compare real paths.
    this.downloadDir = await fs.realpath(this.downloadDir)
    this.Store = createSafeStoreClass(this.downloadDir, (infoHash, err) => this._onBlocked(infoHash, err))

    this._connect()
    this._historyTimer = setInterval(() => {
      this.history.push(Math.round(this.client.downloadSpeed))
      this.history.shift()
    }, 1000)
    this._historyTimer.unref()

    let saved = null
    try {
      saved = JSON.parse(await fs.readFile(this.statePath, 'utf8'))
    } catch (err) {
      if (err.code !== 'ENOENT') this.log.error('[engine] could not read saved state:', err.message)
    }
    if (saved?.settings) this.applySettings(saved.settings, { persist: false })
    for (const item of Array.isArray(saved?.torrents) ? saved.torrents : []) {
      if (!isInfoHash(item?.infoHash) || this.entries.has(item.infoHash)) continue
      const entry = {
        infoHash: item.infoHash,
        name: displayName(item.name, item.infoHash),
        title: displayName(item.title, null),
        addedAt: Number(item.addedAt) || Date.now(),
        completedAt: Number(item.completedAt) || null,
        paused: Boolean(item.paused),
        magnet: typeof item.magnet === 'string' ? item.magnet : null,
        length: Number(item.length) || 0,
        progress: Math.min(1, Math.max(0, Number(item.progress) || 0)),
        files: null,
        error: null,
        torrent: null
      }
      this.entries.set(entry.infoHash, entry)
      try {
        const parsed = await this._loadParsed(entry)
        if (parsed?.info) entry.files = this._fileList(parsed.files)
        if (!entry.paused) this._start(entry, parsed)
      } catch (err) {
        entry.error = 'Could not restore this torrent.'
        this.log.error('[engine] restore failed for', entry.infoHash, err.message)
      }
    }
  }

  // ---------- adding ----------

  async addMagnet (text) {
    const parsed = await parseMagnetInput(text, this.downloadDir)
    return this._add(parsed)
  }

  /** `title` is shown instead of the torrent's own name, which is often a file name. */
  async addTorrentFile (bytes, title = null) {
    const parsed = await parseTorrentFileInput(bytes, this.downloadDir)
    const entry = this._add(parsed, title)
    await this._writeTorrentFile(parsed.infoHash, bytes)
    return entry
  }

  _add (parsed, title = null) {
    if (this.entries.has(parsed.infoHash)) {
      throw new InputError('That torrent is already in your list.', 409)
    }
    if (this.entries.size >= MAX_TORRENTS) {
      throw new InputError('You have too many torrents. Remove some first.', 429)
    }
    const entry = {
      infoHash: parsed.infoHash,
      name: displayName(parsed.name, parsed.infoHash),
      title: displayName(title, null),
      addedAt: Date.now(),
      completedAt: null,
      paused: false,
      magnet: magnetFor(parsed),
      length: parsed.length || 0,
      progress: 0,
      files: parsed.info ? this._fileList(parsed.files) : null,
      error: null,
      torrent: null
    }
    this.entries.set(entry.infoHash, entry)
    this._start(entry, parsed)
    this._scheduleSave()
    return this._summary(entry)
  }

  _start (entry, parsed) {
    entry.error = null
    const torrent = this.client.add(parsed, {
      path: this.downloadDir,
      store: this.Store,
      strategy: 'rarest', // spreads scarce pieces, which keeps the swarm healthy
      destroyStoreOnDestroy: false
    })
    entry.torrent = torrent

    torrent.on('metadata', () => {
      if (entry.torrent !== torrent) return
      if (torrent._rarityMap) torrent._rarityMap.getRarestPiece = rarestFirst(torrent._rarityMap._pieces)
      entry.name = displayName(torrent.name, entry.infoHash)
      entry.length = torrent.length
      entry.files = this._fileList(torrent.files)
      if (torrent.torrentFile) this._writeTorrentFile(entry.infoHash, torrent.torrentFile).catch(() => {})
      this._scheduleSave()
    })
    torrent.on('ready', () => {
      // Fetch the artwork first so the list looks right straight away.
      const cover = coverIndex(entry.files)
      if (entry.torrent === torrent && cover !== null) torrent.files[cover]?.select(5)
    })
    torrent.on('done', () => {
      if (entry.torrent !== torrent) return
      entry.completedAt = entry.completedAt || Date.now()
      entry.progress = 1
      this._scheduleSave()
    })
    torrent.on('error', err => {
      if (entry.torrent !== torrent) return
      this.log.error('[torrent]', entry.infoHash, err.message)
      entry.error = friendlyError(err)
      entry.torrent = null
    })
    torrent.on('warning', () => {}) // tracker hiccups are normal; don't crash or spam
    return torrent
  }

  _onBlocked (infoHash, err) {
    const entry = this.entries.get(infoHash)
    this.log.error('[security]', infoHash, err.message)
    if (!entry) return
    const torrent = entry.torrent
    entry.error = 'Blocked: this torrent tried to write files outside your downloads folder.'
    entry.paused = true
    entry.torrent = null
    if (torrent && !torrent.destroyed) torrent.destroy({ destroyStore: false })
    this._scheduleSave()
  }

  // ---------- controls ----------

  pause (infoHash) {
    const entry = this._get(infoHash)
    if (entry.paused) return this._summary(entry)
    this._snapshot(entry)
    entry.paused = true
    const torrent = entry.torrent
    entry.torrent = null
    if (torrent && !torrent.destroyed) torrent.destroy({ destroyStore: false })
    this._scheduleSave()
    return this._summary(entry)
  }

  async resume (infoHash) {
    const entry = this._get(infoHash)
    if (entry.error && entry.error.startsWith('Blocked')) {
      throw new InputError('This torrent was blocked for safety and cannot be resumed.', 409)
    }
    if (!entry.paused && entry.torrent) return this._summary(entry)
    const parsed = await this._loadParsed(entry)
    if (!parsed) throw new InputError('This torrent can no longer be started. Remove it and add it again.', 409)
    entry.paused = false
    this._start(entry, parsed)
    this._scheduleSave()
    return this._summary(entry)
  }

  async remove (infoHash, deleteFiles) {
    const entry = this._get(infoHash)
    this.entries.delete(infoHash)
    const torrent = entry.torrent
    entry.torrent = null
    const blocked = Boolean(entry.error && entry.error.startsWith('Blocked'))

    if (torrent && !torrent.destroyed) {
      await new Promise(resolve => torrent.destroy({ destroyStore: Boolean(deleteFiles) && !blocked }, () => resolve()))
    } else if (deleteFiles && !blocked && entry.files) {
      await this._deleteFilesFromDisk(entry.files)
    }
    await fs.rm(this._torrentFilePath(infoHash), { force: true })
    this._scheduleSave()
  }

  async _deleteFilesFromDisk (files) {
    const rels = files.map(f => f.path)
    if (findUnsafePath(rels, this.downloadDir)) return
    for (const rel of rels) {
      const full = path.resolve(this.downloadDir, rel)
      await fs.rm(full, { force: true }).catch(() => {})
    }
  }

  applySettings (input, { persist = true } = {}) {
    const clean = v => {
      const n = Number(v)
      if (!Number.isFinite(n) || n <= 0 || n >= MAX_RATE) return -1
      return Math.floor(n)
    }
    if (input && 'downloadLimit' in input) this.settings.downloadLimit = clean(input.downloadLimit)
    if (input && 'uploadLimit' in input) this.settings.uploadLimit = clean(input.uploadLimit)
    if (this.client) {
      this.client.throttleDownload(this.settings.downloadLimit)
      this.client.throttleUpload(this.settings.uploadLimit)
    }
    if (persist) this._scheduleSave()
    return { ...this.settings }
  }

  // ---------- reading ----------

  stats () {
    return {
      downloadSpeed: this.client ? Math.round(this.client.downloadSpeed) : 0,
      uploadSpeed: this.client ? Math.round(this.client.uploadSpeed) : 0,
      history: this.history
    }
  }

  list () {
    return [...this.entries.values()]
      .sort((a, b) => b.addedAt - a.addedAt)
      .map(e => this._summary(e))
  }

  detail (infoHash) {
    const entry = this._get(infoHash)
    const torrent = entry.torrent
    const live = torrent && torrent.ready ? torrent.files : null
    const files = (entry.files || []).map((f, index) => ({
      index,
      name: f.name,
      path: f.path,
      length: f.length,
      progress: live?.[index] ? (live[index].done ? 1 : round(live[index].progress)) : (entry.progress === 1 ? 1 : null)
    }))
    return { ...this._summary(entry), torrentName: entry.name, magnet: entry.magnet, files, ...this._pieces(entry) }
  }

  /** The live WebTorrent file object for streaming, or an error explaining why not. */
  liveFile (infoHash, index) {
    const entry = this._get(infoHash)
    const torrent = entry.torrent
    if (!torrent || !torrent.ready) {
      throw new InputError(entry.paused ? 'Resume the torrent to open its files.' : 'This torrent is not ready yet.', 409)
    }
    if (!Number.isSafeInteger(index) || index < 0 || index >= torrent.files.length) {
      throw new InputError('No such file.', 404)
    }
    return torrent.files[index]
  }

  _pieces (entry) {
    const t = entry.torrent
    if (!t || t.destroyed || !t.ready) return { pieces: null, pieceCount: null, pieceLength: null }
    return {
      pieces: t.done ? null : pieceMap(t.bitfield, t.pieces.length, MAP_CELLS),
      pieceCount: t.pieces.length,
      pieceLength: t.pieceLength
    }
  }

  _summary (entry) {
    const t = entry.torrent
    const live = Boolean(t && !t.destroyed)
    if (live && t.ready) entry.progress = t.done ? 1 : round(t.progress)
    const status = entry.error
      ? 'error'
      : entry.paused
        ? 'paused'
        : !live
          ? 'paused'
          : !t.ready
            ? 'metadata'
            : t.done ? 'seeding' : 'downloading'
    const cover = live && t.ready ? coverIndex(entry.files) : null
    const remaining = live && t.ready && !t.done ? t.timeRemaining : null
    return {
      infoHash: entry.infoHash,
      name: entry.title || entry.name,
      status,
      error: entry.error,
      length: entry.length,
      progress: entry.progress,
      downloaded: live && t.ready ? t.downloaded : Math.round(entry.progress * entry.length),
      uploaded: live ? t.uploaded : 0,
      downloadSpeed: live ? Math.round(t.downloadSpeed) : 0,
      uploadSpeed: live ? Math.round(t.uploadSpeed) : 0,
      peers: live ? t.numPeers : 0,
      seeds: live ? t.wires.filter(w => w.isSeeder).length : 0,
      eta: Number.isFinite(remaining) && remaining > 0 ? Math.round(remaining) : null,
      ratio: live && t.ready && entry.length ? round(t.uploaded / entry.length) : null,
      addedAt: entry.addedAt,
      completedAt: entry.completedAt,
      fileCount: entry.files ? entry.files.length : null,
      kind: mainKind(entry.files),
      // Only offered once the picture has fully arrived and been verified.
      cover: cover !== null && t.files[cover]?.done ? cover : null
    }
  }

  _snapshot (entry) {
    const t = entry.torrent
    if (t && t.ready && !t.destroyed) {
      entry.progress = round(t.progress)
      entry.length = t.length
    }
  }

  _get (infoHash) {
    if (!isInfoHash(infoHash)) throw new InputError('No such torrent.', 404)
    const entry = this.entries.get(infoHash)
    if (!entry) throw new InputError('No such torrent.', 404)
    return entry
  }

  _fileList (files) {
    return (files || []).map(f => ({
      name: displayName(f.name, 'file'),
      path: diskPath(f.path),
      length: Number(f.length) || 0
    }))
  }

  // ---------- persistence ----------

  _torrentFilePath (infoHash) {
    if (!isInfoHash(infoHash)) throw new Error('bad info hash')
    return path.join(this.torrentDir, `${infoHash}.torrent`)
  }

  async _writeTorrentFile (infoHash, bytes) {
    const file = this._torrentFilePath(infoHash)
    const tmp = `${file}.${crypto.randomBytes(6).toString('hex')}.tmp`
    await fs.writeFile(tmp, bytes, { mode: 0o600 })
    await fs.rename(tmp, file)
  }

  async _loadParsed (entry) {
    try {
      const bytes = await fs.readFile(this._torrentFilePath(entry.infoHash))
      const parsed = await parseTorrentFileInput(new Uint8Array(bytes), this.downloadDir)
      if (parsed.infoHash === entry.infoHash) {
        // Keep the trackers from the original magnet link if there were any.
        if (entry.magnet && parsed.announce.length === 0) {
          const fromMagnet = await parseMagnetInput(entry.magnet, this.downloadDir).catch(() => null)
          if (fromMagnet) parsed.announce = fromMagnet.announce
        }
        return parsed
      }
    } catch (err) {
      if (err.code !== 'ENOENT') this.log.error('[engine] bad saved .torrent for', entry.infoHash)
    }
    if (entry.magnet) {
      const parsed = await parseMagnetInput(entry.magnet, this.downloadDir)
      if (parsed.infoHash === entry.infoHash) return parsed
    }
    return null
  }

  _scheduleSave () {
    if (this._saveTimer) return
    this._saveTimer = setTimeout(() => {
      this._saveTimer = null
      this.save().catch(err => this.log.error('[engine] save failed:', err.message))
    }, 500)
  }

  async save () {
    for (const entry of this.entries.values()) this._snapshot(entry)
    const data = {
      version: 1,
      settings: this.settings,
      torrents: [...this.entries.values()].map(e => ({
        infoHash: e.infoHash,
        name: e.name,
        title: e.title,
        addedAt: e.addedAt,
        completedAt: e.completedAt,
        paused: e.paused || Boolean(e.error && e.error.startsWith('Blocked')),
        magnet: e.magnet,
        length: e.length,
        progress: e.progress
      }))
    }
    const tmp = `${this.statePath}.${crypto.randomBytes(6).toString('hex')}.tmp`
    await fs.writeFile(tmp, JSON.stringify(data, null, 2), { mode: 0o600 })
    await fs.rename(tmp, this.statePath)
  }

  /** Starts again with new connections. iOS takes the old ones away while the app isn't open. */
  async reconnect () {
    const old = this.client
    const running = [...this.entries.values()].filter(e => !e.paused && !e.error)
    for (const entry of running) {
      this._snapshot(entry)
      entry.torrent = null
    }
    // Waits for open files to be closed, but not for ever: the old connections may be broken.
    if (!old.destroyed) {
      await new Promise(resolve => {
        setTimeout(resolve, 5000).unref()
        old.destroy(() => resolve())
      })
    }
    this._connect()
    this.applySettings(this.settings, { persist: false })
    for (const entry of running) {
      const parsed = await this._loadParsed(entry).catch(() => null)
      // It may have been paused or removed in the meantime.
      if (parsed && !entry.paused && !entry.torrent && this.entries.has(entry.infoHash)) this._start(entry, parsed)
    }
  }

  async close () {
    clearTimeout(this._saveTimer)
    this._saveTimer = null
    clearInterval(this._historyTimer)
    await this.save().catch(() => {})
    if (this.client) await new Promise(resolve => this.client.destroy(() => resolve()))
  }
}

const extension = name => path.extname(name).slice(1).toLowerCase()

/** What a torrent mostly is, judged by which kind of file takes up most space. */
export function mainKind (files) {
  const totals = {}
  for (const f of files || []) {
    const ext = extension(f.name)
    const kind = Object.keys(KINDS).find(k => KINDS[k].includes(ext)) || 'other'
    totals[kind] = (totals[kind] || 0) + f.length
  }
  return Object.keys(totals).sort((a, b) => totals[b] - totals[a])[0] || 'other'
}

/** Which parts have arrived, as one digit per cell: 0 is nothing, 1-8 is partly there, 9 is complete. */
export function pieceMap (bitfield, count, cells) {
  const n = Math.min(cells, count)
  let map = ''
  for (let c = 0; c < n; c++) {
    const from = Math.floor(c * count / n)
    const to = Math.floor((c + 1) * count / n)
    let have = 0
    for (let i = from; i < to; i++) if (bitfield.get(i)) have++
    map += have === to - from ? 9 : Math.ceil(have / (to - from) * 8)
  }
  return map
}

/** Index of the picture to use as artwork, or null. Named covers win, then the only picture. */
export function coverIndex (files) {
  const pictures = (files || [])
    .map((f, index) => ({ index, name: f.name, length: f.length }))
    .filter(f => COVER_TYPES.includes(extension(f.name)) && f.length > 0 && f.length <= MAX_COVER_BYTES)
  const named = pictures.find(f => /^(cover|poster|folder|front|album|artwork|__ia_thumb)\b/i.test(f.name))
  if (named) return named.index
  return pictures.length === 1 ? pictures[0].index : null
}

function round (n) {
  return Math.round(n * 10000) / 10000
}

function friendlyError (err) {
  const msg = String(err?.message || '')
  if (/duplicate/i.test(msg)) return 'This torrent is already loaded.'
  if (/ENOSPC/.test(msg)) return 'The disk is full.'
  if (/EACCES|EPERM/.test(msg)) return 'No permission to write to the downloads folder.'
  return 'Something went wrong with this torrent.'
}
