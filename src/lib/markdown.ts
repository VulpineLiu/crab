import { marked } from 'marked'
import DOMPurify from 'dompurify'
import hljs from 'highlight.js'
import { assetUrl } from './assets'

marked.setOptions({
  gfm: true,
  breaks: true,
  async: false,
})

marked.use({
  renderer: {
    code({ text, lang }) {
      const language = lang?.split(/\s+/)[0] || ''
      let highlighted: string
      try {
        highlighted = language && hljs.getLanguage(language)
          ? hljs.highlight(text, { language }).value
          : hljs.highlightAuto(text).value
      } catch {
        highlighted = text.replace(/[&<>]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;' })[c] || c)
      }
      return `<pre data-slot="code-block"><code class="hljs language-${language}">${highlighted}</code></pre>`
    },
  },
})

export function renderMarkdown(source: string): string {
  const html = DOMPurify.sanitize(marked.parse(source || '') as string, {
    ADD_ATTR: ['target', 'rel', 'type', 'checked', 'disabled', 'data-crab-src'],
  })
  // 本地图片：相对路径 -> 资源协议地址，同时留一份原始路径供「复制链接」使用
  return html.replace(
    /(<img\b[^>]*?)\bsrc="(\.?\/?assets\/[^"]+)"/g,
    (_m, pre: string, rel: string) => `${pre}src="${assetUrl(rel)}" data-crab-src="${rel}"`,
  )
}

export function plainText(source: string): string {
  return source
    .replace(/```[\s\S]*?```/g, ' ')
    .replace(/[#*`>_~\[\]()!]/g, '')
    .replace(/\s+/g, ' ')
    .trim()
}
