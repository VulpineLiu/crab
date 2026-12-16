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
}

const escapeHtml = (s: string) =>
  s.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c] || c)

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

/** 行内公式：$…$ 与 $$…$$。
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
    // 块级公式有两种形态：源码里独立的 $$…$$ 段，以及 marked 把 `$$…$$`
    // 转成单 $ 段落后剩下的单个 $ 对（marked 会吃掉一层 $）。
    // 内容跨行的按块级处理，否则正文里的块级公式会被挤进行内样式里
    .replace(/\$\$([\s\S]+?)\$\$/g, (_m, src: string) => tex(src, true))
    .replace(/(^|[^\\$])\$(?![\s$])((?:[^$\\]|\\.)+?)(?<![\\ ])\$(?![0-9])/g, (_m, pre: string, src: string) => tex(src, src.includes('\n')))
}

/** 在块级标签的边界上跑数学替换：代码块/行内代码里的 $ 不参与，
 *  代码块内容先换成占位符再换回来 */
function renderMathInHtml(html: string): string {
  const parts = html.split(/(<pre\b[\s\S]*?<\/pre>|<code\b[^>]*>[\s\S]*?<\/code>)/g)
  return parts
    .map((part) => ((part.startsWith('<pre') || part.startsWith('<code')) ? part : renderMath(part)))
    .join('')
}

export function renderMarkdown(source: string): string {
  const html = DOMPurify.sanitize(marked.parse(source || '') as string, {
    // DOMPurify 默认会剥掉不在白名单里的自定义属性：Mermaid/LaTeX 骨架的
    // data-*-src 一旦丢失，挂载后的 enrich 就找不到要渲染的源文，图永远是空块
    ADD_ATTR: ['target', 'rel', 'type', 'checked', 'disabled', 'data-crab-src', 'data-lang', 'align'],
  })
  // 本地图片：相对路径 -> 资源协议地址，同时留一份原始路径供「复制链接」使用
  const withAssets = html.replace(
    /(<img\b[^>]*?)\bsrc="(\.?\/?assets\/[^"]+)"/g,
    (_m, pre: string, rel: string) => `${pre}src="${assetUrl(rel)}" data-crab-src="${rel}"`,
  )
  return renderMathInHtml(withAssets)
}

export function plainText(source: string): string {
  return source
    .replace(/```[\s\S]*?```/g, ' ')
    .replace(/[#*`>_~\[\]()!]/g, '')
    .replace(/\s+/g, ' ')
    .trim()
}
