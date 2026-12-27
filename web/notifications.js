import { $, $$, api, busy, esc, icon, lang, stamp, t, toast } from './common.js'
import { modal } from './projects.js'

const providers = {
  feishu: [
    t('飞书', 'Feishu / Lark'),
    'plane',
    'blue',
    t(
      '群设置 → 群机器人 → 添加自定义机器人，复制 Webhook。',
      'Add a custom bot in the group settings and copy its webhook.',
    ),
  ],
  wecom: [
    t('企业微信', 'WeCom'),
    'other',
    'mint',
    t(
      '在群里添加自定义消息推送机器人，复制 Webhook。',
      'Create a group webhook bot and copy its URL.',
    ),
  ],
  smtp: [
    t('邮件', 'Email'),
    'mail',
    'iris',
    t(
      '先在邮箱中开启 SMTP，按邮箱要求生成授权码或应用专用密码。',
      'Enable SMTP and create an app password with your email provider.',
    ),
  ],
  dingtalk: [
    t('钉钉', 'DingTalk'),
    'bolt',
    'blue',
    t(
      '添加自定义群机器人并复制 Webhook。关键词模式请设置 OpenFeedback。',
      'Copy the custom bot URL. Use OpenFeedback as the required keyword if applicable.',
    ),
  ],
  telegram: [
    'Telegram',
    'plane',
    'blue',
    t(
      '从 @BotFather 获取令牌，先与机器人对话或将它加入目标群。',
      'Get a token from @BotFather and start the bot or add it to your group.',
    ),
  ],
  slack: [
    'Slack',
    'hash',
    'rose',
    t(
      '为工作区启用 Incoming Webhooks 并选择目标频道。',
      'Enable Incoming Webhooks and choose a channel.',
    ),
  ],
  discord: [
    'Discord',
    'other',
    'iris',
    t(
      '打开频道设置 → 整合 → Webhook，复制地址。',
      'Channel settings → Integrations → Webhooks → Copy URL.',
    ),
  ],
  webhook: [
    'Webhook',
    'code',
    'ink',
    t(
      '填写可接收 JSON POST 的公网 HTTPS 地址。可选用签名校验。',
      'Use a public HTTPS endpoint that accepts JSON POST. Signing is optional.',
    ),
  ],
}
const events = {
  'feedback.created': t('收到新反馈', 'New feedback'),
  'feedback.followup': t('用户追问', 'User follow-up'),
  'feedback.high': t('标记高优先级', 'Marked high priority'),
  'feedback.daily': t('每日摘要', 'Daily digest'),
}
const mailHosts = {
  'qq.com': 'smtp.qq.com',
  'foxmail.com': 'smtp.qq.com',
  '163.com': 'smtp.163.com',
  '126.com': 'smtp.126.com',
  'gmail.com': 'smtp.gmail.com',
  'yeah.net': 'smtp.yeah.net',
  'sina.com': 'smtp.sina.com',
}
const mark = (k) =>
  `<span class="provider-icon ${providers[k][2]}">${icon(providers[k][1], 20)}</span>`
