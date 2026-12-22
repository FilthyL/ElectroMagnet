// Outbound HTTP guard.
//
// Trackers and web seeds are URLs chosen by whoever made the torrent. Even
// after filtering the URLs themselves (see sanitize.js) a public hostname can
// resolve to, or redirect to, a private address. This installs a global fetch
// dispatcher that checks the *actual* IP of every outbound connection and
// refuses anything on this machine or the local network.

import dns from 'node:dns'
import net from 'node:net'
import { Agent, buildConnector, setGlobalDispatcher } from 'undici'
import { isLocalOrPrivateHost } from './sanitize.js'

function blocked (host) {
  const err = new Error(`Blocked outbound request to private address ${host}`)
  err.code = 'EBLOCKEDPRIVATE'
  return err
}

const makeLookup = isBlocked => (hostname, options, callback) => {
  dns.lookup(hostname, { ...options, all: true }, (err, addresses) => {
    if (err) return callback(err)
    const list = Array.isArray(addresses) ? addresses : [{ address: addresses, family: options.family }]
    if (list.length === 0) return callback(new Error(`No address for ${hostname}`))
    for (const entry of list) {
      if (isBlocked(entry.address)) return callback(blocked(hostname))
    }
    if (options.all) return callback(null, list)
    callback(null, list[0].address, list[0].family)
  })
}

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
