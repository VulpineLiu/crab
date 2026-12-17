import { useDeferredValue, useEffect, useMemo, useRef, useState } from 'react'
import { Button } from '@/components/ui/button'
import { Icon } from '@/components/ui/icon'
import { Input } from '@/components/ui/input'
import { commands, type Heading, type Note } from '@/lib/api'
import { copyImageToClipboard, extFromMime, readFileAsDataUrl } from '@/lib/assets'
import { useI18n, type TKey } from '@/lib/i18n'
import { renderMarkdown } from '@/lib/markdown'
import { enrichPreview } from '@/lib/enrich'
import { extractTags, mergeTags } from '@/lib/tags'
import { isImeKeyEvent } from '@/lib/ime'
import 'highlight.js/styles/github.css'
import 'katex/dist/katex.min.css'

interface Props {
  note: Note | null
  headings: Heading[]
  onUpdate: (patch: Partial<Note>) => void
  onTogglePin: () => void
  onToggleArchive: () => void
  onDelete: () => void
  onRestore: () => void
  onPurge: () => void
  onExport: (format: string) => void
  onAddTag: (tag: string) => void
  onRemoveTag: (tag: string) => void
  onNotify: (msg: string) => void
}

type ViewMode = 'edit' | 'preview' | 'split'

/** 正在跑的滚动补间，同一个元素重开时先取消上一次 */
const scrollAnims = new WeakMap<HTMLElement, number>()

/**
 * 自己补间滚动位置。
 *
 * 原生 `behavior: 'smooth'` 在 WebView 窗口失焦时会被节流，表现就是点了大纲
 * 半天没反应；rAF 由渲染循环驱动，前台窗口稳定，还能精确控制时长与缓动。
 */
function animateScrollTop(el: HTMLElement, target: number, ms = 340) {
  const prev = scrollAnims.get(el)
  if (prev) window.clearInterval(prev)
  const from = el.scrollTop
  const delta = target - from
  if (Math.abs(delta) < 1) {
    el.scrollTop = target
    scrollAnims.delete(el)
    return
  }
  // 用 setInterval 而不是 rAF：后台/失焦的 WebView 会把 rAF 冻住，
  // 补间停在一半、scroll 事件跟着停，大纲高亮就卡在上一站；
  // 定时器在后台照样跑（只是被节流到 ~1Hz），跳转最终能落到位
  const t0 = performance.now()
  const step = () => {
    const p = Math.min(1, (performance.now() - t0) / ms)
    const eased = 1 - Math.pow(1 - p, 3) // ease-out cubic：起步快、收尾稳
    el.scrollTop = from + delta * eased
    if (p < 1) return
    window.clearInterval(handle)
    scrollAnims.delete(el)
  }
  const handle = window.setInterval(step, 16)
  scrollAnims.set(el, handle as unknown as number)
}


interface PickedImage {
  src: string
  rel: string
  top: number
  left: number
}

/**
 * Markdown 快捷工具。
 *
 * 图标优先用 Looseleaf 自带的手绘图标集，和侧栏、标题栏的笔触是一套东西；
 * 图标集里没有对应的图形（标题、引用）才退化成字形，字形统一走 --font-ui，
 * 不再出现 ☑ ❝ ▦ 这类系统 emoji 字体渲染出来的「另一种风格」。
 * 按「文字样式 / 块级结构 / 插入」分三组，组间用一条虚线分隔，扫一眼就能找到。
 */
type Tool = {
  key: string
  tip: TKey
  before: string
  after?: string
  icon?: string
  glyph?: string
}

const latexSnippet = '$$\nE = mc^2\n$$\n'
const mermaidSnippet = '```mermaid\nflowchart LR\n  A[开始] --> B[结束]\n```\n'

