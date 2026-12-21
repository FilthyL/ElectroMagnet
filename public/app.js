// appleechers web app. No frameworks, no third-party code.
// Rule for this file: text that came from a torrent (names, file names, errors)
// is only ever put on the page with textContent, never as HTML.
'use strict'

;(() => {
  const $ = sel => document.querySelector(sel)
  const POLL_MS = 1500

  // ---------- look (theme) ----------
  // Each look has its own colours, shapes, icon style and app icon.
  const THEMES = {
    glass: { name: 'Aurora Glass', bg: '#08070f', icons: 'solid' },
    carbon: { name: 'Carbon Signal', bg: '#0d0d0d', icons: 'line' },
    cloud: { name: 'Cloud Iris', bg: '#f4f4f8', icons: 'duo' }
  }
  const DEFAULT_THEME = 'glass'
  let THEME = DEFAULT_THEME
  try {
    const saved = localStorage.getItem('al-theme')
    if (Object.hasOwn(THEMES, saved)) THEME = saved
  } catch {}
  document.documentElement.dataset.theme = THEME
  document.querySelectorAll('meta[name="theme-color"]').forEach(m => m.setAttribute('content', THEMES[THEME].bg))
  document.querySelectorAll('img[data-logo]').forEach(img => { img.src = `/icons/icon-${THEME}.svg` })

  // ---------- icons (static, trusted) ----------
  // Parts: s = stroked line, f = solid fill, t = soft tint (duotone background)
  const CIRCLE = 'M12 2a10 10 0 1 1 0 20 10 10 0 0 1 0-20z'
  const ICON_SETS = {
    line: {
      settings: [['s', 'M4 21v-7M4 10V3M12 21v-9M12 8V3M20 21v-5M20 12V3M1 14h6M9 8h6M17 16h6']],
      down: [['s', 'M12 4v16M5 13l7 7 7-7']],
      up: [['s', 'M12 20V4M5 11l7-7 7 7']],
      plus: [['s', 'M12 4v16M4 12h16']],
      pause: [['s', 'M8 5v14M16 5v14']],
      play: [['s', 'M7 4v16l13-8z']],
      file: [['s', 'M14 3H5v18h14V8zM14 3v5h5']],
      close: [['s', 'M19 5 5 19M5 5l14 14']],
      save: [['s', 'M12 3v12M6 10l6 6 6-6M4 21h16']],
      retry: [['s', 'M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5']]
    },
    solid: {
      settings: [['f', 'M3 5.5h18v2.6H3zM3 15.9h18v2.6H3z'], ['f', 'M9 3.5a3.3 3.3 0 1 1 0 6.6 3.3 3.3 0 0 1 0-6.6zM15 13.9a3.3 3.3 0 1 1 0 6.6 3.3 3.3 0 0 1 0-6.6z']],
      down: [['f', 'M10.4 3.5h3.2v10.4l3.7-3.7 2.3 2.3L12 20.1l-7.6-7.6 2.3-2.3 3.7 3.7z']],
      up: [['f', 'M10.4 20.5h3.2V10.1l3.7 3.7 2.3-2.3L12 3.9l-7.6 7.6 2.3 2.3 3.7-3.7z']],
      plus: [['f', 'M10.4 3.5h3.2v6.9h6.9v3.2h-6.9v6.9h-3.2v-6.9H3.5v-3.2h6.9z']],
      pause: [['f', 'M5.5 4h5v16h-5zM13.5 4h5v16h-5z']],
      play: [['f', 'M7 3.8v16.4a1 1 0 0 0 1.5.86l13-8.2a1 1 0 0 0 0-1.72l-13-8.2A1 1 0 0 0 7 3.8z']],
      file: [['f', 'M6 2h8l6 6v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2z'], ['t', 'M14 2v6h6']],
      close: [['f', 'M6.3 4 12 9.7 17.7 4 20 6.3 14.3 12l5.7 5.7-2.3 2.3-5.7-5.7L6.3 20 4 17.7 9.7 12 4 6.3z']],
      save: [['f', 'M10.4 2.5h3.2v8.4l3.2-3.2 2.3 2.3-7.1 7.1-7.1-7.1 2.3-2.3 3.2 3.2zM4 18.5h16v3H4z']],
      retry: [['s', 'M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5']]
    },
    duo: {
      settings: [['t', CIRCLE], ['s', 'M7.5 9.5h9M7.5 14.5h9'], ['f', 'M10 7.6a1.9 1.9 0 1 1 0 3.8 1.9 1.9 0 0 1 0-3.8zM14 12.6a1.9 1.9 0 1 1 0 3.8 1.9 1.9 0 0 1 0-3.8z']],
      down: [['t', CIRCLE], ['s', 'M12 7v9.5M8 12.5l4 4 4-4']],
      up: [['t', CIRCLE], ['s', 'M12 17V7.5M8 11.5l4-4 4 4']],
      plus: [['t', CIRCLE], ['s', 'M12 7.5v9M7.5 12h9']],
      pause: [['t', CIRCLE], ['s', 'M10 8.5v7M14 8.5v7']],
      play: [['t', CIRCLE], ['f', 'M10 8.3v7.4a.6.6 0 0 0 .9.5l5.8-3.7a.6.6 0 0 0 0-1l-5.8-3.7a.6.6 0 0 0-.9.5z']],
      file: [['t', 'M6 2h8l6 6v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2z'], ['s', 'M14 2v6h6M8.5 13h7M8.5 17h5']],
      close: [['t', CIRCLE], ['s', 'M15 9l-6 6M9 9l6 6']],
      save: [['t', CIRCLE], ['s', 'M12 6.5v8M8.5 11.5l3.5 3.5 3.5-3.5M8 17.5h8']],
      retry: [['t', CIRCLE], ['s', 'M7.5 12a4.5 4.5 0 1 0 1.5-3.4L7.5 10M7.5 7v3h3']]
    }
  }
  const ICONS = ICON_SETS[THEMES[THEME].icons]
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
      if (kind === 't') { p.setAttribute('fill', 'currentColor'); p.setAttribute('fill-opacity', '0.16'); p.setAttribute('stroke', 'none') }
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
    return `${v >= 100 || i === 0 ? Math.round(v) : v.toFixed(1)} ${UNITS[i]}`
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
  const pct = p => `${Math.floor((p || 0) * 1000) / 10}%`.replace('.0%', '%')
  const STATUS_TEXT = {
    downloading: 'Downloading',
    seeding: 'Done · sharing',
    paused: 'Paused',
    metadata: 'Finding peers',
    error: 'Problem'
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
    const focusable = openSheetEl.querySelector('textarea, input:not(.sr-only), button:not([hidden])')
    if (focusable && id !== 'sheet-detail') setTimeout(() => focusable.focus({ preventScroll: true }), 250)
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
      toast('Signed in. Welcome to the orchard.', 'ok')
    } catch (e) {
      err.textContent = e.message
      $('#login').hidden = false
    }
  }
  $('#login-form').addEventListener('submit', e => {
    e.preventDefault()
    signIn($('#login-secret').value)
  })

  // ---------- list ----------
  let torrents = []
  let filter = 'all'
  const cards = new Map()

  const matches = (t, f) => f === 'all' ||
    (f === 'active' && (t.status === 'downloading' || t.status === 'metadata')) ||
    (f === 'done' && t.status === 'seeding') ||
    (f === 'paused' && (t.status === 'paused' || t.status === 'error'))

  document.querySelectorAll('.chip').forEach(chip => chip.addEventListener('click', () => {
    filter = chip.dataset.filter
    document.querySelectorAll('.chip').forEach(c => {
      const on = c === chip
      c.classList.toggle('is-active', on)
      c.setAttribute('aria-selected', String(on))
    })
    renderList()
  }))

  function buildCard (t) {
    const refs = {}
    refs.name = h('h3', { class: 'card-name' })
    refs.pill = h('span', { class: 'pill' })
    refs.files = h('span')
    refs.toggle = h('button', { class: 'card-toggle', type: 'button' })
    refs.fill = h('div', { class: 'bar-fill' })
    refs.left = h('span')
    refs.right = h('span')
    refs.toggle.addEventListener('click', e => {
      e.stopPropagation()
      togglePause(refs.t)
    })
    const li = h('li', { class: 'card', tabindex: '0' },
      h('div', { class: 'card-top' },
        h('div', { class: 'card-main' }, refs.name, h('div', { class: 'card-sub' }, refs.pill, refs.files)),
        refs.toggle),
      h('div', { class: 'bar' }, refs.fill),
      h('div', { class: 'card-meta' }, refs.left, refs.right))
    li.addEventListener('click', () => openDetail(refs.t.infoHash))
    li.addEventListener('keydown', e => { if (e.key === 'Enter') openDetail(refs.t.infoHash) })
    refs.el = li
    return refs
  }

  function updateCard (refs, t) {
    refs.t = t
    refs.el.className = `card s-${t.status}`
    refs.name.textContent = t.name
    refs.pill.textContent = STATUS_TEXT[t.status] || t.status
    refs.files.textContent = t.fileCount ? `${t.fileCount} file${t.fileCount === 1 ? '' : 's'}` : ''
    refs.fill.style.width = `${Math.max(0, Math.min(1, t.progress)) * 100}%`
    const running = t.status === 'downloading' || t.status === 'seeding' || t.status === 'metadata'
    refs.toggle.replaceChildren(icon(running ? 'pause' : t.status === 'error' ? 'retry' : 'play'))
    refs.toggle.setAttribute('aria-label', running ? `Pause ${t.name}` : `Resume ${t.name}`)
    refs.toggle.hidden = t.status === 'error' && /^Blocked/.test(t.error || '')

    refs.left.textContent = t.status === 'metadata'
      ? 'Getting file list…'
      : t.length ? `${pct(t.progress)} · ${bytes(t.downloaded)} of ${bytes(t.length)}` : pct(t.progress)

    refs.right.replaceChildren()
    if (t.status === 'downloading') {
      refs.right.append(h('span', { class: 'down', text: `↓ ${speed(t.downloadSpeed)}` }))
      const left = eta(t.eta)
      if (left) refs.right.append(` · ${left}`)
    } else if (t.status === 'seeding') {
      refs.right.append(h('span', { class: 'up', text: `↑ ${speed(t.uploadSpeed)}` }), ` · ${t.peers} peers`)
    } else if (t.status === 'metadata') {
      refs.right.textContent = `${t.peers} peers`
    } else if (t.status === 'error') {
      refs.right.textContent = t.error || ''
    }
  }

  function renderList () {
    const counts = { all: 0, active: 0, done: 0, paused: 0 }
    for (const t of torrents) for (const f of Object.keys(counts)) if (matches(t, f)) counts[f]++
    document.querySelectorAll('[data-count]').forEach(el => { el.textContent = counts[el.dataset.count] })

    const list = $('#list')
    const seen = new Set()
    const visible = torrents.filter(t => matches(t, filter))
    visible.forEach((t, i) => {
      seen.add(t.infoHash)
      let refs = cards.get(t.infoHash)
      if (!refs) {
        refs = buildCard(t)
        cards.set(t.infoHash, refs)
      }
      updateCard(refs, t)
      if (list.children[i] !== refs.el) list.insertBefore(refs.el, list.children[i] || null)
    })
    for (const [hash, refs] of cards) {
      if (!seen.has(hash)) {
        refs.el.remove()
        if (!torrents.some(t => t.infoHash === hash)) cards.delete(hash)
      }
    }
    const empty = $('#empty')
    empty.hidden = visible.length > 0
    if (!empty.hidden) {
      empty.querySelector('h2').textContent = torrents.length ? 'Nothing here' : 'Your orchard is empty'
    }
  }

  // ---------- polling ----------
  let pollTimer = null
  let polling = false
  let offlineShown = false
  async function refresh () {
    try {
      const data = await api('/api/torrents')
      torrents = data.torrents
      $('#speed-down').textContent = speed(data.stats.downloadSpeed)
      $('#speed-up').textContent = speed(data.stats.uploadSpeed)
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
    const running = t.status === 'downloading' || t.status === 'seeding' || t.status === 'metadata'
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
      toast(`Added “${added.name}”`, 'ok')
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
  const RING = 213.63

  async function openDetail (infoHash) {
    detailHash = infoHash
    $('#detail-files').replaceChildren()
    $('#detail-stats').replaceChildren()
    openSheet('sheet-detail')
    await refreshDetail()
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

  function stat (label, value) {
    return h('div', { class: 'stat' }, h('dt', { text: label }), h('dd', { text: value }))
  }

  let renderedFilesFor = null
  function renderDetail (d) {
    $('#detail-name').textContent = d.name
    const pill = $('#detail-status')
    pill.className = `pill s-${d.status}`
    pill.textContent = STATUS_TEXT[d.status] || d.status
    $('#detail-ring').className = `ring s-${d.status}`
    $('#detail-ring-fill').style.strokeDashoffset = String(RING * (1 - (d.progress || 0)))
    $('#detail-percent').textContent = d.status === 'metadata' ? '…' : pct(d.progress)

    const errBox = $('#detail-error')
    errBox.hidden = !d.error
    errBox.textContent = d.error || ''

    $('#detail-stats').replaceChildren(
      stat('Size', d.length ? bytes(d.length) : '—'),
      stat('Downloaded', bytes(d.downloaded)),
      stat('Download speed', speed(d.downloadSpeed)),
      stat('Upload speed', speed(d.uploadSpeed)),
      stat('Peers', String(d.peers)),
      stat(d.status === 'downloading' ? 'Time left' : 'Added',
        d.status === 'downloading' ? (eta(d.eta).replace(' left', '') || '—') : new Date(d.addedAt).toLocaleDateString())
    )

    const running = d.status === 'downloading' || d.status === 'seeding' || d.status === 'metadata'
    const toggle = $('#detail-toggle')
    toggle.replaceChildren(icon(running ? 'pause' : 'play'), running ? 'Pause' : 'Resume')
    toggle.hidden = d.status === 'error' && /^Blocked/.test(d.error || '')

    const list = $('#detail-files')
    const files = d.files || []
    if (files.length === 0) {
      list.replaceChildren(h('li', { class: 'muted small', text: d.status === 'metadata' ? 'The file list appears once a peer shares it.' : 'No files yet.' }))
      renderedFilesFor = null
      return
    }
    const canOpen = running && d.status !== 'metadata'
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
      if (files.length > LIMIT) rows.push(h('li', { class: 'muted small', text: `…and ${files.length - LIMIT} more files` }))
      list.replaceChildren(...rows)
    }
    files.slice(0, LIMIT).forEach((f, i) => {
      const row = list.children[i]
      if (!row || !row._bar) return
      const p = f.progress == null ? 0 : f.progress
      row._bar.style.width = `${p * 100}%`
      row._barWrap.classList.toggle('done', p >= 1)
      row._meta.textContent = f.progress == null ? bytes(f.length) : `${bytes(f.length)} · ${pct(p)}`
    })
  }

  function fileRow (d, f, canOpen, shownPath) {
    const url = `/api/torrents/${d.infoHash}/files/${f.index}`
    const bar = h('span')
    const barWrap = h('div', { class: 'file-bar' }, bar)
    const meta = h('div', { class: 'file-meta' })
    const actions = h('div', { class: 'file-actions' })
    if (canOpen) {
      const kind = mediaKind(f.name)
      if (kind) {
        const play = h('button', { class: 'icon-btn', type: 'button', 'aria-label': `Open ${f.name}` }, icon('play'))
        play.addEventListener('click', () => openViewer(kind, url, f.name))
        actions.append(play)
      }
      actions.append(h('a', { class: 'icon-btn', href: `${url}?download=1`, download: '', 'aria-label': `Save ${f.name}` }, icon('save')))
    }
    const li = h('li', { class: 'file' },
      h('div', { class: 'file-info' }, h('div', { class: 'file-name', text: shownPath || f.name }), meta, barWrap),
      actions)
    li._bar = bar
    li._barWrap = barWrap
    li._meta = meta
    return li
  }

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
    $('#remove-name').textContent = detail.name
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
    body.replaceChildren(el, h('p', { class: 'muted small', text: name }))
    $('#viewer').hidden = false
  }
  function closeViewer () {
    const body = $('#viewer-body')
    body.querySelectorAll('video, audio').forEach(m => { m.pause(); m.removeAttribute('src'); m.load() })
    body.replaceChildren()
    $('#viewer').hidden = true
  }
  $('#viewer-close').addEventListener('click', closeViewer)

  // ---------- look picker ----------
  const picker = $('#theme-picker')
  for (const [key, t] of Object.entries(THEMES)) {
    const btn = h('button', {
      class: `theme-option${key === THEME ? ' is-active' : ''}`,
      type: 'button',
      role: 'radio',
      'aria-checked': String(key === THEME)
    }, h('img', { src: `/icons/icon-${key}.svg`, alt: '', width: '40', height: '40' }), h('span', { text: t.name }))
    btn.addEventListener('click', () => {
      try { localStorage.setItem('al-theme', key) } catch {}
      location.reload()
    })
    picker.append(btn)
  }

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
