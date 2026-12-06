import { Button } from '@/components/ui/button'
import { Icon } from '@/components/ui/icon'
import type { NoteFilter, SyncStatus, Tag } from '@/lib/api'
import { useI18n } from '@/lib/i18n'

interface Props {
  filter: NoteFilter
  onFilter: (f: NoteFilter) => void
  tags: Tag[]
  counts: { notes: number; pinned: number; archived: number; trash: number }
  sync: SyncStatus
  syncing: boolean
  collapsed: boolean
  onToggleCollapse: () => void
  onNew: () => void
  onSync: () => void
  onSettings: () => void
}

export function Sidebar({ filter, onFilter, tags, counts, sync, syncing, collapsed, onToggleCollapse, onNew, onSync, onSettings }: Props) {
  const { t, locale } = useI18n()

  const item = (key: string, label: string, icon: string, f: NoteFilter, count: number) => {
    const active = filter.kind === f.kind && (f.kind !== 'tag' || (filter.kind === 'tag' && filter.tag === f.tag))
    return (
      <button key={key} className={`nav-item ${active ? 'active' : ''}`} onClick={() => onFilter(f)} title={collapsed ? label : undefined}>
        <Icon name={icon} size={16} />
        <span className="hide-when-collapsed">{label}</span>
        <span className="count hide-when-collapsed">{count}</span>
      </button>
    )
  }

  const pinnedTags = tags.filter((t) => t.pinned)
  const otherTags = tags.filter((t) => !t.pinned)

  return (
    <aside className={`sidebar ${collapsed ? 'collapsed' : ''}`}>
      <div className="brand">
        <button
          type="button"
          className={`brand-mark ${collapsed ? 'as-button' : ''}`}
          onClick={collapsed ? onToggleCollapse : undefined}
          title={collapsed ? t('nav.expand') : 'Crab'}
        >
          <img src="/icon.png" alt="Crab" />
        </button>
        {!collapsed && (
          <>
            <div>
              <div className="brand-name">Crab</div>
              <div className="brand-sub">{t('app.tagline')}</div>
            </div>
            <button className="icon-btn plain" style={{ marginLeft: 'auto' }} onClick={onToggleCollapse} title={t('nav.collapse')}>
              <Icon name="panel-left-close" size={15} />
            </button>
          </>
        )}
      </div>

      {collapsed && (
        <button className="icon-btn plain rail-toggle" onClick={onToggleCollapse} title={t('nav.expand')}>
          <Icon name="panel-left-open" size={15} />
        </button>
      )}

      {collapsed ? (
        <button className="icon-btn plain rail-toggle" onClick={onNew} title={t('app.newNote')}><Icon name="plus" size={16} /></button>
      ) : (
        <Button size="sm" onClick={onNew} className="w-full"><Icon name="plus" size={15} /> {t('app.newNote')}</Button>
      )}

      <div className="nav-section">
        {!collapsed && <div className="nav-title">{t('nav.section.notes')}</div>}
        {item('notes', t('nav.all'), 'file-text', { kind: 'notes' }, counts.notes)}
        {item('pinned', t('nav.pinned'), 'bookmark', { kind: 'pinned' }, counts.pinned)}
        {item('archived', t('nav.archived'), 'archive', { kind: 'archived' }, counts.archived)}
        {item('trash', t('nav.trash'), 'trash', { kind: 'trash' }, counts.trash)}
      </div>

      {!collapsed && (
        <div className="nav-section" style={{ flex: 1, overflowY: 'auto' }}>
          <div className="nav-title">{t('nav.section.tags')}</div>
          {pinnedTags.map((tag) => item('tag-' + tag.name, tag.name, 'star', { kind: 'tag', tag: tag.name }, 0))}
          {pinnedTags.length > 0 && otherTags.length > 0 && <div style={{ height: 6 }} />}
          {otherTags.map((tag) => (
            <button key={tag.name} className={`nav-item ${filter.kind === 'tag' && filter.tag === tag.name ? 'active' : ''}`} onClick={() => onFilter({ kind: 'tag', tag: tag.name })}>
              <span className="tag-dot" style={{ background: tag.color }} />
              <span className="hide-when-collapsed">{tag.name}</span>
            </button>
          ))}
        </div>
      )}
      {collapsed && <div style={{ flex: 1 }} />}

      <div className="sync-card hide-when-collapsed">
        <div><span className={`dot ${sync.error ? 'error' : ''}`} />{sync.configured ? t('nav.sync.connected') : t('nav.sync.unconfigured')}</div>
        <div style={{ color: 'var(--ll-ink-muted)' }}>
          {sync.last_sync
            ? t('nav.sync.lastAt', { time: new Date(sync.last_sync).toLocaleString(locale, { hour: '2-digit', minute: '2-digit', month: 'numeric', day: 'numeric' }) })
            : t('nav.sync.linkHint')}
        </div>
        {sync.error && <div style={{ color: 'var(--ll-red)' }}>{sync.error}</div>}
        <div style={{ display: 'flex', gap: 6, marginTop: 8 }}>
          <Button size="xs" variant="outline" onClick={onSync} disabled={syncing}>
            <Icon name="rotate-cw" size={12} className={syncing ? 'spin' : undefined} /> {syncing ? t('nav.sync.running') : t('nav.sync.now')}
          </Button>
          <Button size="xs" variant="ghost" onClick={onSettings}><Icon name="settings" size={12} /> {t('nav.settings')}</Button>
        </div>
      </div>
      {collapsed && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
          <button className="icon-btn plain" onClick={onSync} disabled={syncing} title={syncing ? t('nav.sync.running') : t('nav.sync.now')}>
            <Icon name="rotate-cw" size={15} className={syncing ? 'spin' : undefined} />
          </button>
          <button className="icon-btn plain" onClick={onSettings} title={t('nav.settings')}><Icon name="settings" size={15} /></button>
        </div>
      )}
    </aside>
  )
}
