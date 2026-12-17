import { marked } from 'marked'
import { gfmHeadingId } from 'marked-gfm-heading-id'
import DOMPurify from 'dompurify'
import hljs from 'highlight.js'
import katex from 'katex'
import { assetUrl } from './assets'

/** 代码块语言别名 → hljs 语言。leaf 的 syntax.rs 也做了一层别名映射，
 *  这里挑最常用的：用户写 py/cpp/ts 时不该因为 hljs 不认而退化成自动识别 */
const LANG_ALIAS: Record<string, string> = {
  py: 'python', python3: 'python', rb: 'ruby', rs: 'rust', ts: 'typescript', tsx: 'typescript',
  js: 'javascript', jsx: 'javascript', yml: 'yaml', dockerfile: 'dockerfile', bash: 'shell',
  sh: 'shell', zsh: 'shell', console: 'shell', text: 'plaintext', txt: 'plaintext', md: 'markdown',
  cpp: 'cpp', 'c++': 'cpp', cs: 'csharp', ps1: 'powershell', pwsh: 'powershell', toml: 'ini',
}

const escapeHtml = (s: string) =>
  s.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c] || c)

/** GitHub 式锚点。演示文档里的目录链接就是按这套规则手写的，必须一致才能跳转 */
const slugify = (value: string) => value
  .trim()
  .toLowerCase()
  .replace(/[^\p{L}\p{N}\s-]/gu, '')
  .replace(/\s+/g, '-')

marked.setOptions({
  gfm: true,
  breaks: true,
  async: false,
})

// 标题 slug：大纲跳转与「定位到标题」都要一个稳定的锚点
marked.use(gfmHeadingId())

marked.use({
  renderer: {
    // 表格：保留 GFM 分隔行的对齐意图（marked 会把 :---: 变成 align 属性），
    // 样式层只去掉浏览器默认的居中，不再一律左对齐
    table(token: any) {
      const header = (token.header || [])
        .map((c: any) => `<th${c.align ? ` align="${c.align}"` : ''}>${this.parser.parseInline(c.tokens)}</th>`)
        .join('')
      const rows = (token.rows || [])
        .map((r: any) => `<tr>${(r || []).map((c: any) => `<td${c.align ? ` align="${c.align}"` : ''}>${this.parser.parseInline(c.tokens)}</td>`).join('')}</tr>`)
        .join('')
      return `<table><thead><tr>${header}</tr></thead><tbody>${rows}</tbody></table>`
    },

    code({ text, lang }: any) {
      const info = String(lang || '').split(/\s+/)[0].toLowerCase()

      // LaTeX / Mermaid 代码块：渲染交给挂载后的 enrich（那边有 DOM 与主题色）。
      // 源文必须存成「文本内容」而不是属性：Mermaid 源码里的 `-->` 会被
      // DOMPurify 的属性解析误当成注释起点，连属性一起剥掉（实测 3.5.1），
      // 文本节点则没有这个问题。
      if (info === 'latex' || info === 'tex' || info === 'math') {
        return `<div class="crab-latex-block" data-latex-block>${escapeHtml(text)}</div>`
      }
      if (info === 'mermaid' || info === 'mmd') {
        return `<pre class="crab-mermaid-src" hidden>${escapeHtml(text)}</pre><div class="crab-mermaid-block" data-mermaid-block>${escapeHtml(text)}</div>`
      }

      const language = LANG_ALIAS[info] || info
      let highlighted: string
      try {
        highlighted = language && hljs.getLanguage(language)
          ? hljs.highlight(text, { language }).value
          : hljs.highlightAuto(text).value
      } catch {
        highlighted = escapeHtml(text)
      }
      // 行号与「复制代码」按钮由挂载后的 enrich 生成（leaf 的代码块交互同款）
      return `<div class="crab-code" data-lang="${escapeHtml(language)}"><pre data-slot="code-block" data-lang="${escapeHtml(language)}"><code class="hljs language-${escapeHtml(language)}">${highlighted}</code></pre></div>`
    },
  },
})

