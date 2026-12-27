export const $ = (s, root = document) => root.querySelector(s)
export const $$ = (s, root = document) => [...root.querySelectorAll(s)]
export const app = $('#app')
export const params = new URLSearchParams(location.search)
export const lang = ['en', 'zh'].includes(params.get('lang'))
  ? params.get('lang')
  : navigator.language.startsWith('zh')
    ? 'zh'
    : 'en'
export const t = (zh, en) => (lang === 'zh' ? zh : en)
document.documentElement.lang = t('zh-CN', 'en')
const colorPreference = matchMedia('(prefers-color-scheme: dark)')
function appearance() {
  const theme = params.get('theme')
  document.documentElement.classList.toggle(
    'dark',
    theme === 'dark' || (theme !== 'light' && colorPreference.matches),
  )
}
appearance()
colorPreference.addEventListener('change', appearance)
export const esc = (value) =>
  String(value ?? '').replace(
    /[&<>"']/g,
    (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c],
  )
export const types = {
  bug: t('遇到问题', 'Bug'),
  idea: t('功能建议', 'Idea'),
  other: t('其他反馈', 'Other'),
}
export const states = {
  new: t('待处理', 'New'),
  active: t('处理中', 'In progress'),
  done: t('已解决', 'Resolved'),
  closed: t('已关闭', 'Closed'),
}
export const levels = {
  high: t('高优先级', 'High'),
  normal: t('普通', 'Normal'),
  low: t('低优先级', 'Low'),
}
const paths = {
  bell: 'M5 10a7 7 0 1 1 14 0c0 4 1 5 2 7H3c1-2 2-3 2-7M9 20q3 4 6 0',
  mail: 'M3 5h18v14H3zm0 1 9 7 9-7',
  bolt: 'M13 2 4 14h7l-1 8 10-13h-8z',
  hash: 'M10 3 6 21m12-18-4 18M4 9h17M3 15h17',
  plane: 'M3 11 21 3l-5 18-5-7-8-3zm8 3L21 3',
  bug: 'M8 6V5a4 4 0 0 1 8 0v1M6 10a4 4 0 0 1 4-4h4a4 4 0 0 1 4 4v5a6 6 0 0 1-12 0zM12 12v9M3 5l3 4m15-4-3 4M2 13h4m12 0h4M3 21l4-4m14 4-4-4',
  idea: 'M9 18c0-4-4-4-4-9a7 7 0 1 1 14 0c0 5-4 5-4 9zM10 22h4m-4-12 2 2 2-2m-2 2v6',
  other: 'M21 11a9 9 0 0 1-13 8l-5 1 1-5a9 9 0 1 1 17-4ZM8 11h.1m3.9 0h.1m3.9 0h.1',
  plus: 'M12 5v14M5 12h14',
  close: 'M6 6l12 12M18 6 6 18',
  down: 'm6 9 6 6 6-6',
  right: 'm9 6 6 6-6 6',
  left: 'm15 6-6 6 6 6',
  send: 'm3 4 18-2-6 19-4-8-8-4 18-7-10 11',
  go: 'M4 12h16m-6-6 6 6-6 6',
  link: 'm10 13 4-4m-6 1-3 3a4 4 0 1 0 6 6l3-3m2-3 3-3a4 4 0 1 0-6-6l-3 3',
  copy: 'M9 10q0-2 2-2h8q2 0 2 2v10q0 2-2 2h-8q-2 0-2-2zM15 5V4q0-2-2-2H5Q3 2 3 4v10q0 2 2 2h1',
  clip: 'M20 12 11 21a6 6 0 0 1-8-8L13 3a4 4 0 0 1 6 6L9 19a2 2 0 0 1-3-3l10-10',
  search: 'M18 10a8 8 0 1 1-16 0 8 8 0 0 1 16 0Zm-2 6 6 6',
  inbox: 'M3 12 6 4h12l3 8v8H3zM3 12h5l1 3h6l1-3h5',
  new: 'M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0ZM12 7v5l3 2',
  active: 'M12 3a9 9 0 1 1-9 9M4 7l.1-.1M7 4l.1-.1M12 7v5l3 2',
  done: 'M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0Zm-13 0 3 3 5-6',
  closed: 'M3 4h18v5H3zM5 9v11h14V9m-9 4h4',
  check: 'm4 12 5 5L20 6',
  code: 'M8 6 2 12l6 6m8-12 6 6-6 6m-3-15-2 18',
  logout: 'M10 4H4v16h6m-1-8h12m-5-5 5 5-5 5',
  export: 'M12 3v12m-5-5 5 5 5-5M4 16v5h16v-5',
  menu: 'M4 6h16M4 12h16M4 18h16',
  filter: 'M3 7h4m4 0h10M3 17h10m4 0h4M7 5v4h4V5zm6 10v4h4v-4z',
  trash: 'M4 6h16M9 6V3h6v3M6 6l1 15h10l1-15m-8 4v7m4-7v7',
  edit: 'm4 16 12-12 4 4-12 12-5 1zM14 6l4 4',
  lock: 'M5 10h14v11H5zM8 10V7a4 4 0 0 1 8 0v3M12 14v3',
  globe: 'M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0ZM2 12h20M12 2q-8 10 0 20 8-10 0-20Z',
  external: 'M14 3h7v7m0-7L10 14m0-10H4v16h16v-6',
  refresh: 'M20 10a8 8 0 1 0-1 7M20 4v6h-6',
  flag: 'M5 22V4q4-3 8 0t7 0v10q-3 3-7 0t-8 0',
  user: 'M16 7a4 4 0 1 1-8 0 4 4 0 1 1 8 0ZM4 21v-2a8 6 0 0 1 16 0v2',
  monitor: 'M3 4h18v12H3zm9 12v4m-5 0h10',
  layers: 'm12 3 10 5-10 5L2 8zm-10 9 10 5 10-5M2 16l10 5 10-5',
  chart: 'M5 20v-7m7 7V4m7 16V9',
}
export const icon = (key, size = 18) =>
  `<svg aria-hidden="true" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="${paths[key]}"/></svg>`
export const brand = `<span class="brand"><img width="30" height="30" src="/logo.svg" alt="">OpenFeedback</span>`
export const langBtn = () => {
  const u = new URL(location.href)
  u.searchParams.set('lang', t('en', 'zh'))
  return `<a class="btn ghost small" href="${esc(u.href)}" hreflang="${t('en', 'zh')}">${icon('globe', 16)} ${t('EN', '中文')}</a>`
}
export const avatar = (p) =>
  `<span class="avatar ${p.color}">${esc([...p.name][0].toUpperCase())}</span>`
export const status = (k) => `<span class="state ${k}"><i></i>${states[k]}</span>`
export const badge = (k) => `<span class="badge ${k}">${icon(k, 14)}${types[k]}</span>`
export const stamp = (ms) =>
  new Date(ms).toLocaleString(t('zh-CN', 'en-US'), {
    month: 'short',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
    hour12: false,
  })
export const ago = (ms) => {
  const n = Math.floor((Date.now() - ms) / 60000)
  return n < 1
    ? t('刚刚', 'now')
    : n < 60
      ? n + t(' 分钟前', 'm')
      : n < 1440
        ? Math.floor(n / 60) + t(' 小时前', 'h')
        : stamp(ms).split(t(' ', ' at '))[0]
}
export const btn = (id, key, label) =>
  `<button type="button" id="${id}" class="iconbtn" title="${label}" aria-label="${label}">${icon(key)}</button>`
export const plane = `<svg class="plane" viewBox="0 0 214 130" fill="none" aria-hidden="true">
<path d="M1 106C50 129 90 77 58 73S50 135 124 76" stroke="currentColor" stroke-opacity=".64" stroke-width="1.8" stroke-dasharray="4 5" stroke-linecap="round"/>
<g stroke="currentColor" stroke-width="2.4" stroke-linejoin="round">
<path d="M76 53 192 15 155 103 129 77 109 89 106 66Z" fill="currentColor" opacity=".1" transform="translate(0 6)"/>
<path d="M76 53 192 15 155 103 129 77 109 89 106 66Z" fill="white"/>
<path d="M106 66 192 15 122 70 109 89Z" fill="currentColor" fill-opacity=".23"/>
<path d="M122 70 192 15 155 103Z" fill="currentColor" fill-opacity=".12"/>
<path d="m109 89 13-19 7 7Z" fill="currentColor"/>
</g><g fill="currentColor"><path d="M69 14q1 9 9 10-8 1-9 10-2-9-10-10 8-1 10-10M195 77q1 7 7 8-6 1-7 8-1-7-7-8 6-1 7-8"/><circle cx="42" cy="48" r="2.6"/><circle cx="118" cy="14" r="2"/></g></svg>`
let timer
export function toast(msg) {
  const box =
    $('#toast') || Object.assign(document.createElement('div'), { id: 'toast', role: 'status' })
  const modal = $('#modal')
  if (modal.open) {
    modal.append(box)
  } else document.body.append(box)
  box.textContent = msg
  box.classList.add('show')
  clearTimeout(timer)
  timer = setTimeout(() => box.classList.remove('show'), 3300)
}
const errors = {
  notifications_paused: t('服务端已暂停通知和测试', 'Notifications are paused by the server'),
  channel: t('请检查名称和渠道类型', 'Check the name and provider'),
  endpoint: t(
    '请粘贴对应平台的完整 HTTPS Webhook 地址',
    'Paste the full HTTPS webhook URL for this provider',
  ),
  events: t('至少选择一种通知事件', 'Choose at least one event'),
  blocked: t('仅支持公网接收地址', 'Only public destinations are supported'),
  locked: t('无法解密，请恢复原 notify-key 文件', 'Restore the original notify-key file'),
  password: t(
    '修改 SMTP 服务器或账号后，请重新填写授权码',
    'Re-enter the password after changing SMTP settings',
  ),
  telegram: t('请检查 Bot Token 与 Chat ID', 'Check the bot token and chat ID'),
  smtp: t('请检查邮箱地址、授权码和 SMTP 设置', 'Check addresses, password and SMTP settings'),
  capacity: t('最多可配置 64 个渠道', 'Maximum of 64 channels'),
  quota: t('附件空间不足，请移除附件后重试', 'Storage full. Remove attachments and try again.'),
  wrong: t('管理密钥不正确', 'Incorrect admin token'),
  auth: t('请重新登录', 'Sign in again'),
  missing: t('未找到记录，请检查链接或查询码', 'Not found. Check the link or receipt code.'),
  size: t('最多 3 个附件，合计不超过 4 MB', 'Up to 3 files, 4 MB total'),
  file: t('仅支持 PNG、JPEG 和 UTF-8 文本日志', 'Use PNG, JPEG or UTF-8 logs'),
  fields: t('请检查内容是否为空或过长', 'Check for empty or overly long fields'),
  project: t('请检查项目名称和标识', 'Check the project name and ID'),
  taken: t('该项目标识已被使用', 'Project ID is already taken'),
  limit: t('操作频繁，请稍后再试', 'Too many attempts. Try again in a minute.'),
  closed: t('该对话已关闭', 'This conversation is closed'),
  full: t('已达到消息上限', 'Message limit reached'),
  paused: t('项目已暂停接收反馈', 'This project is paused'),
  conflict: t('记录有更新，请刷新后重试', 'This ticket changed. Refresh and try again.'),
}
export async function api(path, { body, method = body ? 'POST' : 'GET', code, blob = false } = {}) {
  const headers = {}
  if (path.startsWith('/admin/')) headers['X-OpenFeedback'] = '1'
  if (body) headers['Content-Type'] = 'application/json'
  if (code) headers.Authorization = 'Bearer ' + code
  let res
  try {
    res = await fetch('/api' + path, {
      method,
      headers,
      body: body ? JSON.stringify(body) : undefined,
    })
  } catch {
    throw new Error(t('连接失败，请检查网络', 'Unable to connect. Check your network.'))
  }
  if (res.ok) return blob ? res.blob() : res.json()
  const { error } = await res.json().catch(() => ({}))
  if (error === 'auth') window.dispatchEvent(new Event('signedout'))
  throw Object.assign(
    new Error(errors[error] || t('操作失败，请稍后重试', 'Something went wrong. Try again.')),
    { code: error },
  )
}
export async function busy(el, fn) {
  if (el?.disabled) return
  if (el) el.disabled = true
  try {
    await fn()
  } catch (e) {
    toast(e.message)
  } finally {
    if (el) el.disabled = false
  }
}
export async function copy(value) {
  try {
    await navigator.clipboard.writeText(value)
    toast(t('已复制', 'Copied'))
  } catch {
    prompt(t('复制以下内容', 'Copy this text'), value)
  }
}
export function download(blob, name) {
  const a = document.createElement('a')
  a.href = URL.createObjectURL(blob)
  a.download = name
  a.click()
  setTimeout(() => URL.revokeObjectURL(a.href), 30000)
}
export function messages(list, admin = false) {
  return list
    .map(
      (m) => `<article class="message ${m.role}">
 <header><span class="by">${icon(m.role === 'note' ? 'lock' : m.role === 'admin' ? 'code' : 'user', 15)}
 ${m.role === 'note' ? t('内部备注', 'Private note') : m.role === 'admin' ? t('开发者', 'Developer') : admin ? t('用户', 'User') : t('我', 'You')}</span><time>${stamp(m.created)}</time></header>
 <p>${esc(m.text)}</p></article>`,
    )
    .join('')
}
const entry = location.pathname === '/' ? './app.js' : './form.js'
import(entry)
  .then((m) => m.start())
  .catch((e) => {
    app.innerHTML = `<div class="loading">${esc(e.message)}</div>`
  })