const dialog = $('#modal')
const title = t('通知中心', 'Notifications')
dialog.addEventListener('close', () => {
  if (!dialog.open) $$('#channel-form input[type=password]').forEach((input) => (input.value = ''))
})
const all = t('全部项目', 'All projects')
const testLabel = t('发送测试', 'Send test')
function result(code) {
  const labels = {
    ok: t('已被接收', 'Accepted'),
    network: t('连接失败，请检查地址、网络和证书', 'Check the address, connection and certificate'),
    timeout: t('连接超时，请检查服务端网络', 'Connection timed out'),
    smtp_tls: t('TLS 连接失败，请核对安全模式和端口', 'Check TLS mode and port'),
    smtp_connect: t('无法连接邮件服务', 'Could not connect to SMTP'),
    smtp_auth: t('登录失败，请检查授权码和 SMTP 权限', 'Check SMTP access and app password'),
    smtp_address: t('发件人或收件人被拒绝', 'Sender or recipient rejected'),
    smtp_data: t('邮件服务未接受邮件', 'Mail server did not accept the message'),
    blocked: t('仅支持公网地址', 'Only public addresses are allowed'),
    locked: t('请恢复原 notify-key 文件', 'Restore the original notify-key file'),
    response: t('未收到有效的平台响应', 'Unexpected provider response'),
    rejected: t('平台拒绝消息，请检查凭据', 'Provider rejected message. Check credentials.'),
  }
  if (code?.startsWith('http_'))
    return (
      'HTTP ' +
      code.slice(5) +
      t(' · 请检查地址、权限和频率限制', ' · Check URL, permission and rate limits')
    )
  if (code?.startsWith('provider_'))
    return (
      t('平台错误 ', 'Provider error ') +
      code.slice(9) +
      t(' · 请检查签名、关键词和权限', ' · Check signature, keyword and permissions')
    )
  return labels[code] || t('暂无投递记录', 'No deliveries yet')
}
function show(title, html) {
  modal(title, html)
  dialog.classList.add('notify-modal')
  dialog.scrollTop = 0
}
function handleTest(button, body, output) {
  busy(button, async () => {
    output.className = 'test-status'
    output.textContent = t('正在发送测试消息…', 'Sending test…')
    try {
      const res = await api('/admin/channels/test', { body })
      if (!output.textContent) return
      output.classList.add(res.ok ? 'success' : 'failure')
      output.textContent =
        (res.ok ? t('测试成功 · ', 'Test sent · ') : t('测试失败 · ', 'Test failed · ')) +
        result(res.result)
    } catch (e) {
      output.classList.add('failure')
      output.textContent = e.message
    }
  })
}
export async function notificationCenter(projects) {
  const { channels, legacy, linked, paused } = await api('/admin/channels')
  $('#notifications')?.classList.toggle(
    'attention',
    channels.some((x) => x.failed || x.result === 'locked'),
  )
  const active = channels.filter((x) => x.config.enabled).length
  const projectName = (k) => projects.find((p) => p.slug === k)?.name || k || all
  const rows = channels
    .map(
      (
        { config: c, pending, failed, at, result: code },
        i,
      ) => `<div class="destination" data-row="${i}">
 <div class="channel-heading">${mark(c.kind)}
 <div><b>${esc(c.name)}</b> <span class="enabled ${c.enabled ? 'live' : ''}">${c.enabled ? t('已开启', 'On') : t('已停用', 'Off')}</span>
 <small>${providers[c.kind][0]} · ${esc(projectName(c.project))}${c.preview ? t(' · 含正文', ' · Preview on') : ''}${pending ? ' · ' + pending + t(' 待发送', ' pending') : ''}</small></div></div>
 <div class="actions">${code === 'locked' ? '' : `<button class="btn small test-saved">${testLabel}</button>`}<button class="btn small ghost edit-channel">${t('管理', 'Manage')}</button></div>
 <div class="test-status ${code && code !== 'ok' ? 'failure' : ''}" role="status">${at ? stamp(at) + ' · ' : ''}${result(code)}</div>
 ${failed ? `<button class="btn small retry">${icon('refresh', 14)}${t('重试失败投递', 'Retry failed')} (${failed})</button>` : ''}</div>`,
    )
    .join('')
  show(
    title,
    `<div class="stack">
 <div class="notify-banner">${icon('bell', 23)}<div><b>${active ? active + t(' 个渠道已开启', ' active destinations') : t('选择你常用的通知方式', 'Choose where to receive feedback')}</b>
 <p>${t('可同时添加多个群或邮箱，分别选择项目和事件。', 'Add several destinations with their own projects and triggers.')}</p></div></div>
 ${paused ? `<p class="failure">${t('已暂停通知发送和测试。请检查 OF_PAUSE_NOTIFICATIONS。', 'Delivery and testing paused by OF_PAUSE_NOTIFICATIONS.')}</p>` : ''}
 ${channels.length ? `<div><div class="row"><b>${t('我的渠道', 'Destinations')}</b><button class="btn ghost small" id="refresh-channels">${icon('refresh', 15)}${t('刷新', 'Refresh')}</button></div>${rows}</div>` : ''}
 <div><b>${t('添加渠道', 'Add destination')}</b>
 <div class="providers">${Object.entries(providers)
   .map(
     ([k, [name]]) =>
       `<button class="provider-card" data-kind="${k}">${mark(k)}<span>${name}</span>${icon('plus', 16)}</button>`,
   )
   .join('')}</div></div>
 <small class="notify-hint">${icon('lock', 15)}${t('默认隐藏正文。测试只会发送一条示例消息。', 'Content is private by default. Tests send a sample only.')}</small>
 ${legacy ? `<small>${t('环境变量 Webhook 已独立启用。请勿重复添加同一地址。', 'Environment webhook active. Avoid configuring the same URL twice.')}</small>` : ''}
 ${!linked ? `<small>${t('设置 OF_PUBLIC_URL 后，通知会附上管理页链接。', 'Set OF_PUBLIC_URL to include inbox links.')}</small>` : ''}
 </div>`,
  )
  const back = () => notificationCenter(projects)
  if ($('#refresh-channels')) $('#refresh-channels').onclick = (e) => busy(e.currentTarget, back)
  $$('.provider-card').forEach(
    (b) => (b.onclick = () => configure(projects, b.dataset.kind, null, back)),
  )
  $$('.destination').forEach((row, i) => {
    const entry = channels[i],
      c = entry.config
    const button = $('.test-saved', row)
    if (button)
      button.onclick = () =>
        handleTest(button, { id: c.id, revision: c.revision, saved: true }, $('.test-status', row))
    $('.edit-channel', row).onclick = () => configure(projects, c.kind, entry, back)
    const retry = $('.retry', row)
    if (retry)
      retry.onclick = () =>
        busy(retry, async () => {
          await api('/admin/channels/' + c.id + '/retry', { body: {} })
          await back()
        })
  })
}
function configure(projects, k, entry, back) {
  const c = entry?.config || {
    enabled: true,
    events: ['feedback.created', 'feedback.followup'],
    language: lang,
    offset: -new Date().getTimezoneOffset(),
  }
  const [name, , , help] = providers[k]
  const locked = entry?.result === 'locked'
  const secretHint = t('已保存，留空保持不变', 'Saved · leave blank to keep')
  const input = (key, label, placeholder = '', sensitive = false, required = true, type = 'text') =>
    `<label>${label}<input type="${sensitive ? 'password' : type}" autocomplete="${sensitive ? 'new-password' : 'off'}" spellcheck="false" name="${key}" value="${sensitive ? '' : esc(c[key])}" placeholder="${esc(sensitive && entry && (key !== 'secret' || entry.signed) ? secretHint : placeholder)}" ${required && !(entry && sensitive) ? 'required' : ''}></label>`
  let fields
  if (k === 'telegram') {
    fields =
      input('token', 'Bot Token', t('粘贴机器人令牌', 'Paste bot token'), true) +
      input('chat', 'Chat ID', t('群组数字 ID 或 @频道名', 'Numeric ID or @channel'))
  } else if (k === 'smtp') {
    fields = `<div class="grid2">${input('from', t('发件邮箱', 'From'), 'you@example.com', false, true, 'email')}${input('to', t('收件邮箱', 'To'), 'team@example.com', false, true, 'email')}</div>
 ${input('password', t('SMTP 授权码或密码', 'SMTP app password'), t('填写发件邮箱授权码', 'Enter the app password'), true)}
 <details id="smtp-more" ${entry ? 'open' : ''}><summary>${icon('filter', 15)} SMTP <span id="smtp-caption"></span>${icon('down', 16)}</summary>
 <div class="grid2">${input('host', t('服务器', 'Host'), 'smtp.example.com')}
 <label>${t('连接方式', 'Security')}<select name="tls"><option value="tls">TLS</option><option value="starttls" ${c.tls === 'starttls' ? 'selected' : ''}>STARTTLS</option></select></label>
 <label>${t('端口', 'Port')}<select name="port">${[465, 587, 25, 2525].map((port) => `<option ${port === c.port ? 'selected' : ''}>${port}</option>`).join('')}</select></label>
 ${input('user', t('用户名', 'Username'), t('默认同发件邮箱', 'Same as sender'), false, false)}</div></details>`
  } else {
    fields = input(
      'url',
      'Webhook URL',
      t('粘贴完整的 HTTPS 地址', 'Paste the full HTTPS URL'),
      true,
    )
    if (['feishu', 'dingtalk', 'webhook'].includes(k)) {
      fields += input(
        'secret',
        t('签名密钥（选填）', 'Signing secret (optional)'),
        t('启用签名时填写', 'Only if signing is enabled'),
        true,
        false,
      )
      if (entry?.signed)
        fields += `<label class="toggle"><input type="checkbox" name="clearSecret">${t('移除当前签名密钥', 'Remove stored signing secret')}</label>`
    }
  }
  show(
    name + t('通知', ' notifications'),
    `<form class="stack" id="channel-form" method="post" autocomplete="off">
 <div class="row"> <button type="button" class="btn small ghost" id="go-back">${icon('left', 14)}${title}</button>
 <label class="toggle"><input name="enabled" type="checkbox" ${c.enabled ? 'checked' : ''}>${t('启用通知', 'Enabled')}</label></div>
 ${
   locked
     ? `<p class="failure">${result('locked')}</p>`
     : `<div class="provider-help">${mark(k)}<p>${help}</p></div>
 ${fields}
 <div class="grid2"><label>${t('渠道名称', 'Label')}<input name="name" maxlength="48" value="${esc(c.name || name)}" required></label>
 <label>${t('接收范围', 'Scope')}<select name="project"><option value="">${all}</option>${projects.map((p) => `<option value="${p.slug}" ${p.slug === c.project ? 'selected' : ''}>${esc(p.name)}</option>`).join('')}</select></label></div>
 <fieldset><legend>${t('通知事件', 'Events')}</legend><div class="grid2 event-options">${Object.entries(
   events,
 )
   .map(
     ([key, label]) =>
       `<label class="toggle"><input type="checkbox" name="events" value="${key}" ${c.events.includes(key) ? 'checked' : ''}>${label}</label>`,
   )
   .join('')}</div></fieldset>
 <small id="daily-hint"></small>
 <details><summary>${icon('lock', 15)}${t('隐私和语言', 'Privacy and language')}${icon('down', 16)}</summary>
 <label class="toggle"><input type="checkbox" name="preview" ${c.preview ? 'checked' : ''}>${t('附上用户消息前 180 字（可能含隐私）', 'Include up to 180 characters of user text (may be sensitive)')}</label>
 <label>${t('通知语言', 'Message language')}<select name="language"><option value="zh">简体中文</option><option value="en" ${c.language === 'en' ? 'selected' : ''}>English</option></select></label></details>
 <small>${t('测试会向所填地址发送示例消息，无需先保存。', 'Testing sends a sample to this destination without saving.')}</small>
 <div class="test-status" id="test-result" role="status"></div>
 <div class="grid2"><button type="button" class="btn" id="test-channel">${icon('plane', 16)}${testLabel}</button>
 <button class="btn primary" id="save-channel">${icon('check', 16)}${t('保存', 'Save')}</button></div>`
 }
 ${entry ? `<button id="delete-channel" class="btn ghost small" type="button">${icon('trash', 15)}${t('删除渠道', 'Delete destination')}</button>` : ''}
 </form>`,
  )
  const f = $('#channel-form'),
    el = f.elements
  $('#go-back').onclick = (e) => busy(e.currentTarget, back)
  if (entry)
    $('#delete-channel').onclick = (e) => {
      if (!confirm(t('确定删除渠道和它的待发通知？', 'Delete this destination and its queue?')))
        return
      busy(e.currentTarget, async () => {
        await api('/admin/channels/' + c.id + '?revision=' + c.revision, { method: 'DELETE' })
        await back()
      })
    }
  f.onsubmit = (e) => e.preventDefault()
  if (locked) return
  if (k === 'smtp') {
    const host = $('[name=host]', f),
      from = el.from
    const update = () =>
      ($('#smtp-caption').textContent =
        (host.value || t('服务器设置', 'settings')) + ' · ' + el.port.value)
    let auto = !entry
    host.oninput = () => {
      auto = false
      update()
    }
    from.oninput = () => {
      if (!auto) return
      host.value = mailHosts[from.value.split('@')[1]?.toLowerCase()] || ''
      update()
    }
    from.onblur = () => {
      if (!host.value) $('#smtp-more').open = true
    }
    el.tls.onchange = () => {
      el.port.value = el.tls.value === 'tls' ? '465' : '587'
      update()
    }
    el.port.onchange = update
    host.oninvalid = () => ($('#smtp-more').open = true)
    update()
  }
  const daily = $('[value="feedback.daily"]', f)
  function showTime() {
    const offset = c.offset
    const hhmm =
      String(Math.floor(Math.abs(offset) / 60)).padStart(2, '0') +
      ':' +
      String(Math.abs(offset) % 60).padStart(2, '0')
    $('#daily-hint').hidden = !daily.checked
    $('#daily-hint').textContent =
      t('每天 09:00 汇总昨日反馈', 'Previous day summary at 09:00') +
      ' (UTC' +
      (offset >= 0 ? '+' : '−') +
      hhmm +
      ')'
  }
  showTime()
  daily.onchange = showTime
  function values() {
    const data = new FormData(f)
    const body = Object.fromEntries(data)
    for (const key in body) if (key !== 'password') body[key] = body[key].trim()
    Object.assign(body, {
      id: c.id,
      revision: c.revision,
      kind: k,
      enabled: data.has('enabled'),
      offset: c.offset,
      events: data.getAll('events'),
      preview: data.has('preview'),
      clearSecret: data.has('clearSecret'),
    })
    if (k === 'smtp') {
      body.port = Number(body.port)
      body.user = body.user || body.from
    }
    return body
  }
  const output = $('#test-result')
  if (el.clearSecret)
    el.clearSecret.onchange = () => {
      el.secret.disabled = el.clearSecret.checked
    }
  f.onchange = () => {
    output.textContent = ''
  }
  f.oninput = () => {
    output.textContent = ''
  }
  $('#test-channel').onclick = (e) => {
    if (f.reportValidity()) handleTest(e.currentTarget, values(), output)
  }
  f.onsubmit = (e) => {
    e.preventDefault()
    const body = values()
    if (
      entry &&
      (entry.pending || entry.failed) &&
      !confirm(
        t(
          '更换目标、停用或缩小范围可能清除待发通知。继续保存？',
          'Changing the destination, disabling or narrowing scope may discard queued events. Continue?',
        ),
      )
    )
      return
    busy($('#save-channel'), async () => {
      await api('/admin/channels', { body })
      await back()
      toast(t('通知设置已保存', 'Notifications saved'))
    })
  }
}
