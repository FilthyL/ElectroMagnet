// Outbound HTTP guard.
//
// Trackers and web seeds are URLs chosen by whoever made the torrent. Even
// after filtering the URLs themselves (see sanitize.js) a public hostname can
// resolve to, or redirect to, a private address. This installs a global fetch
// dispatcher that checks the *actual* IP of every outbound connection and
// refuses anything on this machine or the local network.

import net from 'node:net'
import { Agent, buildConnector, setGlobalDispatcher } from 'undici'
import { blocked, makeLookup } from './lookup.js'
import { isLocalOrPrivateHost } from './sanitize.js'

/** `isBlocked` can be swapped in tests; the app always uses the default. */
export function installEgressGuard ({ isBlocked = isLocalOrPrivateHost } = {}) {
  const connector = buildConnector({ lookup: makeLookup(isBlocked), timeout: 15_000 })
  const guardedConnect = (opts, callback) => {
    const host = (opts.hostname || '').replace(/^\[|\]$/g, '')
    // IP literals skip DNS, so check them here.
    if (net.isIP(host) && isBlocked(host)) {
      return queueMicrotask(() => callback(blocked(host), null))
    }
    return connector(opts, callback)
  }
  setGlobalDispatcher(new Agent({
    connect: guardedConnect,
    maxRedirections: 0,
    headersTimeout: 20_000,
    bodyTimeout: 30_000
  }))
}
