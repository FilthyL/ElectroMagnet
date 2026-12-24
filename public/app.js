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

  // True inside the Android and iPhone apps, where the torrent engine runs on the phone itself.
  const onPhone = / ElectromagnetPhone$/.test(navigator.userAgent)
  const onIPhone = onPhone && /iPhone/.test(navigator.userAgent)

  // ---------- icons (static, trusted) ----------
  // Parts: s = stroked line, f = solid fill
  const ICONS = {
    sort: [['s', 'M4 7h16M4 12h10.5M4 17h5']],
    settings: [['s', 'M4 8h9M19 8h1M4 16h1M11 16h9'], ['s', 'M16 5.6a2.4 2.4 0 1 1 0 4.8 2.4 2.4 0 0 1 0-4.8zM8 13.6a2.4 2.4 0 1 1 0 4.8 2.4 2.4 0 0 1 0-4.8z']],
    plus: [['s', 'M12 5v14M5 12h14']],
    up: [['s', 'M12 20V5M5.5 11.5L12 5l6.5 6.5']],
    search: [['s', 'M10.5 4a6.5 6.5 0 1 1 0 13 6.5 6.5 0 0 1 0-13zM15.5 15.5L20 20']],
    link: [['s', 'M10 14a4 4 0 0 0 5.7 0l3.3-3.3a4 4 0 0 0-5.7-5.7L12 6.3M14 10a4 4 0 0 0-5.7 0L5 13.3a4 4 0 0 0 5.7 5.7l1.3-1.3']],
    out: [['s', 'M14 5h5v5M19 5l-8 8M17 14v3.5A1.5 1.5 0 0 1 15.5 19h-9A1.5 1.5 0 0 1 5 17.5v-9A1.5 1.5 0 0 1 6.5 7H10']],
    check: [['s', 'M5 12.5l4.5 4.5L19 7.5']],
    close: [['s', 'M6.5 6.5l11 11M17.5 6.5l-11 11']],
    chevron: [['s', 'M9 5.5l6.5 6.5L9 18.5']],
    file: [['s', 'M7 3.5h7l4 4v13H7zM14 3.5v4h4']],
    info: [['s', 'M12 3.5a8.5 8.5 0 1 1 0 17 8.5 8.5 0 0 1 0-17zM12 11v5'], ['f', 'M12 6.9a1.2 1.2 0 1 1 0 2.4 1.2 1.2 0 0 1 0-2.4z']],
    trash: [['s', 'M4.5 7h15M9.5 7V4.5h5V7M6.5 7l.8 12a1 1 0 0 0 1 1h7.4a1 1 0 0 0 1-1l.8-12M10.3 11v5M13.7 11v5']],
    save: [['s', 'M12 4v11M7.5 11l4.5 4.5 4.5-4.5M5 20h14']],
    retry: [['s', 'M19.5 12a7.5 7.5 0 1 1-2.2-5.3M19.5 4v4.5H15']],
    pause: [['f', 'M6 4h3.6a.9.9 0 0 1 .9.9v14.2a.9.9 0 0 1-.9.9H6a.9.9 0 0 1-.9-.9V4.9A.9.9 0 0 1 6 4zM14.4 4H18a.9.9 0 0 1 .9.9v14.2a.9.9 0 0 1-.9.9h-3.6a.9.9 0 0 1-.9-.9V4.9a.9.9 0 0 1 .9-.9z']],
    play: [['f', 'M7 4.6v14.8a1.2 1.2 0 0 0 1.8 1l12-7.4a1.2 1.2 0 0 0 0-2L8.8 3.6A1.2 1.2 0 0 0 7 4.6z']],
    image: [['s', 'M3.5 18.5l5.5-8 4 5.5 2.5-3 5 5.5z'], ['f', 'M17 4.5a2 2 0 1 1 0 4 2 2 0 0 1 0-4z']],
    waiting: [['s', 'M12 4.5v15M5.5 13l6.5 6.5 6.5-6.5']]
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

  /** Changes a text only if it is another one, so screen readers aren't disturbed every second. */
  function say (el, text) {
    if (el.textContent !== text) el.textContent = text
  }
  function mark (el, name, value) {
    if (el.getAttribute(name) !== value) el.setAttribute(name, value)
  }
  /** Fills a list of facts, `[name, value, a quiet addition]` each, if anything changed. */
  function sayFacts (list, facts) {
    const now = JSON.stringify(facts)
    if (list._shown === now) return
    list._shown = now
    list.replaceChildren(...facts.map(([k, v, small]) => h('div', {}, h('dt', { text: k }), h('dd', { text: v }, small ? h('small', { text: small }) : null))))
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
  let goBack = null // for a sheet that was opened from another one
  function openSheet (id, back = null) {
    closeSheet(true)
    goBack = back
    lastFocus = document.activeElement
    openSheetEl = document.getElementById(id)
    $('#scrim').hidden = false
    openSheetEl.hidden = false
    openSheetEl.style.transform = ''
    for (const el of [openSheetEl, ...openSheetEl.querySelectorAll('.scrolls')]) el.scrollTop = 0
    document.body.classList.add('locked')
  }
  function closeSheet (silent) {
    if (!openSheetEl) return
    // What was typed last is saved when its field is left.
    if (openSheetEl.contains(document.activeElement)) document.activeElement.blur()
    openSheetEl.hidden = true
    if (['sheet-detail', 'sheet-files'].includes(openSheetEl.id)) detailHash = choosing = null
    const back = goBack
    openSheetEl = goBack = null
    $('#scrim').hidden = true
    document.body.classList.remove('locked')
    if (silent) return
    if (back) back()
    else if (lastFocus && lastFocus.focus) lastFocus.focus({ preventScroll: true })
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
      const inner = e.target.closest('.scrolls')
      startY = sheet.scrollTop <= 0 && !(inner && inner.scrollTop > 0) ? e.touches[0].clientY : null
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
  // Without a picture of its own, a torrent shows a piece of glass for its kind.
  const picture = src => h('img', { src, alt: '', decoding: 'async' })
  const glassCover = kind => picture(`/covers/${KINDS.includes(kind) ? kind : 'other'}.webp`)
  function updateCover (el, t, crystal = false) {
    const kind = t.fileCount ? t.kind : 'other'
    const key = `${t.infoHash}|${kind}|${t.cover}`
    if (el._key !== key) {
      el._key = key
      el._pictured = false
      const pictured = t.cover !== null && t.cover !== undefined
      el.className = crystal && !pictured ? 'cover is-crystal' : 'cover'
      el.replaceChildren(crystal && !pictured ? picture('/icons/crystal.webp') : glassCover(kind))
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
  const isRunning = t => ['downloading', 'seeding', 'metadata', 'waiting'].includes(t.status)
  const isReady = t => t.status === 'seeding' || (t.progress >= 1 && ['paused', 'waiting', 'moving'].includes(t.status))
  const isBlocked = t => t.status === 'error' && /^Blocked/.test(t.error || '')

  function svgEl (tag, attrs) {
    const el = document.createElementNS(SVG_NS, tag)
    for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v)
    return el
  }

  // Progress as a run of blocks, echoing the piece map on the detail screen.
  const BLOCKS = 32
  const CUT = 2 // how far each block leans, like a cut stone
  function buildStrip () {
    const svg = svgEl('svg', { class: 'strip', viewBox: `0 0 ${BLOCKS * 7 - 2 + CUT} 9`, preserveAspectRatio: 'none', 'aria-hidden': 'true' })
    svg.append(svgEl('path', { class: 'strip-rest' }), svgEl('path', { class: 'strip-have' }))
    return svg
  }
  function updateStrip (svg, t) {
    const filled = t.progress > 0 ? Math.max(1, Math.floor(t.progress * BLOCKS)) : 0
    if (svg._filled === filled) return
    svg._filled = filled
    const blocks = (from, to) => Array.from({ length: to - from }, (_, i) => `M${(from + i) * 7 + CUT} 0h5l-${CUT} 9h-5z`).join('')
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
    refs.main = h('button', { class: 'row-main', type: 'button', onclick: () => picked ? pick(refs.t) : openTorrent(refs.t) },
      h('span', { class: 'row-check', 'aria-hidden': 'true' }, icon('check')),
      refs.cover, h('span', { class: 'row-text' }, refs.title, refs.sub, refs.strip, refs.note))
    refs.el = h('li', { class: 'row' }, refs.main, refs.toggle)
    onHold(refs.el, () => picked ? pick(refs.t) : openMenu(refs.t))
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
  // Only breaks between the parts, so "5 min left" stays together.
  const facts = (...parts) => join(...parts.map(p => p && p.replace(/ /g, '\u00a0')))

  const WAITS = {
    turn: 'Waiting for its turn', all: 'Everything is paused', wifi: 'Waiting for Wi-Fi',
    vpn: 'Waiting for the VPN', charging: 'Waiting for the charger', battery: 'Waiting because the battery is low'
  }
  function rowText (t) {
    switch (t.status) {
      case 'waiting': return [WAITS[t.waitingFor] || 'Waiting', isReady(t) || !t.length ? bytes(t.length) : `${pct(t.progress)} · ${amount(t.downloaded, t.length)}`]
      case 'choosing': return ['Tap to choose the files', bytes(t.length)]
      case 'moving': return [`Moving to the other folder · ${pct(t.moving || 0)}`, bytes(t.length)]
      case 'error': return [t.error || 'Something went wrong', '']
      case 'metadata': return ['Fetching metadata', t.peers ? `From ${count(t.peers, 'peer')}` : 'Looking for peers']
      case 'paused': return [isReady(t) ? `Complete · ${bytes(t.length)}` : '', isReady(t) ? '' : `${pct(t.progress)} · ${amount(t.downloaded, t.length)}`]
      case 'seeding': return [facts(`↑ ${speed(t.uploadSpeed)}`, ratio(t)), facts(bytes(t.length), t.peers || t.leechersKnown ? part(t.peers, t.leechersKnown, 'peer') : 'no peers right now')]
      default: return [facts(pct(t.progress), `↓ ${speed(t.downloadSpeed)}`, eta(t.eta)), facts(amount(t.downloaded, t.length), swarm(t))]
    }
  }

  function updateRow (refs, t) {
    refs.t = t
    const { title } = parseName(t.name)
    const [sub, note] = rowText(t)
    say(refs.title, title)
    say(refs.sub, sub)
    say(refs.note, note)
    refs.sub.hidden = !sub
    refs.note.hidden = !note
    refs.strip.style.display = t.status === 'downloading' || (['paused', 'waiting'].includes(t.status) && !isReady(t)) ? '' : 'none'
    updateStrip(refs.strip, t)
    updateCover(refs.cover, t)
    const glyph = isRunning(t) ? 'pause' : t.status === 'error' ? 'retry' : 'play'
    if (refs.glyphName !== glyph) {
      refs.glyphName = glyph
      refs.toggle.firstChild.replaceChildren(icon(glyph))
    }
    mark(refs.toggle, 'aria-label', `${isRunning(t) ? 'Pause' : 'Resume'} ${title}`)
    refs.toggle.hidden = isBlocked(t) || t.status === 'choosing' || t.status === 'moving' || Boolean(picked)
    const chosen = Boolean(picked && picked.has(t.infoHash))
    const held = refs.el.classList.contains('is-held') // under a finger right now
    mark(refs.el, 'class', `row s-${t.status}${picked ? ' is-picking' : ''}${chosen ? ' is-picked' : ''}${held ? ' is-held' : ''}`)
    mark(refs.main, 'aria-pressed', String(chosen))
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
    ['#downloading', t => ['downloading', 'metadata', 'error', 'choosing', 'moving'].includes(t.status)],
    ['#waiting', t => t.status === 'waiting'],
    ['#seeding', t => t.status === 'seeding'],
    ['#paused', t => t.status === 'paused']
  ].map(([sel, belongs]) => ({ list: $(sel), belongs, render: keyedList($(sel), buildRow, updateRow) }))

  function renderList () {
    for (const { list, belongs, render } of SECTIONS) {
      const wanted = torrents.filter(t => belongs(t) && isShown(t)).sort((a, b) => SORTS[view.sort](a, b) || a.addedAt - b.addedAt)
      render(wanted)
      list.parentElement.hidden = wanted.length === 0
    }
    const none = torrents.length > 0 && !torrents.some(isShown)
    const parts = [view.find && `“${view.find}”`, view.kind !== 'all' && $(`#tools-kind [data-show="${view.kind}"]`).textContent]
    $('#view-bar').hidden = !parts.some(Boolean)
    $('#view-note').textContent = `${none ? 'Nothing for' : 'Showing'} ${parts.filter(Boolean).join(', ')}. Tap to show all.`
    placeTools()
  }

  /** The button to sort and filter stands beside the first title on the screen. */
  function placeTools () {
    const first = document.querySelector('.content > section:not([hidden]) .section-head') || $('#view-bar')
    const button = $('#open-tools')
    if (button.parentElement !== first) first.append(button)
  }

  // ---------- sorting, filtering, selecting ----------
  const view = { find: '', kind: 'all', sort: 'queue' }
  try { view.sort = localStorage.getItem('sort') || 'queue' } catch {}
  const SORTS = {
    queue: (a, b) => (a.status === 'metadata') - (b.status === 'metadata') || a.order - b.order,
    new: (a, b) => b.addedAt - a.addedAt,
    name: (a, b) => parseName(a.name).title.localeCompare(parseName(b.name).title, undefined, { numeric: true }),
    progress: (a, b) => b.progress - a.progress,
    speed: (a, b) => (b.downloadSpeed + b.uploadSpeed) - (a.downloadSpeed + a.uploadSpeed),
    size: (a, b) => b.length - a.length
  }
  if (!SORTS[view.sort]) view.sort = 'queue'
  function isShown (t) {
    if (view.kind === 'other' ? ['video', 'audio', 'book', 'game'].includes(t.kind) : view.kind !== 'all' && t.kind !== view.kind) return false
    const name = `${t.name} ${parseName(t.name).title}`.toLowerCase()
    return view.find.toLowerCase().split(/\s+/).every(w => name.includes(w))
  }
  const sortBox = value => $(`#tools-sort [value="${value}"]`)
  $('#open-tools').addEventListener('click', () => {
    $('#tools-find').value = view.find
    sortBox(view.sort).checked = true
    setButton($('#tools-pause'), allPaused ? 'play' : 'pause', allPaused ? 'Resume everything' : 'Pause everything')
    setButton($('#tools-select'), 'check', 'Select several')
    openSheet('sheet-tools')
  })
  $('#tools-find').addEventListener('input', e => { view.find = e.target.value.trim(); renderList() })
  $('#tools-find').addEventListener('keydown', e => {
    if (e.key !== 'Enter') return
    e.preventDefault()
    closeSheet()
  })
  $('#tools-sort').addEventListener('change', e => {
    view.sort = e.target.value
    try { localStorage.setItem('sort', view.sort) } catch {}
    renderList()
  })
  function showKind (kind) {
    view.kind = kind
    for (const b of $('#tools-kind').children) b.setAttribute('aria-pressed', String(b.dataset.show === kind))
    renderList()
  }
  $('#tools-kind').addEventListener('click', e => {
    const chosen = e.target.closest('[data-show]')
    if (chosen) showKind(chosen.dataset.show)
  })
  $('#view-note').addEventListener('click', () => { view.find = ''; showKind('all') })

  let allPaused = false
  $('#tools-pause').addEventListener('click', async () => {
    closeSheet()
    await act(() => api('/api/settings', { method: 'POST', json: { allPaused: !allPaused } }))
    refresh()
  })
  /** Does something and says so if it fails. */
  async function act (what) {
    try { return await what() } catch (e) { if (e.status !== 401) toast(e.message, 'err') }
  }

  let picked = null // the info hashes, while selecting
  function pick (t) {
    if (!picked.delete(t.infoHash)) picked.add(t.infoHash)
    showPicked()
  }
  function showPicked () {
    $('#bar').hidden = Boolean(picked)
    $('#picked').hidden = !picked
    if (picked) {
      $('#picked-count').textContent = picked.size ? `${picked.size} selected` : 'Tap torrents to select'
      for (const id of ['resume', 'pause', 'remove']) $(`#picked-${id}`).disabled = !picked.size
    }
    renderList()
  }
  $('#tools-select').addEventListener('click', () => { closeSheet(); picked = new Set(); showPicked() })
  $('#picked-done').addEventListener('click', () => { picked = null; showPicked() })
  async function withPicked (what) {
    const hashes = [...picked]
    picked = null
    await act(async () => { for (const hash of hashes) await api(`/api/torrents/${hash}${what.path || ''}`, { method: what.method }) })
    showPicked()
    refresh()
  }
  $('#picked-resume').addEventListener('click', () => withPicked({ path: '/resume', method: 'POST' }))
  $('#picked-pause').addEventListener('click', () => withPicked({ path: '/pause', method: 'POST' }))
  $('#picked-remove').addEventListener('click', () => {
    removeTarget = null
    $('#remove-name').textContent = count(picked.size, 'torrent')
    openSheet('sheet-remove')
  })

  // ---------- the bar at the bottom ----------
  /** The bar at this width has two sides, and between them the space where the block lands. */
  function drawBar () {
    const width = $('#bar').clientWidth
    if (!width) return
    const [gap, deep] = [70, 40]
    const side = (width - gap) / 2
    const space = `q6 0 6 6v${deep - 18}q0 12 12 12h${gap - 24}q12 0 12 -12v${18 - deep}q0 -6 6 -6`
    $('.bar-gap').setAttribute('d', `M${side - 6} 0${space}z`)
    const outline = `M22 0h${side - 28}${space}h${side - 28}a22 22 0 0 1 22 22v24a22 22 0 0 1 -22 22h${44 - width}a22 22 0 0 1 -22 -22v-24a22 22 0 0 1 22 -22z`
    for (const path of document.querySelectorAll('.bar-shape')) path.setAttribute('d', outline)
  }
  new ResizeObserver(drawBar).observe($('#bar'))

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
    } else if (torrents.some(t => t.status === 'waiting')) {
      const why = torrents.find(t => t.status === 'waiting').waitingFor
      ;[number, sub] = [why === 'all' ? 'Paused' : 'Waiting', WAITS[why]]
    } else if (torrents.length) {
      [number, sub] = ['Paused', `${count(torrents.length, 'torrent')} stopped`]
    } else {
      [number, sub] = ['No torrents', 'Find something, or bring your own link.']
    }
    $('#hero').classList.toggle('is-calm', !loading.length)
    $('.hero-value').classList.toggle('is-wide', loading.length > 0 && number.length > 3 && !number.includes('.'))
    $('#hero-label').hidden = !loading.length
    $('#brand').hidden = torrents.length > 0
    $('#start').hidden = torrents.length > 0
    say($('#hero-label'), label)
    $('#hero-arrow').toggleAttribute('hidden', !loading.length)
    say($('#hero-number'), number)
    say($('#hero-unit'), unit || '')
    say($('#hero-sub'), sub)
    if (loading.length) drawGraph(stats.history || [])
  }

  function drawGraph (history) {
    const width = $('#graph').clientWidth
    const height = 60
    const top = Math.max(1, ...history)
    const step = width / (history.length - 1)
    $('#graph-line').setAttribute('d', history.map((v, i) => `${i ? 'L' : 'M'}${(i * step).toFixed(1)} ${(height - v / top * (height - 4)).toFixed(1)}`).join(''))
  }

  // ---------- polling ----------
  let pollTimer = null
  let polling = false
  let offlineShown = false
  let failures = 0
  async function refresh () {
    try {
      const data = await api('/api/torrents')
      torrents = data.torrents
      allPaused = Boolean(data.stats.allPaused)
      renderHero(data.stats)
      renderList()
      if (detailHash) await refreshDetail()
      offlineShown = false
      failures = 0
    } catch (e) {
      // On iPhone the engine needs a moment after the app was in the background.
      if (e.status === 0 && ++failures > (onIPhone ? 8 : 0) && !offlineShown) {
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
  const isMagnet = text => /^(magnet:|https:\/\/\S+\.\S)/i.test(text.trim())
  let kind = 'all'
  let searchTimer = null
  let searchRun = 0
  let shownSearch = ''

  function updateAdd () {
    const file = fileInput.files[0]
    const text = addInput.value.trim()
    const ready = Boolean(file) || isMagnet(text)
    $('#add-file-label').textContent = file ? file.name : 'Choose a .torrent file'
    $('#file-pick').hidden = !file && text !== ''
    $('#open-sources').hidden = ready || text !== ''
    $('#add-submit').hidden = !ready
    $('#add-choose').hidden = !ready
    $('#open-create').hidden = ready || text !== ''
    $('#add-other').hidden = !file && text !== ''
    $('#kinds').hidden = ready
    $('#search-note').hidden = ready
    $('#add-crystal').hidden = text !== '' || Boolean(file)
    $('#results').hidden = ready
    clearTimeout(searchTimer)
    if (!ready && text.length >= 3) searchTimer = setTimeout(search, 500)
    if (!text) clearResults()
  }
  const startTyping = () => setTimeout(() => addInput.focus({ preventScroll: true }), 250)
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
    const cover = h('div', { class: 'cover', 'aria-hidden': 'true' }, glassCover(r.kind))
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
        const added = await api(`/api/search${chooseFirst ? '?choose=1' : ''}`, { method: 'POST', json: { id: r.id, title: r.title, source: r.source } })
        if (chooseFirst) openChoose(added)
        else toast(`Added ${parseName(added.name).title}`)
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
  function sourceRow (name, note, onRemove, onFollow) {
    const info = [h('div', { class: 'file-name', text: name }), h('div', { class: 'file-meta', text: note })]
    return h('li', { class: 'file' },
      onFollow ? h('button', { class: 'file-info', type: 'button', onclick: onFollow }, ...info) : h('div', { class: 'file-info' }, ...info),
      onRemove && h('button', { class: 'file-button', type: 'button', 'aria-label': `Remove ${name}`, onclick: onRemove }, icon('close')))
  }
  async function showSources () {
    try {
      const { sources } = await api('/api/sources')
      $('#source-list').replaceChildren(
        sourceRow('Internet Archive', 'Built in'),
        ...sources.map(s => sourceRow(s.name, s.follow ? `Adds what matches “${s.follow}” by itself` : `${s.host} · tap to follow`, async () => {
          try {
            await api(`/api/sources/${s.id}`, { method: 'DELETE' })
            shownSearch = ''
          } catch (e) {
            if (e.status !== 401) toast(e.message, 'err')
          }
          showSources()
        }, () => followSource(s))))
    } catch (e) {
      if (e.status !== 401) toast(e.message, 'err')
    }
  }
  /** New items with these words are downloaded without asking. */
  function followSource (s) {
    const input = h('input', { type: 'text', value: s.follow, placeholder: 'Words the title must have', maxlength: '200', 'aria-label': `Words to follow in ${s.name}` })
    const form = h('form', { class: 'follow' }, h('div', { class: 'paste' }, icon('search'), input), h('button', { class: 'secondary', type: 'submit', text: 'Follow' }))
    form.addEventListener('submit', async e => {
      e.preventDefault()
      const saved = await act(() => api(`/api/sources/${s.id}`, { method: 'POST', json: { words: input.value } }))
      if (saved) toast(saved.follow ? 'New ones will be added by themselves' : 'No longer followed', 'ok')
      showSources()
    })
    const row = [...$('#source-list').children].find(li => li.firstChild.contains(document.activeElement))
    if (row) row.after(form)
    else $('#source-list').append(form)
    input.focus()
  }
  $('#open-sources').addEventListener('click', () => {
    $('#source-error').textContent = ''
    openSheet('sheet-sources', () => openSheet('sheet-add'))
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
  /** Both open the same screen: Search starts with typing, the block with everything you can do. */
  function openAdd () {
    $('#add-error').textContent = ''
    openSheet('sheet-add')
  }
  $('#open-add').addEventListener('click', openAdd)
  $('#open-search').addEventListener('click', () => {
    openAdd()
    startTyping()
  })
  const canPaste = Boolean(window.isSecureContext && navigator.clipboard && navigator.clipboard.readText)
  async function paste () {
    try { addInput.value = (await navigator.clipboard.readText()).trim() } catch {}
    updateAdd()
  }
  $('#paste-magnet').hidden = !canPaste
  $('#paste-magnet').addEventListener('click', paste)

  // The first screen, while there is nothing in the list.
  $('#start-search').addEventListener('click', () => $('#open-search').click())
  $('#start-link').addEventListener('click', () => {
    openAdd()
    if (canPaste) paste()
  })
  $('#start-file').addEventListener('click', () => {
    openAdd()
    fileInput.click()
  })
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
      const choose = $('#add-choose-on').checked ? '?choose=1' : ''
      let added
      if (file) {
        if (file.size > 10 * 1024 * 1024) throw new Error('That .torrent file is too large.')
        added = await api(`/api/torrents${choose}`, {
          method: 'POST',
          body: await file.arrayBuffer(),
          headers: { 'Content-Type': 'application/x-bittorrent' }
        })
      } else {
        added = await api(`/api/torrents${choose}`, { method: 'POST', json: { magnet } })
      }
      $('#add-form').reset()
      updateAdd()
      closeSheet()
      if (choose) openChoose(added)
      else toast(`Added ${parseName(added.name).title}`, 'ok')
      refresh()
    } catch (e2) {
      if (e2.status !== 401) err.textContent = e2.message
    } finally {
      submit.disabled = false
    }
  })

  // Makes a torrent of a file, which the engine then shares.
  $('#open-create').addEventListener('click', () => $('#create-file').click())
  $('#create-file').addEventListener('change', async e => {
    const file = e.target.files[0]
    if (!file) return
    const button = $('#open-create')
    button.disabled = true
    button.firstChild.textContent = 'Preparing…'
    await act(async () => {
      const made = await api(`/api/create?${new URLSearchParams({ name: file.name })}`, { method: 'POST', body: file, headers: { 'Content-Type': 'application/octet-stream' } })
      closeSheet()
      openDetail(made)
      toast('Ready. Share its magnet link with others', 'ok')
    })
    e.target.value = ''
    button.disabled = false
    button.firstChild.textContent = 'Share a file of your own'
    refresh()
  })

  // ---------- detail ----------
  let detailHash = null
  let detail = null
  const detailCover = buildCover()
  $('#detail-cover').append(detailCover)

  const openTorrent = t => t.status === 'choosing' ? openChoose(t) : openDetail(t)
  function openDetail (t, tab = 'files') {
    openSheet('sheet-detail')
    detailHash = t.infoHash
    detail = null
    renderedFilesFor = null
    showTab(tab)
    renderDetail({ ...t, files: [] })
    refreshDetail()
  }

  // Files, peers, trackers and details take turns, so the sheet stays short.
  const TABS = ['files', 'peers', 'trackers', 'info']
  let tab = 'files'
  function showTab (name) {
    tab = name
    for (const t of TABS) {
      $(`#panel-${t}`).hidden = t !== name
      $(`#tab-${t}`).setAttribute('aria-selected', String(t === name))
      $(`#tab-${t}`).tabIndex = t === name ? 0 : -1
    }
    $('#peer-list').replaceChildren()
    $('#tracker-list').replaceChildren()
    showPeople()
  }
  $('#tabs').addEventListener('click', e => {
    const chosen = e.target.closest('[role=tab]')
    if (chosen) showTab(chosen.id.slice(4))
  })
  $('#tabs').addEventListener('keydown', e => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key]
    if (!step) return
    showTab(TABS[(TABS.indexOf(tab) + step + TABS.length) % TABS.length])
    $(`#tab-${tab}`).focus()
  })

  let looks = 0
  async function refreshDetail () {
    const hash = detailHash
    if (!hash) return
    try {
      const d = await api(`/api/torrents/${hash}`)
      if (detailHash !== hash) return
      detail = d
      if (choosing) return renderChoose(d)
      renderDetail(d)
      if (++looks % 4 === 0) showPeople()
    } catch (e) {
      if (e.status === 404) {
        closeSheet()
        toast('That torrent is gone.')
      }
    }
  }

  let renderedFilesFor = null
  function renderDetail (d) {
    const { title, facts: about } = parseName(d.name)
    const files = d.files || []
    const done = isReady(d)
    updateCover(detailCover, d, true) // the crystal itself, if there is no picture
    say($('#detail-name'), title)
    say($('#detail-meta'), facts(...about, d.length ? bytes(d.length) : null, d.fileCount > 1 ? count(d.fileCount, 'file') : null))

    const errBox = $('#detail-error')
    errBox.hidden = !d.error
    say(errBox, d.error || '')

    $('#detail-progress').hidden = d.status === 'metadata'
    say($('#detail-percent'), pct(d.progress))
    say($('#detail-amount'), done ? 'Complete' : amount(d.downloaded, d.length).replace(/ (?!of)/g, '\u00a0'))
    say($('#detail-left'), done ? bytes(d.downloaded) : d.status === 'paused' ? 'Paused' : eta(d.eta))
    updatePieces(d, done)
    say($('#detail-piece-note'), d.pieceCount && !done
      ? `${Math.floor(d.progress * d.pieceCount).toLocaleString()} of ${d.pieceCount.toLocaleString()} pieces, ${bytes(d.pieceLength)} each`
      : '')

    const known = (n, all) => all > n ? ` of ${all.toLocaleString()}` : ''
    sayFacts($('#detail-swarm'), [
      ['Seeds connected', String(d.seeds), known(d.seeds, d.seedsKnown)], ['Peers connected', String(d.peers - d.seeds), known(d.peers - d.seeds, d.leechersKnown)],
      ['Down', speed(d.downloadSpeed)], ['Up', speed(d.uploadSpeed)]
    ])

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
    toggle.hidden = isBlocked(d) || d.status === 'moving'
    $('#files-choose').hidden = files.length < 2 || d.status === 'metadata' || d.status === 'moving'
    say($('#files-count'), files.length ? `${count(files.length, 'file')}, ${bytes(d.length)}` : 'The files are not known yet')

    sayFacts($('#detail-info'), [
      ['Added', new Date(d.addedAt).toLocaleDateString(undefined, { day: 'numeric', month: 'long' })],
      ['Uploaded', join(bytes(d.uploaded), ratio(d))],
      ['Info hash', d.infoHash],
      ['Original name', d.torrentName || d.name]
    ])

    const list = $('#detail-files')
    if (files.length === 0) {
      list.replaceChildren()
      renderedFilesFor = null
      return
    }
    const canOpen = isRunning(d) && d.status !== 'metadata' && d.status !== 'waiting'
    const key = `${d.infoHash}:${files.length}:${canOpen}`
    const LIMIT = 400
    if (renderedFilesFor !== key) {
      renderedFilesFor = key
      const names = shortPaths(files)
      const rows = files.slice(0, LIMIT).map((f, i) => fileRow(d, f, canOpen, names[i]))
      if (files.length > LIMIT) rows.push(h('li', { class: 'file soft', text: `And ${count(files.length - LIMIT, 'more file')}` }))
      list.replaceChildren(...rows)
    }
    files.slice(0, LIMIT).forEach((f, i) => {
      const row = list.children[i]
      if (!row || !row._meta) return
      const complete = f.progress >= 1
      row.classList.toggle('is-waiting', !complete)
      row.classList.toggle('is-unwanted', f.wanted === false)
      say(row._meta, f.wanted === false ? `${bytes(f.length)} · not downloaded` : f.progress == null || complete ? bytes(f.length) : amount(f.progress * f.length, f.length))
    })
  }

  /** Multi-file torrents put everything in a folder named after the torrent. Leaves out that shared start, so the file names stand out. */
  function shortPaths (files) {
    const start = files[0].path.split('/')[0] + '/'
    const cutAt = files.length > 1 && files.every(f => f.path.startsWith(start)) ? start.length : 0
    return files.map(f => f.path.slice(cutAt) || f.name)
  }

  // Each block is a slice of the torrent, cut out of the crystal of the app's
  // icon. It lies under a cover, which clears as the slice arrives. Without live
  // data it falls back to plain progress. The crystal fills from its tip up.
  const STONES = [
    [[92.1, 2.3], [111, 204.6], [166.6, 194], [172.9, 189.8], [174, 184.5], [178, 17.4], [101.4, 0]],
    [[1, 165], [122.1, 331.8], [131.8, 340.9], [127.9, 232.2]],
    [[154, 229.5], [154.4, 344], [278.1, 166.2], [159.2, 224.1]]
  ]
  const [WIDE, HIGH, BLOCK] = [28, 35, 10]
  function isInside (corners, x, y) {
    let inside = false
    corners.forEach(([x1, y1], i) => {
      const [x2, y2] = corners[(i + 1) % corners.length]
      if ((y1 > y) !== (y2 > y) && x < (x2 - x1) * (y - y1) / (y2 - y1) + x1) inside = !inside
    })
    return inside
  }
  /** The crystal, and a cover for every block that shows in one of its stones, the lowest first. */
  function buildPieces () {
    const box = $('#detail-pieces')
    const outline = STONES.map(corners => `M${corners.map(c => c.join(' ')).join('L')}z`).join('')
    const shape = svgEl('clipPath', { id: 'pieces-shape' })
    shape.append(svgEl('path', { d: outline }))
    const stones = svgEl('g', { 'clip-path': 'url(#pieces-shape)' })
    stones.append(svgEl('path', { d: outline, class: 'pieces-ground' }), svgEl('image', { href: '/icons/crystal.webp', width: 280, height: 344.5 }))
    const spots = [0.15, 0.5, 0.85].flatMap(a => [0.15, 0.5, 0.85].map(b => [a, b]))
    const covers = []
    for (let y = HIGH - 1; y >= 0; y--) {
      for (let x = 0; x < WIDE; x++) {
        const cover = svgEl('rect', { x: x * BLOCK, y: y * BLOCK, width: BLOCK, height: BLOCK })
        const shown = spots.filter(([a, b]) => STONES.some(s => isInside(s, (x + a) * BLOCK, (y + b) * BLOCK))).length
        if (!shown) continue
        stones.append(cover)
        // A splinter at the edge clears together with the block beside it.
        if (shown > 1) covers.push([cover])
        else if (covers.length) covers[covers.length - 1].push(cover)
        else covers.push([cover])
      }
    }
    const lines = [...Array(WIDE + 1)].map((_, x) => `M${x * BLOCK} 0V345`).concat([...Array(HIGH + 1)].map((_, y) => `M0 ${y * BLOCK}H280`)).join('')
    stones.append(svgEl('path', { d: lines, class: 'pieces-lines' }))
    box.append(shape, stones)
    return covers
  }
  let blocks = null
  function updatePieces (d, done) {
    if (!blocks) blocks = buildPieces()
    const count = blocks.length
    // A finished torrent is a whole crystal, also if only some of its files were wanted.
    const map = (!done && d.pieces) || '9'.repeat(Math.round(d.progress * count)).padEnd(count, '0')
    let whole = true
    blocks.forEach((covers, i) => {
      // The engine sends up to 336 slices, small torrents have fewer.
      const from = Math.floor(i * map.length / count)
      const slices = [...map.slice(from, Math.max(from + 1, Math.floor((i + 1) * map.length / count)))].map(Number)
      const mean = slices.reduce((a, b) => a + b) / slices.length
      const level = mean === 0 || mean === 9 ? mean : Math.min(8, Math.max(1, Math.round(mean)))
      if (level < 9) whole = false
      if (covers._level === level) return
      covers._level = level
      for (const el of covers) el.setAttribute('class', level ? `p${level}` : '')
    })
    $('#detail-pieces').classList.toggle('is-whole', whole)
  }

  /** The file "Play" should open: the biggest one this phone can show. */
  function mainFile (d) {
    let best = null
    for (const f of d.files || []) {
      const kind = mediaKind(f.name)
      if (kind && f.wanted !== false && (!best || f.length > best.length)) best = { ...f, kind }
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
      h('div', { class: 'file-info' }, h('div', { class: 'file-name', text: shownPath }), meta))
    li._meta = meta
    if (canOpen && f.wanted !== false) {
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

  // ---------- choosing files ----------
  let choosing = null // { wanted, back }: the files ticked so far
  /** Before a download starts, or later from the details (`back`). */
  function openChoose (t, back) {
    openSheet('sheet-files', back)
    detailHash = t.infoHash
    choosing = { wanted: null }
    $('#files-list').replaceChildren()
    renderChoose({ ...t, files: [] })
    refreshDetail()
  }
  function renderChoose (d) {
    const { files } = d
    $('#files-name').textContent = join(parseName(d.name).title, d.length ? bytes(d.length) : null)
    if (files.length && !choosing.wanted) {
      choosing.wanted = new Set(files.filter(f => f.wanted).map(f => f.index))
      const names = shortPaths(files)
      $('#files-list').replaceChildren(...files.map((f, i) => {
        const box = h('input', { class: 'tick', type: 'checkbox', 'aria-label': f.name })
        box.checked = choosing.wanted.has(f.index)
        box.addEventListener('change', () => {
          if (box.checked) choosing.wanted.add(f.index)
          else choosing.wanted.delete(f.index)
          renderChosen(files)
        })
        return h('li', {}, h('label', { class: 'file' }, box, h('span', { class: 'file-info' }, h('div', { class: 'file-name', text: names[i] }), h('div', { class: 'file-meta', text: bytes(f.length) }))))
      }))
    }
    renderChosen(files)
  }
  function renderChosen (files) {
    const { wanted } = choosing
    const size = files.filter(f => wanted && wanted.has(f.index)).reduce((sum, f) => sum + f.length, 0)
    const some = Boolean(wanted && wanted.size)
    $('#files-chosen').textContent = wanted ? `${wanted.size} of ${count(files.length, 'file')}, ${bytes(size)}` : 'Getting the list of files…'
    $('#files-all').hidden = !wanted
    $('#files-all').textContent = wanted && wanted.size === files.length ? 'Select none' : 'Select all'
    $('#files-save').textContent = some ? `Download ${bytes(size)}` : wanted ? 'Choose at least one file' : 'Download'
    $('#files-save').disabled = !some
  }
  $('#files-all').addEventListener('click', () => {
    const boxes = [...$('#files-list').querySelectorAll('input')]
    const on = choosing.wanted.size < boxes.length
    for (const box of boxes) if (box.checked !== on) box.click()
  })
  $('#files-choose').addEventListener('click', () => { const d = detail; if (d) openChoose(d, () => openDetail(d)) })
  $('#files-save').addEventListener('click', async () => {
    const wanted = [...choosing.wanted]
    const done = await act(() => api(`/api/torrents/${detailHash}/files`, { method: 'POST', json: { wanted } }))
    if (!done) return
    closeSheet()
    refresh()
  })

  // ---------- trackers and peers ----------
  const fact = (title, note, side, below) => h('li', { class: 'file' },
    h('div', { class: 'file-info' }, h('div', { class: 'file-name', text: title }), h('div', { class: 'file-meta', text: note })),
    side ? h('div', { class: 'file-side' }, side, h('small', { text: below })) : null)
  function showTrackers ({ trackers, private: isPrivate }) {
    $('#tracker-list').replaceChildren(...trackers.map(t => {
      let name = t.address
      try { name = new URL(t.address.replace(/^udp:/, 'http:')).hostname } catch {}
      const answered = t.seeds != null
      return fact(name, join(answered ? 'Working' : 'No answer yet', t.own ? null : 'added by the app'), answered ? count(t.seeds, 'seed') : null, answered ? count(t.leechers, 'peer') : null)
    }), ...(isPrivate ? [fact('Private torrent', 'Only its own trackers are asked')] : trackers.length ? [] : [fact('No trackers', 'People are found without them')]))
  }
  /** Fills the tab with the peers or the trackers, if one of them is open. */
  async function showPeople () {
    const hash = detailHash
    if (!hash || (tab !== 'peers' && tab !== 'trackers')) return
    const wanted = tab
    await act(async () => {
      const found = await api(`/api/torrents/${hash}/${wanted}`)
      if (hash !== detailHash || wanted !== tab) return
      if (wanted === 'trackers') return showTrackers(found)
      $('#peer-list').replaceChildren(...(found.peers.length
        ? found.peers.slice(0, 200).map(p => fact(p.client || p.address, p.client && p.address ? p.address : 'Connected', `↓ ${bytes(p.down)}`, `↑ ${bytes(p.up)}`))
        : [fact('Nobody yet', 'New people are looked for all the time')]))
    })
  }
  $('#tracker-form').addEventListener('submit', e => {
    e.preventDefault()
    const trackers = $('#tracker-new').value.trim()
    if (!trackers) return
    act(async () => {
      showTrackers(await api(`/api/torrents/${detail.infoHash}/trackers`, { method: 'POST', json: { trackers } }))
      $('#tracker-form').reset()
    })
  })
  $('#ask-again').addEventListener('click', () => act(async () => {
    await api(`/api/torrents/${detail.infoHash}/announce`, { method: 'POST' })
    toast('Asking everyone again', 'ok')
    setTimeout(showPeople, 3000)
  }))

  // ---------- more about one torrent ----------
  let moreFor = null
  const fromDetail = d => () => openDetail(d, tab)
  setButton($('#more-recheck'), 'retry', 'Check the files again')
  setButton($('#more-torrent'), 'save', 'Save the .torrent file')
  async function openMore (t, back) {
    moreFor = t
    openSheet('sheet-more', back)
    await act(async () => {
      const [d, s] = await Promise.all([api(`/api/torrents/${t.infoHash}`), api('/api/settings')])
      $('#more-name').value = d.name
      $('#more-down').value = d.downloadLimit > 0 ? Math.round(d.downloadLimit / 1024) : ''
      $('#more-up').value = d.uploadLimit > 0 ? Math.round(d.uploadLimit / 1024) : ''
      setButton($('#more-move'), 'out', `Move to ${onPhone ? place(s) : 'the chosen folder'}`)
      $('#more-move').hidden = !onPhone || Boolean(d.folder) === s.ownFolder
      $('#more-torrent').hidden = !d.files.length
      $('#more-torrent').href = saveLink(`torrents/${d.infoHash}/torrent`, `${parseName(d.name).title}.torrent`)
    })
  }
  // In the app, the phone asks where to save it. In a browser it is an ordinary download.
  const saveLink = (path, name) => onPhone ? `electromagnet-save:${encodeURIComponent(`${path}\n${name}`)}` : `/api/${path}`
  $('#detail-more').addEventListener('click', () => detail && openMore(detail, fromDetail(detail)))
  $('#more-form').addEventListener('submit', async e => {
    e.preventDefault()
    const at = `/api/torrents/${moreFor.infoHash}`
    const done = await act(async () => {
      await api(`${at}/name`, { method: 'POST', json: { name: $('#more-name').value } })
      return api(`${at}/limits`, { method: 'POST', json: { downloadLimit: toBytes($('#more-down').value), uploadLimit: toBytes($('#more-up').value) } })
    })
    if (!done) return
    closeSheet()
    toast('Saved', 'ok')
    refresh()
  })
  for (const [id, path, said] of [['recheck', 'recheck', 'Checking the files'], ['move', 'move', 'Moving the files']]) {
    $(`#more-${id}`).addEventListener('click', async () => {
      const done = await act(() => api(`/api/torrents/${moreFor.infoHash}/${path}`, { method: 'POST' }))
      if (!done) return
      closeSheet()
      toast(said, 'ok')
      refresh()
    })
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
  setButton($('#menu-first'), 'up', 'Download this first')
  setButton($('#menu-more'), 'settings', 'Limits, name and more')
  setButton($('#menu-copy'), 'link', 'Copy magnet link')
  setButton($('#menu-remove'), 'close', 'Remove from the list')
  let menuFor = null
  let menuDetail = null // what the list doesn't say: the files and the magnet link

  function openMenu (t) {
    menuFor = t
    const { title, facts: known } = parseName(t.name)
    updateCover(menuCover, t)
    $('#menu-name').textContent = title
    const state = t.status === 'seeding' || isReady(t) ? 'Complete' : t.status === 'metadata' ? 'Fetching metadata' : t.status === 'error' ? 'Stopped' : pct(t.progress)
    $('#menu-meta').textContent = facts(state, ...known, t.length ? bytes(t.length) : null)
    $('#menu-play').hidden = !(t.status === 'seeding' && ['video', 'audio', 'image'].includes(t.kind))
    setButton($('#menu-play'), 'play', t.kind === 'image' ? 'View' : 'Play')
    $('#menu-out').hidden = !(onPhone && t.status === 'seeding')
    $('#menu-out').href = '#'
    setButton($('#menu-detail'), t.status === 'choosing' ? 'check' : 'info', t.status === 'choosing' ? 'Choose files' : 'Details')
    const toggle = $('#menu-toggle')
    toggle.hidden = isBlocked(t) || t.status === 'choosing' || t.status === 'moving'
    $('#menu-first').hidden = isReady(t) || t.status === 'error' || torrents.length < 2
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
  const biggest = files => files.filter(f => f.wanted !== false).reduce((best, f) => !best || f.length > best.length ? f : best, null)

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
  $('#menu-detail').addEventListener('click', () => openTorrent(torrents.find(t => t.infoHash === menuFor.infoHash) || menuFor))
  $('#menu-first').addEventListener('click', async () => {
    closeSheet()
    await act(() => api(`/api/torrents/${menuFor.infoHash}/first`, { method: 'POST' }))
    refresh()
  })
  $('#menu-more').addEventListener('click', () => openMore(menuFor))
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
    openSheet('sheet-remove', fromDetail(detail))
  })
  async function remove (t, deleteFiles) {
    if (!t) return
    try {
      await api(`/api/torrents/${t.infoHash}${deleteFiles ? '?deleteFiles=1' : ''}`, { method: 'DELETE' })
      goBack = null // there is nothing to go back to
      closeSheet()
      toast(deleteFiles ? 'Removed and files deleted' : `Removed. Your files are still ${onPhone ? 'on your phone' : 'on your computer'}.`, 'ok')
      refresh()
    } catch (e) {
      if (e.status !== 401) toast(e.message, 'err')
    }
  }
  const removeAll = files => { closeSheet(); withPicked({ path: files ? '?deleteFiles=1' : '', method: 'DELETE' }) }
  $('#remove-keep').addEventListener('click', () => removeTarget ? remove(removeTarget, false) : removeAll(false))
  $('#remove-delete').addEventListener('click', () => removeTarget ? remove(removeTarget, true) : removeAll(true))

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
    $('#device').hidden = true
    $('#stay-on').hidden = onIPhone // iOS has no such setting
    $('#folder-note').hidden = false
    $('#folder-pick').href = 'electromagnet-folder:pick'
    $('#folder-pick').lastElementChild.hidden = false
    $('#phone-rules').hidden = false
    $('#seeds-vpn').hidden = onIPhone // no app can open those there
    $('#seeds-router').hidden = onIPhone // iOS keeps apps from finding the router
    $('#backup-save').href = saveLink('backup', 'ElectroMagnet list.json')
  } else if (/Android/.test(navigator.userAgent)) {
    $('#install-help').textContent = 'To use it like an app: in Chrome, open the menu, then tap Add to Home screen.'
  }
  let pairTimer = null
  /** For a sheet that was opened from the settings: goes back to the same place in them. */
  function backToSettings () {
    const at = $('#sheet-settings').scrollTop
    return () => {
      openSheet('sheet-settings')
      $('#sheet-settings').scrollTop = at
    }
  }
  $('#open-settings').addEventListener('click', async () => {
    openSheet('sheet-settings')
    try {
      const s = await api('/api/settings')
      $('#limit-down').value = s.downloadLimit > 0 ? Math.round(s.downloadLimit / 1024) : ''
      $('#limit-up').value = s.uploadLimit > 0 ? Math.round(s.uploadLimit / 1024) : ''
      showFolder(s)
      showRules(s)
      $('#totals').textContent = `In total ${bytes(s.totalDown)} downloaded and ${bytes(s.totalUp)} shared.`
    } catch {}
  })
  const clock = minutes => `${String(Math.floor(minutes / 60)).padStart(2, '0')}:${String(minutes % 60).padStart(2, '0')}`
  const minutes = text => Number(text.slice(0, 2)) * 60 + Number(text.slice(3, 5))
  const kilobytes = n => n > 0 ? Math.round(n / 1024) : ''
  /** Selects a value, adding it if the list doesn't have it. */
  function choose (select, value, label = value) {
    if (![...select.options].some(o => o.value === value)) select.append(new Option(label, value))
    select.value = value
  }
  /** Fills in a field, unless someone is typing in it. */
  function write (id, value) {
    const field = $(`#${id}`)
    if (field !== document.activeElement) field.value = value
  }
  function showRules (s) {
    document.querySelectorAll('[data-rule]').forEach(box => { box.checked = s[box.dataset.rule] })
    $('#max-seeds').checked = s.maxSeeds
    say($('#max-seeds-note'), seedsNote(s))
    $('#night-rules').hidden = !s.night
    write('night-from', clock(s.nightFrom))
    write('night-to', clock(s.nightTo))
    write('night-down', kilobytes(s.nightDown))
    write('night-up', kilobytes(s.nightUp))
    choose($('#at-once'), String(s.atOnce))
    choose($('#seed-ratio'), String(s.seedRatio))
    choose($('#seed-time'), String(s.seedMinutes), `${s.seedMinutes} minutes`)
  }
  /** What "Max seeds" does right now. */
  function seedsNote (s) {
    if (!s.maxSeeds) return 'Connects to more people at once. Best with a VPN.'
    if (onIPhone) return s.vpn ? 'More connections, through your VPN.' : 'More connections. Everyone who shares a torrent can see your internet address.'
    if (s.portOpen) return 'More connections, and others can connect to you.'
    if (s.vpn || s.vpnOnly) return 'More connections. With a VPN, your router isn’t asked to let others in.'
    return s.direct ? 'More connections. Your router hasn’t let others in so far, and not every router does.' : 'More connections. Turn it off and on again to also let others connect to you.'
  }
  $('#max-seeds').addEventListener('change', async e => {
    if (!e.target.checked) return setRule({ maxSeeds: false })
    e.target.checked = false // until it has been decided
    const s = await act(() => api('/api/settings'))
    if (!s) return
    if (s.vpn || s.vpnOnly) return setRule({ maxSeeds: true })
    openSheet('sheet-seeds', backToSettings())
  })
  $('#seeds-on').addEventListener('click', async () => {
    await setRule({ maxSeeds: true, direct: !onIPhone })
    closeSheet()
    setTimeout(async () => { // the router takes a moment to answer
      try { showRules(await api('/api/settings')) } catch {}
    }, 9000)
  })
  $('#seeds-vpn').addEventListener('click', () => setTimeout(closeSheet)) // after the link has been followed
  // Each of these is saved as soon as it is changed.
  let rulesSaved = 0
  async function setRule (json) {
    const run = ++rulesSaved
    const s = await act(() => api('/api/settings', { method: 'POST', json }))
    // An older answer doesn't know what was changed since.
    if (s && run === rulesSaved) showRules(s)
  }
  document.querySelectorAll('[data-rule]').forEach(box => box.addEventListener('change', () => setRule({ [box.dataset.rule]: box.checked })))
  $('#at-once').addEventListener('change', e => setRule({ atOnce: Number(e.target.value) }))
  $('#seed-ratio').addEventListener('change', e => setRule({ seedRatio: Number(e.target.value) }))
  $('#seed-time').addEventListener('change', e => setRule({ seedMinutes: Number(e.target.value) }))
  for (const [id, key] of [['night-from', 'nightFrom'], ['night-to', 'nightTo']]) {
    $(`#${id}`).addEventListener('change', e => { if (e.target.value) setRule({ [key]: minutes(e.target.value) }) })
  }
  for (const [id, key] of [['limit-down', 'downloadLimit'], ['limit-up', 'uploadLimit'], ['night-down', 'nightDown'], ['night-up', 'nightUp']]) {
    $(`#${id}`).addEventListener('change', e => setRule({ [key]: toBytes(e.target.value) }))
  }
  $('#backup-file').addEventListener('change', async e => {
    const file = e.target.files[0]
    if (!file) return
    await act(async () => {
      const { added } = await api('/api/backup', { method: 'POST', body: file, headers: { 'Content-Type': 'application/json' } })
      toast(added ? `${count(added, 'torrent')} put back` : 'Everything in there is already in your list', 'ok')
    })
    e.target.value = ''
    refresh()
  })
  const place = s => s.downloadDir.replace(/^\/storage\/emulated\/\d+\//, '')
  function showFolder (s) {
    $('#settings-dir').textContent = onPhone ? place(s) : s.downloadDir
    $('#folder-normal').hidden = !(onPhone && s.ownFolder)
  }
  // Remembered by this phone: whether new torrents ask which files to download.
  let chooseFirst = false
  function setChooseFirst (on) {
    chooseFirst = on
    $('#choose-first').checked = $('#add-choose-on').checked = $('#add-choose-on').defaultChecked = on
    try { localStorage.setItem('chooseFirst', on ? '1' : '') } catch {}
  }
  try { setChooseFirst(localStorage.getItem('chooseFirst') === '1') } catch {}
  $('#choose-first').addEventListener('change', e => setChooseFirst(e.target.checked))

  // Black or grey in the dark: remembered by this phone. look.js shows it at the next start.
  $('#grey').checked = document.documentElement.classList.contains('grey')
  $('#grey').addEventListener('change', e => {
    const on = e.target.checked
    window.showGrey(on)
    try { localStorage.setItem('grey', on ? '1' : '') } catch {}
    if (onPhone) location.href = `electromagnet-look:${on ? 'grey' : 'black'}` // the strips around the page follow
  })

  // Said by the app after a folder was picked.
  window.addEventListener('electromagnet:folder', async () => {
    try {
      showFolder(await api('/api/settings'))
      toast('New torrents will be saved there', 'ok')
    } catch {}
  })
  $('#open-licences').addEventListener('click', async () => {
    openSheet('sheet-licences', backToSettings())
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
  function toBytes (v) { return v === '' || Number(v) <= 0 ? -1 : Math.round(Number(v) * 1024) }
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
