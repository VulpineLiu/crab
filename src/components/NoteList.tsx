import { Input } from '@/components/ui/input'
import { Icon } from '@/components/ui/icon'
import type { Note, NoteFilter } from '@/lib/api'
import { plainText } from '@/lib/markdown'

interface Props {
  notes: Note[]
  filter: NoteFilter
  query: string
  onQuery: (q: string) => void
  selectedId: string | null
  onSelect: (id: string) => void
  onNew: () => void
  dense: boolean
  onToggleDense: () => void
}

function highlight(text: string, query: string) {
  if (!query.trim()) return text
  const q = query.trim().replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
  const parts = text.split(new RegExp(`(${q})`, 'ig'))
  return parts.map((p, i) => p.toLowerCase() === query.trim().toLowerCase() ? <mark key={i}>{p}</mark> : <span key={i}>{p}</span>)
}

function timeAgo(iso: string) {
  const diff = Date.now() - new Date(iso).getTime()
  const mins = Math.floor(diff / 60000)
  if (mins < 1) return '刚刚'
  if (mins < 60) return `${mins} 分钟前`
  const hours = Math.floor(mins / 60)
  if (hours < 24) return `${hours} 小时前`
  const days = Math.floor(hours / 24)
  if (days < 7) return `${days} 天前`
  return new Date(iso).toLocaleDateString('zh-CN', { month: 'numeric', day: 'numeric' })
}

const titles: Record<NoteFilter['kind'], string> = {
  notes: '全部笔记',
  pinned: '置顶笔记',
  archived: '归档',
  trash: '废纸篓',
  tag: '标签',
}

export function NoteList({ notes, filter, query, onQuery, selectedId, onSelect, onNew, dense, onToggleDense }: Props) {
  const title = filter.kind === 'tag' ? `#${filter.tag}` : titles[filter.kind]
  return (
    <section className="note-list">
      <div className="list-head">
        <div className="list-title-row">
          <div>
            <div className="list-title">{query ? '搜索结果' : title}</div>
            <div className="list-sub">{notes.length} 篇笔记</div>
          </div>
          <div className="list-actions">
            <button
              className={`icon-btn plain view-toggle ${dense ? 'on' : ''}`}
              onClick={onToggleDense}
              title={dense ? '切换到详细视图' : '切换到简要视图'}
              aria-label={dense ? '切换到详细视图' : '切换到简要视图'}
              aria-pressed={dense}
            >
              <Icon name={dense ? 'layout-dashboard' : 'list-filter'} size={15} />
            </button>
            <button className="icon-btn plain" onClick={onNew} title="新建笔记"><Icon name="plus" size={15} /></button>
          </div>
        </div>
        <div style={{ marginTop: 10, position: 'relative' }}>
          <span style={{ position: 'absolute', left: 10, top: 9, color: 'var(--ll-ink-muted)' }}><Icon name="search" size={14} /></span>
          <Input
            value={query}
            onChange={(e) => onQuery(e.target.value)}
            placeholder="搜索笔记、标签…"
            className="w-full pl-9"
            aria-label="搜索笔记"
          />
        </div>
      </div>
      <div className={`list-scroll ${dense ? 'dense' : ''}`}>
        {notes.length === 0 && (
          <div className="empty-state" style={{ padding: '40px 10px' }}>
            <div>
              <div className="big">∅</div>
              <p>{query ? '没有找到匹配的笔记' : '这里还空着'}</p>
            </div>
          </div>
        )}
        {notes.map((n) => dense ? (
          <button key={n.id} className={`note-card dense ${selectedId === n.id ? 'active' : ''}`} onClick={() => onSelect(n.id)} title={n.title}>
            <span className="dense-title">
              {n.pinned && <span className="dense-pin">✦</span>}
              {highlight(n.title || '空白笔记', query)}
            </span>
            <span className="dense-time">{timeAgo(n.updated_at)}</span>
          </button>
        ) : (
          <button key={n.id} className={`note-card ${selectedId === n.id ? 'active' : ''}`} onClick={() => onSelect(n.id)}>
            {n.pinned && <span className="pin-mark" title="置顶">✦</span>}
            <h3>{highlight(n.title, query)}</h3>
            <p>{highlight(plainText(n.content).slice(0, 110) || '空白笔记', query)}</p>
            <div className="note-meta">
              <span>{timeAgo(n.updated_at)}</span>
              <span>·</span>
              <span>{n.word_count} 字</span>
              {n.tags.slice(0, 2).map((t) => <span key={t} className="note-tag">#{t}</span>)}
            </div>
          </button>
        ))}
      </div>
    </section>
  )
}