const toolGroups: Tool[][] = [
  [
    { key: 'heading', glyph: 'H', tip: 'editor.tool.heading', before: '# ' },
    { key: 'bold', icon: 'bold', tip: 'editor.tool.bold', before: '**', after: '**' },
    { key: 'italic', icon: 'italic', tip: 'editor.tool.italic', before: '*', after: '*' },
  ],
  [
    { key: 'todo', icon: 'square-check', tip: 'editor.tool.todo', before: '- [ ] ' },
    { key: 'list', icon: 'list', tip: 'editor.tool.list', before: '- ' },
    { key: 'quote', glyph: '❞', tip: 'editor.tool.quote', before: '> ' },
    { key: 'code', icon: 'code', tip: 'editor.tool.code', before: '```\n', after: '\n```' },
  ],
  [
    { key: 'latex', icon: 'calculator', tip: 'editor.tool.latex', before: latexSnippet },
    { key: 'mermaid', icon: 'git-branch', tip: 'editor.tool.mermaid', before: mermaidSnippet },
    { key: 'table', icon: 'table', tip: 'editor.tool.table', before: '| 列 1 | 列 2 |\n| --- | --- |\n| 内容 | 内容 |\n' },
    { key: 'link', icon: 'link', tip: 'editor.tool.link', before: '[', after: '](https://)' },
  ],
]

const toolShortcuts: Record<string, string> = {
  bold: '⌘⌥B',
  italic: '⌘⌥I',
  code: '⌘⌥C',
  latex: '⌘⌥L',
  mermaid: '⌘⌥M',
}

