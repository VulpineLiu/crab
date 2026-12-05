import { useEffect, useMemo, useRef, useState } from 'react'
import { Button } from '@/components/ui/button'
import { Icon } from '@/components/ui/icon'
import { Input } from '@/components/ui/input'
import type { Heading, Note } from '@/lib/api'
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

const tools: Array<{ label: string; icon: string; before: string; after?: string; tip: string }> = [
  { label: 'H', icon: 'heading', before: '# ', tip: '标题' },
  { label: 'B', icon: 'bold', before: '**', after: '**', tip: '粗体' },
  { label: 'I', icon: 'italic', before: '*', after: '*', tip: '斜体' },
  { label: '☑', icon: 'check', before: '- [ ] ', tip: '待办' },
  { label: '•', icon: 'list', before: '- ', tip: '列表' },
  { label: '❝', icon: 'quote', before: '> ', tip: '引用' },
  { label: '</>', icon: 'code', before: '```\n', after: '\n```', tip: '代码块' },
  { label: '▦', icon: 'table', before: '| 列 1 | 列 2 |\n| --- | --- |\n| 内容 | 内容 |\n', tip: '表格' },
  { label: '↗', icon: 'link', before: '[', after: '](https://)', tip: '链接' },
]

export function Editor({ note, headings, onUpdate, onTogglePin, onToggleArchive, onDelete, onRestore, onPurge, onExport, onAddTag, onRemoveTag }: Props) {
  const [view, setView] = useState<ViewMode>('split')
  const [tagDraft, setTagDraft] = useState('')
  const taRef = useRef<HTMLTextAreaElement>(null)

  useEffect(() => { setView('split') }, [note?.id])

  const html = useMemo(() => renderMarkdown(note?.content || ''), [note?.content])
  if (!note) {
    return (
      <section className="editor-pane">
        <div className="empty-state">
          <div>
            <div className="big">Crab</div>
            <p>选择一篇笔记，或者新建一篇。</p>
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
  }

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
          placeholder="无标题笔记"
        />
        <button className={`icon-btn ${note.pinned ? 'active' : ''}`} onClick={onTogglePin} title={note.pinned ? '取消置顶' : '置顶'}><Icon name="bookmark" size={15} /></button>
        <button className="icon-btn" onClick={onToggleArchive} title={note.archived ? '取消归档' : '归档'}><Icon name="archive" size={15} /></button>
        <button className="icon-btn" onClick={() => onExport('md')} title="导出 Markdown"><Icon name="folder" size={15} /></button>
        {note.trashed ? (
          <>
            <Button size="xs" variant="outline" onClick={onRestore}>恢复</Button>
            <Button size="xs" variant="destructive" onClick={onPurge}>彻底删除</Button>
          </>
        ) : (
          <button className="icon-btn" onClick={onDelete} title="移入废纸篓"><Icon name="trash" size={15} /></button>
        )}
      </div>

      <div className="toolbar">
        {tools.map((t) => (
          <button key={t.label} className="icon-btn" style={{ minWidth: 30, padding: '0 7px' }} onClick={() => applyTool(t.before, t.after)} title={t.tip}>{t.label}</button>
        ))}
        <span style={{ flex: 1 }} />
        {(['edit', 'split', 'preview'] as ViewMode[]).map((m) => (
          <button key={m} className={`icon-btn ${view === m ? 'active' : ''}`} onClick={() => setView(m)} title={{ edit: '编辑', split: '分屏', preview: '预览' }[m]}>
            {m === 'edit' ? '编写' : m === 'split' ? '分屏' : '预览'}
          </button>
        ))}
      </div>

      <div className="tag-row">
        <Icon name="tag" size={14} />
        {note.tags.map((t) => (
          <span key={t} className="tag-chip">#{t}<button onClick={() => onRemoveTag(t)} title="移除标签">×</button></span>
        ))}
        <Input
          value={tagDraft}
          onChange={(e) => setTagDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter' && tagDraft.trim()) { onAddTag(tagDraft.trim().replace(/^#/, '')); setTagDraft('') }
          }}
          placeholder="添加标签…"
          className="w-28 h-7 text-xs"
          aria-label="添加标签"
        />
      </div>

      <div className="editor-body">
        {view !== 'preview' && (
          <textarea
            ref={taRef}
            className="md-textarea"
            value={note.content}
            onChange={(e) => onUpdate({ content: e.target.value })}
            placeholder="在这里写下想法…支持 Markdown"
            spellCheck={false}
          />
        )}
        {view !== 'edit' && <div className="md-preview" dangerouslySetInnerHTML={{ __html: html }} />}
        {view === 'split' && headings.length > 0 && (
          <aside className="outline">
            <div className="outline-title">大纲</div>
            {headings.map((h, i) => (
              <button key={i} className="outline-item" style={{ paddingLeft: 6 + (h.level - 1) * 10, fontWeight: h.level <= 2 ? 700 : 400 }} onClick={() => goToLine(h.line)}>{h.text}</button>
            ))}
          </aside>
        )}
      </div>

      <div className="status-bar">
        <span>{note.word_count} 字</span>
        <span>{note.content.split('\n').length} 行</span>
        <span>更新于 {new Date(note.updated_at).toLocaleString('zh-CN')}</span>
        <span style={{ marginLeft: 'auto' }}>ID {note.id.slice(0, 8)}</span>
      </div>
    </section>
  )
}
