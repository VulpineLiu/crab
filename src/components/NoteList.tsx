import { Input } from '@/components/ui/input'
import { Icon } from '@/components/ui/icon'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import type { Note, NoteFilter, UpdateInfo } from '@/lib/api'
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
  /** 启动时自动检查到的新版本；为 null 就不占位置 */
  update: UpdateInfo | null
  onOpenUpdate: () => void
  onDismissUpdate: () => void
  /** 把当前分类下的笔记（含图片）打包成 zip 导出 */
  onExportCategory: () => void
  /** 从磁盘选 Markdown 导入 */
  onImportMarkdown: () => void
  /** 导入/导出正在跑，菜单项先禁用，避免重复点 */
  busy: boolean
}

function highlight(text: string, query: string) {
  if (!query.trim()) return text
  const q = query.trim().replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
  const parts = text.split(new RegExp(`(${q})`, 'ig'))
  return parts.map((p, i) => p.toLowerCase() === query.trim().toLowerCase() ? <mark key={i}>{p}</mark> : <span key={i}>{p}</span>)
}

export function NoteList({ notes, filter, query, onQuery, selectedId, onSelect, onNew, dense, onToggleDense, update, onOpenUpdate, onDismissUpdate, onExportCategory, onImportMarkdown, busy }: Props) {
  const { t } = useI18n()

  // 提示条只放一行：更新说明可能很长，详情留给设置里的排版块。
  // 标题行（## 本次更新）只表示结构，摘要要取第一条真正的内容
  const updateHint = (() => {
    for (const line of (update?.notes || '').replace(/\r\n?/g, '\n').split('\n')) {
      const text = line.trim()
      if (!text || /^#{1,6}\s+/.test(text)) continue
      return text.replace(/^[-*+·•]\s+/, '').replace(/^\d+[.)]\s+/, '').replace(/[*`]/g, '')
    }
    return t('update.sub')
  })()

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
          </div>
          <div className="list-actions">
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <button
                  className="icon-btn plain"
                  title={t('list.menu')}
                  aria-label={t('list.menu')}
                  disabled={busy}
                >
                  <Icon name="ellipsis" size={15} />
                </button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end" className="min-w-56">
                <DropdownMenuLabel>{title}</DropdownMenuLabel>
                <DropdownMenuSeparator />
                <DropdownMenuItem disabled={busy} onSelect={onExportCategory}>
                  <Icon name="archive" size={15} />
                  <span className="flex-1">
                    {busy ? t('list.busy') : t('list.exportZip')}
                    <span className="menu-hint">{t('list.exportZipHint')}</span>
                  </span>
                </DropdownMenuItem>
                <DropdownMenuItem disabled={busy} onSelect={onImportMarkdown}>
                  <Icon name="file-plus" size={15} />
                  <span className="flex-1">
                    {t('list.importMd')}
                    <span className="menu-hint">{t('list.importMdHint')}</span>
                  </span>
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
            <button
              className={`icon-btn plain view-toggle ${dense ? 'on' : ''}`}
              onClick={onToggleDense}
              title={dense ? t('list.toDetailed') : t('list.toDense')}
              aria-label={dense ? t('list.toDetailed') : t('list.toDense')}
              aria-pressed={dense}
            >
              <Icon name={dense ? 'layout-grid' : 'list'} size={15} />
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
      {update?.has_update && (
        <div className="update-banner" role="status">
          <span className="update-banner-mark">✦</span>
          <button className="update-banner-main" onClick={onOpenUpdate}>
            <span className="update-banner-title">{t('update.available', { version: update.latest })}</span>
            <span className="update-banner-sub">{updateHint}</span>
          </button>
          <button className="update-banner-cta" onClick={onOpenUpdate}>{t('update.view')}</button>
          <button className="update-banner-x" onClick={onDismissUpdate} title={t('update.dismiss')} aria-label={t('update.dismiss')}>×</button>
        </div>
      )}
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