export function Editor({ note, headings, onUpdate, onTogglePin, onToggleArchive, onDelete, onRestore, onPurge, onExport, onAddTag, onRemoveTag, onNotify }: Props) {
  const { t, locale } = useI18n()
  const [view, setView] = useState<ViewMode>('split')
  const [outlineOpen, setOutlineOpen] = useState(false)
  const [picked, setPicked] = useState<PickedImage | null>(null)
  const [confirmPurge, setConfirmPurge] = useState(false)
  const taRef = useRef<HTMLTextAreaElement>(null)
  const pvRef = useRef<HTMLDivElement>(null)
  const lastScrollSync = useRef(0)
  // 大纲跳转动画期间暂停「分屏比例同步」，否则预览会被比例算法拽回去
  const jumpUntil = useRef(0)
  // 事件回调里读最新的视图模式：切换模式时旧回调可能还在跑
  const viewRef = useRef<ViewMode>(view)
  viewRef.current = view

  useEffect(() => { setView('split'); setConfirmPurge(false) }, [note?.id])

  const deferredContent = useDeferredValue(note?.content || '')
  const html = useMemo(() => renderMarkdown(deferredContent), [deferredContent])
  /** 大纲「当前小节」高亮用的文本；'' 表示不高亮任何一条 */
  const [activeHeading, setActiveHeading] = useState('')

  // 大纲「当前小节」：leaf 的 active section tracking。
  // 两条路并用：
  // - 渲染期用「预览滚动比例 × 标题行数」算一个基准值。纯计算，不依赖
  //   事件/定时器/rAF——后台或失焦的 WebView 会把这套全节流掉，跳转补间
  //   停在哪、纯事件驱动的高亮就卡在哪，比例法不受影响
  // - scroll 事件负责前台跟手：用户慢慢滚时高亮即时更新
  useEffect(() => {
    const el = pvRef.current
    if (!el || view === 'edit' || !headings.length) { setActiveHeading(''); return }
    const max = el.scrollHeight - el.clientHeight
    const ratio = max > 0 ? Math.min(1, Math.max(0, el.scrollTop / max)) : 0
    const idx = Math.min(headings.length - 1, Math.round(ratio * (headings.length - 1)))
    setActiveHeading(headings[idx].text.trim())
  }, [html, view, note?.id, headings])

  useEffect(() => {
    const el = pvRef.current
    if (!el || view === 'edit' || !headings.length) return
    const onScroll = () => {
      const max = el.scrollHeight - el.clientHeight
      if (max <= 0) return
      const ratio = Math.min(1, Math.max(0, el.scrollTop / max))
      const idx = Math.min(headings.length - 1, Math.round(ratio * (headings.length - 1)))
      setActiveHeading(headings[idx].text.trim())
    }
    el.addEventListener('scroll', onScroll, { passive: true })
    return () => el.removeEventListener('scroll', onScroll)
  }, [html, view, note?.id, headings])


  // 预览内容落进 DOM 之后做二次加工：LaTeX 公式、代码块行号/复制按钮、Mermaid 图。
  // 每次 HTML 变化都重跑：enrich 内部按 done 标记跳过已处理节点，重复调用是安全的
  useEffect(() => {
    const el = pvRef.current
    if (!el) return
    void enrichPreview(el)
    // 视图模式切换会卸载/重挂预览容器，那一刻 effect 的依赖没变、不会重跑，
    // 新容器里的骨架就没人加工了；下一帧补扫一次，只处理未标记的节点
    const raf = requestAnimationFrame(() => { void enrichPreview(el) })
    return () => cancelAnimationFrame(raf)
  }, [html, view, note?.id])

  // 标签行 = 已保存的标签 ∪ 正文里写到的 #标签。
  // 正文改了但还没保存、或旧笔记正文里有标签而元数据是空的，都要能立刻看到。
  const shownTags = useMemo(
    () => mergeTags(note?.tags ?? [], extractTags(note?.content ?? '')),
    [note?.tags, note?.content],
  )

  // 正文或视图变化后，图片上的浮动工具条失效，避免停留在错误位置
  useEffect(() => { setPicked(null) }, [html, view, note?.id])

  // 记录两个面板各自的阅读位置（按比例），切换模式时续上
  const ratioRef = useRef({ edit: 0, preview: 0 })
  const recordRatio = (el: HTMLElement, key: 'edit' | 'preview') => {
    const max = el.scrollHeight - el.clientHeight
    ratioRef.current[key] = max > 0 ? el.scrollTop / max : 0
  }

  useEffect(() => {
    const pv = pvRef.current
    const ta = taRef.current
    if (view === 'preview' && pv) {
      const max = pv.scrollHeight - pv.clientHeight
      if (max > 0) pv.scrollTop = ratioRef.current.edit * max
    } else if (view === 'edit' && ta) {
      const max = ta.scrollHeight - ta.clientHeight
      if (max > 0) ta.scrollTop = ratioRef.current.preview * max
    }
  }, [view])

  // 分屏模式下编辑区与预览区按滚动比例双向同步
  const syncScroll = (from: 'edit' | 'preview') => {
    if (viewRef.current !== 'split') return
    const now = performance.now()
    // 大纲跳转的补间正在跑：这时的 scroll 事件来自我们自己，别让比例同步覆盖精确位置
    if (now < jumpUntil.current) return
    if (now - lastScrollSync.current < 70) return
    lastScrollSync.current = now
    const src = from === 'edit' ? taRef.current : pvRef.current
    const dst = from === 'edit' ? pvRef.current : taRef.current
    // 切换模式时旧元素可能已经卸载，此时同步会把新面板拽到错误位置
    if (!src || !dst || !src.isConnected || !dst.isConnected) return
    recordRatio(src, from)
    const srcMax = src.scrollHeight - src.clientHeight
    const dstMax = dst.scrollHeight - dst.clientHeight
    if (srcMax <= 0 || dstMax <= 0) return
    dst.scrollTop = (src.scrollTop / srcMax) * dstMax
  }

  if (!note) {
    return (
      <section className="editor-pane">
        <div className="empty-state">
          <div>
            <div className="big">Crab</div>
            <p>{t('app.selectNote')}</p>
          </div>
        </div>
      </section>
    )
  }

  const applyTool = (before: string, after = '') => {
    const ta = taRef.current
    if (!ta) return
    const start = ta.selectionStart
    const end = ta.selectionEnd
    const selected = note.content.slice(start, end)
    const next = note.content.slice(0, start) + before + selected + after + note.content.slice(end)
    onUpdate({ content: next })
    requestAnimationFrame(() => {
      ta.focus()
      ta.setSelectionRange(start + before.length, start + before.length + selected.length)
    })
  }

  const applyToolByKey = (key: string) => {
    const tool = toolGroups.flat().find((item) => item.key === key)
    if (tool) applyTool(tool.before, tool.after)
  }

  const handleEditorKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (isImeKeyEvent(e) || !(e.metaKey || e.ctrlKey) || !e.altKey) return
    const key = e.key.toLowerCase()
    const shortcuts: Record<string, string> = { b: 'bold', i: 'italic', c: 'code', l: 'latex', m: 'mermaid' }
    const toolKey = shortcuts[key]
    if (!toolKey) return
    e.preventDefault()
    applyToolByKey(toolKey)
  }

  const insertSnippet = (snippet: string) => {
    const ta = taRef.current
    if (!ta) {
      onUpdate({ content: note.content + snippet })
      return
    }
    const start = ta.selectionStart
    const end = ta.selectionEnd
    const next = note.content.slice(0, start) + snippet + note.content.slice(end)
    onUpdate({ content: next })
    const pos = start + snippet.length
    requestAnimationFrame(() => {
      ta.focus()
      ta.setSelectionRange(pos, pos)
    })
  }

  const insertImageFile = async (file: File) => {
    try {
      const dataUrl = await readFileAsDataUrl(file)
      const rel = await commands.saveImage(dataUrl, extFromMime(file.type))
      const lead = note.content && !note.content.endsWith('\n') ? '\n' : ''
      insertSnippet(`${lead}![](${rel})\n`)
      onNotify(t('editor.imagePasted'))
    } catch (e) {
      onNotify(t('editor.imageFailed', { error: String(e) }))
    }
  }

  const handlePaste = (e: React.ClipboardEvent<HTMLTextAreaElement>) => {
    const items = e.clipboardData?.items
    if (!items || !items.length) return
    for (const item of Array.from(items)) {
      if (item.kind === 'file' && item.type.startsWith('image/')) {
        const file = item.getAsFile()
        if (!file) continue
        e.preventDefault()
        void insertImageFile(file)
        return
      }
    }
  }

  const handleDrop = (e: React.DragEvent<HTMLTextAreaElement>) => {
    const files = Array.from(e.dataTransfer?.files || []).filter((f) => f.type.startsWith('image/'))
    if (!files.length) return
    e.preventDefault()
    for (const file of files) void insertImageFile(file)
  }

  const goToLine = (line: number) => {
    const ta = taRef.current
    if (!ta) return
    const total = Math.max(1, note.content.split('\n').length)
    const pos = note.content.split('\n').slice(0, line).join('\n').length + (line ? 1 : 0)
    ta.focus()
    ta.setSelectionRange(pos, pos)
    const ratio = ta.scrollHeight / total
    animateScrollTop(ta, Math.max(0, line * ratio - ta.clientHeight * 0.3))
  }

  /** 预览区里的标题节点：按「层级 + 文字」顺序对齐，跳过代码块里的假标题 */
  const previewNodeFor = (index: number): HTMLElement | null => {
    const pv = pvRef.current
    if (!pv) return null
    const nodes = Array.from(pv.querySelectorAll<HTMLElement>('h1,h2,h3,h4,h5,h6'))
    if (!nodes.length) return null
    let cursor = 0
    for (let i = 0; i <= index && i < headings.length; i += 1) {
      const want = headings[i].text.trim()
      for (let j = cursor; j < nodes.length; j += 1) {
        if ((nodes[j].textContent || '').trim() === want) {
          if (i === index) return nodes[j]
          cursor = j + 1
          break
        }
      }
    }
    return nodes[Math.min(index, nodes.length - 1)]
  }

  const goToHeading = (h: Heading, index: number) => {
    setPicked(null)
    // 两边都要动（分屏）：编辑区按行数比例、预览区按标题节点精确对齐，
    // 动画期间屏蔽比例同步，否则预览会被编辑区的滚动事件拽走
    jumpUntil.current = performance.now() + 460
    if (view !== 'edit') {
      const pv = pvRef.current
      const el = previewNodeFor(index)
      if (pv && el) {
        const top = el.getBoundingClientRect().top - pv.getBoundingClientRect().top + pv.scrollTop - 18
        animateScrollTop(pv, Math.max(0, top), 360)
        // 补间在 WebView 失焦/后台时会被节流，scroll 事件可能停在半路：
        // 动画结束后强制把「当前小节」重算一次，大纲高亮才不会停在上一站
        el.classList.add('heading-flash')
        window.setTimeout(() => el.classList.remove('heading-flash'), 1400)
      }
    }
    if (view !== 'preview') goToLine(h.line)
  }

  const onPreviewClick = (e: React.MouseEvent<HTMLDivElement>) => {
    const el = e.target as HTMLElement
    if (!el || el.tagName !== 'IMG') { setPicked(null); return }
    const img = el as HTMLImageElement
    const pv = pvRef.current
    if (!pv) return
    const r = img.getBoundingClientRect()
    const pr = pv.getBoundingClientRect()
    setPicked({
      src: img.src,
      rel: img.dataset.crabSrc || img.getAttribute('src') || '',
      top: Math.max(6, r.top - pr.top - 40),
      left: Math.max(6, Math.min(r.right - pr.left - 168, pr.width - 176)),
    })
  }

  const copyPickedImage = async () => {
    if (!picked) return
    try {
      // 本地图片走 IPC 取 data URL，避免资源协议的跨源限制
      let src = picked.src
      if (picked.rel.startsWith('assets/')) {
        try { src = await commands.imageData(picked.rel) } catch { /* 取不到就退回直接请求 */ }
      }
      await copyImageToClipboard(src)
      onNotify(t('editor.imageCopied'))
    } catch (e) {
      onNotify(t('editor.imageFailed', { error: String(e) }))
    }
  }

  const copyPickedLink = async () => {
    if (!picked) return
    try {
      await navigator.clipboard.writeText(`![](${picked.rel})`)
      onNotify(t('editor.imageLinkCopied'))
    } catch (e) {
      onNotify(t('editor.imageFailed', { error: String(e) }))
    }
  }

  const showOutline = outlineOpen && headings.length > 0

  return (
    <section className="editor-pane">
      <div className="editor-top">
        <Icon name="file-text" size={18} />
        <input
          className="editor-title-input"
          value={note.title}
          onChange={(e) => {
            const next = e.target.value
            const lines = note.content.split('\n')
            if (lines[0]?.startsWith('# ')) lines[0] = `# ${next}`
            else lines.unshift(`# ${next}`)
            onUpdate({ content: lines.join('\n'), title: next })
          }}
          placeholder={t('app.untitled')}
        />
        {/* 废纸篓里的笔记只有「恢复」和「彻底删除」两个动作，别的先把空间让出来；
            归档里的笔记不参与置顶，按钮也一并收掉 */}
        {note.trashed ? (
          <>
            <Button size="xs" variant="outline" onClick={onRestore}>{t('editor.restore')}</Button>
            <Button size="xs" variant="destructive" onClick={() => setConfirmPurge(true)}>{t('editor.purge')}</Button>
          </>
        ) : (
          <>
            {!note.archived && (
              <button className={`icon-btn ${note.pinned ? 'active' : ''}`} onClick={onTogglePin} title={note.pinned ? t('editor.unpin') : t('editor.pin')}><Icon name="bookmark" size={15} /></button>
            )}
            <button className="icon-btn" onClick={onToggleArchive} title={note.archived ? t('editor.unarchive') : t('editor.archive')}><Icon name="archive" size={15} /></button>
            <button className="icon-btn" onClick={() => onExport('md')} title={t('editor.export')}><Icon name="folder" size={15} /></button>
            <button className="icon-btn" onClick={onDelete} title={t('editor.trash')}><Icon name="trash" size={15} /></button>
          </>
        )}
      </div>

      {/* 彻底删除不可撤销，就地展开一条确认带：不弹窗，也不挤标题行 */}
      {note.trashed && confirmPurge && (
        <div className="purge-confirm" role="alertdialog" aria-label={t('editor.purgeConfirm')}>
          <Icon name="trash" size={14} />
          <span>{t('editor.purgeConfirm')}</span>
          <span className="purge-confirm-gap" />
          <button className="yes" onClick={() => { setConfirmPurge(false); onPurge() }}>{t('editor.purgeYes')}</button>
          <button onClick={() => setConfirmPurge(false)}>{t('editor.purgeCancel')}</button>
        </div>
      )}

      <div className="toolbar">
        <div className="tool-groups">
          {toolGroups.map((group, gi) => (
            <div className="tool-group" key={gi}>
              {group.map((tool) => (
                <Button
                  key={tool.key}
                  size="icon-sm"
                  variant="ghost"
                  className="tool-btn"
                  onClick={() => applyTool(tool.before, tool.after)}
                  title={toolShortcuts[tool.key] ? `${t(tool.tip)} ${toolShortcuts[tool.key]}` : t(tool.tip)}
                  aria-label={t(tool.tip)}
                >
                  {tool.icon ? <Icon name={tool.icon} size={15} /> : <span className="tool-glyph">{tool.glyph}</span>}
                </Button>
              ))}
            </div>
          ))}
        </div>
        <span style={{ flex: 1 }} />
        <button
          className={`icon-btn ${showOutline ? 'active' : ''}`}
          onClick={() => setOutlineOpen((v) => !v)}
          title={showOutline ? t('editor.hideOutline') : t('editor.showOutline')}
          aria-pressed={showOutline}
        >
          <Icon name="outline" size={15} />
        </button>
        {/* 三个视图模式是一组互斥选项：做成一段连体开关，比三颗各自带边框的按钮
            更容易看出「这是一组、当前在第几个」 */}
        <div className="segmented" role="group" aria-label={t('editor.mode.label')}>
          {(['edit', 'split', 'preview'] as ViewMode[]).map((m) => (
            <Button
              key={m}
              size="xs"
              variant={view === m ? 'default' : 'outline'}
              onClick={() => setView(m)}
              title={t(`editor.mode.${m}` as TKey)}
              aria-pressed={view === m}
            >
              {t(`editor.mode.${m}` as TKey)}
            </Button>
          ))}
        </div>
      </div>

      <div className="tag-row">
        <Icon name="tag" size={14} />
        {shownTags.map((tag) => (
          <span key={tag} className="tag-chip">#{tag}<button onClick={() => onRemoveTag(tag)} title={t('editor.removeTag')}>×</button></span>
        ))}
        {/* 非受控 + ref：受控写法每敲一个字都让 React 重渲染一次这个 input，
            WKWebView 会把这次回写当成「外部改了文本」，直接掐断输入法的组合串，
            中英混打时拼音刚露头就没了、光标也丢。文本交给 DOM 自己管，
            React 只在提交时读一次，合成过程完全不被打断。 */}
        <Input
          defaultValue=""
          onKeyDown={(e) => {
            // 输入法按回车是在确认候选词，不是在提交标签
            if (isImeKeyEvent(e)) return
            if (e.key !== 'Enter') return
            const el = e.currentTarget
            const value = el.value.trim().replace(/^#/, '')
            if (!value) return
            onAddTag(value)
            el.value = ''
            el.focus()
          }}
          placeholder={t('editor.addTag')}
          className="w-28 h-7 text-xs"
          aria-label={t('editor.addTag')}
        />
      </div>

      <div className="editor-body">
        {view !== 'preview' && (
          <textarea
            ref={taRef}
            className="md-textarea"
            value={note.content}
            onChange={(e) => onUpdate({ content: e.target.value })}
            onKeyDown={handleEditorKeyDown}
            onScroll={() => syncScroll('edit')}
            onPaste={handlePaste}
            onDrop={handleDrop}
            onDragOver={(e) => { if (e.dataTransfer?.types?.includes('Files')) e.preventDefault() }}
            placeholder={t('editor.placeholder')}
            spellCheck={false}
          />
        )}
        {view !== 'edit' && (
          <div className="preview-box">
            <div
              ref={pvRef}
              className="md-preview"
              onScroll={(e) => { recordRatio(e.currentTarget, 'preview'); syncScroll('preview'); setPicked(null) }}
              onClick={onPreviewClick}
              dangerouslySetInnerHTML={{ __html: html }}
            />
            {picked && (
              <div className="img-tools" style={{ top: picked.top, left: picked.left }} onMouseDown={(e) => e.preventDefault()}>
                <button onClick={() => void copyPickedImage()}>{t('editor.copyImage')}</button>
                <button onClick={() => void copyPickedLink()}>{t('editor.copyImageLink')}</button>
              </div>
            )}
          </div>
        )}
        {showOutline && (
          <aside className="outline">
            <div className="outline-title">{t('editor.outline')}</div>
            {headings.map((h, i) => (
              <button
                key={`${h.line}-${i}`}
                className={`outline-item${h.text.trim() === activeHeading ? ' active' : ''}`}
                style={{ paddingLeft: 6 + (h.level - 1) * 10, fontWeight: h.level <= 2 ? 700 : 400 }}
                onClick={() => goToHeading(h, i)}
              >{h.text}</button>
            ))}
          </aside>
        )}
      </div>

      <div className="status-bar">
        <span>{t('status.words', { n: note.word_count })}</span>
        <span>{t('status.lines', { n: note.content.split('\n').length })}</span>
        <span>{t('status.updated', { time: new Date(note.updated_at).toLocaleString(locale) })}</span>
        <span style={{ marginLeft: 'auto' }}>ID {note.id.slice(0, 8)}</span>
      </div>
    </section>
  )
}
