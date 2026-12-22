// appleechers web app. No frameworks, no third-party code.
// Rule for this file: text that came from a torrent (names, file names, errors)
// is only ever put on the page with textContent, never as HTML.
'use strict'

;(() => {
  const $ = sel => document.querySelector(sel)
  const POLL_MS = 1000

  // ---------- icons (static, trusted) ----------
  // Parts: s = stroked line, f = solid fill
  const ICONS = {
    settings: [['s', 'M4 8h9M19 8h1M4 16h1M11 16h9'], ['s', 'M16 5.6a2.4 2.4 0 1 1 0 4.8 2.4 2.4 0 0 1 0-4.8zM8 13.6a2.4 2.4 0 1 1 0 4.8 2.4 2.4 0 0 1 0-4.8z']],
    plus: [['s', 'M12 5v14M5 12h14']],
    magnet: [['s', 'M5.5 19v-8.5a6.5 6.5 0 0 1 13 0V19h-4.5v-8.5a2 2 0 0 0-4 0V19zM5.5 15h4.5M14 15h4.5']],
    close: [['s', 'M6.5 6.5l11 11M17.5 6.5l-11 11']],
    chevron: [['s', 'M9 5.5l6.5 6.5L9 18.5']],
    save: [['s', 'M12 4v11M7.5 11l4.5 4.5 4.5-4.5M5 20h14']],
    retry: [['s', 'M19.5 12a7.5 7.5 0 1 1-2.2-5.3M19.5 4v4.5H15']],
    pause: [['f', 'M6 4h3.6a.9.9 0 0 1 .9.9v14.2a.9.9 0 0 1-.9.9H6a.9.9 0 0 1-.9-.9V4.9A.9.9 0 0 1 6 4zM14.4 4H18a.9.9 0 0 1 .9.9v14.2a.9.9 0 0 1-.9.9h-3.6a.9.9 0 0 1-.9-.9V4.9a.9.9 0 0 1 .9-.9z']],
    play: [['f', 'M7 4.6v14.8a1.2 1.2 0 0 0 1.8 1l12-7.4a1.2 1.2 0 0 0 0-2L8.8 3.6A1.2 1.2 0 0 0 7 4.6z']],
    video: [['f', 'M7 4.6v14.8a1.2 1.2 0 0 0 1.8 1l12-7.4a1.2 1.2 0 0 0 0-2L8.8 3.6A1.2 1.2 0 0 0 7 4.6z']],
    audio: [['s', 'M4 10v4M8 7v10M12 4v16M16 8v8M20 10.5v3']],
    image: [['s', 'M3.5 18.5l5.5-8 4 5.5 2.5-3 5 5.5z'], ['f', 'M17 4.5a2 2 0 1 1 0 4 2 2 0 0 1 0-4z']],
    book: [['s', 'M12 6.5C10 5 7 4.5 3.5 4.5v13.5c3.5 0 6.5.5 8.5 2 2-1.5 5-2 8.5-2V4.5C17 4.5 14 5 12 6.5zM12 6.5V20']],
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
    if (method !== 'GET') opts.headers['X-Appleechers'] = '1'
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
      throw new ApiError('Can’t reach your computer. Is appleechers still running?', 0)
    }
    let data = null
    try { data = await res.json() } catch {}
    if (res.status === 401 && path !== '/api/login') {
      showLogin()
      throw new ApiError('Please sign in.', 401)
    }
    if (!res.ok) throw new ApiError(data?.error || 'Something went wrong.', res.status)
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
    openSheetEl = null
    $('#scrim').hidden = true
    document.body.classList.remove('locked')
    if (!silent && lastFocus && lastFocus.focus) lastFocus.focus({ preventScroll: true })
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
  }
  async function signIn (secret) {
    const err = $('#login-error')
    err.textContent = ''
    try {
      await api('/api/login', { method: 'POST', json: { secret } })
      $('#login-secret').value = ''
      await showApp()
      toast('Signed in', 'ok')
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
  const KINDS = ['video', 'audio', 'image', 'book', 'disc', 'other']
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
    return refs
  }

  const swarm = t => t.peers ? `${count(t.seeds, 'seed')}, ${count(t.peers - t.seeds, 'peer')}` : 'no peers'
  const ratio = t => t.ratio == null ? null : `ratio ${t.ratio.toFixed(2)}`
  const join = (...parts) => parts.filter(Boolean).join(' · ')

  function rowText (t) {
    switch (t.status) {
      case 'error': return [t.error || 'Something went wrong', '']
      case 'metadata': return ['Fetching metadata', t.peers ? `From ${count(t.peers, 'peer')}` : 'Looking for peers']
      case 'paused': return [isReady(t) ? `Complete · ${bytes(t.length)}` : '', isReady(t) ? '' : `${pct(t.progress)} of ${bytes(t.length)}`]
      case 'seeding': return [join(`↑ ${speed(t.uploadSpeed)}`, ratio(t)), join(bytes(t.length), t.peers ? count(t.peers, 'peer') : 'no peers right now')]
      default: return [join(`↓ ${speed(t.downloadSpeed)}`, eta(t.eta)), join(`${pct(t.progress)} of ${bytes(t.length)}`, swarm(t))]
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

  // ---------- add ----------
  const fileInput = $('#add-file')
  fileInput.addEventListener('change', () => {
    const f = fileInput.files[0]
    $('#add-file-label').textContent = f ? f.name : 'Choose a .torrent file'
    $('.file-pick').classList.toggle('has-file', Boolean(f))
  })
  $('#open-add').addEventListener('click', () => {
    $('#add-error').textContent = ''
    openSheet('sheet-add')
  })
  const pasteBtn = $('#paste-magnet')
  if (window.isSecureContext && navigator.clipboard && navigator.clipboard.readText) {
    pasteBtn.hidden = false
    pasteBtn.addEventListener('click', async () => {
      try { $('#add-magnet').value = (await navigator.clipboard.readText()).trim() } catch {}
    })
  }
  $('#add-form').addEventListener('submit', async e => {
    e.preventDefault()
    const err = $('#add-error')
    const submit = $('#add-submit')
    err.textContent = ''
    const file = fileInput.files[0]
    const magnet = $('#add-magnet').value.trim()
    if (!file && !magnet) {
      err.textContent = 'Paste a magnet link or choose a .torrent file.'
      return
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
      fileInput.dispatchEvent(new Event('change'))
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
    $('#detail-left').textContent = d.status === 'paused' ? 'Paused' : eta(d.eta)
    updatePieces(d)
    $('#detail-piece-note').textContent = d.pieceCount
      ? `${Math.floor(d.progress * d.pieceCount).toLocaleString()} of ${d.pieceCount.toLocaleString()} pieces, ${bytes(d.pieceLength)} each`
      : ''

    const figures = [['Seeds', d.seeds], ['Peers', d.peers - d.seeds], ['Down', speed(d.downloadSpeed)], ['Up', speed(d.uploadSpeed)]]
    $('#detail-swarm').replaceChildren(...figures.map(([k, v]) => h('div', {}, h('dt', { text: k }), h('dd', { text: String(v) }))))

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
      ['Original name', d.name]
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
      row._meta.textContent = f.progress == null || complete ? bytes(f.length) : `${pct(f.progress)} of ${bytes(f.length)}`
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
      li.append(h('a', { class: 'file-button', href: `${fileUrl(d, f)}?download=1`, download: '', 'aria-label': `Save ${f.name}` }, icon('save')))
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
    if (!detail?.magnet) return
    toast(await copyText(detail.magnet) ? 'Magnet link copied' : 'Could not copy on this device', 'ok')
  })

  // ---------- remove ----------
  let removeTarget = null
  $('#detail-remove').addEventListener('click', () => {
    if (!detail) return
    removeTarget = detail
    $('#remove-name').textContent = parseName(detail.name).title
    openSheet('sheet-remove')
  })
  async function doRemove (deleteFiles) {
    const t = removeTarget
    if (!t) return
    try {
      await api(`/api/torrents/${t.infoHash}${deleteFiles ? '?deleteFiles=1' : ''}`, { method: 'DELETE' })
      closeSheet()
      toast(deleteFiles ? 'Removed and files deleted' : 'Removed. Your files are still on your computer.', 'ok')
      refresh()
    } catch (e) {
      if (e.status !== 401) toast(e.message, 'err')
    }
  }
  $('#remove-keep').addEventListener('click', () => doRemove(false))
  $('#remove-delete').addEventListener('click', () => doRemove(true))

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
  let pairTimer = null
  $('#open-settings').addEventListener('click', async () => {
    openSheet('sheet-settings')
    try {
      const s = await api('/api/settings')
      $('#limit-down').value = s.downloadLimit > 0 ? Math.round(s.downloadLimit / 1024) : ''
      $('#limit-up').value = s.uploadLimit > 0 ? Math.round(s.uploadLimit / 1024) : ''
      $('#settings-dir').textContent = s.downloadDir
    } catch {}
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
  async function keyFromUrl () {
    const m = /^#key=([A-Za-z0-9_-]{20,100})$/.exec(location.hash)
    if (location.hash) history.replaceState(null, '', location.pathname)
    if (!m) return false
    await signIn(m[1])
    return true
  }
  window.addEventListener('hashchange', keyFromUrl)

  async function boot () {
    if (await keyFromUrl()) return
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