/** 把预览 HTML 里的标题补上 id，并给内置 [TOC] 生成文档目录 */
function enrichHeadingsAndToc(source: string, html: string): string {
  const slugCount = new Map<string, number>()
  const headings = source.split('\n').flatMap((line, lineIndex) => {
    const match = line.match(/^(#{1,6})\s+(.+?)(?:\s*#*)$/)
    if (!match) return []
    const text = match[2]
    const raw = slugify(text)
    const count = slugCount.get(raw) ?? 0
    slugCount.set(raw, count + 1)
    return [{ level: match[1].length, line: lineIndex + 1, text, id: count ? `${raw}-${count}` : raw }]
  })

  let headingIndex = 0
  const withIds = html.replace(/<h([1-6])>/g, (_match, level: string) => {
    const heading = headings[headingIndex]
    headingIndex += 1
    return heading && heading.level === Number(level)
      ? `<h${level} id="${heading.id}" data-line="${heading.line}">`
      : `<h${level}>`
  })

  if (!/^\s*\[(TOC|目录)\]\s*$/im.test(source)) return withIds

  const tocItems = headings
    .map(({ level, text, id }) => `<li class="toc-level-${level}"><a href="#${id}">${escapeHtml(text)}</a></li>`)
    .join('')
  const tocHtml = `<nav class="markdown-toc"><div class="markdown-toc-title">目录</div><ol>${tocItems}</ol></nav>`
  return withIds.replace(/<p>\[(?:TOC|目录)\]<\/p>/i, tocHtml)
}

/** 行内公式：$…$。
 *  刻意避开「货币金额」误报：$ 两侧不能是空格、两个 $ 之间不能含换行、
 *  且结束 $ 后面不能紧跟数字（`价格 $100 和 $200` 不该被吃掉）。 */
function renderMath(text: string): string {
  const tex = (src: string, display: boolean) => {
    try {
      return katex.renderToString(src, { displayMode: display, throwOnError: false, strict: false })
    } catch {
      return `<code>${escapeHtml(src)}</code>`
    }
  }
  return text
    .replace(/(^|[^\\$])\$(?![\s$])((?:[^$\\]|\\.)+?)(?<![\\ ])\$(?![0-9])/g, (_m, pre: string, src: string) => tex(src, src.includes('\n')))
}

/** 先抽出块级公式，避免 marked 把换行变成 <br>、对齐符变成 &amp;。
 *  提取时跳过围栏代码块和行内代码，防止示例表格里的 `$$…$$` 被误渲染；
 *  公式可能跨行，所以必须在整段文本上扫描，而不是逐行匹配。 */
function extractDisplayMath(source: string): { text: string; restore: (html: string) => string } {
  const formulas: string[] = []
  const codeChunks: string[] = []
  let fenceMarker = ''
  let inFence = false
  let inMath = false
  let mathBuffer: string[] = []
  const outputLines: string[] = []

  source.split('\n').forEach((line) => {
    const fence = line.match(/^\s{0,3}(`{3,}|~{3,})/)
    if (!inFence && fence) {
      inFence = true
      fenceMarker = fence[1]
      outputLines.push(line)
      return
    }
    if (inFence) {
      if (line.trimStart().startsWith(fenceMarker)) {
        inFence = false
        fenceMarker = ''
      }
      outputLines.push(line)
      return
    }

    // 行内代码先占位，避免说明文字里的 `$$…$$` 被当成公式
    const safeLine = line.replace(/(`+)([^`]|[^`][\s\S]*?)\1/g, (_m, marker: string, content: string) => {
      codeChunks.push(`${marker}${content}${marker}`)
      return `CRABCODE${codeChunks.length - 1}TOKEN`
    })
    let remaining = safeLine
    const rendered: string[] = []

    while (remaining) {
      if (inMath) {
        const end = remaining.indexOf('$$')
        if (end < 0) {
          mathBuffer.push(remaining)
          remaining = ''
          break
        }
        mathBuffer.push(remaining.slice(0, end))
        formulas.push(mathBuffer.join('\n'))
        rendered.push(`CRABMATHBLOCK${formulas.length - 1}TOKEN`)
        mathBuffer = []
        inMath = false
        remaining = remaining.slice(end + 2)
        continue
      }

      const start = remaining.indexOf('$$')
      if (start < 0) {
        rendered.push(remaining)
        remaining = ''
        break
      }
      rendered.push(remaining.slice(0, start))
      remaining = remaining.slice(start + 2)
      const end = remaining.indexOf('$$')
      if (end < 0) {
        inMath = true
        mathBuffer = [remaining]
        remaining = ''
      } else {
        formulas.push(remaining.slice(0, end))
        rendered.push(`CRABMATHBLOCK${formulas.length - 1}TOKEN`)
        remaining = remaining.slice(end + 2)
      }
    }
    outputLines.push(rendered.join(''))
  })

  const text = outputLines.join('\n').replace(/CRABCODE(\d+)TOKEN/g, (_m, index: string) => codeChunks[Number(index)] || '')

  if (!formulas.length) return { text: source, restore: (html) => html }

  const restore = (html: string) => html.replace(/CRABMATHBLOCK(\d+)TOKEN/g, (_m, index: string) => {
    const src = formulas[Number(index)] || ''
    try {
      return katex.renderToString(src, { displayMode: true, throwOnError: false, strict: false })
    } catch {
      return `<code>${escapeHtml(src)}</code>`
    }
  })
  return { text, restore }
}

export function renderMarkdown(source: string): string {
  const { text, restore } = extractDisplayMath(source)
  const html = DOMPurify.sanitize(marked.parse(text || '') as string, {
    // DOMPurify 默认会剥掉不在白名单里的自定义属性：Mermaid/LaTeX 骨架的
    // data-*-src 一旦丢失，挂载后的 enrich 就找不到要渲染的源文，图永远是空块
    ADD_ATTR: ['target', 'rel', 'type', 'checked', 'disabled', 'data-crab-src', 'data-lang', 'align'],
  })
  // 本地图片：相对路径 -> 资源协议地址，同时留一份原始路径供「复制链接」使用
  const withAssets = html.replace(
    /(<img\b[^>]*?)\bsrc="(\.?\/?assets\/[^"]+)"/g,
    (_m, pre: string, rel: string) => `${pre}src="${assetUrl(rel)}" data-crab-src="${rel}"`,
  )
  return restore(renderMath(enrichHeadingsAndToc(source, withAssets)))
}

export function plainText(source: string): string {
  return source
    .replace(/```[\s\S]*?```/g, ' ')
    .replace(/[#*`>_~\[\]()!]/g, '')
    .replace(/\s+/g, ' ')
    .trim()
}
