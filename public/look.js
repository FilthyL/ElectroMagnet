// Runs before anything is drawn, so that a dark page never starts with a bright flash, nor a grey one with black.
'use strict'

;(() => {
  const root = document.documentElement
  const system = matchMedia('(prefers-color-scheme: dark)')
  // Web viewers from 2019 and 2020 don't notice that the phone is in dark mode, so the Android app says it.
  const night = / Night ElectromagnetPhone$/.test(navigator.userAgent)
  const bar = document.querySelector('meta[name=theme-color][media*=dark]')
  const black = bar.content
  const showDark = () => { root.classList.toggle('dark', night || system.matches) }
  window.showGrey = on => {
    root.classList.toggle('grey', on)
    bar.content = on ? '#252628' : black
  }
  showDark()
  system.addListener(showDark)
  try { window.showGrey(localStorage.getItem('grey') === '1') } catch {}
})()
