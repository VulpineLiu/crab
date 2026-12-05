import { Button } from '@/components/ui/button'
import { Icon } from '@/components/ui/icon'
import type { NoteFilter, SyncStatus, Tag } from '@/lib/api'

interface Props {
  filter: NoteFilter
  onFilter: (f: NoteFilter) => void
  tags: Tag[]
  counts: { notes: number; pinned: number; archived: number; trash: number }
  sync: SyncStatus
  collapsed: boolean
  onToggleCollapse: () => void
  onNew: () => void
  onSync: () => void
  onSettings: () => void
}

export function Sidebar({ filter, onFilter, tags, counts, sync, collapsed, onToggleCollapse, onNew, onSync, onSettings }: Props) {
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
          title={collapsed ? '展开侧栏' : 'Crab'}
        >
          <img src="/icon.png" alt="Crab" />
        </button>
        {!collapsed && (
          <>
            <div>
              <div className="brand-name">Crab</div>
              <div className="brand-sub">纸上的想法，不会丢</div>
            </div>
            <button className="icon-btn plain" style={{ marginLeft: 'auto' }} onClick={onToggleCollapse} title="收起侧栏">
              <Icon name="panel-left-close" size={15} />
            </button>
          </>
        )}
      </div>

      {collapsed && (
        <button className="icon-btn plain rail-toggle" onClick={onToggleCollapse} title="展开侧栏">
          <Icon name="panel-left-open" size={15} />
        </button>
      )}

      {collapsed ? (
        <button className="icon-btn plain rail-toggle" onClick={onNew} title="新建笔记"><Icon name="plus" size={16} /></button>
      ) : (
        <Button size="sm" onClick={onNew} className="w-full"><Icon name="plus" size={15} /> 新建笔记</Button>
      )}

      <div className="nav-section">
        {!collapsed && <div className="nav-title">笔记</div>}
        {item('notes', '全部笔记', 'file-text', { kind: 'notes' }, counts.notes)}
        {item('pinned', '置顶', 'bookmark', { kind: 'pinned' }, counts.pinned)}
        {item('archived', '归档', 'archive', { kind: 'archived' }, counts.archived)}
        {item('trash', '废纸篓', 'trash', { kind: 'trash' }, counts.trash)}
      </div>

      {!collapsed && (
        <div className="nav-section" style={{ flex: 1, overflowY: 'auto' }}>
          <div className="nav-title">标签</div>
          {pinnedTags.map((t) => item('tag-' + t.name, t.name, 'star', { kind: 'tag', tag: t.name }, 0))}
          {pinnedTags.length > 0 && otherTags.length > 0 && <div style={{ height: 6 }} />}
          {otherTags.map((t) => (
            <button key={t.name} className={`nav-item ${filter.kind === 'tag' && filter.tag === t.name ? 'active' : ''}`} onClick={() => onFilter({ kind: 'tag', tag: t.name })}>
              <span className="tag-dot" style={{ background: t.color }} />
              <span className="hide-when-collapsed">{t.name}</span>
            </button>
          ))}
        </div>
      )}
      {collapsed && <div style={{ flex: 1 }} />}

      <div className="sync-card hide-when-collapsed">
        <div><span className={`dot ${sync.error ? 'error' : ''}`} />{sync.configured ? 'Git 同步已连接' : '尚未配置同步'}</div>
        <div style={{ color: 'var(--ll-ink-muted)' }}>{sync.last_sync ? `上次同步 ${new Date(sync.last_sync).toLocaleString('zh-CN', { hour: '2-digit', minute: '2-digit', month: 'numeric', day: 'numeric' })}` : '链接你的 Git 仓库'}</div>
        {sync.error && <div style={{ color: 'var(--ll-red)' }}>{sync.error}</div>}
        <div style={{ display: 'flex', gap: 6, marginTop: 8 }}>
          <Button size="xs" variant="outline" onClick={onSync} disabled={sync.running}><Icon name="rotate-cw" size={12} /> {sync.running ? '同步中' : '同步'}</Button>
          <Button size="xs" variant="ghost" onClick={onSettings}><Icon name="settings" size={12} /> 设置</Button>
        </div>
      </div>
      {collapsed && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
          <button className="icon-btn plain" onClick={onSync} title="立即同步"><Icon name="rotate-cw" size={15} /></button>
          <button className="icon-btn plain" onClick={onSettings} title="设置"><Icon name="settings" size={15} /></button>
        </div>
      )}
    </aside>
  )
}
