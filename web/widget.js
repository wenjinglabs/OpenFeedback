// Drop-in launcher. No cookies, telemetry, host-page inspection or network requests until opened.
;(() => {
  const script = document.currentScript
  if (!script?.src) return
  const { project, version, platform, lang, theme, label, position, trigger, kind } = script.dataset
  if (!/^[a-z0-9][a-z0-9-]{0,39}$/.test(project || '')) return
  const url = new URL('/p/' + project, script.src)
  for (const [key, value] of Object.entries({ version, platform, lang, theme, kind })) {
    if (value) url.searchParams.set(key, value)
  }
  const zh = (lang || navigator.language).startsWith('zh')
  function init() {
    const host = document.createElement('div')
    const root = host.attachShadow({ mode: 'open' })
    const style = document.createElement('style')
    if (script.nonce) style.nonce = script.nonce
    style.textContent = `
      :host{all:initial;color-scheme:light}
      button{font:600 15px system-ui,sans-serif;background:#5c43e7;color:white;border:0;border-radius:28px;display:flex;align-items:center;gap:8px;padding:13px 19px;cursor:pointer}
      button:focus-visible{outline:3px solid #a5a0ff;outline-offset:3px}
      .launch{position:fixed;z-index:2147483600;bottom:22px;${position === 'left' ? 'left' : 'right'}:22px;box-shadow:0 6px 18px #30267735}
      .launch:hover{background:#4834bd}
      dialog{padding:0;border:0;background:#fff;border-radius:22px;width:min(590px,96vw);height:min(780px,94dvh);max-height:96dvh;box-shadow:0 14px 80px #100f273b;overflow:hidden}
      dialog::backdrop{background:#1a17386b}
      dialog button{position:absolute;top:10px;right:12px;padding:0;justify-content:center;width:32px;height:32px;background:#f1f1f8;color:#363549;font-size:22px}
      iframe{border:0;height:100%;width:100%;display:block}
      @media(max-width:600px){dialog{width:100vw;height:100dvh;max-width:100vw;max-height:100dvh;border-radius:0}}
    `
    const dialog = document.createElement('dialog')
    const close = document.createElement('button')
    const frame = document.createElement('iframe')
    frame.title = label || (zh ? '意见反馈' : 'Feedback')
    frame.referrerPolicy = 'no-referrer'
    dialog.setAttribute('aria-label', frame.title)
    close.type = 'button'
    close.setAttribute('aria-label', zh ? '关闭' : 'Close')
    close.textContent = '×'
    close.onclick = () => dialog.close()
    dialog.append(close, frame)
    root.append(style, dialog)
    document.body.append(host)
    function open(e) {
      e.preventDefault()
      if (!dialog.showModal) {
        window.open(url.href, '_blank', 'noopener,noreferrer')
        return
      }
      if (!frame.hasAttribute('src')) frame.src = url.href
      dialog.showModal()
    }
    if (trigger) {
      document.querySelectorAll(trigger).forEach((el) => el.addEventListener('click', open))
    } else {
      const button = document.createElement('button')
      button.type = 'button'
      button.className = 'launch'
      button.innerHTML =
        '<svg width="19" height="19" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M21 11a9 9 0 0 1-13 8l-5 1 1-5a9 9 0 1 1 17-4ZM8 11h8"/></svg>'
      button.append(document.createTextNode(frame.title))
      button.onclick = open
      root.append(button)
    }
  }
  if (document.body) init()
  else document.addEventListener('DOMContentLoaded', init, { once: true })
})()
