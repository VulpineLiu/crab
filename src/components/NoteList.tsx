import { Input } from '@/components/ui/input'
import { Icon } from '@/components/ui/icon'
import type { Note, NoteFilter } from '@/lib/api'
import { useI18n } from '@/lib/i18n'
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

export function NoteList({ notes, filter, query, onQuery, selectedId, onSelect, onNew, dense, onToggleDense }: Props) {
  const { t } = useI18n()

  const timeAgo = (iso: string) => {
    const diff = Date.now() - new Date(iso).getTime()
    const mins = Math.floor(diff / 60000)
    if (mins < 1) return t('time.justNow')
    if (mins < 60) return t('time.minutes', { n: mins })
    const hours = Math.floor(mins / 60)
    if (hours < 24) return t('time.hours', { n: hours })
    const days = Math.floor(hours / 24)
    if (days < 7) return t('time.days', { n: days })
    return new Date(iso).toLocaleDateString(undefined, { month: 'numeric', day: 'numeric' })
  }

  const titles: Record<NoteFilter['kind'], string> = {
    notes: t('nav.all'),
    pinned: t('nav.pinned'),
    archived: t('nav.archived'),
    trash: t('nav.trash'),
    tag: t('nav.section.tags'),
  }

  const title = filter.kind === 'tag' ? `#${filter.tag}` : titles[filter.kind]
  return (
    <section className="note-list">
      <div className="list-head">
        <div className="list-title-row">
          <div>
            <div className="list-title">{query ? t('list.searchTitle') : title}</div>
            <div className="list-sub">{t('list.count', { n: notes.length })}</div>
          </div>
          <div className="list-actions">
            <button
              className={`icon-btn plain view-toggle ${dense ? 'on' : ''}`}
              onClick={onToggleDense}
              title={dense ? t('list.toDetailed') : t('list.toDense')}
              aria-label={dense ? t('list.toDetailed') : t('list.toDense')}
              aria-pressed={dense}
            >
              <Icon name={dense ? 'layout-dashboard' : 'list-filter'} size={15} />
            </button>
            <button className="icon-btn plain" onClick={onNew} title={t('app.newNote')}><Icon name="plus" size={15} /></button>
          </div>
        </div>
        <div style={{ marginTop: 10, position: 'relative' }}>
          <span style={{ position: 'absolute', left: 10, top: 9, color: 'var(--ll-ink-muted)' }}><Icon name="search" size={14} /></span>
          <Input
            value={query}
            onChange={(e) => onQuery(e.target.value)}
            placeholder={t('list.searchPlaceholder')}
            className="w-full pl-9"
            aria-label={t('list.searchPlaceholder')}
          />
        </div>
      </div>
      <div className={`list-scroll ${dense ? 'dense' : ''}`}>
        {notes.length === 0 && (
          <div className="empty-state" style={{ padding: '40px 10px' }}>
            <div>
              <div className="big">∅</div>
              <p>{query ? t('app.noResults') : t('app.emptyList')}</p>
            </div>
          </div>
        )}
        {notes.map((n) => dense ? (
          <button key={n.id} className={`note-card dense ${selectedId === n.id ? 'active' : ''}`} onClick={() => onSelect(n.id)} title={n.title}>
            <span className="dense-title">
              {n.pinned && <span className="dense-pin">✦</span>}
              {highlight(n.title || t('app.untitled'), query)}
            </span>
            <span className="dense-time">{timeAgo(n.updated_at)}</span>
          </button>
        ) : (
          <button key={n.id} className={`note-card ${selectedId === n.id ? 'active' : ''}`} onClick={() => onSelect(n.id)}>
            {n.pinned && <span className="pin-mark" title={t('editor.pin')}>✦</span>}
            <h3>{highlight(n.title, query)}</h3>
            <p>{highlight(plainText(n.content).slice(0, 110) || t('app.blankNote'), query)}</p>
            <div className="note-meta">
              <span>{timeAgo(n.updated_at)}</span>
              <span>·</span>
              <span>{t('list.words', { n: n.word_count })}</span>
              {n.tags.slice(0, 2).map((tag) => <span key={tag} className="note-tag">#{tag}</span>)}
            </div>
          </button>
        ))}
      </div>
    </section>
  )
}
