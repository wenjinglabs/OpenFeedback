// Run after building the app. See CONTRIBUTING.md.
const { chromium } = require('playwright')
const assert = require('node:assert/strict')
const { spawn } = require('node:child_process')
const http = require('node:http')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const { once } = require('node:events')
const { setTimeout: pause } = require('node:timers/promises')

async function main() {
  const binary = path.resolve(process.argv[2] || 'openfeedback')
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'openfeedback-test-'))
  const host = http.createServer()
  const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH || undefined })
  let child
  try {
    host.listen(0, '127.0.0.1')
    await once(host, 'listening')
    const widgetOrigin = 'http://127.0.0.1:' + host.address().port
    const port = http.createServer()
    port.listen(0, '127.0.0.1')
    await once(port, 'listening')
    const addr = '127.0.0.1:' + port.address().port
    const base = 'http://' + addr
    port.close()
    const env = Object.fromEntries(
      Object.entries(process.env).filter(([key]) => !key.toUpperCase().startsWith('OF_')),
    )
    child = spawn(binary, [], {
      windowsHide: true,
      env: { ...env, OF_DATA: dir, OF_ADDR: addr },
      stdio: 'inherit',
    })
    for (let i = 0; i < 60; i++) {
      if (
        await fetch(base + '/healthz')
          .then((r) => r.ok)
          .catch(() => false)
      )
        break
      await pause(100)
    }
    const errors = []
    const admin = await browser.newPage({ locale: 'zh-CN', viewport: { width: 1360, height: 840 } })
    const user = await browser.newPage({ locale: 'en-US', viewport: { width: 390, height: 844 } })
    for (const page of [admin, user]) {
      page.on('pageerror', (e) => errors.push(e.message))
      page.setDefaultTimeout(5500)
    }
    await admin.goto(base)
    await admin.fill('#login input', fs.readFileSync(path.join(dir, 'admin-token'), 'utf8').trim())
    await admin.click('#login button')
    await admin.click('#add')
    await admin.fill('#config input[name=name]', 'Test Notes')
    assert.equal(await admin.inputValue('input[name=slug]'), 'test-notes')
    await admin.click('#config button')
    await admin.waitForSelector('#qrrow img')
    assert.equal(await admin.innerText('#sample'), base + '/p/test-notes')
    await admin.click('[data-i="1"]')
    const snippet = await admin.innerText('#sample')
    await admin.click('#dismiss')
    host.on('request', (_, res) => {
      res.setHeader('Content-Type', 'text/html; charset=utf-8')
      res.end('<!doctype html><title>Widget host</title>' + snippet)
    })
    await user.goto(widgetOrigin)
    assert.equal(user.frames().filter((f) => f.url().startsWith(base)).length, 0)
    await user.click('button.launch')
    const frame = user.frameLocator('iframe')
    await frame.locator('.kinds label').nth(1).click()
    await frame.locator('#body').fill('Add dark mode\nEspecially on mobile')
    await frame.locator('#contact').fill('test@example.invalid')
    await frame.locator('#files').setInputFiles({
      name: 'sample.log',
      mimeType: 'text/plain',
      buffer: Buffer.from('Diagnostic sample'),
    })
    await frame.locator('#feedback .primary').click()
    const code = await frame.locator('.receipt').innerText()
    assert.match(code, /^[A-Z2-7]{26}$/)
    await frame.locator('#view').click()
    await frame.locator('#follow').waitFor()
    await admin.click('#sync')
    await admin.click('.file')
    assert.equal(await admin.innerText('.log'), 'Diagnostic sample')
    const download = admin.waitForEvent('download')
    await admin.click('#download')
    assert.equal((await download).suggestedFilename(), 'sample.log')
    await admin.click('#dismiss')
    await admin.click('#private')
    await admin.fill('#reply', 'internal only')
    await admin.click('#public')
    assert.equal(await admin.inputValue('#reply'), '')
    await admin.click('#private')
    assert.equal(await admin.inputValue('#reply'), 'internal only')
    await admin.click('#send')
    await admin.waitForSelector('.message.note')
    await admin.click('#public')
    await admin.fill('#reply', 'Thanks for sharing')
    await admin.click('#send')
    await admin.waitForSelector('.message.admin')
    await frame.locator('#refresh').click()
    await frame.locator('.message.admin').waitFor()
    assert.equal(await frame.locator('.note').count(), 0)
    assert.ok(!(await frame.locator('body').innerText()).includes('internal only'))
    await frame.locator('#follow textarea').fill('Thanks!')
    await frame.locator('#follow button').click()
    await frame.locator('.message.user').nth(1).waitFor()
    await user.goto(base + '/track#' + code)
    await user.waitForSelector('.message.admin')
    assert.equal(user.url(), base + '/track')
    await admin.click('#sync')
    await admin.waitForSelector('.message.user:nth-of-type(4)')
    assert.equal(await admin.inputValue('#state'), 'new')
    await admin.selectOption('#state', 'done')
    await admin.waitForSelector('.properties .done')
    await admin.click('#info')
    await admin.waitForSelector('.days')
    assert.equal(await admin.locator('.totals b').last().innerText(), '1')
    await admin.click('#dismiss')
    await admin.goto(base + '/?ticket=1')
    await admin.waitForSelector('#reply')
    assert.equal(await admin.inputValue('#query'), '#1')
    assert.equal(await admin.locator('.trail span').last().innerText(), '#1')
    await admin.click('#notifications')
    await admin.waitForSelector('.providers')
    assert.equal(await admin.locator('.provider-card').count(), 8)
    await admin.click('[data-kind="webhook"]')
    await admin.fill('#channel-form [name=url]', 'https://127.0.0.1/')
    await admin.click('#test-channel')
    await admin.waitForSelector('#test-result.failure')
    await admin.fill('#channel-form [name=url]', 'https://example.invalid/notifications')
    await admin.fill('#channel-form [name=name]', 'Sample URL')
    await admin.uncheck('#channel-form [name=enabled]')
    await admin.check('[value="feedback.daily"]')
    await admin.waitForSelector('#daily-hint')
    await admin.click('#save-channel')
    await admin.waitForSelector('.destination')
    assert.ok(!(await admin.content()).includes('example.invalid/notifications'))
    await admin.click('.edit-channel')
    assert.equal(await admin.inputValue('#channel-form [name=url]'), '')
    assert.equal(await admin.isChecked('#channel-form [name=enabled]'), false)
    await admin.fill('#channel-form [name=name]', 'Edited')
    await admin.click('#save-channel')
    await admin.waitForSelector('.test-saved')
    assert.ok((await admin.innerText('.destination')).includes('Edited'))
    await admin.click('.edit-channel')
    admin.once('dialog', (d) => d.accept())
    await admin.click('#delete-channel')
    await admin.waitForSelector('.providers')
    assert.equal(await admin.locator('.destination').count(), 0)
    await admin.click('[data-kind="smtp"]')
    await admin.fill('[name=from]', 'openfeedback-demo' + '@qq.com')
    assert.equal(await admin.inputValue('[name=host]'), 'smtp.qq.com')
    await admin.click('#go-back')
    await admin.setViewportSize({ width: 320, height: 740 })
    for (const kind of [
      'feishu',
      'wecom',
      'dingtalk',
      'telegram',
      'smtp',
      'webhook',
      'slack',
      'discord',
    ]) {
      await admin.click('[data-kind="' + kind + '"]')
      await admin.waitForSelector('#channel-form')
      assert.ok(
        await admin.locator('#modal').evaluate((e) => e.scrollWidth <= e.clientWidth + 1),
        kind,
      )
      await admin.click('#go-back')
    }
    await admin.click('#dismiss')
    await admin.setViewportSize({ width: 360, height: 740 })
    // A notification opens the conversation directly on mobile.
    await admin.waitForSelector('#reply')
    await admin.click('#back')
    await admin.click('.item')
    await admin.waitForSelector('#reply')
    await admin.click('#back')
    await admin.click('#menu')
    await admin.click('#logout')
    await admin.waitForSelector('#login')
    for (const width of [320, 390, 768, 1200]) {
      await user.setViewportSize({ width, height: 800 })
      await user.goto(base + '/p/test-notes?version=2&platform=Android')
      await user.waitForSelector('#feedback')
      assert.equal(await user.inputValue('[name=version]'), '2')
      assert.ok(await user.evaluate(() => document.documentElement.scrollWidth <= innerWidth))
    }
    assert.deepEqual(errors, [])
    console.log('Browser checks passed')
  } finally {
    await browser.close()
    host.close()
    if (child && child.exitCode === null && child.kill()) await once(child, 'exit')
    fs.rmSync(dir, { recursive: true, force: true, maxRetries: 3 })
  }
}
main().catch((err) => {
  console.error(err)
  process.exitCode = 1
})
