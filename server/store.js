// A thin wrapper around the normal file store. Its only job is a last line of
// defence: if a torrent (for example one whose file list arrived from a peer
// via a magnet link) would place any file outside the downloads folder, the
// store refuses every read, write and delete instead of touching the disk.

import path from 'node:path'
import FSChunkStore from 'fs-chunk-store'
import { diskPath } from './sanitize.js'

export function createSafeStoreClass (downloadRoot, onBlocked) {
  const root = path.resolve(downloadRoot)

  return class SafeStore extends FSChunkStore {
    constructor (chunkLength, opts = {}) {
      super(chunkLength, opts)
      // fs-chunk-store has already computed absolute paths at this point but
      // has not opened anything yet (files open lazily).
      const optsRoot = opts.path ? path.resolve(opts.path) : null
      const bad = optsRoot !== root ||
        this.files.some(f => !f.path.startsWith(root + path.sep))
      // Files open lazily, so the final names can still be set here.
      if (!bad && opts.files) this.files.forEach((f, i) => { f.path = path.join(root, diskPath(opts.files[i].path)) })
      if (bad) {
        this.blocked = new Error('Blocked: torrent tried to write outside the downloads folder')
        this.files = []
        const infoHash = opts.torrent?.infoHash
        queueMicrotask(() => onBlocked(infoHash, this.blocked))
      }
    }

    put (index, buf, cb = () => {}) {
      if (this.blocked) return queueMicrotask(() => cb(this.blocked))
      return super.put(index, buf, cb)
    }

    get (index, opts, cb = () => {}) {
      if (typeof opts === 'function') return this.get(index, null, opts)
      if (this.blocked) return queueMicrotask(() => cb(this.blocked))
      return super.get(index, opts, cb)
    }

    destroy (cb = () => {}) {
      if (this.blocked) return queueMicrotask(() => cb(null))
      return super.destroy(cb)
    }
  }
}
