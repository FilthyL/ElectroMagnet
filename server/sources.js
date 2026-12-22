// Extra search sources: torrent RSS or Atom feeds that you add yourself.
//
// A feed is written by a stranger, so it is read with a small scanner that
// only pulls out titles, sizes and links. There is no XML parser, so there are
// no entities, includes or external files to abuse. Only https is used, and
// the outbound guard (egress.js) refuses addresses on your own network.

import crypto from 'node:crypto'
import fs from 'node:fs/promises'
import path from 'node:path'
import { InputError, MAX_TORRENT_BYTES, displayName, isLocalOrPrivateHost } from './sanitize.js'

const MAX_SOURCES = 20
const MAX_ITEMS = 1000
const MAX_FEED_BYTES = 4 * 1024 * 1024
const MAX_REDIRECTS = 4
const TIMEOUT_MS = 12_000
const CACHE_MS = 10 * 60 * 1000

const NO_FEED = 'No torrent feed there. Look for an RSS link on that site and paste that instead.'
const hash = text => crypto.createHash('sha256').update(text).digest('hex').slice(0, 24)

/** The address as a URL if it is one we are willing to contact, otherwise null. */
export function publicHttpsUrl (text, base) {
  let url
  try {
    url = new URL(text, base)
  } catch {
    return null
  }
  const host = url.hostname.replace(/^\[|\]$/g, '')
  if (url.protocol !== 'https:' || url.username || url.password || !host.includes('.') || isLocalOrPrivateHost(host)) return null
  return url
}

const NAMED = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'" }
function decode (text) {
  return text.replace(/&(?:#(\d{1,7})|#x([\da-f]{1,6})|(amp|lt|gt|quot|apos));/gi, (all, dec, hex, name) => {
    if (name) return NAMED[name.toLowerCase()]
    const code = dec ? Number(dec) : parseInt(hex, 16)
    return code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : ''
  })
}

/** Text of the first <name>…</name> in `xml`, or ''. Plain searching, so it is always fast. */
function textOf (xml, name) {
  const lower = xml.toLowerCase()
  let from = 0
  for (;;) {
    const open = lower.indexOf('<' + name, from)
    if (open === -1) return ''
    from = open + name.length + 1
    if (!/[\s>]/.test(lower[from] || '')) continue
    const start = lower.indexOf('>', from) + 1
    const end = lower.indexOf('</' + name, start)
    if (!start || end === -1) return ''
    const raw = xml.slice(start, end).trim()
    return raw.startsWith('<![CDATA[') ? raw.slice(9).split(']]>')[0].trim() : decode(raw).trim()
  }
}

