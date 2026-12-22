// Collects the licence of everything that goes into the Android or iPhone app,
// so the app can show them. Fails the build if a library comes without any licence.

import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const here = path.dirname(fileURLToPath(import.meta.url))
const read = f => fs.readFileSync(f, 'utf8').replace(/\r\n?/g, '\n').trim()

export function licences (bundledFiles, phone = 'android') {
  const folders = new Set()
  for (const file of bundledFiles) {
    const m = /^(.*node_modules\/(?:@[^/]+\/)?[^/]+)\//.exec(file)
    if (m) folders.add(m[1])
  }
  const parts = [
    ['ElectroMagnet', read(path.join(here, '../../LICENSE'))],
    [`Node.js for ${phone === 'ios' ? 'iPhone' : 'Android'} (nodejs-mobile)`, read(path.join(here, 'licenses/nodejs.txt'))]
  ]
  // iOS has its own copy of libc++, so only the Android app carries one.
  if (phone === 'android') parts.push(['LLVM libc++', read(path.join(here, 'licenses/libcxx.txt'))])
  const libraries = [...folders].map(folder => {
    const pkg = JSON.parse(read(path.join(folder, 'package.json')))
    const name = pkg.license?.type || pkg.license || pkg.licenses?.map(l => l.type).join(' or ')
    const texts = fs.readdirSync(folder).filter(f => /^(licen[cs]e|copying|notice)/i.test(f)).sort().map(f => read(path.join(folder, f)))
    if (!name && !texts.length) throw new Error(`No licence found for ${folder}`)
    const author = typeof pkg.author === 'string' ? pkg.author : pkg.author?.name
    // Some libraries only name their licence; then say so, with who made it.
    return [`${pkg.name} ${pkg.version}`, texts.join('\n\n') || `Licence: ${name}${author ? `\nCopyright ${author.replace(/\s*<[^>]*>/, '')}` : ''}`]
  }).sort((a, b) => a[0].localeCompare(b[0]))
  return parts.concat(libraries).map(([title, text]) => `${title}\n${'='.repeat(title.length)}\n\n${text}\n`).join('\n\n')
}
