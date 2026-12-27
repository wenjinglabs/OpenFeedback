import { $, $$, api, avatar, btn, busy, copy, download, esc, icon, t, toast } from './common.js'
const dialog = $('#modal')
export function modal(title, html) {
  if (dialog.contains($('#toast'))) document.body.append($('#toast'))
  if (dialog.open) dialog.close()
  dialog.classList.remove('notify-modal')
  dialog.innerHTML = `<header class="row"><h2>${title}</h2>${btn('dismiss', 'close', t('关闭', 'Close'))}</header>${html}`
  $('#dismiss').onclick = () => dialog.close()
  dialog.showModal()
}
export function editProject(p, saved) {
  const colors = ['iris', 'blue', 'mint', 'rose', 'amber', 'ink']
  modal(
    p ? t('项目设置', 'Project settings') : t('创建项目', 'Create project'),
    `<form id="config" class="stack">
 <label>${t('软件名称', 'Product name')}<input name="name" autofocus required maxlength="48" placeholder="${t('例如，云朵笔记', 'e.g. Cloud Notes')}" value="${esc(p?.name)}"></label>
 <label>${t('反馈链接', 'Feedback link')}<span class="slug"><span>/p/</span><input name="slug" maxlength="40" required pattern="[a-z0-9][a-z0-9\\-]{0,39}" value="${esc(p?.slug)}" ${p ? 'readonly' : ''} placeholder="cloud-notes"></span><small>${t('使用小写字母、数字或短横线。创建后不可修改。', 'Lowercase letters, numbers or hyphens. Permanent once created.')}</small></label>
 <fieldset><legend>${t('主题色', 'Accent color')}</legend>
 <div class="swatches">${colors.map((c) => `<label class="${c}"><input type="radio" aria-label="${c}" name="color" value="${c}" ${c === (p?.color || 'iris') ? 'checked' : ''}><span>${icon('check', 15)}</span></label>`).join('')}</div></fieldset>
 <label>${t('欢迎语', 'Welcome message')} <small>${t('选填', 'Optional')}</small><textarea name="prompt" maxlength="180" rows="2" placeholder="${t('遇到了问题，或是有个好点子？我们想听听。', 'What could we do better?')}">${esc(p?.prompt)}</textarea></label>
 ${p ? `<label class="toggle"><input type="checkbox" name="paused" ${p.paused ? 'checked' : ''}>${t('暂停接收新反馈', 'Pause new submissions')}</label>` : ''}
 <button class="btn primary">${p ? t('保存设置', 'Save settings') : t('创建并获取链接', 'Create and get link')} ${icon('go')}</button></form>`,
  )
  const form = $('#config')
  if (!p) {
    let manual = false
    const fallback = 'app-' + Math.random().toString(36).slice(2, 9)
    form.elements.slug.oninput = () => (manual = !!form.elements.slug.value)
    form.elements.name.oninput = () => {
      if (!manual)
        form.elements.slug.value =
          form.elements.name.value
            .toLowerCase()
            .replace(/[^a-z0-9]+/g, '-')
            .replace(/^-|-$/g, '')
            .slice(0, 40) || fallback
    }
  }
  form.onsubmit = (e) => {
    e.preventDefault()
    const data = Object.fromEntries(new FormData(form))
    data.paused = !!data.paused
    busy($('#config button'), async () => {
      const result = await api('/admin/projects' + (p ? '/' + p.slug : ''), {
        body: data,
        method: p ? 'PUT' : 'POST',
      })
      dialog.close()
      await saved(result)
    })
  }
}
export function connect(projects, current, origin, settings) {
  const p = projects.find((p) => p.slug === current) || projects[0]
  const base = origin || location.origin
  const link = base + '/p/' + p.slug
  const examples = [
    [
      t('直接链接', 'Link'),
      t(
        '把链接放到软件的「意见反馈」入口，或分享二维码。',
        'Link your feedback menu to this URL or share the QR code.',
      ),
      link,
    ],
    [
      t('网页挂件', 'Widget'),
      t(
        '在网页的 </body> 前粘贴这一行，右下角就会出现反馈按钮。',
        'Paste before </body> for a floating feedback button.',
      ),
      `<script defer src="${base}/widget.js" data-project="${p.slug}"></script>`,
    ],
    [
      'Android',
      t(
        '在 Activity 的反馈按钮点击事件中调用，版本和系统可选。',
        'Use in your Activity click listener. Version and OS are optional.',
      ),
      `val url = android.net.Uri.parse("${link}").buildUpon()
    .appendQueryParameter("version", BuildConfig.VERSION_NAME)
    .appendQueryParameter("platform", "Android " + android.os.Build.VERSION.RELEASE)
    .build()
startActivity(android.content.Intent(android.content.Intent.ACTION_VIEW, url))`,
    ],
    [
      'iOS',
      t('将以下 SwiftUI 链接放在设置页。', 'Place this SwiftUI link in your settings view.'),
      `Link("${t('意见反馈', 'Feedback')}", destination: URL(string: "${link}")!)`,
    ],
    [
      'API',
      t(
        '只需 text 字段。请将返回的 code 交给用户并保密。',
        'Only text is required. Give the returned code to the user privately.',
      ),
      `curl -X POST '${base}/api/projects/${p.slug}/feedback' \\
  -H 'Content-Type: application/json' \\
  -d '{"text":"${t('希望支持深色模式', 'Please add dark mode')}","kind":"idea"}'`,
    ],
  ]
  modal(
    t('接入反馈', 'Add feedback'),
    `<div class="stack">
 <div class="row">${avatar(p)}<select id="choose" aria-label="Project">${projects.map((x) => `<option value="${x.slug}" ${x === p ? 'selected' : ''}>${esc(x.name)}</option>`).join('')}</select>
 <button class="btn small" id="editp">${icon('edit', 15)}${t('设置', 'Edit')}</button></div>
 <div class="tabs">${examples.map(([k], i) => `<button data-i="${i}">${k}</button>`).join('')}</div>
 <p id="instructions"></p><pre id="sample"></pre>
 <div class="grid2"><button id="copy" class="btn primary">${icon('copy', 16)}${t('复制', 'Copy')}</button><a class="btn" target="_blank" rel="noopener noreferrer" href="${esc(link)}">${icon('external', 16)}${t('预览表单', 'Preview')}</a></div>
 <div id="qrrow" class="row"><span>${t('扫码反馈', 'Scan to send feedback')}</span><button class="btn small" id="saveqr">${icon('export', 15)}${t('下载二维码', 'Download QR')}</button></div>
 ${p.paused ? `<small class="warn">${t('当前项目已暂停接收反馈', 'This project is paused')}</small>` : ''}
 ${/^(localhost|127\.0\.0\.1|\[::1\])$/.test(new URL(base).hostname) ? `<small class="warn">${t('当前链接仅本机可用。对外分享前，请部署到公网并设置 OF_PUBLIC_URL。', 'Local link only. Deploy and set OF_PUBLIC_URL before sharing externally.')}</small>` : ''}</div>`,
  )
  $('#choose').onchange = (e) => connect(projects, e.target.value, origin, settings)
  $('#editp').onclick = () => settings(p)
  function show(i) {
    $$('.tabs button', dialog).forEach((b, j) => b.classList.toggle('selected', i === j))
    $('#instructions').textContent = examples[i][1]
    $('#sample').textContent = examples[i][2]
    $('#copy').onclick = () => copy(examples[i][2])
    $('#qrrow').hidden = i !== 0
  }
  $$('.tabs button', dialog).forEach((b, i) => (b.onclick = () => show(i)))
  show(0)
  const row = $('#qrrow')
  busy(null, async () => {
    const blob = await api('/admin/projects/' + p.slug + '/qr', { blob: true })
    if (!row.isConnected) return
    const img = new Image()
    img.alt = 'QR'
    img.src = URL.createObjectURL(blob)
    img.onload = () => URL.revokeObjectURL(img.src)
    row.prepend(img)
    $('#saveqr').onclick = () => download(blob, p.slug + '-feedback.png')
  })
}
export function deleteTicket(d, done) {
  modal(
    t('删除反馈', 'Delete feedback'),
    `<div class="stack"><p>${t('将永久删除这条反馈、对话、备注和所有附件。', 'This permanently removes the thread, notes and attachments.')}</p><strong>#${d.id} ${esc(d.title)}</strong><button class="btn danger" id="confirm">${t('确认删除', 'Delete permanently')}</button></div>`,
  )
  $('#confirm').onclick = (e) =>
    busy(e.currentTarget, async () => {
      await api('/admin/tickets/' + d.id + '?revision=' + d.revision, { method: 'DELETE' })
      dialog.close()
      toast(t('已删除', 'Deleted'))
      await done()
    })
}