/** Attributes of every <name …> tag in `xml`. */
function tagsOf (xml, name) {
  const lower = xml.toLowerCase()
  const found = []
  let from = 0
  while (found.length < 50) {
    const open = lower.indexOf('<' + name, from)
    if (open === -1) break
    const end = lower.indexOf('>', open)
    if (end === -1) break
    from = end
    if (!/[\s/>]/.test(lower[open + name.length + 1])) continue
    const attrs = {}
    for (const m of xml.slice(open, Math.min(end, open + 10_000)).matchAll(/\s([\w:-]{1,40})\s?=\s?(?:"([^"]*)"|'([^']*)')/g)) attrs[m[1].toLowerCase()] = decode(m[2] ?? m[3])
    found.push(attrs)
  }
  return found
}

function linkOf (item, base) {
  const enclosures = [...tagsOf(item, 'enclosure'), ...tagsOf(item, 'link').filter(l => l.rel === 'enclosure').map(l => ({ ...l, url: l.href }))]
  const candidates = [
    textOf(item, 'torrent:magneturi'),
    textOf(item, 'magneturi'),
    ...enclosures.filter(e => e.type === 'application/x-bittorrent' || /\.torrent(\?|$)/i.test(e.url || '') || /^magnet:/i.test(e.url || '')).map(e => e.url),
    ...[textOf(item, 'link'), textOf(item, 'guid')].filter(l => /^magnet:|\.torrent(\?|$)/i.test(l))
  ]
  for (const link of candidates) {
    if (!link || link.length > 8192) continue
    if (/^magnet:\?/i.test(link)) return link
    const url = publicHttpsUrl(link, base)
    if (url) return url.href
  }
  return null
}

export function parseFeed (xml, base) {
  const lower = xml.toLowerCase()
  const tag = lower.includes('<item') ? 'item' : 'entry'
  const items = []
  let from = lower.search(new RegExp(`<${tag}[\\s>]`))
  const head = from === -1 ? xml : xml.slice(0, from)
  while (from !== -1 && items.length < MAX_ITEMS) {
    const end = lower.indexOf(`</${tag}>`, from)
    if (end === -1) break
    const item = xml.slice(from, Math.min(end, from + 100_000))
    const link = linkOf(item, base)
    if (link) {
      const size = [textOf(item, 'size'), textOf(item, 'torrent:contentlength'), textOf(item, 'contentlength'), tagsOf(item, 'enclosure')[0]?.length].map(Number).find(n => n > 0)
      items.push({ id: hash(link), title: displayName(textOf(item, 'title'), 'Untitled'), size: Number.isSafeInteger(size) ? size : 0, link })
    }
    from = lower.indexOf(`<${tag}`, end)
  }
  return { title: displayName(textOf(head, 'title'), null), items }
}

export class Sources {
  constructor ({ dataDir, fetch = globalThis.fetch, log = console }) {
    this.file = path.join(dataDir, 'sources.json')
    this.fetch = fetch
    this.log = log
    this.sources = new Map()
    this.cache = new Map()
  }

  async init () {
    try {
      for (const s of JSON.parse(await fs.readFile(this.file, 'utf8'))) {
        const url = publicHttpsUrl(s?.url)
        if (url) this.sources.set(hash(url.href), { id: hash(url.href), name: displayName(s.name, url.hostname), url: url.href })
      }
    } catch (err) {
      if (err.code !== 'ENOENT') this.log.error('[sources] could not read sources:', err.message)
    }
  }

  async _save () {
    const tmp = `${this.file}.${crypto.randomBytes(6).toString('hex')}.tmp`
    // Feed links can contain personal keys, so only the owner may read this.
    await fs.writeFile(tmp, JSON.stringify([...this.sources.values()].map(({ name, url }) => ({ name, url }))), { mode: 0o600 })
    await fs.rename(tmp, this.file)
  }

  /** What the phone sees: never the full link, in case it holds a personal key. */
  list () {
    return [...this.sources.values()].map(({ id, name, url }) => ({ id, name, host: new URL(url).hostname }))
  }

  async _get (address, maxBytes) {
    let url = publicHttpsUrl(address)
    const signal = AbortSignal.timeout(TIMEOUT_MS)
    try {
      for (let hop = 0; hop <= MAX_REDIRECTS; hop++) {
        if (!url) throw new Error('refused address')
        const res = await this.fetch(url.href, { redirect: 'manual', signal, headers: { 'User-Agent': 'electromagnet' } })
        if (res.status >= 300 && res.status < 400 && res.headers.get('location')) {
          await res.body?.cancel()
          url = publicHttpsUrl(res.headers.get('location'), url)
          continue
        }
        if (!res.ok) {
          await res.body?.cancel()
          throw new Error(`status ${res.status}`)
        }
        const chunks = []
        let size = 0
        for await (const chunk of res.body) {
          size += chunk.length
          if (size > maxBytes) throw new Error('too large')
          chunks.push(chunk)
        }
        return { body: Buffer.concat(chunks), url: url.href }
      }
      throw new Error('too many redirects')
    } catch (err) {
      this.log.error('[sources]', err.message)
      throw new InputError('Can’t reach that site right now.', 502)
    }
  }

  async add (text) {
    let input = String(text ?? '').trim()
    if (!input || input.length > 2000) throw new InputError('Paste a link to a site or a torrent feed.')
    if (!/^[a-z][a-z0-9+.-]*:/i.test(input)) input = 'https://' + input
    const wanted = publicHttpsUrl(input)
    if (!wanted) throw new InputError('Use a full https link to a public site.')
    if (this.sources.size >= MAX_SOURCES) throw new InputError('You have too many sources. Remove one first.', 429)

    let page = await this._get(wanted.href, MAX_FEED_BYTES)
    let feed = parseFeed(page.body.toString('utf8'), page.url)
    let address = wanted.href
    if (feed.items.length === 0) {
      // Maybe a normal web page: sites announce their feed in a <link> tag.
      const link = tagsOf(page.body.toString('utf8', 0, 200_000), 'link')
        .find(l => /\balternate\b/i.test(l.rel || '') && /^application\/(rss|atom)\+xml$/i.test(l.type || ''))
      const found = link && publicHttpsUrl(link.href, page.url)
      if (!found) throw new InputError(NO_FEED)
      address = found.href
      page = await this._get(address, MAX_FEED_BYTES)
      feed = parseFeed(page.body.toString('utf8'), page.url)
      if (feed.items.length === 0) throw new InputError(NO_FEED)
    }
    const id = hash(address)
    if (this.sources.has(id)) throw new InputError('You already added that source.', 409)
    this.sources.set(id, { id, name: feed.title || new URL(address).hostname, url: address })
    this.cache.set(id, { at: Date.now(), items: feed.items })
    await this._save()
    return this.list().find(s => s.id === id)
  }

  async remove (id) {
    if (!this.sources.delete(id)) throw new InputError('No such source.', 404)
    this.cache.delete(id)
    await this._save()
  }

  async _items (source) {
    const cached = this.cache.get(source.id)
    if (cached && Date.now() - cached.at < CACHE_MS) return cached.items
    const { body, url } = await this._get(source.url, MAX_FEED_BYTES)
    const { items } = parseFeed(body.toString('utf8'), url)
    this.cache.set(source.id, { at: Date.now(), items })
    return items
  }

  /** Items whose title has every word. A source that is down is skipped. */
  async search (words) {
    const lists = await Promise.all([...this.sources.values()].map(async source => {
      const items = await this._items(source).catch(() => [])
      return items
        .filter(i => { const title = i.title.toLowerCase(); return words.every(w => title.includes(w)) })
        .slice(0, 30)
        .map(({ id, title, size }) => ({ id, title, size, year: null, kind: 'other', downloads: 0, source: source.id, sourceName: source.name }))
    }))
    return lists.flat()
  }

  /** The magnet link or the .torrent file of a result from this source. */
  async open (sourceId, itemId) {
    const source = this.sources.get(sourceId)
    const item = source && (await this._items(source)).find(i => i.id === itemId)
    if (!item) throw new InputError('That result is gone. Search again.', 404)
    if (/^magnet:/i.test(item.link)) return { magnet: item.link }
    return { bytes: new Uint8Array((await this._get(item.link, MAX_TORRENT_BYTES)).body), title: item.title }
  }
}
