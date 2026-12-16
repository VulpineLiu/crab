/**
 * 预览挂载后的二次加工。
 *
 * 参照 leaf 的 viewer（RivoLink/leaf）：代码块带行号与「复制」、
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

/* ---------------- 代码块：行号 + 复制 ---------------- */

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

function addLineNumbers(block: HTMLElement) {
  const pre = block.querySelector(':scope > pre > code') as HTMLElement | null
  if (!pre || pre.querySelector(':scope > .line-gutter')) return
  const lines = (pre.textContent || '').split('\n')
  while (lines.length > 1 && lines[lines.length - 1] === '') lines.pop()
  // 长行折行后行号会错位，交给 CSS 的「不折行 + 横向滚动」保证 1 行 = 1 行号
  const gutter = document.createElement('span')
  gutter.className = 'line-gutter'
  gutter.setAttribute('aria-hidden', 'true')
  gutter.textContent = lines.map((_, i) => String(i + 1)).join('\n')
  pre.prepend(gutter)
  block.classList.add('has-gutter')
}

function addCodeChrome(root: HTMLElement) {
  for (const block of Array.from(root.querySelectorAll<HTMLElement>('.crab-code:not([data-code-done])'))) {
    block.dataset.codeDone = '1'
    addLineNumbers(block)
    addCopyButton(block)
  }
}

/** 渲染管道跑完后的统一后处理。返回的 Promise 等 Mermaid 画完 */
export function enrichPreview(root: HTMLElement): Promise<void> {
  renderLatex(root)
  addCodeChrome(root)
  return renderMermaidBlocks(root)
}
