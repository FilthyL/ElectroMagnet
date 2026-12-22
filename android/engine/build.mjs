// Packs the server and its libraries into one file for the Android app.
// Usage: node build.mjs <output file> [entry file]

import { build } from 'esbuild'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { licences } from './licenses.mjs'

const here = path.dirname(fileURLToPath(import.meta.url))

// Native add-ons that don't exist for Android. The libraries work without them:
// no WebRTC peers (used by browsers) and no uTP, so ordinary TCP peers only.
const WITHOUT = {
  'webrtc-polyfill': 'export const RTCPeerConnection = undefined, RTCSessionDescription = undefined, RTCIceCandidate = undefined; export default {}',
  'utp-native': 'module.exports = {}',
  'fs-native-extensions': 'module.exports = null',
  bufferutil: 'throw new Error("not on Android")',
  'utf-8-validate': 'throw new Error("not on Android")'
}

const result = await build({
  entryPoints: [process.argv[3] || path.join(here, 'main.js')],
  outfile: process.argv[2],
  inject: [path.join(here, 'polyfill.js')],
  bundle: true,
  platform: 'node',
  format: 'esm',
  target: 'node18',
  minify: true,
  legalComments: 'none',
  logLevel: 'warning',
  metafile: true,
  // server/index.js starts itself when it is the file being run; here it never is.
  define: { 'import.meta.url': '"file:///engine"' },
  banner: { js: 'import { createRequire as engineRequire } from "node:module"; const require = engineRequire("file:///engine");' },
  plugins: [{
    name: 'without-native-addons',
    setup (b) {
      b.onResolve({ filter: /^[a-z0-9-]+$/ }, a => Object.hasOwn(WITHOUT, a.path) ? { path: a.path, namespace: 'without' } : undefined)
      b.onLoad({ filter: /.*/, namespace: 'without' }, a => ({ contents: WITHOUT[a.path] }))
    }
  }]
})
if (Object.keys(result.metafile.inputs).some(f => f.endsWith('.node'))) throw new Error('A native add-on got into the bundle')

const pub = path.join(path.dirname(process.argv[2]), 'public')
fs.mkdirSync(pub, { recursive: true })
fs.writeFileSync(path.join(pub, 'licenses.txt'), licences(Object.keys(result.metafile.inputs)))
