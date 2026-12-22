// ElectroMagnet web app. No frameworks, no third-party code.
// Rule for this file: text that came from a torrent (names, file names, errors)
// is only ever put on the page with textContent, never as HTML.
'use strict'

;(() => {
  const $ = sel => document.querySelector(sel)
  const POLL_MS = 1000

  // Phones that never updated their web viewer still have one from 2019.
  if (!Element.prototype.replaceChildren) {
    Element.prototype.replaceChildren = function (...nodes) {
      this.textContent = ''
      this.append(...nodes)
    }
  }

  // True inside the Android app, where the torrent engine runs on the phone itself.
  const onPhone = / ElectromagnetPhone$/.test(navigator.userAgent)

  // ---------- icons (static, trusted) ----------
  // Parts: s = stroked line, f = solid fill
  const ICONS = {
    settings: [['s', 'M4 8h9M19 8h1M4 16h1M11 16h9'], ['s', 'M16 5.6a2.4 2.4 0 1 1 0 4.8 2.4 2.4 0 0 1 0-4.8zM8 13.6a2.4 2.4 0 1 1 0 4.8 2.4 2.4 0 0 1 0-4.8z']],
    plus: [['s', 'M12 5v14M5 12h14']],
    search: [['s', 'M10.5 4a6.5 6.5 0 1 1 0 13 6.5 6.5 0 0 1 0-13zM15.5 15.5L20 20']],
    link: [['s', 'M10 14a4 4 0 0 0 5.7 0l3.3-3.3a4 4 0 0 0-5.7-5.7L12 6.3M14 10a4 4 0 0 0-5.7 0L5 13.3a4 4 0 0 0 5.7 5.7l1.3-1.3']],
    out: [['s', 'M14 5h5v5M19 5l-8 8M17 14v3.5A1.5 1.5 0 0 1 15.5 19h-9A1.5 1.5 0 0 1 5 17.5v-9A1.5 1.5 0 0 1 6.5 7H10']],
    check: [['s', 'M5 12.5l4.5 4.5L19 7.5']],
    close: [['s', 'M6.5 6.5l11 11M17.5 6.5l-11 11']],
    chevron: [['s', 'M9 5.5l6.5 6.5L9 18.5']],
    info: [['s', 'M12 3.5a8.5 8.5 0 1 1 0 17 8.5 8.5 0 0 1 0-17zM12 11v5'], ['f', 'M12 6.9a1.2 1.2 0 1 1 0 2.4 1.2 1.2 0 0 1 0-2.4z']],
    trash: [['s', 'M4.5 7h15M9.5 7V4.5h5V7M6.5 7l.8 12a1 1 0 0 0 1 1h7.4a1 1 0 0 0 1-1l.8-12M10.3 11v5M13.7 11v5']],
    save: [['s', 'M12 4v11M7.5 11l4.5 4.5 4.5-4.5M5 20h14']],
    retry: [['s', 'M19.5 12a7.5 7.5 0 1 1-2.2-5.3M19.5 4v4.5H15']],
    pause: [['f', 'M6 4h3.6a.9.9 0 0 1 .9.9v14.2a.9.9 0 0 1-.9.9H6a.9.9 0 0 1-.9-.9V4.9A.9.9 0 0 1 6 4zM14.4 4H18a.9.9 0 0 1 .9.9v14.2a.9.9 0 0 1-.9.9h-3.6a.9.9 0 0 1-.9-.9V4.9a.9.9 0 0 1 .9-.9z']],
    play: [['f', 'M7 4.6v14.8a1.2 1.2 0 0 0 1.8 1l12-7.4a1.2 1.2 0 0 0 0-2L8.8 3.6A1.2 1.2 0 0 0 7 4.6z']],
    video: [['f', 'M7 4.6v14.8a1.2 1.2 0 0 0 1.8 1l12-7.4a1.2 1.2 0 0 0 0-2L8.8 3.6A1.2 1.2 0 0 0 7 4.6z']],
    audio: [['s', 'M4 10v4M8 7v10M12 4v16M16 8v8M20 10.5v3']],
    image: [['s', 'M3.5 18.5l5.5-8 4 5.5 2.5-3 5 5.5z'], ['f', 'M17 4.5a2 2 0 1 1 0 4 2 2 0 0 1 0-4z']],
    book: [['s', 'M12 6.5C10 5 7 4.5 3.5 4.5v13.5c3.5 0 6.5.5 8.5 2 2-1.5 5-2 8.5-2V4.5C17 4.5 14 5 12 6.5zM12 6.5V20']],
    game: [['s', 'M7.5 7h9a5 5 0 0 1 4.9 6l-.7 3.3a2.6 2.6 0 0 1-4.6 1L14.3 15H9.7l-1.8 2.3a2.6 2.6 0 0 1-4.6-1L2.6 13a5 5 0 0 1 4.9-6zM8.5 9.5v3M7 11h3'], ['f', 'M15.5 9.9a1.1 1.1 0 1 1 0 2.2 1.1 1.1 0 0 1 0-2.2z']],
    disc: [['s', 'M12 3.5a8.5 8.5 0 1 1 0 17 8.5 8.5 0 0 1 0-17z'], ['f', 'M12 9.7a2.3 2.3 0 1 1 0 4.6 2.3 2.3 0 0 1 0-4.6z']],
    waiting: [['s', 'M12 4.5v15M5.5 13l6.5 6.5 6.5-6.5']],
    other: [['s', 'M3.5 18V6.5h6l2.5 3h8.5V18a1 1 0 0 1-1 1h-15a1 1 0 0 1-1-1z']]
  }

  const SVG_NS = 'http://www.w3.org/2000/svg'
  function icon (name) {
    const svg = document.createElementNS(SVG_NS, 'svg')
    svg.setAttribute('viewBox', '0 0 24 24')
    svg.setAttribute('aria-hidden', 'true')
    svg.setAttribute('class', 'ic')
    for (const [kind, d] of ICONS[name]) {
      const p = document.createElementNS(SVG_NS, 'path')
      p.setAttribute('d', d)
      if (kind === 'f') { p.setAttribute('fill', 'currentColor'); p.setAttribute('stroke', 'none') }
      svg.appendChild(p)
    }
    return svg
  }
  document.querySelectorAll('[data-icon]').forEach(el => el.appendChild(icon(el.dataset.icon)))

  // ---------- tiny DOM helper ----------
  function h (tag, props, ...children) {
    const el = document.createElement(tag)
    for (const [k, v] of Object.entries(props || {})) {
      if (v == null || v === false) continue
      if (k === 'class') el.className = v
      else if (k === 'text') el.textContent = v
      else if (k.startsWith('on')) el.addEventListener(k.slice(2), v)
      else el.setAttribute(k, v === true ? '' : String(v))
    }
    for (const c of children) if (c != null) el.append(c)
    return el
  }

  // ---------- formatting ----------
  const UNITS = ['B', 'KB', 'MB', 'GB', 'TB', 'PB']
  function bytes (n) {
    if (!Number.isFinite(n) || n <= 0) return '0 B'
    const i = Math.min(UNITS.length - 1, Math.floor(Math.log(n) / Math.log(1024)))
    const v = n / 1024 ** i
    return `${v >= 100 || i === 0 ? Math.round(v) : v.toFixed(1).replace('.0', '')} ${UNITS[i]}`
  }
  const speed = n => `${bytes(n)}/s`
  // "312 MB of 4.3 GB": each amount in the unit that suits it.
  const amount = (have, all) => `${bytes(have)} of ${bytes(all)}`
  function eta (ms) {
    if (!ms) return ''
    const s = Math.round(ms / 1000)
    if (s < 60) return `${s}s left`
    const m = Math.round(s / 60)
    if (m < 60) return `${m} min left`
    const hrs = Math.floor(m / 60)
    if (hrs < 48) return `${hrs} h ${m % 60} min left`
    return `${Math.round(hrs / 24)} days left`
  }
  const pct = p => `${Math.floor((p || 0) * 100)}%`
  const count = (n, word) => `${n} ${word}${n === 1 ? '' : 's'}`

  // Torrent names are often written for machines: "Some.Film.1968.1080p-GRP".
  // Split that into a readable title and a few facts. The original name is
  // always shown in full under Details.
  const FACT = /\b(?:(2160p|1440p|1080p|720p|576p|480p|4K)|(S\d{1,2}E\d{1,3}|S\d{1,2})|((?:18|19|20)\d\d)|(?:blu-?ray|bdrip|brrip|web-?dl|web-?rip|web|hdtv|dvdrip|remux|x26[45]|h ?26[45]|hevc|av1))\b/gi
  function parseName (raw) {
    let name = String(raw).replace(/\.(mkv|mp4|m4v|avi|mov|webm|mp3|flac|m4b|iso|img|dmg|zip|pdf|epub)$/i, '')
    if (!/\s/.test(name)) {
      // Dots stand for spaces, except inside version numbers such as 26.04.
      name = name.replace(/_|(?<!\b\d{1,2})\.|\.(?!\d{1,2}\b)/g, ' ')
        .replace(/(?<=\S )(Of|The|And|A|An|In|To|On|For|From)(?= )/g, w => w.toLowerCase())
    }
    name = name.replace(/^\s*\[[^\]]*\]\s*/, '').trim()
    let cutAt = name.length
    const facts = []
    for (const m of name.matchAll(FACT)) {
      if (m.index === 0) continue // "1917" or "2012" is the title, not a fact
      cutAt = Math.min(cutAt, m.index)
      const fact = m[1] || (m[2] && m[2].toUpperCase()) || m[3]
      if (fact && !facts.includes(fact)) facts.push(fact)
    }
    const title = name.slice(0, cutAt).replace(/[\s([{\-–—_,.:]+$/, '').trim()
    return { title: title || String(raw), facts: facts.slice(0, 2) }
  }

  const MEDIA = {
    video: ['mp4', 'm4v', 'mov', 'webm'],
    audio: ['mp3', 'm4a', 'aac', 'flac', 'wav', 'ogg', 'opus'],
    image: ['jpg', 'jpeg', 'png', 'gif', 'webp']
  }
  function mediaKind (name) {
    const ext = String(name).split('.').pop().toLowerCase()
    for (const [kind, list] of Object.entries(MEDIA)) if (list.includes(ext)) return kind
    return null
  }

  // ---------- API ----------
  class ApiError extends Error {
    constructor (message, status) { super(message); this.status = status }
  }
  async function api (path, { method = 'GET', json, body, headers = {} } = {}) {
    const opts = { method, credentials: 'same-origin', headers: { ...headers } }
    if (method !== 'GET') opts.headers['X-Electromagnet'] = '1'
    if (json !== undefined) {
      opts.headers['Content-Type'] = 'application/json'
      opts.body = JSON.stringify(json)
    } else if (body !== undefined) {
      opts.body = body
    }
    let res
    try {
      res = await fetch(path, opts)
    } catch {
      throw new ApiError(onPhone ? 'Something went wrong. Close the app and open it again.' : 'Can’t reach your computer. Is ElectroMagnet still running?', 0)
    }
    let data = null
    try { data = await res.json() } catch {}
    if (res.status === 401 && path !== '/api/login') {
      showLogin()
      throw new ApiError('Please sign in.', 401)
    }
    if (!res.ok) throw new ApiError((data && data.error) || 'Something went wrong.', res.status)
    return data
  }

  // ---------- toasts ----------
  function toast (message, kind = '') {
    const el = h('div', { class: `toast ${kind}`, text: message })
    $('#toasts').append(el)
    setTimeout(() => {
      el.classList.add('out')
      setTimeout(() => el.remove(), 300)
    }, 3200)
  }

  // ---------- sheets ----------
  let openSheetEl = null
  let lastFocus = null
  function openSheet (id) {
    closeSheet(true)
    lastFocus = document.activeElement
    openSheetEl = document.getElementById(id)
    $('#scrim').hidden = false
    openSheetEl.hidden = false
    openSheetEl.style.transform = ''
    openSheetEl.scrollTop = 0
    document.body.classList.add('locked')
    const focusable = openSheetEl.querySelector('textarea, input:not(.sr-only), button:not([hidden]):not([data-close])')
    // Only the add sheet starts with typing; elsewhere don't pop up the keyboard.
    if (focusable && id === 'sheet-add') setTimeout(() => focusable.focus({ preventScroll: true }), 250)
  }
  function closeSheet (silent) {
    if (!openSheetEl) return
    openSheetEl.hidden = true
    if (openSheetEl.id === 'sheet-detail') detailHash = null
    // These two open from another sheet, so closing them goes back there.
    const back = !silent && { 'sheet-sources': 'sheet-add', 'sheet-licences': 'sheet-settings' }[openSheetEl.id]
    openSheetEl = null
    $('#scrim').hidden = true
    document.body.classList.remove('locked')
    if (back) openSheet(back)
    else if (!silent && lastFocus && lastFocus.focus) lastFocus.focus({ preventScroll: true })
  }
  $('#scrim').addEventListener('click', () => closeSheet())
  document.addEventListener('keydown', e => {
    if (e.key !== 'Escape') return
    if (!$('#viewer').hidden) closeViewer()
    else closeSheet()
  })
  document.querySelectorAll('[data-close]').forEach(b => b.addEventListener('click', () => closeSheet()))

  // Swipe a sheet down to close it.
  document.querySelectorAll('.sheet').forEach(sheet => {
    let startY = null
    let dy = 0
    sheet.addEventListener('touchstart', e => {
      startY = sheet.scrollTop <= 0 ? e.touches[0].clientY : null
      dy = 0
    }, { passive: true })
    sheet.addEventListener('touchmove', e => {
      if (startY === null) return
      dy = e.touches[0].clientY - startY
      if (dy > 0) sheet.style.transform = `translateY(${dy}px)`
    }, { passive: true })
    sheet.addEventListener('touchend', () => {
      if (startY === null) return
      if (dy > 110) closeSheet()
      else sheet.style.transform = ''
      startY = null
    })
  })

  // ---------- sign in ----------
  function showLogin () {
    stopPolling()
    closeSheet(true)
    $('#app').hidden = true
    $('#login').hidden = false
  }
  async function showApp () {
    $('#login').hidden = true
    $('#app').hidden = false
    startPolling()
    showOffered()
  }
  async function signIn (secret) {
    const err = $('#login-error')
    err.textContent = ''
    try {
      await api('/api/login', { method: 'POST', json: { secret } })
      $('#login-secret').value = ''
      await showApp()
      if (!onPhone) toast('Signed in', 'ok')
    } catch (e) {
      err.textContent = e.message
      $('#login').hidden = false
    }
  }
  $('#login-form').addEventListener('submit', e => {
    e.preventDefault()
    signIn($('#login-secret').value)
  })

  // ---------- artwork ----------
  const KINDS = ['video', 'audio', 'image', 'book', 'game', 'disc', 'other']
  const coverUrl = t => `/api/torrents/${t.infoHash}/files/${t.cover}`
  function buildCover () {
    const el = h('div', { class: 'cover', 'aria-hidden': 'true' })
    el._key = null
    return el
  }
  function updateCover (el, t) {
    const kind = !t.fileCount ? 'waiting' : KINDS.includes(t.kind) ? t.kind : 'other'
    const key = `${t.infoHash}|${kind}`
    if (el._key !== key) {
      el._key = key
      el._pictured = false
      el.className = `cover c${parseInt(t.infoHash.slice(0, 6), 16) % 6}`
      el.replaceChildren(icon(kind))
    }
    if (t.cover !== null && t.cover !== undefined && !el._pictured) {
      el._pictured = true
      const img = h('img', { alt: '', decoding: 'async' })
      img.addEventListener('error', () => img.remove())
      img.src = coverUrl(t)
      el.append(img)
    }
  }

  // ---------- list ----------
  let torrents = []
  const isRunning = t => t.status === 'downloading' || t.status === 'seeding' || t.status === 'metadata'
  const isReady = t => t.status === 'seeding' || (t.status === 'paused' && t.progress >= 1)
  const isBlocked = t => t.status === 'error' && /^Blocked/.test(t.error || '')

  function svgEl (tag, attrs) {
    const el = document.createElementNS(SVG_NS, tag)
    for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v)
    return el
  }

  // Progress as a run of blocks, echoing the piece map on the detail screen.
  const BLOCKS = 32
  function buildStrip () {
    const svg = svgEl('svg', { class: 'strip', viewBox: `0 0 ${BLOCKS * 7 - 2} 9`, preserveAspectRatio: 'none', 'aria-hidden': 'true' })
    svg.append(svgEl('path', { class: 'strip-rest' }), svgEl('path', { class: 'strip-have' }))
    return svg
  }
  function updateStrip (svg, t) {
    const filled = t.progress > 0 ? Math.max(1, Math.floor(t.progress * BLOCKS)) : 0
    if (svg._filled === filled) return
    svg._filled = filled
    const blocks = (from, to) => Array.from({ length: to - from }, (_, i) => `M${(from + i) * 7} 0h5v9h-5z`).join('')
    svg.children[0].setAttribute('d', blocks(filled, BLOCKS))
    svg.children[1].setAttribute('d', blocks(0, filled))
  }

  function buildRow () {
    const refs = {
      cover: buildCover(),
      title: h('div', { class: 'row-title' }),
      sub: h('div', { class: 'row-sub' }),
      strip: buildStrip(),
      note: h('div', { class: 'row-note' })
    }
    refs.toggle = h('button', { class: 'row-toggle', type: 'button', onclick: () => togglePause(refs.t) }, h('span'))
    refs.el = h('li', { class: 'row' },
      h('button', { class: 'row-main', type: 'button', onclick: () => openDetail(refs.t) },
        refs.cover, h('span', { class: 'row-text' }, refs.title, refs.sub, refs.strip, refs.note)),
      refs.toggle)
    onHold(refs.el, () => openMenu(refs.t))
    return refs
  }

  // Lifting the finger after a hold isn't a tap, wherever it ends up.
  let afterHold = false
  for (const type of ['pointerdown', 'keydown']) document.addEventListener(type, () => { afterHold = false }, true)
  document.addEventListener('click', e => {
    if (!afterHold || e.detail === 0) return // 0: pressed with the keyboard
    afterHold = false
    e.preventDefault()
    e.stopPropagation()
  }, true)

  /** Calls `act` when `el` is held, right-clicked, or opened with the keyboard's menu key. */
  function onHold (el, act) {
    const HOLD_MS = 420
    const SLACK = 10 // a finger is never perfectly still
    let timer = null
    let from = null
    const cancel = () => {
      clearTimeout(timer)
      timer = null
      el.classList.remove('is-held')
    }
    const open = () => {
      cancel()
      if (afterHold) return // Android reports the same hold a second time as a right-click
      afterHold = true
      if (navigator.vibrate) navigator.vibrate(12)
      act()
    }
    el.addEventListener('pointerdown', e => {
      cancel()
      if (!e.isPrimary || e.button !== 0) return
      from = [e.clientX, e.clientY]
      timer = setTimeout(open, HOLD_MS)
      el.classList.add('is-held')
    })
    el.addEventListener('pointermove', e => {
      if (timer && Math.hypot(e.clientX - from[0], e.clientY - from[1]) > SLACK) cancel()
    })
    for (const type of ['pointerup', 'pointercancel', 'pointerleave']) el.addEventListener(type, cancel)
    el.addEventListener('contextmenu', e => {
      e.preventDefault()
      open()
    })
  }

  // Connected right now, out of as many as the trackers know about.
  const part = (n, known, word) => known > n ? `${n}/${known.toLocaleString()} ${word}s` : count(n, word)
  // The list only has room for the seeds. The details say the rest.
  const swarm = t => t.seedsKnown || t.seeds ? part(t.seeds, t.seedsKnown, 'seed') : t.peers || t.leechersKnown ? part(t.peers, t.leechersKnown, 'peer') : 'no peers'
  const ratio = t => t.ratio == null ? null : `ratio ${t.ratio.toFixed(2)}`
  const join = (...parts) => parts.filter(Boolean).join(' · ')

  function rowText (t) {
    switch (t.status) {
      case 'error': return [t.error || 'Something went wrong', '']
      case 'metadata': return ['Fetching metadata', t.peers ? `From ${count(t.peers, 'peer')}` : 'Looking for peers']
      case 'paused': return [isReady(t) ? `Complete · ${bytes(t.length)}` : '', isReady(t) ? '' : `${pct(t.progress)} · ${amount(t.downloaded, t.length)}`]
      case 'seeding': return [join(`↑ ${speed(t.uploadSpeed)}`, ratio(t)), join(bytes(t.length), t.peers || t.leechersKnown ? part(t.peers, t.leechersKnown, 'peer') : 'no peers right now')]
      default: return [join(pct(t.progress), `↓ ${speed(t.downloadSpeed)}`, eta(t.eta)), join(amount(t.downloaded, t.length), swarm(t))]
    }
  }

  function updateRow (refs, t) {
    refs.t = t
    const { title } = parseName(t.name)
    const [sub, note] = rowText(t)
    refs.el.className = `row s-${t.status}`
    refs.title.textContent = title
    refs.sub.textContent = sub
    refs.note.textContent = note
    refs.sub.hidden = !sub
    refs.note.hidden = !note
    refs.strip.style.display = t.status === 'downloading' || (t.status === 'paused' && !isReady(t)) ? '' : 'none'
    updateStrip(refs.strip, t)
    updateCover(refs.cover, t)
    const glyph = isRunning(t) ? 'pause' : t.status === 'error' ? 'retry' : 'play'
    if (refs.glyphName !== glyph) {
      refs.glyphName = glyph
      refs.toggle.firstChild.replaceChildren(icon(glyph))
    }
    refs.toggle.setAttribute('aria-label', `${isRunning(t) ? 'Pause' : 'Resume'} ${title}`)
    refs.toggle.hidden = isBlocked(t)
  }

  // Keeps existing elements in place so taps, images and animations survive a refresh.
  function keyedList (list, build, update) {
    const items = new Map()
    return wanted => {
      const seen = new Set()
      wanted.forEach((t, i) => {
        seen.add(t.infoHash)
        let refs = items.get(t.infoHash)
        if (!refs) items.set(t.infoHash, refs = build())
        update(refs, t)
        if (list.children[i] !== refs.el) list.insertBefore(refs.el, list.children[i] || null)
      })
      for (const [hash, refs] of items) {
        if (!seen.has(hash)) { refs.el.remove(); items.delete(hash) }
      }
    }
  }
  const SECTIONS = [
    ['#downloading', t => t.status === 'downloading' || t.status === 'metadata' || t.status === 'error'],
    ['#seeding', t => t.status === 'seeding'],
    ['#paused', t => t.status === 'paused']
  ].map(([sel, belongs]) => ({ list: $(sel), belongs, render: keyedList($(sel), buildRow, updateRow) }))

  function renderList () {
    for (const { list, belongs, render } of SECTIONS) {
      const wanted = torrents.filter(belongs).sort((a, b) => (a.status === 'metadata') - (b.status === 'metadata'))
      render(wanted)
      list.parentElement.hidden = wanted.length === 0
    }
  }

  // ---------- hero ----------
  function renderHero (stats) {
    const loading = torrents.filter(t => t.status === 'downloading')
    const waiting = torrents.filter(t => t.status === 'metadata').length
    const seeding = torrents.filter(t => t.status === 'seeding').length
    const peers = torrents.reduce((sum, t) => sum + t.peers, 0)
    const up = `↑ ${speed(stats.uploadSpeed)}`
    let label = ''
    let number, unit, sub
    if (loading.length) {
      ;[number, unit] = speed(stats.downloadSpeed).split(' ')
      const left = loading.reduce((sum, t) => sum + t.length * (1 - t.progress), 0)
      label = stats.downloadSpeed > 1024 ? `Done in ${eta(left / stats.downloadSpeed * 1000).replace(' left', '')}` : 'Waiting for peers'
      sub = join(up, count(peers, 'peer'))
    } else if (waiting) {
      [number, sub] = ['Finding peers', 'Fetching metadata. This can take a minute.']
    } else if (seeding) {
      [number, sub] = ['Seeding', join(up, count(peers, 'peer'))]
    } else if (torrents.length) {
      [number, sub] = ['Paused', `${count(torrents.length, 'torrent')} stopped`]
    } else {
      [number, sub] = ['No torrents', 'Add a magnet link or a .torrent file to start.']
    }
    $('#hero').classList.toggle('is-calm', !loading.length)
    $('#hero-label').textContent = label
    $('#hero-arrow').toggleAttribute('hidden', !loading.length)
    $('#hero-number').textContent = number
    $('#hero-unit').textContent = unit || ''
    $('#hero-sub').textContent = sub
    if (loading.length) drawGraph(stats.history || [])
  }

  function drawGraph (history) {
    const width = $('#graph').clientWidth
    const height = 88
    const top = Math.max(1, ...history)
    const step = width / (history.length - 1)
    const line = history.map((v, i) => `${i ? 'L' : 'M'}${(i * step).toFixed(1)} ${(height - 2 - v / top * (height - 6)).toFixed(1)}`).join('')
    $('#graph-line').setAttribute('d', line)
    $('#graph-area').setAttribute('d', `${line}L${width} ${height}L0 ${height}z`)
  }

  // ---------- polling ----------
  let pollTimer = null
  let polling = false
  let offlineShown = false
  async function refresh () {
    try {
      const data = await api('/api/torrents')
      torrents = data.torrents
      renderHero(data.stats)
      renderList()
      if (detailHash) await refreshDetail()
      offlineShown = false
    } catch (e) {
      if (e.status === 0 && !offlineShown) {
        offlineShown = true
        toast(e.message, 'err')
      }
    }
  }
  function startPolling () {
    polling = true
    clearTimeout(pollTimer)
    const tick = async () => {
      if (!polling) return
      if (!document.hidden) await refresh()
      if (polling) pollTimer = setTimeout(tick, POLL_MS)
    }
    tick()
  }
  function stopPolling () {
    polling = false
    clearTimeout(pollTimer)
  }
  document.addEventListener('visibilitychange', () => { if (!document.hidden && polling) refresh() })

  // ---------- actions ----------
  async function togglePause (t) {
    const running = isRunning(t)
    try {
      await api(`/api/torrents/${t.infoHash}/${running ? 'pause' : 'resume'}`, { method: 'POST' })
      await refresh()
    } catch (e) {
      if (e.status !== 401) toast(e.message, 'err')
    }
  }

  // ---------- add and search ----------
  // One box: a magnet link is added, anything else is a search.
  const fileInput = $('#add-file')
  const addInput = $('#add-magnet')
  const isMagnet = text => /^magnet:/i.test(text.trim())
  let kind = 'all'
  let searchTimer = null
  let searchRun = 0
  let shownSearch = ''

  function updateAdd () {
    const file = fileInput.files[0]
    const text = addInput.value.trim()
    const ready = Boolean(file) || isMagnet(text)
    $('#add-file-label').textContent = file ? file.name : 'Choose a .torrent file'
    $('#file-pick').classList.toggle('has-file', Boolean(file))
    $('#file-pick').hidden = !file && text !== ''
    $('#open-sources').hidden = ready || text !== ''
    $('#add-submit').hidden = !ready
    $('#kinds').hidden = ready
    $('#search-note').hidden = ready
    $('#results').hidden = ready
    clearTimeout(searchTimer)
    if (!ready && text.length >= 3) searchTimer = setTimeout(search, 500)
    if (!text) clearResults()
  }
  function clearResults () {
    searchRun++
    shownSearch = ''
    $('#results').replaceChildren()
    $('#search-note').textContent = 'Search free films, music, books and software from the Internet Archive.'
  }

  async function search () {
    clearTimeout(searchTimer)
    const text = addInput.value.trim()
    if (!text || isMagnet(text) || shownSearch === `${kind} ${text}`) return
    shownSearch = `${kind} ${text}`
    const run = ++searchRun
    const note = $('#search-note')
    $('#add-error').textContent = ''
    $('#results').classList.add('is-loading')
    note.textContent = 'Searching…'
    try {
      const { results } = await api(`/api/search?${new URLSearchParams({ q: text, kind })}`)
      if (run !== searchRun) return
      $('#results').replaceChildren(...results.map(resultRow))
      note.textContent = results.length ? results.some(r => r.source) ? 'From the Internet Archive and your sources' : 'From the Internet Archive' : 'Nothing found. Try fewer or different words.'
    } catch (e) {
      if (run !== searchRun) return
      shownSearch = ''
      $('#results').replaceChildren()
      note.textContent = e.status === 401 ? '' : e.message
    } finally {
      if (run === searchRun) $('#results').classList.remove('is-loading')
    }
  }

  const compact = n => n >= 1e6 ? `${(n / 1e6).toFixed(1).replace('.0', '')}M` : n >= 1e3 ? `${Math.round(n / 1e3)}K` : String(n)
  const resultCoverUrl = r => `/api/search/cover?${new URLSearchParams({ id: r.id })}`
  function resultRow (r) {
    const type = KINDS.includes(r.kind) ? r.kind : 'other'
    const cover = h('div', { class: 'cover c4', 'aria-hidden': 'true' }, icon(type))
    const img = h('img', { alt: '', loading: 'lazy', decoding: 'async' })
    img.addEventListener('error', () => img.remove())
    if (!r.source) {
      img.src = resultCoverUrl(r)
      cover.append(img)
    }
    const button = h('button', { class: 'row-toggle result-add', type: 'button', 'aria-label': `Download ${r.title}` }, h('span', {}, icon('plus')))
    button.addEventListener('click', async () => {
      button.disabled = true
      try {
        const added = await api('/api/search', { method: 'POST', json: { id: r.id, title: r.title, source: r.source } })
        toast(`Added ${parseName(added.name).title}`)
        refresh()
      } catch (e) {
        if (e.status !== 409) { // 409: already in the list, so show it as added
          button.disabled = false
          if (e.status !== 401) toast(e.message, 'err')
          return
        }
        toast(e.message)
      }
      button.firstChild.replaceChildren(icon('check'))
      button.setAttribute('aria-label', `${r.title} added`)
    })
    return h('li', { class: 'row' },
      h('div', { class: 'row-main' }, cover,
        h('div', { class: 'row-text' },
          h('div', { class: 'row-title', text: r.title }),
          h('div', { class: 'row-note', text: join(r.sourceName, r.year, r.size ? bytes(r.size) : null, r.downloads ? `${compact(r.downloads)} downloads` : null) }))),
      button)
  }

  // ---------- sources ----------
  function sourceRow (name, note, onRemove) {
    return h('li', { class: 'file' },
      h('div', { class: 'file-info' }, h('div', { class: 'file-name', text: name }), h('div', { class: 'file-meta', text: note })),
      onRemove && h('button', { class: 'file-button', type: 'button', 'aria-label': `Remove ${name}`, onclick: onRemove }, icon('close')))
  }
  async function showSources () {
    try {
      const { sources } = await api('/api/sources')
      $('#source-list').replaceChildren(
        sourceRow('Internet Archive', 'Built in'),
        ...sources.map(s => sourceRow(s.name, s.host, async () => {
          try {
            await api(`/api/sources/${s.id}`, { method: 'DELETE' })
            shownSearch = ''
          } catch (e) {
            if (e.status !== 401) toast(e.message, 'err')
          }
          showSources()
        })))
    } catch (e) {
      if (e.status !== 401) toast(e.message, 'err')
    }
  }
  $('#open-sources').addEventListener('click', () => {
    $('#source-error').textContent = ''
    openSheet('sheet-sources')
    showSources()
  })
  $('#source-form').addEventListener('submit', async e => {
    e.preventDefault()
    const button = $('#source-submit')
    const error = $('#source-error')
    error.textContent = ''
    button.disabled = true
    button.textContent = 'Checking…'
    try {
      const added = await api('/api/sources', { method: 'POST', json: { url: $('#source-url').value } })
      $('#source-form').reset()
      shownSearch = ''
      toast(`Added ${added.name}`)
      showSources()
    } catch (e2) {
      if (e2.status !== 401) error.textContent = e2.message
    } finally {
      button.disabled = false
      button.textContent = 'Add source'
    }
  })

  $('#kinds').addEventListener('click', e => {
    const chosen = e.target.closest('[data-kind]')
    if (!chosen) return
    kind = chosen.dataset.kind
    for (const b of $('#kinds').children) b.setAttribute('aria-pressed', String(b === chosen))
    search()
  })
  addInput.addEventListener('input', updateAdd)
  fileInput.addEventListener('change', updateAdd)

  // Something to add that came from outside the page. It waits for sign-in.
  let offered = null
  function offerAdd (item) {
    offered = item
    if (!$('#app').hidden) showOffered()
  }
  function showOffered () {
    if (!offered) return
    const { magnet, file } = offered
    offered = null
    $('#add-form').reset()
    if (magnet) addInput.value = magnet
    if (file) {
      const picked = new DataTransfer()
      picked.items.add(file)
      fileInput.files = picked.files
    }
    updateAdd()
    $('#add-error').textContent = ''
    openSheet('sheet-add')
  }
  $('#open-add').addEventListener('click', () => {
    $('#add-error').textContent = ''
    openSheet('sheet-add')
  })
  const pasteBtn = $('#paste-magnet')
  if (window.isSecureContext && navigator.clipboard && navigator.clipboard.readText) {
    pasteBtn.hidden = false
    pasteBtn.addEventListener('click', async () => {
      try { addInput.value = (await navigator.clipboard.readText()).trim() } catch {}
      updateAdd()
    })
  }
  $('#add-form').addEventListener('submit', async e => {
    e.preventDefault()
    const err = $('#add-error')
    const submit = $('#add-submit')
    err.textContent = ''
    const file = fileInput.files[0]
    const magnet = addInput.value.trim()
    if (!file && !isMagnet(magnet)) {
      addInput.blur() // puts the keyboard away so the results are visible
      return search()
    }
    submit.disabled = true
    try {
      let added
      if (file) {
        if (file.size > 10 * 1024 * 1024) throw new Error('That .torrent file is too large.')
        added = await api('/api/torrents', {
          method: 'POST',
          body: await file.arrayBuffer(),
          headers: { 'Content-Type': 'application/x-bittorrent' }
        })
      } else {
        added = await api('/api/torrents', { method: 'POST', json: { magnet } })
      }
      $('#add-form').reset()
      updateAdd()
      closeSheet()
      toast(`Added ${parseName(added.name).title}`, 'ok')
      refresh()
    } catch (e2) {
      if (e2.status !== 401) err.textContent = e2.message
    } finally {
      submit.disabled = false
    }
  })

  // ---------- detail ----------
  let detailHash = null
  let detail = null
  const detailCover = buildCover()
  $('#detail-cover').append(detailCover)

  function openDetail (t) {
    detailHash = t.infoHash
    detail = null
    $('#detail-files').replaceChildren()
    renderedFilesFor = null
    openSheet('sheet-detail')
    renderDetail({ ...t, files: [] })
    refreshDetail()
  }

  async function refreshDetail () {
    const hash = detailHash
    if (!hash) return
    try {
      const d = await api(`/api/torrents/${hash}`)
      if (detailHash !== hash) return
      detail = d
      renderDetail(d)
    } catch (e) {
      if (e.status === 404) {
        closeSheet()
        toast('That torrent is gone.')
      }
    }
  }

  let renderedFilesFor = null
  function renderDetail (d) {
    const { title, facts } = parseName(d.name)
    const files = d.files || []
    const done = isReady(d)
    updateCover(detailCover, d)
    $('#detail-name').textContent = title
    $('#detail-meta').textContent = [...facts, d.length ? bytes(d.length) : null, d.fileCount > 1 ? count(d.fileCount, 'file') : null].filter(Boolean).join(' · ')

    const errBox = $('#detail-error')
    errBox.hidden = !d.error
    errBox.textContent = d.error || ''

    $('#detail-progress').hidden = done || d.status === 'metadata'
    $('#detail-percent').textContent = pct(d.progress)
    $('#detail-amount').textContent = amount(d.downloaded, d.length)
    $('#detail-left').textContent = d.status === 'paused' ? 'Paused' : eta(d.eta)
    updatePieces(d)
    $('#detail-piece-note').textContent = d.pieceCount
      ? `${Math.floor(d.progress * d.pieceCount).toLocaleString()} of ${d.pieceCount.toLocaleString()} pieces, ${bytes(d.pieceLength)} each`
      : ''

    const figures = [
      ['Seeds connected', d.seeds, d.seedsKnown], ['Peers connected', d.peers - d.seeds, d.leechersKnown],
      ['Down', speed(d.downloadSpeed)], ['Up', speed(d.uploadSpeed)]
    ]
    $('#detail-swarm').replaceChildren(...figures.map(([k, v, known]) =>
      h('div', {}, h('dt', { text: k }), h('dd', { text: String(v) }, known > v ? h('small', { text: ` of ${known.toLocaleString()}` }) : null))))

    // One main button: open it if it can be opened, otherwise control it.
    const main = mainFile(d)
    const open = $('#detail-open')
    open.hidden = !(d.status === 'seeding' && main)
    if (!open.hidden) setButton(open, 'play', main.kind === 'image' ? 'View' : 'Play')
    const toggle = $('#detail-toggle')
    toggle.className = isRunning(d) ? 'secondary' : 'primary'
    if (d.status === 'seeding') setButton(toggle, 'pause', 'Stop seeding')
    else if (isRunning(d)) setButton(toggle, 'pause', 'Pause')
    else setButton(toggle, d.status === 'error' ? 'retry' : 'play', d.status === 'error' ? 'Try again' : 'Resume')
    toggle.hidden = isBlocked(d)

    const info = [
      ['Added', new Date(d.addedAt).toLocaleDateString(undefined, { day: 'numeric', month: 'long' })],
      ['Uploaded', join(bytes(d.uploaded), ratio(d))],
      ['Info hash', d.infoHash],
      ['Original name', d.torrentName || d.name]
    ]
    $('#detail-info').replaceChildren(...info.map(([k, v]) => h('div', {}, h('dt', { text: k }), h('dd', { text: v }))))

    const list = $('#detail-files')
    $('#files-title').hidden = files.length === 0
    if (files.length === 0) {
      list.replaceChildren()
      renderedFilesFor = null
      return
    }
    const canOpen = isRunning(d) && d.status !== 'metadata'
    const key = `${d.infoHash}:${files.length}:${canOpen}`
    const LIMIT = 400
    if (renderedFilesFor !== key) {
      renderedFilesFor = key
      // Multi-file torrents put everything in a folder named after the
      // torrent; hide that shared prefix so the file names stand out.
      const prefix = files.length > 1 && files.every(f => f.path.startsWith(files[0].path.split('/')[0] + '/'))
        ? files[0].path.split('/')[0].length + 1
        : 0
      const rows = files.slice(0, LIMIT).map(f => fileRow(d, f, canOpen, f.path.slice(prefix)))
      if (files.length > LIMIT) rows.push(h('li', { class: 'file soft', text: `And ${count(files.length - LIMIT, 'more file')}` }))
      list.replaceChildren(...rows)
    }
    files.slice(0, LIMIT).forEach((f, i) => {
      const row = list.children[i]
      if (!row || !row._meta) return
      const complete = f.progress >= 1
      row.classList.toggle('is-waiting', !complete)
      row._meta.textContent = f.progress == null || complete ? bytes(f.length) : amount(f.progress * f.length, f.length)
    })
  }

  // Each square is a slice of the torrent; the more of it has arrived, the
  // stronger the colour. Without live data it falls back to plain progress.
  const CELLS = 336
  function updatePieces (d) {
    const box = $('#detail-pieces')
    const map = d.pieces || '9'.repeat(Math.round(d.progress * CELLS)).padEnd(CELLS, '0')
    while (box.children.length < map.length) box.append(h('i'))
    while (box.children.length > map.length) box.lastChild.remove()
    for (let i = 0; i < map.length; i++) {
      const cell = map[i] === '0' ? '' : `p${map[i]}`
      if (box.children[i].className !== cell) box.children[i].className = cell
    }
  }

  /** The file "Play" should open: the biggest one this phone can show. */
  function mainFile (d) {
    let best = null
    for (const f of d.files || []) {
      const kind = mediaKind(f.name)
      if (kind && (!best || f.length > best.length)) best = { ...f, kind }
    }
    return best
  }

  function setButton (el, iconName, label) {
    if (el._label === label) return
    el._label = label
    el.replaceChildren(icon(iconName), label)
  }

  const fileUrl = (d, f) => `/api/torrents/${d.infoHash}/files/${f.index}`
  function fileRow (d, f, canOpen, shownPath) {
    const meta = h('div', { class: 'file-meta' })
    const li = h('li', { class: 'file' },
      h('div', { class: 'file-info' }, h('div', { class: 'file-name', text: shownPath || f.name }), meta))
    li._meta = meta
    if (canOpen) {
      const kind = mediaKind(f.name)
      if (kind) {
        li.append(h('button', {
          class: 'file-button',
          type: 'button',
          'aria-label': `Open ${f.name}`,
          onclick: () => openViewer(kind, fileUrl(d, f), f.name)
        }, icon(kind === 'image' ? 'image' : 'play')))
      }
      // On the phone the file is already in Downloads, so offer other apps instead of a copy.
      li.append(onPhone
        ? h('a', { class: 'file-button', href: outside(d, f), 'aria-label': `Open ${f.name} in another app` }, icon('out'))
        : h('a', { class: 'file-button', href: `${fileUrl(d, f)}?download=1`, download: '', 'aria-label': `Save ${f.name}` }, icon('save')))
    }
    return li
  }

  $('#detail-open').addEventListener('click', () => {
    const f = detail && mainFile(detail)
    if (f) openViewer(f.kind, fileUrl(detail, f), f.name)
  })
  $('#detail-toggle').addEventListener('click', async () => {
    if (detail) await togglePause(detail)
  })

  async function copyText (text) {
    try {
      if (window.isSecureContext && navigator.clipboard) {
        await navigator.clipboard.writeText(text)
        return true
      }
    } catch {}
    const ta = h('textarea', { readonly: true, class: 'sr-only' })
    ta.value = text
    document.body.append(ta)
    ta.select()
    ta.setSelectionRange(0, text.length)
    let ok = false
    try { ok = document.execCommand('copy') } catch {}
    ta.remove()
    return ok
  }
  $('#detail-copy').addEventListener('click', async () => {
    if (!detail || !detail.magnet) return
    toast(await copyText(detail.magnet) ? 'Magnet link copied' : 'Could not copy on this device', 'ok')
  })

  // ---------- menu of one torrent ----------
  const menuCover = buildCover()
  $('#menu-cover').append(menuCover)
  setButton($('#menu-out'), 'out', 'Open in another app')
  setButton($('#menu-detail'), 'info', 'Details')
  setButton($('#menu-copy'), 'link', 'Copy magnet link')
  setButton($('#menu-remove'), 'close', 'Remove from the list')
  let menuFor = null
  let menuDetail = null // what the list doesn't say: the files and the magnet link

  function openMenu (t) {
    menuFor = t
    const { title, facts } = parseName(t.name)
    updateCover(menuCover, t)
    $('#menu-name').textContent = title
    const state = t.status === 'seeding' || isReady(t) ? 'Complete' : t.status === 'metadata' ? 'Fetching metadata' : t.status === 'error' ? 'Stopped' : pct(t.progress)
    $('#menu-meta').textContent = join(state, ...facts, t.length ? bytes(t.length) : null)
    $('#menu-play').hidden = !(t.status === 'seeding' && ['video', 'audio', 'image'].includes(t.kind))
    setButton($('#menu-play'), 'play', t.kind === 'image' ? 'View' : 'Play')
    $('#menu-out').hidden = !(onPhone && t.status === 'seeding')
    $('#menu-out').href = '#'
    const toggle = $('#menu-toggle')
    toggle.hidden = isBlocked(t)
    if (t.status === 'seeding') setButton(toggle, 'pause', 'Stop seeding')
    else if (isRunning(t)) setButton(toggle, 'pause', 'Pause')
    else setButton(toggle, t.status === 'error' ? 'retry' : 'play', t.status === 'error' ? 'Try again' : isReady(t) ? 'Seed again' : 'Resume')
    armDelete(false)
    openSheet('sheet-menu')
    menuDetail = api(`/api/torrents/${t.infoHash}`).catch(() => null)
    menuDetail.then(d => {
      if (menuFor !== t) return
      const file = d && biggest(d.files)
      if (file) $('#menu-out').href = outside(d, file)
      else $('#menu-out').hidden = true
      if (!d || !mainFile(d)) $('#menu-play').hidden = true
    })
  }
  // The app reads this link itself: the chosen folder, if any, then the file.
  const outside = (d, f) => `electromagnet-file:${encodeURIComponent((d.folder ? d.folder + '\n' : '') + f.path)}`
  const biggest = files => files.reduce((best, f) => !best || f.length > best.length ? f : best, null)

  // Deleting files can't be undone, so it takes a second tap.
  let deleteArmed = false
  function armDelete (armed) {
    deleteArmed = armed
    setButton($('#menu-delete'), 'trash', armed ? 'Tap again to delete the files' : 'Remove and delete files')
  }

  $('#menu-play').addEventListener('click', async () => {
    const d = await menuDetail
    const f = d && mainFile(d)
    closeSheet()
    if (f) openViewer(f.kind, fileUrl(d, f), f.name)
  })
  $('#menu-out').addEventListener('click', () => setTimeout(closeSheet)) // after the link has been followed
  $('#menu-toggle').addEventListener('click', () => {
    closeSheet()
    togglePause(menuFor)
  })
  $('#menu-detail').addEventListener('click', () => openDetail(torrents.find(t => t.infoHash === menuFor.infoHash) || menuFor))
  $('#menu-copy').addEventListener('click', async () => {
    const d = await menuDetail
    const copied = d && d.magnet && await copyText(d.magnet)
    closeSheet()
    toast(copied ? 'Magnet link copied' : 'Could not copy the link', copied ? 'ok' : 'err')
  })
  $('#menu-remove').addEventListener('click', () => remove(menuFor, false))
  $('#menu-delete').addEventListener('click', () => deleteArmed ? remove(menuFor, true) : armDelete(true))

  // ---------- remove ----------
  let removeTarget = null
  $('#detail-remove').addEventListener('click', () => {
    if (!detail) return
    removeTarget = detail
    $('#remove-name').textContent = parseName(detail.name).title
    openSheet('sheet-remove')
  })
  async function remove (t, deleteFiles) {
    if (!t) return
    try {
      await api(`/api/torrents/${t.infoHash}${deleteFiles ? '?deleteFiles=1' : ''}`, { method: 'DELETE' })
      closeSheet()
      toast(deleteFiles ? 'Removed and files deleted' : `Removed. Your files are still ${onPhone ? 'on your phone' : 'on your computer'}.`, 'ok')
      refresh()
    } catch (e) {
      if (e.status !== 401) toast(e.message, 'err')
    }
  }
  $('#remove-keep').addEventListener('click', () => remove(removeTarget, false))
  $('#remove-delete').addEventListener('click', () => remove(removeTarget, true))

  // ---------- viewer ----------
  function openViewer (kind, url, name) {
    const body = $('#viewer-body')
    let el
    if (kind === 'video') el = h('video', { src: url, controls: true, playsinline: true, autoplay: true, preload: 'metadata' })
    else if (kind === 'audio') el = h('audio', { src: url, controls: true, autoplay: true })
    else el = h('img', { src: url, alt: name })
    body.replaceChildren(el, h('p', { text: name }))
    $('#viewer').hidden = false
  }
  function closeViewer () {
    const body = $('#viewer-body')
    body.querySelectorAll('video, audio').forEach(m => { m.pause(); m.removeAttribute('src'); m.load() })
    body.replaceChildren()
    $('#viewer').hidden = true
  }
  $('#viewer-close').addEventListener('click', closeViewer)

  // ---------- settings ----------
  if (onPhone) {
    for (const id of ['install-title', 'install-help', 'pair-new', 'sign-out']) $('#' + id).hidden = true
    $('#stay-on').hidden = false
    $('#folder-tools').hidden = false
  } else if (/Android/.test(navigator.userAgent)) {
    $('#install-help').textContent = 'In Chrome, open the menu, then tap Add to Home screen.'
  }
  let pairTimer = null
  $('#open-settings').addEventListener('click', async () => {
    openSheet('sheet-settings')
    try {
      const s = await api('/api/settings')
      $('#limit-down').value = s.downloadLimit > 0 ? Math.round(s.downloadLimit / 1024) : ''
      $('#limit-up').value = s.uploadLimit > 0 ? Math.round(s.uploadLimit / 1024) : ''
      showFolder(s)
    } catch {}
  })
  function showFolder (s) {
    $('#settings-dir').textContent = onPhone ? s.downloadDir.replace(/^\/storage\/emulated\/\d+\//, '') : s.downloadDir
    $('#folder-normal').hidden = !(onPhone && s.ownFolder)
  }
  // Said by the app after a folder was picked.
  window.addEventListener('electromagnet:folder', async () => {
    try {
      showFolder(await api('/api/settings'))
      toast('New torrents will be saved there', 'ok')
    } catch {}
  })
  $('#open-licences').addEventListener('click', async () => {
    openSheet('sheet-licences')
    const el = $('#licences-text')
    if (el.textContent) return
    try {
      const res = await fetch('/licenses.txt')
      if (!res.ok) throw new Error()
      el.textContent = await res.text()
    } catch {
      toast('Couldn’t load the licences', 'err')
    }
  })
  $('#limits-form').addEventListener('submit', async e => {
    e.preventDefault()
    const toBytes = v => (v === '' || Number(v) <= 0 ? -1 : Math.round(Number(v) * 1024))
    try {
      await api('/api/settings', {
        method: 'POST',
        json: { downloadLimit: toBytes($('#limit-down').value), uploadLimit: toBytes($('#limit-up').value) }
      })
      toast('Speed limits saved', 'ok')
    } catch (e2) {
      if (e2.status !== 401) toast(e2.message, 'err')
    }
  })
  $('#pair-new').addEventListener('click', async () => {
    try {
      const { code, expiresAt } = await api('/api/pair', { method: 'POST' })
      $('#pair-code').textContent = code
      $('#pair-box').hidden = false
      clearInterval(pairTimer)
      const tick = () => {
        const left = Math.max(0, Math.round((expiresAt - Date.now()) / 1000))
        $('#pair-expiry').textContent = left
          ? `Expires in ${Math.floor(left / 60)}:${String(left % 60).padStart(2, '0')} · works once`
          : 'Expired'
        if (!left) clearInterval(pairTimer)
      }
      tick()
      pairTimer = setInterval(tick, 1000)
    } catch (e) {
      if (e.status !== 401) toast(e.message, 'err')
    }
  })
  $('#sign-out').addEventListener('click', async () => {
    try { await api('/api/logout', { method: 'POST' }) } catch {}
    showLogin()
  })

  // ---------- boot ----------
  // A QR code from the terminal opens /#key=..., which signs this device in.
  // The key lives in the URL fragment, which browsers never send to servers,
  // and is wiped from the address bar and history straight away.
  //
  // The Android app opens /#add=<magnet link>. That only fills in the add
  // sheet; nothing starts until you tap the button.
  async function readHash () {
    const hash = location.hash
    if (hash) history.replaceState(null, '', location.pathname)
    const key = /^#key=([A-Za-z0-9_-]{20,100})$/.exec(hash)
    if (key) {
      await signIn(key[1])
      return true
    }
    if (hash.startsWith('#add=')) {
      let magnet = ''
      try { magnet = decodeURIComponent(hash.slice(5)) } catch {}
      if (/^magnet:\?/i.test(magnet) && magnet.length <= 8192) offerAdd({ magnet })
    }
    return false
  }
  window.addEventListener('hashchange', readHash)

  // A .torrent file opened on an Android phone arrives this way.
  window.addEventListener('electromagnet:torrent', e => {
    try {
      const data = Uint8Array.from(atob(e.detail.data), c => c.charCodeAt(0))
      offerAdd({ file: new File([data], String(e.detail.name).slice(0, 200), { type: 'application/x-bittorrent' }) })
    } catch {
      toast('That .torrent file couldn’t be opened', 'err')
    }
  })

  async function boot () {
    if (await readHash()) return
    try {
      const s = await api('/api/session')
      if (s.authenticated) showApp()
      else showLogin()
    } catch (e) {
      showLogin()
      $('#login-error').textContent = e.message
    }
  }

  if ('serviceWorker' in navigator && window.isSecureContext) {
    navigator.serviceWorker.register('/sw.js').catch(() => {})
  }
  boot()
})()
