import test from 'node:test'
import assert from 'node:assert/strict'
import { rarestFirst } from '../server/rarest.js'

test('pieces are asked for rarest first, each one once', () => {
  const availability = [3, 1, 2, 1, 5, 2]
  const next = rarestFirst(availability)
  const all = () => true
  const order = Array.from({ length: 7 }, () => next(all))
  assert.deepEqual(order.slice(0, 2).sort(), [1, 3])
  assert.deepEqual(order.slice(2, 4).sort(), [2, 5])
  assert.deepEqual(order.slice(4), [0, 4, -1])

  // A new search starts over, sees what changed, and keeps to its filter.
  availability[4] = 0
  assert.equal(next(i => i !== 1), 4)
  assert.equal(next(() => false), -1)
})
