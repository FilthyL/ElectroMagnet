// Picks which piece of a torrent to ask for next: the rarest one, as WebTorrent
// does. WebTorrent looks through every piece again for each attempt, which can
// take seconds near the end of a download when JavaScript runs slowly, as it
// does on an iPhone (iOS doesn't let apps compile it). This looks through them
// once and remembers the order for the attempts that follow.

/** `availability[i]` is how many peers have piece i. */
export function rarestFirst (availability) {
  let wanted = null
  let groups = [] // groups[n]: the pieces that n peers have, still to be tried

  /** A random one of the rarest pieces that `filter` accepts, or -1. Repeated with the same filter, the next one. */
  return filter => {
    if (filter !== wanted) {
      wanted = filter
      groups = []
      for (let i = 0; i < availability.length; i++) {
        if (filter(i)) (groups[availability[i]] ??= []).push(i)
      }
    }
    for (const group of groups) {
      if (!group?.length) continue
      const at = Math.random() * group.length | 0
      const piece = group[at]
      group[at] = group[group.length - 1]
      group.pop()
      return piece
    }
    return -1
  }
}
