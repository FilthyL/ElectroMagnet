// Torrent search, using the Internet Archive (archive.org): free films, music,
// books and software, nearly all available as torrents.
//
// The phone never talks to archive.org itself. This module only ever contacts
// https://archive.org and its own subdomains, limits how much it will read,
// and passes on nothing but plain, checked values.

import { InputError, MAX_TORRENT_BYTES, displayName } from './sanitize.js'

const SITE = 'https://archive.org'
const TIMEOUT_MS = 15_000
const MAX_REDIRECTS = 4
const MAX_RESULTS_BYTES = 2 * 1024 * 1024
const MAX_COVER_BYTES = 2 * 1024 * 1024
const ROWS = 30

const MEDIA_TYPES = {
  all: ['movies', 'audio', 'etree', 'texts', 'software', 'image'],
  video: ['movies'],
  audio: ['audio', 'etree'],
  book: ['texts'],
  game: ['software'],
  software: ['software']
}
const GAMES = '(subject:(game OR games OR "video game" OR "video games") OR collection:(softwarelibrary_msdos_games OR classicpcgames OR consolelivingroom OR internetarcade))'
const KIND_OF = { movies: 'video', audio: 'audio', etree: 'audio', texts: 'book', software: 'disc', image: 'image' }

export const isItemId = id => typeof id === 'string' && /^[A-Za-z0-9][A-Za-z0-9._-]{0,99}$/.test(id)

// Everything that isn't part of a word: spaces, control characters, and ASCII,
// Latin, general and full-width punctuation. Spelled out because the Node.js
// inside the Android app doesn't know Unicode classes such as \p{L}.
const NOT_WORDS = /[\s\u0000-\u002f\u003a-\u0040\u005b-\u0060\u007b-\u00a9\u00ab-\u00b4\u00b6-\u00b9\u00bb-\u00bf\u00d7\u00f7\u2000-\u206f\u20a0-\u20cf\u2190-\u2bff\u2e00-\u2e7f\u3000-\u3004\u3008-\u3020\ud800-\udfff\ufe10-\ufe6f\ufeff\uff00-\uff0f\uff1a-\uff20\uff3b-\uff40\uff5b-\uff65\ufff0-\uffff]+/

/** Keeps only words, so nothing typed can act as query syntax. */
export function searchWords (text) {
  const words = String(text ?? '').normalize('NFC').toLowerCase().split(NOT_WORDS).filter(Boolean)
  return words.slice(0, 12).map(w => w.slice(0, 40))
}

export function isArchiveUrl (url) {
  return url.protocol === 'https:' && url.port === '' && !url.username && !url.password &&
    (url.hostname === 'archive.org' || url.hostname.endsWith('.archive.org'))
}

export class ArchiveSearch {
  constructor ({ fetch = globalThis.fetch } = {}) {
    this.fetch = fetch
  }

  async _get (address, maxBytes) {
    let url = new URL(address)
    const signal = AbortSignal.timeout(TIMEOUT_MS)
    try {
      for (let hop = 0; hop <= MAX_REDIRECTS; hop++) {
        if (!isArchiveUrl(url)) throw new Error(`refused to follow a link to ${url.hostname}`)
        const res = await this.fetch(url.href, { redirect: 'manual', signal, headers: { 'User-Agent': 'electromagnet' } })
        if (res.status >= 300 && res.status < 400 && res.headers.get('location')) {
          await res.body?.cancel()
          url = new URL(res.headers.get('location'), url)
          continue
        }
        if (!res.ok) {
          await res.body?.cancel()
          const err = new Error(`status ${res.status}`)
          err.status = res.status
          throw err
        }
        const chunks = []
        let size = 0
        for await (const chunk of res.body) {
          size += chunk.length
          if (size > maxBytes) throw new Error('response too large')
          chunks.push(chunk)
        }
        return { body: Buffer.concat(chunks), type: String(res.headers.get('content-type') || '').split(';')[0].trim().toLowerCase() }
      }
      throw new Error('too many redirects')
    } catch (err) {
      if ([401, 403, 404].includes(err.status)) throw new InputError('That item isn’t available as a torrent.', 404)
      throw new InputError('Can’t reach the Internet Archive right now.', 502)
    }
  }

