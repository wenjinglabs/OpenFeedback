// Exercise v0.2 -> current -> v0.2, plus optional v0.1 -> current, using disposable data.
// Both processes have notification delivery suspended. No external API is used.
const assert = require('node:assert/strict')
const { spawn } = require('node:child_process')
const { once } = require('node:events')
const fs = require('node:fs')
const http = require('node:http')
const os = require('node:os')
const path = require('node:path')
const { setTimeout: pause } = require('node:timers/promises')
const { randomBytes } = require('node:crypto')

async function run(binary, dir, check, hasChannels = true) {
  const probe = http.createServer()
  probe.listen(0, '127.0.0.1')
  await once(probe, 'listening')
  const addr = '127.0.0.1:' + probe.address().port
  await new Promise((resolve) => probe.close(resolve))
  const origin = 'http://' + addr
  const env = Object.fromEntries(
    Object.entries(process.env).filter(([key]) => !key.toUpperCase().startsWith('OF_')),
  )
  const child = spawn(path.resolve(binary), [], {
    cwd: dir,
    windowsHide: true,
    stdio: 'inherit',
    env: { ...env, OF_ADDR: addr, OF_DATA: dir, OF_PAUSE_NOTIFICATIONS: '1' },
  })
  let cookie = ''
  async function api(method, route, body, code) {
    const headers = { 'Content-Type': 'application/json', Connection: 'close' }
    if (route.startsWith('/api/admin/')) {
      headers['X-OpenFeedback'] = '1'
      if (cookie) headers.Cookie = cookie
    }
    if (code) headers.Authorization = 'Bearer ' + code
    const response = await fetch(origin + route, {
      method,
      headers,
      body: JSON.stringify(body),
      signal: AbortSignal.timeout(5000),
    })
    assert.ok(response.ok, method + ' ' + route + ' returned ' + response.status)
    if (response.headers.has('set-cookie')) cookie = response.headers.get('set-cookie').split(';')[0]
    if (route.startsWith('/api/admin/files/')) return response.text()
    return response.json()
  }
  try {
    for (let i = 0; i < 100; i++) {
      if (child.exitCode !== null) throw new Error('Server stopped before startup')
      if (await api('GET', '/healthz').then((r) => r.ok).catch(() => false)) break
      await pause(75)
    }
    const token = fs.readFileSync(path.join(dir, 'admin-token'), 'utf8').trim()
    await api('POST', '/api/admin/login', { token })
    if (hasChannels) assert.equal((await api('GET', '/api/admin/channels')).paused, true)
    await check(api)
  } finally {
    if (child.exitCode === null && child.signalCode === null) {
      const stopped = once(child, 'exit')
      child.kill()
      await stopped
    }
  }
}

async function upgradeV1(legacy, current) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'openfeedback-v1-'))
  let receipt
  try {
    await run(legacy, dir, async (api) => {
      await api('POST', '/api/admin/projects', { slug: 'v1', name: 'Old project' })
      receipt = await api('POST', '/api/projects/v1/feedback', { text: 'Original report' })
    }, false)
    assert.ok(!fs.existsSync(path.join(dir, 'notify-key')))
    await run(current, dir, async (api) => {
      const original = await api('GET', '/api/thread', undefined, receipt.code)
      assert.equal(original.messages[0].text, 'Original report')
      assert.equal(original.name, 'Old project')
      assert.equal(fs.statSync(path.join(dir, 'notify-key')).size, 32)
      const list = await api('GET', '/api/admin/channels')
      assert.equal(list.channels.length, 0)
      await api('POST', '/api/admin/channels', {
        kind: 'webhook', enabled: false, events: ['feedback.created'],
        url: 'https://receiver.example.invalid/feedback',
      })
    })
    console.log('v0.1 upgrade checks passed')
  } finally {
    fs.rmSync(dir, { recursive: true, force: true, maxRetries: 5 })
  }
}

