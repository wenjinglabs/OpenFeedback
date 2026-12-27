import {
  $,
  $$,
  app,
  t,
  icon,
  esc,
  brand,
  langBtn,
  plane,
  states,
  types,
  levels,
  api,
  busy,
  toast,
  copy,
  download,
  messages,
  btn,
  avatar,
  badge,
  ago,
  stamp,
} from './common.js'
import { editProject, connect, deleteTicket, modal } from './projects.js'
import { notificationCenter } from './notifications.js'
const notificationButton = `<button id="notifications" class="btn ghost">${icon('bell')}${t('通知中心', 'Notifications')}</button>`
function setupNotifications() {
  $('#notifications').onclick = (e) => busy(e.currentTarget, () => notificationCenter(projects))
}

let projects = [],
  origin = '',
  webhook = false,
  failed = 0,
  data,
  ticket,
  listSerial = 0,
  threadSerial = 0
const filters = { project: '', status: '', kind: '', priority: '', sort: '', q: '', page: 1 }
const drafts = new Map()
const projectFor = (slug) => projects.find((p) => p.slug === slug)
const options = (values, key) =>
  Object.entries(values)
    .map(([k, v]) => `<option value="${k}" ${key === k ? 'selected' : ''}>${v}</option>`)
    .join('')
function login() {
  listSerial++
  threadSerial++
  projects = []
  data = null
  ticket = null
  drafts.clear()
  Object.assign(filters, {
    project: '',
    status: '',
    kind: '',
    priority: '',
    sort: '',
    q: '',
    page: 1,
  })
  $('#modal').close()
  document.body.className = 'public'
  app.innerHTML = `<div class="auth"><div class="row">${brand}${langBtn()}</div><section class="paper"><div class="hero"><h1>${t('管理收件箱', 'Open your inbox')}</h1><p>${t('集中处理各个软件的反馈。', 'Manage feedback from your apps.')}</p>${plane}</div>
 <form class="stack" id="login"><label>${t('管理密钥', 'Admin token')}<input type="password" autofocus autocomplete="current-password" name="token" placeholder="${t('粘贴管理密钥', 'Paste your admin token')}" required></label>
 <button class="btn primary">${t('进入收件箱', 'Sign in')} ${icon('go')}</button>
 <small>${t('首次启动时，密钥会保存在服务端数据目录的 admin-token 文件中。如已设置 OF_ADMIN_TOKEN，请使用配置值。', 'Find admin-token in the server data directory or use your configured OF_ADMIN_TOKEN.')}</small></form></section><a class="btn ghost small" href="/track${location.search}">${icon('search', 15)}${t('我是反馈者，查询进度', 'Track my feedback')}</a></div>`
  $('#login').onsubmit = (e) => {
    e.preventDefault()
    busy($('.primary'), async () => {
      await api('/admin/login', { body: { token: e.target.elements.token.value.trim() } })
      e.target.reset()
      await load()
    })
  }
}
window.addEventListener('signedout', login)
async function logout() {
  await api('/admin/logout', { body: {} })
  login()
}
export async function start() {
  try {
    await load()
  } catch (e) {
    if (e.code !== 'auth') throw e
  }
}
async function load() {
  const res = await api('/admin/projects')
  ;({ projects, origin, webhook, failed } = res)
  document.title = t('收件箱', 'Inbox') + ' · OpenFeedback'
  if (!projects.length) {
    document.body.className = 'public'
    app.innerHTML = `<div class="auth"><div class="row">${brand}<div class="actions">${langBtn()}${btn('logout', 'logout', t('退出', 'Sign out'))}</div></div>
  <section class="paper"><div class="hero"><h1>${t('创建第一个项目', 'Create a project')}</h1><p>${t('只需一个软件名称，就能生成专属反馈页。', 'One name is enough to get your own feedback page.')}</p>${plane}</div><div class="stack">
  ${[
    ['link', t('复制链接或一行代码', 'Share a link or a one-line widget')],
    ['other', t('用户免登录，随时提交和追问', 'Users can submit and reply without signing in')],
    ['inbox', t('在收件箱跟进进度和回复', 'Triage and reply from your inbox')],
  ]
    .map(([i, v]) => `<div class="step">${icon(i)}${v}</div>`)
    .join('')}
  <button id="add" class="btn primary">${icon('plus')}${t('创建项目', 'Create project')}</button>${notificationButton}</div></section></div>`
    $('#logout').onclick = () => busy(null, logout)
    setupNotifications()
    $('#notifications').classList.toggle('attention', res.failedChannels > 0)
    $('#add').onclick = () => settings()
    return
  }
  document.body.className = 'workspace'
  app.innerHTML = `<div id="shade"></div><aside>
 ${brand}
 <button class="btn primary" id="connect">${icon('code')}${t('接入反馈', 'Add feedback')}</button>
 <div class="cap">${t('收件箱', 'Inbox')}</div><nav id="states"></nav>
 <div class="cap row">${t('我的项目', 'Projects')}${btn('add', 'plus', t('创建项目', 'Create project'))}</div>
 <nav id="projects"></nav>
 ${notificationButton}<div class="foot"><button id="info">${icon('layers', 16)}${t('工作区', 'Workspace')}${failed ? ' !' : ''}</button>${langBtn()}${btn('logout', 'logout', t('退出', 'Sign out'))}</div>
 </aside>
 <section id="list">
 <header><div class="row"><div class="title">${btn('menu', 'menu', t('菜单', 'Menu'))}<h1 id="title"></h1><span id="total"></span></div>
 <div class="actions">${btn('sync', 'refresh', t('刷新', 'Refresh'))}${btn('export', 'export', t('导出筛选结果', 'Export results'))}</div></div>
 <div class="row search"><label>${icon('search', 17)}<input id="query" type="search" maxlength="150" value="${esc(filters.q)}" placeholder="${t('搜索反馈、版本或编号', 'Search feedback, version or ID')}" aria-label="Search"></label>
 ${btn('filter', 'filter', t('筛选', 'Filters'))}</div>
 <div hidden id="filters">
 ${[
   ['kind', { '': t('所有类型', 'All types'), ...types }],
   ['priority', { '': t('优先级', 'Priority'), ...levels }],
   [
     'sort',
     {
       '': t('最新动态', 'Recent'),
       oldest: t('最早动态', 'Oldest'),
       priority: t('优先级排序', 'Priority first'),
     },
   ],
 ]
   .map(([k, v]) => `<select aria-label="${k}" id="${k}">${options(v, filters[k])}</select>`)
   .join('')}</div>
 <div id="context"></div><button hidden id="updates" class="btn small">${icon('refresh', 15)}${t('有新动态，点击刷新', 'Updates available · refresh')}</button></header><div id="items"></div><div id="pages"></div></section>
 <section id="detail"></section>`
  $('#logout').onclick = () => busy(null, logout)
  $('#menu').onclick = () => document.body.classList.add('navopen')
  $('#shade').onclick = () => document.body.classList.remove('navopen')
  setupNotifications()
  $('#notifications').classList.toggle('attention', res.failedChannels > 0)
  $('#add').onclick = () => settings()
  $('#connect').onclick = () => integrate()
  $('#info').onclick = (e) => busy(e.currentTarget, info)
  $('#filter').onclick = () => ($('#filters').hidden = !$('#filters').hidden)
  $('#sync').onclick = (e) => busy(e.currentTarget, () => refresh(ticket?.id, true))
  $('#updates').onclick = () => busy(null, () => refresh(null, true))
  $('#export').onclick = (e) => busy(e.currentTarget, exportResults)
  let timer
  $('#query').oninput = (e) => {
    const q = e.target.value
    clearTimeout(timer)
    timer = setTimeout(() => {
      if ($('#query') === e.target) change({ q })
    }, 240)
  }
  for (const k of ['kind', 'priority', 'sort'])
    $('#' + k).onchange = (e) => change({ [k]: e.target.value })
  if (filters.kind || filters.priority || filters.sort) $('#filters').hidden = false
  const deepLink = new URL(location.href)
  const target = deepLink.searchParams.get('ticket')
  if (/^[1-9][0-9]{0,14}$/.test(target)) {
    filters.q = '#' + target
    $('#query').value = filters.q
    deepLink.searchParams.delete('ticket')
    history.replaceState(null, '', deepLink.href)
    await refresh(+target, true)
    if (ticket?.id === +target) document.body.classList.add('reading')
    else toast(t('该反馈已删除或不存在', 'Ticket not found'))
  } else await refresh(ticket?.id, true)
}
function integrate(slug = filters.project) {
  connect(projects, slug, origin, settings)
}
function settings(p) {
  editProject(p, async (result) => {
    Object.assign(filters, {
      project: result.slug,
      status: '',
      page: 1,
      q: '',
      priority: '',
      kind: '',
    })
    ticket = null
    await load()
    integrate(result.slug)
  })
}
async function info() {
  const stats = await api('/admin/workspace?offset=' + -new Date().getTimezoneOffset())
  failed = stats.failed
  webhook = stats.webhook
  const max = Math.max(...stats.days, 1)
  const days = stats.days
    .map((n, i) => {
      const date = new Date()
      date.setDate(date.getDate() - 6 + i)
      return `<span><b>${n}</b><svg width="100%" height="68" role="img" aria-label="${n}" viewBox="0 0 34 68"><rect x="1" width="32" height="68" fill="#f4f3fb" rx="5"/><rect x="1" y="${68 - (68 * n) / max}" width="32" height="${(68 * n) / max}" fill="currentColor" rx="5"/></svg><small>${date.getMonth() + 1}/${date.getDate()}</small></span>`
    })
    .join('')
  modal(
    t('工作区', 'Workspace'),
    `<div class="stack">
 <div class="totals">${[
   [stats.total, t('全部反馈', 'Total')],
   [stats.waiting, t('未解决', 'Open')],
   [stats.resolved, t('已解决', 'Resolved')],
 ]
   .map(([n, label]) => `<span><small>${label}</small><b>${n}</b></span>`)
   .join('')}</div>
 <div><strong>${t('近 7 天收到的反馈', 'New feedback · 7 days')}</strong><div class="days">${days}</div></div>
 <small>${t('附件空间', 'Attachments')} · ${(stats.used / 1048576).toFixed(2)} / ${stats.budget / 1048576} MB</small>
 <p>${projects.length} ${t('个项目', 'projects')} ${webhook ? t(' · 环境变量 Webhook 已启用', ' · Legacy webhook enabled') : ''} ${failed ? failed + t(' 次投递失败', ' failed deliveries') : ''}</p>
 ${webhook && failed ? `<button class="btn" id="retry">${t('重试投递', 'Retry deliveries')}</button>` : ''}
 <button class="btn" id="open-notifications">${icon('bell')}${t('通知中心', 'Notifications')}</button>
 <p>${t('快捷键：/ 搜索，J 和 K 切换反馈，R 回复。', 'Shortcuts · / search, J and K navigate, R reply.')}</p>
 <button class="btn primary" id="manage">${t('接入与项目设置', 'Integration and settings')}</button></div>`,
  )
  if ($('#retry'))
    $('#retry').onclick = (e) =>
      busy(e.currentTarget, async () => {
        await api('/admin/retry', { body: {} })
        await info()
      })
  $('#open-notifications').onclick = () => $('#notifications').click()
  $('#manage').onclick = () => integrate()
}
function change(next) {
  threadSerial++
  Object.assign(filters, { page: 1 }, next)
  document.body.classList.remove('navopen', 'reading')
  busy(null, () => refresh(null, true))
}
setInterval(async () => {
  if (!data || document.hidden || $('#modal').open || !$('#updates')?.hidden) return
  const serial = listSerial
  try {
    const next = await api('/admin/tickets?' + new URLSearchParams(filters))
    if (
      serial === listSerial &&
      (next.total !== data.total ||
        next.items.some(
          (v, i) => v.id !== data.items[i]?.id || v.updated !== data.items[i]?.updated,
        ) ||
        JSON.stringify(next.projects) !== JSON.stringify(data.projects))
    )
      $('#updates').hidden = false
  } catch {
    /* Keep unsent drafts while offline. */
  }
}, 30000)
async function refresh(preferred, force = false) {
  const serial = ++listSerial
  const result = await api('/admin/tickets?' + new URLSearchParams(filters))
  if (serial !== listSerial) return
  data = result
  $('#updates').hidden = true
  if (!data.items.length && filters.page > 1) {
    filters.page--
    return refresh(preferred, true)
  }
  navigation()
  const items = $('#items')
  const selected = data.items.find((i) => i.id === preferred) || data.items[0]
  items.innerHTML = data.items
    .map(
      (x) => `<button class="item ${x.id === selected?.id ? 'chosen' : ''}" data-id="${x.id}">
 <span class="row"><span class="itemmeta">${badge(x.kind)}<span class="truncate">${esc(projectFor(x.project)?.name || x.project)}</span>${x.priority === 'high' ? icon('flag', 14) : ''}</span><time>${ago(x.updated)}</time></span>
 <strong>${x.status === 'new' ? '<i class="dot"></i>' : ''}${esc(x.title)}</strong>
 <span class="excerpt">${x.attachment ? icon('clip', 13) : ''}${esc(x.excerpt)}</span>
 </button>`,
    )
    .join('')
  if (force && !preferred) items.scrollTop = 0
  $$('.item').forEach((b) => (b.onclick = () => busy(null, () => select(+b.dataset.id, true))))
  $('#pages').innerHTML =
    data.total > data.pageSize
      ? `${btn('prev', 'left', t('上一页', 'Previous'))} ${filters.page} / ${Math.ceil(data.total / data.pageSize)} ${btn('next', 'right', t('下一页', 'Next'))}`
      : ''
  if ($('#prev')) {
    $('#prev').disabled = filters.page <= 1
    $('#next').disabled = filters.page * data.pageSize >= data.total
    $('#prev').onclick = () => change({ page: filters.page - 1 })
    $('#next').onclick = () => change({ page: filters.page + 1 })
  }
  if (!selected) {
    threadSerial++
    ticket = null
    document.body.classList.remove('reading')
    items.innerHTML = `<div class="noitems">${icon('inbox', 30)}${t('这里还没有反馈', 'No feedback here yet')}</div>`
    $('#detail').innerHTML =
      `<div class="blank">${plane}<h2>${t('等待第一条消息', 'Ready for feedback')}</h2><p>${t('分享反馈页，或自己提交一条试试。', 'Share your form or send a test report.')}</p><button id="share" class="btn primary">${icon('link')}${t('获取接入链接', 'Get link')}</button></div>`
    $('#share').onclick = () => integrate()
    return
  }
  if (force || ticket?.id !== selected.id) await select(selected.id, false)
  if (preferred) $('#items .chosen')?.scrollIntoView({ block: 'nearest' })
}
function navigation() {
  const current = projectFor(filters.project)
  const all = t('全部反馈', 'All feedback')
  const names = { '': all, ...states }
  $('#title').textContent = names[filters.status]
  $('#total').textContent = data.total
  $('#states').innerHTML = Object.entries(names)
    .map(
      ([k, name]) =>
        `<button data-state="${k}" class="${k === filters.status ? 'selected' : ''}">${icon(k || 'inbox')}${name}<span>${data.counts[k || 'all']}</span></button>`,
    )
    .join('')
  $('#projects').innerHTML =
    `<button data-project="" class="${!current ? 'selected' : ''}">${icon('layers')}${t('全部项目', 'All projects')}</button>` +
    projects
      .map(
        (p) =>
          `<button data-project="${p.slug}" class="${p === current ? 'selected' : ''}">${avatar(p)}<b class="truncate">${esc(p.name)}</b><span>${p.paused ? 'Ⅱ' : data.projects[p.slug] || ''}</span></button>`,
      )
      .join('')
  $$('#states button').forEach((el) => (el.onclick = () => change({ status: el.dataset.state })))
  $$('#projects button').forEach(
    (el) => (el.onclick = () => change({ project: el.dataset.project, status: '' })),
  )
  $('#context').innerHTML = current
    ? `<button class="btn ghost small" id="pset">${avatar(current)}<span class="truncate">${esc(current.name)}</span>${icon('edit', 13)}</button>`
    : ''
  if (current) $('#pset').onclick = () => settings(current)
  $('#filter').classList.toggle('on', !!(filters.kind || filters.priority || filters.sort))
}
async function select(id, open) {
  const serial = ++threadSerial
  const d = await api('/admin/tickets/' + id)
  if (serial !== threadSerial) return
  ticket = d
  if (open) document.body.classList.add('reading')
  $$('.item').forEach((b) => b.classList.toggle('chosen', +b.dataset.id === id))
  const p = projectFor(d.project) || { name: d.name, color: 'iris' }
  const draft = drafts.get(id) || { text: '', note: false, privateText: '' }
  $('#detail').innerHTML =
    `<header class="row"><div class="trail">${btn('back', 'left', t('返回', 'Back'))}${avatar(p)}<b class="truncate">${esc(p.name)}</b>${icon('right', 14)}<span>#${d.id}</span></div>
 <div class="actions">${btn('reload', 'refresh', t('刷新', 'Refresh'))}${btn('link', 'link', t('复制反馈页链接', 'Copy public form link'))}${btn('remove', 'trash', t('删除', 'Delete'))}</div></header>
 <div id="scroll">
 <div class="topline">${badge(d.kind)}<time>${stamp(d.created)}</time></div>
 <h2>${esc(d.title)}</h2>
 <div class="properties"><label class="state ${d.status}"><i></i><select id="state" aria-label="Status">${options(states, d.status)}</select></label>
 <label class="priority ${d.priority}">${icon('flag', 15)}<select id="level" aria-label="Priority">${options(levels, d.priority)}</select></label></div>
 <div class="meta">${[
   ['user', d.contact || t('匿名用户', 'Anonymous')],
   ['layers', d.version],
   ['monitor', d.platform],
 ]
   .filter(([, v]) => v)
   .map(([i, v]) => `<span>${icon(i, 15)}${esc(v)}</span>`)
   .join('')}</div>
 <div class="conversation">${messages(d.messages, true)}</div></div>
 <div class="compose"><form id="response"><div class="tabs"><button type="button" id="public">${t('回复用户', 'Reply')}</button><button type="button" id="private">${icon('lock', 13)}${t('内部备注', 'Private note')}</button></div>
 <textarea id="reply" maxlength="5000" required rows="3" aria-label="Reply">${esc(draft.text)}</textarea>
 <div class="row"><small>Ctrl / ⌘ + Enter</small><button class="btn primary small" id="send"></button></div></form></div>`
  if (d.files.length) {
    $('.message').insertAdjacentHTML(
      'beforeend',
      `<div class="attachments">${d.files.map((f, i) => `<button class="file" id="f${i}">${icon('clip', 15)}<span>${esc(f.name)}</span><small>${Math.ceil(f.size / 1024)} KB</small>${icon('search', 15)}</button>`).join('')}</div>`,
    )
    d.files.forEach(
      (f, i) => ($('#f' + i).onclick = (e) => busy(e.currentTarget, () => preview(f))),
    )
  }
  $('#back').onclick = () => document.body.classList.remove('reading')
  $('#reload').onclick = (e) => busy(e.currentTarget, () => refresh(id, true))
  $('#remove').onclick = () =>
    deleteTicket(d, () => {
      drafts.delete(id)
      document.body.classList.remove('reading')
      return refresh(null, true)
    })
  $('#link').onclick = () => copy((origin || location.origin) + '/p/' + d.project)
  $('#state').onchange = (e) => busy(e.target, () => update(d, { status: e.target.value }))
  $('#level').onchange = (e) => busy(e.target, () => update(d, { priority: e.target.value }))
  const mode = (note) => {
    draft.note = note
    $('#reply').value = note ? draft.privateText : draft.text
    $('#private').classList.toggle('selected', note)
    $('#public').classList.toggle('selected', !note)
    $('#response').classList.toggle('internal', note)
    $('#reply').placeholder = note
      ? t('只有管理员可见…', 'Only visible to admins…')
      : t('写下回复，用户可凭查询码查看…', 'Write a reply for the user’s private thread…')
    $('#send').innerHTML =
      (note ? t('保存备注', 'Save note') : t('发送回复', 'Send reply')) +
      icon(note ? 'lock' : 'go', 15)
  }
  mode(draft.note)
  $('#private').onclick = () => mode(true)
  $('#public').onclick = () => mode(false)
  $('#reply').oninput = (e) => {
    draft[draft.note ? 'privateText' : 'text'] = e.target.value
    drafts.set(id, draft)
  }
  $('#reply').onkeydown = (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') $('#response').requestSubmit()
  }
  $('#response').onsubmit = (e) => {
    e.preventDefault()
    busy($('#send'), () =>
      update(d, {
        text: $('#reply').value,
        note: draft.note,
        status: !draft.note && d.status === 'new' ? 'active' : '',
      }),
    )
  }
}
async function preview(f) {
  const blob = await api('/admin/files/' + f.id, { blob: true })
  const image = f.type.startsWith('image/')
  const url = image ? URL.createObjectURL(blob) : ''
  const log = image ? '' : await blob.slice(0, 65536).text()
  modal(
    esc(f.name),
    `<div class="stack">${image ? `<img class="preview" alt="" src="${url}">` : `<pre class="log">${esc(log)}</pre>${blob.size > 65536 ? `<small>${t('仅预览前 64 KB', 'Preview limited to 64 KB')}</small>` : ''}`}
 <button class="btn primary" id="download">${icon('export')}${t('下载附件', 'Download attachment')}</button></div>`,
  )
  if (image) $('#modal').addEventListener('close', () => URL.revokeObjectURL(url), { once: true })
  $('#download').onclick = () => download(blob, f.name)
}
async function update(d, body) {
  try {
    await api('/admin/tickets/' + d.id, {
      method: 'PATCH',
      body: { revision: d.revision, ...body },
    })
  } catch (e) {
    if (ticket === d) {
      $('#state').value = d.status
      $('#level').value = d.priority
    }
    throw e
  }
  if (body.text) {
    const draft = drafts.get(d.id)
    if (draft) draft[body.note ? 'privateText' : 'text'] = ''
  }
  toast(t('已保存', 'Saved'))
  if (ticket === d) {
    await refresh(d.id, true)
    if (body.text && ticket?.id === d.id) $('#scroll').scrollTop = $('#scroll').scrollHeight
  }
}
async function exportResults() {
  const q = { ...filters, page: 1 }
  const rows = []
  let page
  do {
    page = await api('/admin/tickets?' + new URLSearchParams(q))
    rows.push(...page.items)
    q.page++
  } while (rows.length < page.total && page.items.length)
  download(
    new Blob([JSON.stringify(rows, null, 2)], { type: 'application/json' }),
    'feedback-list.json',
  )
}
document.addEventListener('keydown', (e) => {
  if (
    e.ctrlKey ||
    e.metaKey ||
    e.altKey ||
    e.isComposing ||
    !data ||
    $('#modal').open ||
    e.target.matches('input,textarea,select')
  )
    return
  if (e.key === '/') {
    e.preventDefault()
    document.body.classList.remove('reading')
    $('#query').focus()
  }
  if (e.key === 'r' && ticket) {
    e.preventDefault()
    $('#reply').focus()
  }
  if (['j', 'k'].includes(e.key) && ticket) {
    const i = data.items.findIndex((x) => x.id === ticket.id) + (e.key === 'j' ? 1 : -1)
    if (data.items[i]) {
      busy(null, () => select(data.items[i].id, true))
      $$('.item')[i].scrollIntoView({ block: 'nearest' })
    }
  }
  if (e.key === 'Escape') document.body.classList.remove('reading', 'navopen')
})
