// Outbound HTTP on the iPhone, in place of server/egress.js.
//
// iOS doesn't let apps run WebAssembly, and the fetch in Node.js needs it. So
// requests go through node-fetch, which uses Node's own http module. The rule
// is the same: the real IP address of every connection is checked, redirects
// included, and anything on this phone or the local network is refused.

import http from 'node:http'
import https from 'node:https'
import net from 'node:net'
import nodeFetch from 'node-fetch'
import { blocked, makeLookup } from '../../server/lookup.js'
import { isLocalOrPrivateHost } from '../../server/sanitize.js'

let agents = {} // empty until the guard is installed, and then nothing goes out without it

const guarded = (Agent, isBlocked) => {
  const lookup = makeLookup(isBlocked)
  return new class extends Agent {
    createConnection (options, callback) {
      const host = String(options.host).replace(/^\[|\]$/g, '')
      // IP literals skip DNS, so check them here.
      if (net.isIP(host) && isBlocked(host)) {
        process.nextTick(callback, blocked(host))
        return
      }
      return super.createConnection({ ...options, lookup }, callback)
    }
  }({ keepAlive: true, timeout: 30_000 })
}

export default async function fetch (url, options = {}) {
  const headers = Object.keys(options.headers || {}).map(name => name.toLowerCase())
  const res = await nodeFetch(url, {
    signal: AbortSignal.timeout(60_000),
    ...options,
    compress: !headers.includes('range'), // part of a compressed file can't be unpacked
    // Asked again for every redirect.
    agent: to => {
      const agent = agents[to.protocol]
      if (!agent) throw new Error(`Blocked outbound request over ${to.protocol}`)
      return agent
    }
  })
  // The rest of the server expects a web stream, which it only reads or cancels.
  res.body.cancel = async () => { res.body.destroy() }
  return res
}

/** `isBlocked` can be swapped in tests; the app always uses the default. */
export function installEgressGuard ({ isBlocked = isLocalOrPrivateHost } = {}) {
  for (const agent of Object.values(agents)) agent.destroy()
  agents = { 'http:': guarded(http.Agent, isBlocked), 'https:': guarded(https.Agent, isBlocked) }
  globalThis.fetch = fetch
}