async function main() {
  const [previous, current, legacy] = process.argv.slice(2)
  assert.ok(previous && current, 'Usage: node tests/upgrade.cjs <v0.2 binary> <new binary>')
  if (legacy) await upgradeV1(legacy, current)
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'openfeedback-upgrade-'))
  const channelPath = '/api/admin/channels'
  const ticketPath = '/api/admin/tickets/1'
  const secret = randomBytes(32).toString('hex')
  let receipt, second
  try {
    await run(previous, dir, async (api) => {
      await api('POST', '/api/admin/projects', { slug: 'demo', name: '笔记' })
      await api('POST', channelPath, {
        kind: 'webhook', name: 'Test', enabled: true, project: 'demo',
        events: ['feedback.created', 'feedback.followup', 'feedback.high'],
        url: 'https://receiver.example.invalid/feedback', secret,
      })
      await api('POST', channelPath, {
        kind: 'smtp', name: 'Mail', enabled: false, events: ['feedback.created'],
        host: 'smtp.example.invalid', port: 587, tls: 'starttls',
        user: 'mail', password: secret, from: 'sender@example.invalid', to: 'team@example.invalid',
      })
      receipt = await api('POST', '/api/projects/demo/feedback', {
        text: '同步失败', kind: 'bug', contact: 'contact@example.invalid', version: '1.0',
        files: [{ name: 'sample.log', data: Buffer.from('test log').toString('base64') }],
      })
      await api('PATCH', ticketPath, { revision: 1, text: 'private note', note: true, priority: 'high' })
    })
    const keys = () => ['admin-token', 'notify-key'].map((name) => fs.readFileSync(path.join(dir, name)))
    const before = keys()
    const check = async (api, revision, pending) => {
      const ticket = await api('GET', ticketPath)
      assert.equal(ticket.id, receipt.id)
      assert.equal(ticket.name, '笔记')
      assert.equal(ticket.priority, 'high')
      assert.equal(ticket.contact, 'contact@example.invalid')
      assert.equal(ticket.messages[1].text, 'private note')
      assert.equal(await api('GET', '/api/admin/files/' + ticket.files[0].id), 'test log')
      const thread = await api('GET', '/api/thread', undefined, receipt.code)
      assert.equal(thread.messages[0].text, '同步失败')
      assert.doesNotMatch(JSON.stringify(thread), /private note|contact@example|sample\.log/)
      const { channels } = await api('GET', channelPath)
      assert.equal(channels.length, 2)
      assert.ok(!JSON.stringify(channels).includes(secret))
      assert.doesNotMatch(JSON.stringify(channels), /receiver\.example|locked/)
      assert.equal(channels[0].signed, true)
      assert.equal(channels[0].pending, pending)
      assert.equal(channels[1].config.host, 'smtp.example.invalid')
      for (const { config } of channels) assert.equal(config.revision, revision)
      assert.ok(before.every((b, i) => b.equals(keys()[i])), 'Unexpected key rotation')
      return channels
    }
    await run(current, dir, async (api) => {
      const channels = await check(api, 1, 2)
      for (const { config } of channels) {
        await api('POST', channelPath, { ...config, name: config.name + ' edited' })
      }
      await api('PATCH', ticketPath, { revision: 2, text: 'reply', status: 'done' })
      await api('POST', '/api/thread', { text: 'follow-up' }, receipt.code)
      second = await api('POST', '/api/projects/demo/feedback', { text: 'Rust' })
    })
    await run(previous, dir, async (api) => {
      const channels = await check(api, 2, 4)
      assert.equal(channels[0].config.name, 'Test edited')
      assert.equal((await api('GET', '/api/thread', undefined, second.code)).title, 'Rust')
      const original = await api('GET', '/api/thread', undefined, receipt.code)
      assert.equal(original.status, 'new')
      assert.deepEqual(original.messages.map((m) => m.text), ['同步失败', 'reply', 'follow-up'])
      // A blank password or URL must still resolve to the encrypted value.
      for (const { config } of channels) await api('POST', channelPath, config)
    })
    console.log('Upgrade and rollback checks passed')
  } finally {
    fs.rmSync(dir, { recursive: true, force: true, maxRetries: 5 })
  }
}
main().catch((err) => {
  console.error(err)
  process.exitCode = 1
})
