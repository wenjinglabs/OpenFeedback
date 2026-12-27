import {
  $,
  $$,
  app,
  t,
  lang,
  params,
  icon,
  avatar,
  esc,
  brand,
  langBtn,
  plane,
  status,
  types,
  api,
  busy,
  toast,
  copy,
  download,
  messages,
  btn,
} from './common.js'

let project
const embedded = window.self !== window.top
function shell(content, tracking = false) {
  document.body.className = embedded ? 'public embedded' : 'public'
  app.innerHTML = `<div class="formwrap ${project?.color || ''}">
 <nav>${project ? `<span class="product">${avatar(project)}<b>${esc(project.name)}</b></span>` : brand}
 <span class="actions">${langBtn()}${tracking && project ? `<button class="btn ghost small" id="back">${icon('left', 15)}${t('返回', 'Back')}</button>` : !tracking ? `<button class="btn ghost small" id="track">${icon('search', 16)}${t('查询进度', 'Track')}</button>` : ''}</span></nav>
 <section class="paper">${content}</section>
 <footer>${t('由', 'Powered by')} <img src="/logo.svg" width="16" alt=""> OpenFeedback ${t('提供支持', '')}</footer></div>`
  if ($('#back')) $('#back').onclick = form
  if ($('#track')) $('#track').onclick = () => track()
  window.scrollTo(0, 0)
}
function form() {
  if (!project) return track()
  document.title = project.name + ' · ' + t('提交反馈', 'Feedback')
  if (project.paused) {
    shell(
      `<div class="hero"><h1>${t('已暂停接收反馈', 'Feedback paused')}</h1><p>${t('仍可使用查询码查看已有反馈。', 'You can still track an existing report.')}</p></div>`,
    )
    return
  }
  const version = esc((params.get('version') || '').slice(0, 80))
  const platform = esc((params.get('platform') || '').slice(0, 120))
  shell(`<div class="hero"><h1>${t('说说你的体验', 'Share your feedback')}</h1>
 <p>${esc(project.prompt || t('有问题或好点子？欢迎告诉我们。', 'What could we do better? We’d love to hear.'))}</p>${plane}</div>
 <form id="feedback" class="stack">
 <fieldset><legend>${t('反馈类型', 'Feedback type')}</legend><div class="kinds">
 ${Object.entries(types)
   .map(
     ([k, v]) =>
       `<label><input type="radio" name="kind" value="${k}" ${k === (Object.hasOwn(types, params.get('kind')) ? params.get('kind') : 'bug') ? 'checked' : ''}><span>${icon(k, 19)}${v}</span></label>`,
   )
   .join('')}</div></fieldset>
 <div><label for="body">${t('详细描述', 'Description')}</label>
 <div class="editor"><textarea id="body" name="text" required maxlength="5000" rows="4"></textarea>
 <div class="row"><button class="btn ghost small" type="button" id="attach">${icon('clip', 16)}${t('添加截图或日志', 'Add screenshots or logs')}</button><small id="count">0 / 5000</small></div></div>
 <input type="file" hidden multiple accept=".png,.jpg,.jpeg,.txt,.log" id="files"><div id="filelist"></div>
 <small>${t('PNG、JPG、TXT、LOG 共 4 MB。请移除敏感信息。', 'PNG, JPG, TXT or LOG · 4 MB total. Remove sensitive data first.')}</small></div>
 <div><label for="contact">${t('联系方式', 'Contact')} <small>${t('选填', 'Optional')}</small></label>
 <input id="contact" name="contact" maxlength="200" placeholder="${t('邮箱或其他方便联系你的方式', 'Email or preferred way to reach you')}"></div>
 <details ${version || platform ? 'open' : ''}><summary>${icon('monitor', 16)}${t('版本与设备信息', 'Version and device')} <small>${t('选填', 'Optional')}</small> ${icon('down', 15)}</summary>
 <div class="grid2"><input name="version" aria-label="Version" value="${version}" maxlength="80" placeholder="${t('软件版本', 'App version')}"><input name="platform" aria-label="Platform" value="${platform}" maxlength="120" placeholder="${t('设备或系统', 'Device or OS')}"></div></details>
 <button class="btn primary wide">${t('提交反馈', 'Send feedback')} ${icon('go')}</button>
 <small class="center">${icon('lock', 13)} ${t('反馈不会公开，提交后可凭查询码查看回复', 'Private feedback. Track replies with your receipt code.')}</small>
 </form>`)
  const body = $('#body'),
    input = $('#files'),
    files = []
  function hint() {
    body.placeholder = {
      bug: t(
        '发生了什么？请描述操作步骤和预期结果。',
        'What happened? Include any steps to reproduce it and what you expected.',
      ),
      idea: t(
        '希望增加什么功能？它能帮你解决什么问题？',
        'What would you like to see, and how would it help?',
      ),
      other: t('有什么想告诉我们的？', 'What’s on your mind?'),
    }[$('input:checked').value]
  }
  hint()
  $$('input[name=kind]').forEach((i) => (i.onchange = hint))
  body.oninput = () => ($('#count').textContent = body.value.length + ' / 5000')
  $('#attach').onclick = () => input.click()
  function list() {
    $('#filelist').innerHTML = files
      .map(
        (f, i) =>
          `<div class="file">${icon('clip', 15)}<span>${esc(f.name)}</span>${btn('del' + i, 'close', t('移除', 'Remove'))}</div>`,
      )
      .join('')
    files.forEach(
      (_, i) =>
        ($('#del' + i).onclick = () => {
          files.splice(i, 1)
          list()
        }),
    )
  }
  function add(newFiles) {
    const next = files.concat([...newFiles])
    if (next.length > 3 || next.reduce((sum, f) => sum + f.size, 0) > 4194304)
      return toast(t('最多 3 个文件，合计 4 MB', 'Up to 3 files, 4 MB total'))
    if (next.some((f) => !f.size || !/\.(png|jpe?g|txt|log)$/i.test(f.name)))
      return toast(t('请检查文件格式和大小', 'Check the file type and size'))
    files.splice(0, files.length, ...next)
    list()
  }
  input.onchange = () => {
    add(input.files)
    input.value = ''
  }
  body.onpaste = (e) => {
    if (e.clipboardData.files.length) {
      e.preventDefault()
      add(e.clipboardData.files)
    }
  }
  $('.editor').ondragover = (e) => e.preventDefault()
  $('.editor').ondrop = (e) => {
    if (e.dataTransfer.files.length) {
      e.preventDefault()
      add(e.dataTransfer.files)
    }
  }
  $('#feedback').onsubmit = (e) => {
    e.preventDefault()
    const data = Object.fromEntries(new FormData(e.target))
    busy($('button.primary'), async () => {
      data.files = await Promise.all(
        files.map(
          (f) =>
            new Promise((resolve, reject) => {
              const reader = new FileReader()
              reader.onload = () => resolve({ name: f.name, data: reader.result.split(',')[1] })
              reader.onerror = () => reject(reader.error)
              reader.readAsDataURL(f)
            }),
        ),
      )
      const { code, id } = await api('/projects/' + project.slug + '/feedback', { body: data })
      success(code, id)
    })
  }
}
function success(code, id) {
  const link = location.origin + '/track?lang=' + lang + '#' + code
  shell(
    `<div class="stack result"><div class="symbol">${icon('check', 30)}</div>
 <h1>${t('反馈已送达', 'Feedback sent')} #${id}</h1>
 <p>${t('请保存查询码。持码人可查看并补充这条反馈，请勿公开分享。', 'Save this private code. Anyone with it can see and reply to this thread.')}</p>
 <div class="receipt">${code}</div>
 <div class="grid2"><button class="btn" id="save">${icon('export', 16)}${t('保存回执', 'Save receipt')}</button><button class="btn" id="copy">${icon('copy', 16)}${t('复制查询码', 'Copy code')}</button></div>
 <button class="btn primary" id="view">${t('查看进度', 'View thread')} ${icon('go')}</button></div>`,
    true,
  )
  $('#copy').onclick = () => copy(code)
  $('#save').onclick = () =>
    download(
      new Blob([project.name + ' #' + id + '\n' + code + '\n' + link + '\n'], {
        type: 'text/plain',
      }),
      'feedback-' + id + '.txt',
    )
  $('#view').onclick = () => track(code)
}
function track(code = '') {
  document.title = t('查询进度', 'Track feedback') + ' · OpenFeedback'
  shell(
    `<div class="hero"><h1>${t('查询反馈进度', 'Track feedback')}</h1><p>${t('输入提交时获得的查询码。', 'Use the code on your receipt.')}</p>${plane}</div>
 <form class="stack" id="lookup"><label>${t('查询码', 'Receipt code')}<input required maxlength="48" autocomplete="off" name="code" value="${esc(code)}" placeholder="${t('粘贴查询码', 'Paste code')}"></label>
 <button class="btn primary">${t('查看回复', 'View replies')} ${icon('go')}</button></form>`,
    true,
  )
  $('#lookup').onsubmit = (e) => {
    e.preventDefault()
    const key = e.target.elements.code.value.trim()
    busy($('.primary'), () => thread(key))
  }
  if (code) $('#lookup').requestSubmit()
}
async function thread(code) {
  const d = await api('/thread', { code })
  shell(
    `<div class="stack thread">
 <div class="row"><span>#${d.id} · ${esc(d.name)}</span>${status(d.status)}</div>
 <h2>${esc(d.title)}</h2>${messages(d.messages)}
 ${d.status === 'closed' ? `<small>${t('对话已关闭', 'Thread closed')}</small>` : `<form id="follow" class="stack"><textarea name="text" rows="3" required maxlength="5000" aria-label="${t('补充说明', 'Reply')}" placeholder="${t('补充说明…', 'Add a reply…')}"></textarea><button class="btn primary">${t('发送补充', 'Send reply')}${icon('go')}</button></form>`}
 <div class="row"><button class="btn ghost small" id="another">${t('查询其他反馈', 'Track another')}</button><button class="btn small" id="refresh">${icon('refresh', 15)}${t('刷新', 'Refresh')}</button></div></div>`,
    true,
  )
  $('#another').onclick = () => track()
  $('#refresh').onclick = (e) => busy(e.currentTarget, () => thread(code))
  if ($('#follow'))
    $('#follow').onsubmit = (e) => {
      e.preventDefault()
      const text = e.target.elements.text.value
      busy($('.primary'), async () => {
        await api('/thread', { code, body: { text } })
        e.target.reset()
        await thread(code)
        window.scrollTo(0, document.body.scrollHeight)
      })
    }
}
export async function start() {
  if (location.pathname === '/track') {
    const code = location.hash.slice(1)
    history.replaceState(null, '', location.pathname + location.search)
    track(/^[a-z2-7]{26}$/i.test(code) ? code : '')
  } else {
    try {
      project = await api('/projects/' + location.pathname.split('/')[2])
      form()
    } catch (e) {
      shell(
        `<div class="hero"><h1>${t('暂时无法打开', 'Page unavailable')}</h1><p>${esc(e.message)}</p></div>`,
      )
    }
  }
}
