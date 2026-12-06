import { useEffect, useMemo, useRef, useState } from 'react'
import { Button } from '@/components/ui/button'
import { Icon } from '@/components/ui/icon'
import { Input } from '@/components/ui/input'
import type { Heading, Note } from '@/lib/api'
import { useI18n, type TKey } from '@/lib/i18n'
import { renderMarkdown } from '@/lib/markdown'
import 'highlight.js/styles/github.css'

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
}

type ViewMode = 'edit' | 'preview' | 'split'

const tools: Array<{ label: string; tip: TKey; before: string; after?: string }> = [
  { label: 'H', tip: 'editor.tool.heading', before: '# ' },
  { label: 'B', tip: 'editor.tool.bold', before: '**', after: '**' },
  { label: 'I', tip: 'editor.tool.italic', before: '*', after: '*' },
  { label: '☑', tip: 'editor.tool.todo', before: '- [ ] ' },
  { label: '•', tip: 'editor.tool.list', before: '- ' },
  { label: '❝', tip: 'editor.tool.quote', before: '> ' },
  { label: '</>', tip: 'editor.tool.code', before: '```\n', after: '\n```' },
  { label: '▦', tip: 'editor.tool.table', before: '| 列 1 | 列 2 |\n| --- | --- |\n| 内容 | 内容 |\n' },
  { label: '↗', tip: 'editor.tool.link', before: '[', after: '](https://)' },
]

export function Editor({ note, headings, onUpdate, onTogglePin, onToggleArchive, onDelete, onRestore, onPurge, onExport, onAddTag, onRemoveTag }: Props) {
  const { t, locale } = useI18n()
  const [view, setView] = useState<ViewMode>('split')
  const [outlineOpen, setOutlineOpen] = useState(false)
  const [tagDraft, setTagDraft] = useState('')
  const taRef = useRef<HTMLTextAreaElement>(null)
  const pvRef = useRef<HTMLDivElement>(null)
  const lastScrollSync = useRef(0)

  useEffect(() => { setView('split') }, [note?.id])

  const html = useMemo(() => renderMarkdown(note?.content || ''), [note?.content])

  // 分屏模式下编辑区与预览区按滚动比例双向同步
  const syncScroll = (from: 'edit' | 'preview') => {
    if (view !== 'split') return
    const now = performance.now()
    if (now - lastScrollSync.current < 70) return
    lastScrollSync.current = now
    const src = from === 'edit' ? taRef.current : pvRef.current
    const dst = from === 'edit' ? pvRef.current : taRef.current
    if (!src || !dst) return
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

  const goToLine = (line: number) => {
    const ta = taRef.current
    if (!ta) return
    const pos = note.content.split('\n').slice(0, line).join('\n').length + (line ? 1 : 0)
    ta.focus()
    ta.setSelectionRange(pos, pos)
    ta.scrollTop = Math.max(0, line * 28 - 120)
    syncScroll('edit')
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
        <button className={`icon-btn ${note.pinned ? 'active' : ''}`} onClick={onTogglePin} title={note.pinned ? t('editor.unpin') : t('editor.pin')}><Icon name="bookmark" size={15} /></button>
        <button className="icon-btn" onClick={onToggleArchive} title={note.archived ? t('editor.unarchive') : t('editor.archive')}><Icon name="archive" size={15} /></button>
        <button className="icon-btn" onClick={() => onExport('md')} title={t('editor.export')}><Icon name="folder" size={15} /></button>
        {note.trashed ? (
          <>
            <Button size="xs" variant="outline" onClick={onRestore}>{t('editor.restore')}</Button>
            <Button size="xs" variant="destructive" onClick={onPurge}>{t('editor.purge')}</Button>
          </>
        ) : (
          <button className="icon-btn" onClick={onDelete} title={t('editor.trash')}><Icon name="trash" size={15} /></button>
        )}
      </div>

      <div className="toolbar">
        {tools.map((tool) => (
          <button key={tool.label} className="icon-btn" style={{ minWidth: 30, padding: '0 7px' }} onClick={() => applyTool(tool.before, tool.after)} title={t(tool.tip)}>{tool.label}</button>
        ))}
        <span style={{ flex: 1 }} />
        <button
          className={`icon-btn ${showOutline ? 'active' : ''}`}
          onClick={() => setOutlineOpen((v) => !v)}
          title={showOutline ? t('editor.hideOutline') : t('editor.showOutline')}
          aria-pressed={showOutline}
        >
          <Icon name="list-filter" size={15} />
        </button>
        {(['edit', 'split', 'preview'] as ViewMode[]).map((m) => (
          <button key={m} className={`icon-btn ${view === m ? 'active' : ''}`} onClick={() => setView(m)} title={t(`editor.mode.${m}` as TKey)}>
            {t(`editor.mode.${m}` as TKey)}
          </button>
        ))}
      </div>

      <div className="tag-row">
        <Icon name="tag" size={14} />
        {note.tags.map((tag) => (
          <span key={tag} className="tag-chip">#{tag}<button onClick={() => onRemoveTag(tag)} title={t('editor.removeTag')}>×</button></span>
        ))}
        <Input
          value={tagDraft}
          onChange={(e) => setTagDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter' && tagDraft.trim()) { onAddTag(tagDraft.trim().replace(/^#/, '')); setTagDraft('') }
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
            onScroll={() => syncScroll('edit')}
            placeholder={t('editor.placeholder')}
            spellCheck={false}
          />
        )}
        {view !== 'edit' && (
          <div
            ref={pvRef}
            className="md-preview"
            onScroll={() => syncScroll('preview')}
            dangerouslySetInnerHTML={{ __html: html }}
          />
        )}
        {showOutline && (
          <aside className="outline">
            <div className="outline-title">{t('editor.outline')}</div>
            {headings.map((h, i) => (
              <button key={i} className="outline-item" style={{ paddingLeft: 6 + (h.level - 1) * 10, fontWeight: h.level <= 2 ? 700 : 400 }} onClick={() => goToLine(h.line)}>{h.text}</button>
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