  async search (text, kind = 'all') {
    const words = searchWords(text)
    if (words.length === 0) throw new InputError('Type something to search for.')
    // Quoting each word keeps AND, OR, NOT and TO from acting as operators.
    const all = `(${words.map(w => `"${w}"`).join(' AND ')})`
    // Titles and authors first. Descriptions mention all sorts of things, so
    // they are only searched when nothing else matches.
    const found = await this._query(`(title:${all} OR creator:${all})`, kind)
    const results = found.length ? found : await this._query(all, kind)
    return exactFirst(results, words)
  }

  async _query (match, kind) {
    const types = Object.hasOwn(MEDIA_TYPES, kind) ? MEDIA_TYPES[kind] : MEDIA_TYPES.all
    const params = new URLSearchParams({
      q: `${match} AND mediatype:(${types.join(' OR ')})${kind === 'game' ? ` AND ${GAMES}` : ''} AND format:"Archive BitTorrent" AND NOT access-restricted-item:true`,
      rows: String(ROWS),
      page: '1',
      output: 'json'
    })
    for (const field of ['identifier', 'title', 'year', 'mediatype', 'item_size', 'downloads']) params.append('fl[]', field)
    params.append('sort[]', 'downloads desc')
    const { body } = await this._get(`${SITE}/advancedsearch.php?${params}`, MAX_RESULTS_BYTES)
    let docs
    try {
      docs = JSON.parse(body.toString('utf8')).response.docs
    } catch {}
    if (!Array.isArray(docs)) throw new InputError('The Internet Archive sent an answer we couldn’t read.', 502)
    return docs.filter(d => isItemId(d?.identifier)).slice(0, ROWS).map(d => ({
      id: d.identifier,
      title: displayName([d.title].flat()[0], d.identifier),
      year: /^\d{4}$/.test(String(d.year)) ? Number(d.year) : null,
      kind: kind === 'game' ? 'game' : Object.hasOwn(KIND_OF, d.mediatype) ? KIND_OF[d.mediatype] : 'other',
      size: count(d.item_size),
      downloads: count(d.downloads)
    }))
  }

  async torrent (id) {
    if (!isItemId(id)) throw new InputError('No such item.', 404)
    const { body } = await this._get(`${SITE}/download/${id}/${id}_archive.torrent`, MAX_TORRENT_BYTES)
    return new Uint8Array(body)
  }

  /** The picture for a result. The type is decided by its first bytes, not by what it claims. */
  async cover (id) {
    if (!isItemId(id)) throw new InputError('No such item.', 404)
    const { body } = await this._get(`${SITE}/services/img/${id}`, MAX_COVER_BYTES)
    const type = imageType(body)
    if (!type) throw new InputError('No picture.', 404)
    return { body, type }
  }
}

/** Exact titles first, then the rest by popularity. */
export function exactFirst (results, words) {
  const wanted = words.join(' ')
  const bare = w => w.replace(/^(the|a|an) /, '')
  const distance = r => {
    // The year isn't part of the title: "Metropolis (1927)" is exactly "metropolis".
    const title = searchWords(r.title).filter((w, i) => i === 0 || !/^(18|19|20)\d\d$/.test(w) || words.includes(w)).join(' ')
    if (title === wanted) return 0
    return bare(title) === bare(wanted) ? 1 : 2
  }
  // sort() is stable, so equally close results keep their order.
  return results.map(r => [distance(r), r]).sort((a, b) => a[0] - b[0]).map(([, r]) => r)
}

function count (value) {
  const n = Number(value)
  return Number.isFinite(n) && n > 0 ? Math.floor(n) : 0
}

function imageType (b) {
  if (b.length > 3 && b[0] === 0xff && b[1] === 0xd8 && b[2] === 0xff) return 'image/jpeg'
  if (b.length > 8 && b.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]))) return 'image/png'
  if (b.length > 6 && /^GIF8[79]a$/.test(b.subarray(0, 6).toString('latin1'))) return 'image/gif'
  return null
}
