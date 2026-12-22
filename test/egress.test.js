import { test, before, after } from 'node:test'
import assert from 'node:assert/strict'
import http from 'node:http'
import { installEgressGuard } from '../server/egress.js'

let server, port
let hits = 0

before(async () => {
  server = http.createServer((req, res) => {
    hits++
    if (req.url === '/redirect') {
      res.writeHead(302, { Location: `http://127.0.0.2:${port}/secret` })
      return res.end()
    }
    res.end('ok')
  })
  await new Promise(resolve => server.listen(0, '0.0.0.0', resolve))
  port = server.address().port
})
after(() => server.close())

const isBlockedError = err => {
  assert.equal(err.cause?.code, 'EBLOCKEDPRIVATE')
  return true
}

test('outbound requests to private addresses are refused', async () => {
  installEgressGuard()
  hits = 0
  await assert.rejects(fetch(`http://127.0.0.1:${port}/`), isBlockedError)
  await assert.rejects(fetch('http://192.168.1.1/'), isBlockedError)
  await assert.rejects(fetch('http://169.254.169.254/'), isBlockedError)
  await assert.rejects(fetch('http://[::1]/'), isBlockedError)
  assert.equal(hits, 0)
})

test('host names that resolve to private addresses are refused', async () => {
  installEgressGuard()
  hits = 0
  await assert.rejects(fetch(`http://localhost:${port}/`), isBlockedError)
  assert.equal(hits, 0)
})

test('redirects to a blocked address are refused', async () => {
  // Treat 127.0.0.1 as the public site and 127.0.0.2 as the private one.
  installEgressGuard({ isBlocked: ip => ip === '127.0.0.2' })
  hits = 0
  assert.equal(await (await fetch(`http://127.0.0.1:${port}/`)).text(), 'ok')
  await assert.rejects(fetch(`http://127.0.0.1:${port}/redirect`), isBlockedError)
  assert.equal(hits, 2) // the page and the redirect itself, never /secret
  installEgressGuard()
})
