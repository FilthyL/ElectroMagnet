// Runs before anything is drawn, so that the grey dark mode never starts with a black flash.
'use strict'

;(() => {
  const bar = document.querySelector('meta[name=theme-color][media*=dark]')
  const black = bar.content
  window.showGrey = on => {
    document.documentElement.classList.toggle('grey', on)
    bar.content = on ? '#252628' : black
  }
  try { window.showGrey(localStorage.getItem('grey') === '1') } catch {}
})()
