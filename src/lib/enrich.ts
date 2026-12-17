/**
 * 预览挂载后的二次加工。
 *
 * 参照 leaf 的 viewer（RivoLink/leaf）：代码块带「复制」、
 * LaTeX 代码块渲染成公式、Mermaid 代码块渲染成图、大纲有「当前小节」追踪。
 * 这些都需要真实 DOM 与当前主题色，做不进纯函数的 renderMarkdown，
 * 所以统一放在这里，由 Editor 在 HTML 落进 DOM 之后调用。
 */
import katex from 'katex'

const escapeHtml = (s: string) =>
  s.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c] || c)

/* ---------------- Mermaid ---------------- */

interface MermaidApi {
  initialize: (config: Record<string, unknown>) => void
  render: (id: string, text: string, container: HTMLElement) => Promise<{ svg: string }>
}
let mermaidPromise: Promise<MermaidApi> | null = null
let mermaidSeq = 0

function loadMermaid(): Promise<MermaidApi> {
  if (!mermaidPromise) {
    mermaidPromise = import('mermaid').then((m) => {
      const api = m.default as unknown as MermaidApi
      api.initialize({ startOnLoad: false, securityLevel: 'strict' })
      return api
    })
  }
  return mermaidPromise
}

function mermaidTheme(): { theme: 'default' | 'dark'; bg: string } {
  const dark = document.documentElement.dataset.theme === 'ink'
  const probe = document.createElement('span')
  probe.style.color = 'var(--ll-paper)'
  probe.style.display = 'none'
  document.body.appendChild(probe)
  const bg = getComputedStyle(probe).color
  probe.remove()
  return { theme: dark ? 'dark' : 'default', bg }
}

/** 把页面上所有 Mermaid 骨架渲染成 SVG；已渲染过的跳过 */
export async function renderMermaidBlocks(root: HTMLElement): Promise<void> {
  const blocks = Array.from(root.querySelectorAll<HTMLElement>('[data-mermaid-block]:not([data-mermaid-done])'))
  if (!blocks.length) return
  blocks.forEach((b) => b.setAttribute('data-mermaid-done', '1'))
  let api: MermaidApi
  try {
    api = await loadMermaid()
  } catch {
    blocks.forEach(showMermaidSource)
    return
  }
  const conf = mermaidTheme()
  for (const block of blocks) {
    // 源文是渲染管道写进来的文本节点（不是属性：属性里的 `-->` 会被 DOMPurify 剥掉）
    const src = block.textContent || ''
    const id = `crab-mmd-${++mermaidSeq}`
    try {
      const { svg } = await api.render(id, src, block)
      block.innerHTML = svg
      block.classList.add('crab-mermaid-ready')
    } catch {
      showMermaidSource(block)
    }
  }
}

/** 渲染失败时退回到「看源码」：骨架里已经存了一份 <pre>，去掉 hidden 即可 */
function showMermaidSource(block: HTMLElement) {
  const pre = block.previousElementSibling
  if (pre && pre.classList.contains('crab-mermaid-src')) pre.removeAttribute('hidden')
  block.remove()
}

/* ---------------- LaTeX ---------------- */

function renderLatex(root: HTMLElement) {
  for (const el of Array.from(root.querySelectorAll<HTMLElement>('[data-latex-block]:not([data-latex-done])'))) {
    if (el.dataset.latexDone === '1') continue
    el.dataset.latexDone = '1'
    const src = el.textContent || ''
    try {
      el.innerHTML = katex.renderToString(src, { displayMode: true, throwOnError: false, strict: false })
    } catch {
      el.innerHTML = `<code>${escapeHtml(src)}</code>`
    }
  }
}

/* ---------------- 代码块：复制 ---------------- */

function addCopyButton(block: HTMLElement) {
  if (block.querySelector(':scope > .code-copy')) return
  const pre = block.querySelector(':scope > pre')
  if (!pre) return
  const btn = document.createElement('button')
  btn.type = 'button'
  btn.className = 'code-copy'
  btn.textContent = '复制'
  btn.setAttribute('aria-label', '复制代码')
  btn.addEventListener('click', (e) => {
    e.stopPropagation()
    const text = (pre.querySelector('code') || pre).textContent || ''
    void navigator.clipboard.writeText(text).then(
      () => {
        btn.textContent = '已复制'
        window.setTimeout(() => { btn.textContent = '复制' }, 1200)
      },
      () => {
        btn.textContent = '失败'
        window.setTimeout(() => { btn.textContent = '复制' }, 1200)
      },
    )
  })
  block.appendChild(btn)
}

function addCodeChrome(root: HTMLElement) {
  for (const block of Array.from(root.querySelectorAll<HTMLElement>('.crab-code:not([data-code-done])'))) {
    block.dataset.codeDone = '1'
    addCopyButton(block)
  }
}

/** 渲染管道跑完后的统一后处理。返回的 Promise 等 Mermaid 画完 */
export function enrichPreview(root: HTMLElement): Promise<void> {
  renderLatex(root)
  addCodeChrome(root)
  bindAnchorLinks(root)
  return renderMermaidBlocks(root)
}

/** 预览内锚点点击：在滚动容器里定位，不让 Tauri WebView 换页 */
function bindAnchorLinks(root: HTMLElement) {
  root.querySelectorAll<HTMLAnchorElement>('a[href^="#"]').forEach((link) => {
    if (link.dataset.crabAnchor === 'true') return
    link.dataset.crabAnchor = 'true'
    link.addEventListener('click', (event) => {
      const hash = decodeURIComponent(link.hash.slice(1))
      const target = hash ? root.querySelector<HTMLElement>(`[id="${CSS.escape(hash)}"]`) : null
      if (!target) return
      event.preventDefault()
      target.scrollIntoView({ behavior: 'smooth', block: 'start' })
      target.classList.add('heading-flash')
      window.setTimeout(() => target.classList.remove('heading-flash'), 1400)
    })
  })
}
