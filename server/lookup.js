// The address check behind both outbound guards: server/egress.js on computers
// and Android, ios/engine/egress.js on the iPhone.

import dns from 'node:dns'

export function blocked (host) {
  const err = new Error(`Blocked outbound request to private address ${host}`)
  err.code = 'EBLOCKEDPRIVATE'
  return err
}

/** A DNS lookup that fails if any address it finds is blocked. */
export const makeLookup = isBlocked => (hostname, options, callback) => {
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
