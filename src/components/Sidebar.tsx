import { useState } from 'react'
import { Button } from '@/components/ui/button'
import { Icon } from '@/components/ui/icon'
import type { NoteCounts, NoteFilter, SyncStatus, Tag } from '@/lib/api'
import { syncErrorText, useI18n } from '@/lib/i18n'
import { isImeKeyEvent } from '@/lib/ime'

interface Props {
  filter: NoteFilter
  onFilter: (f: NoteFilter) => void
  tags: Tag[]
  counts: NoteCounts
  sync: SyncStatus
  autoSync: boolean
  syncing: boolean
  version: string
  /** 启动自查发现的可用更新；有就在版本号后面挂一个标记 */
  updateAvailable: boolean
  updateVersion: string
  onOpenUpdate: () => void
  collapsed: boolean
  onToggleCollapse: () => void
  onNew: () => void
  onSync: () => void
  onSettings: () => void
  onCreateTag: (name: string) => void
  onRenameTag: (from: string, to: string) => void
  onDeleteTag: (name: string) => void
}

const NAV: Array<{ key: 'notes' | 'pinned' | 'archived' | 'trash'; icon: string; labelKey: 'nav.all' | 'nav.pinned' | 'nav.archived' | 'nav.trash' }> = [
  { key: 'notes', icon: 'file-text', labelKey: 'nav.all' },
  { key: 'pinned', icon: 'bookmark', labelKey: 'nav.pinned' },
  { key: 'archived', icon: 'archive', labelKey: 'nav.archived' },
  { key: 'trash', icon: 'trash', labelKey: 'nav.trash' },
]

export function Sidebar({ filter, onFilter, tags, counts, sync, autoSync, syncing, version, updateAvailable, updateVersion, onOpenUpdate, collapsed, onToggleCollapse, onNew, onSync, onSettings, onCreateTag, onRenameTag, onDeleteTag }: Props) {
  const { t, locale } = useI18n()
  const [creating, setCreating] = useState(false)
  const [draft, setDraft] = useState('')
  const [editing, setEditing] = useState<string | null>(null)
  const [confirming, setConfirming] = useState<string | null>(null)
  // 标签管理态：平时标签行只显示名字和计数，干净；按下标题行的「管理」按钮后
  // 才常驻显示重命名/删除入口，同时让位隐藏计数（两边都要挤在行尾会打架）
  const [managing, setManaging] = useState(false)

  const isActive = (kind: NoteFilter['kind'], tag?: string) => {
    if (filter.kind !== kind) return false
    return kind === 'tag' ? (filter as { kind: 'tag'; tag: string }).tag === tag : true
  }

  const commitCreate = () => {
    const name = draft.trim().replace(/^#/, '')
    setCreating(false)
    setDraft('')
    if (name) onCreateTag(name)
  }

  const commitRename = (from: string) => {
    const name = draft.trim().replace(/^#/, '')
    setEditing(null)
    setDraft('')
    if (name && name !== from) onRenameTag(from, name)
  }

  const tagRow = (tag: Tag) => {
    if (editing === tag.name) {
      return (
        <input
          key={tag.name}
          className="tag-edit"
          autoFocus
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={() => commitRename(tag.name)}
          onKeyDown={(e) => {
            if (isImeKeyEvent(e)) return
            if (e.key === 'Enter') { e.preventDefault(); commitRename(tag.name) }
            else if (e.key === 'Escape') { setEditing(null); setDraft('') }
          }}
        />
      )
    }
    if (confirming === tag.name) {
      return (
        <div key={tag.name} className="tag-confirm">
          <span>{t('nav.tag.confirmDelete', { tag: tag.name })}</span>
          <button className="yes" onClick={() => { setConfirming(null); onDeleteTag(tag.name) }}>{t('nav.tag.delete')}</button>
          <button onClick={() => setConfirming(null)}>{t('nav.tag.cancel')}</button>
        </div>
      )
    }
    const active = isActive('tag', tag.name)
    return (
      <div
        key={tag.name}
        className={`nav-item tag-item ${active ? 'active' : ''} ${managing ? 'managing' : ''}`}
        role="button"
        tabIndex={0}
        onClick={() => onFilter({ kind: 'tag', tag: tag.name })}
        onKeyDown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); onFilter({ kind: 'tag', tag: tag.name }) } }}
        title={tag.name}
      >
        {tag.pinned ? <Icon name="star" size={14} /> : <span className="tag-dot" style={{ background: tag.color }} />}
        <span className="tag-label">{tag.name}</span>
        {!managing && <span className="count">{tag.count}</span>}
        <span className="tag-tools">
          <button
            title={t('nav.tag.rename')}
            aria-label={t('nav.tag.rename')}
            onClick={(e) => { e.stopPropagation(); setEditing(tag.name); setDraft(tag.name) }}
          >
            <Icon name="pencil" size={12} />
          </button>
          <button
            title={t('nav.tag.delete')}
            aria-label={t('nav.tag.delete')}
            onClick={(e) => { e.stopPropagation(); setConfirming(tag.name) }}
          >
            <Icon name="trash" size={12} />
          </button>
        </span>
      </div>
    )
  }

  const pinnedTags = tags.filter((x) => x.pinned)
  const otherTags = tags.filter((x) => !x.pinned)

  return (
    <aside className={`sidebar ${collapsed ? 'collapsed' : ''}`}>
      {/* 展开态整层：宽度由外层动画，内容保持 232px 固定宽，不跟着重排 */}
      <div className={`sidebar-layer sidebar-full ${collapsed ? '' : 'is-on'}`} inert={collapsed}>
        <div className="brand">
          <div className="brand-mark" title={version ? t('nav.version', { version }) : 'Crab'}>
            <img src="/icon.png" alt="Crab" />
          </div>
          <div>
            <div className="brand-name">Crab</div>
            <div className="brand-sub">{t('app.tagline')}</div>
          </div>
          <button className="icon-btn plain brand-collapse" onClick={onToggleCollapse} title={t('nav.collapse')}>
            <Icon name="panel-left-close" size={15} />
          </button>
        </div>

        <Button size="sm" onClick={onNew} className="w-full"><Icon name="pencil" size={15} /> {t('app.newNote')}</Button>

        <div className="nav-section">
          <div className="nav-title"><span>{t('nav.section.notes')}</span></div>
          {NAV.map((n) => (
            <button key={n.key} className={`nav-item ${isActive(n.key) ? 'active' : ''}`} onClick={() => onFilter({ kind: n.key })}>
              <Icon name={n.icon} size={16} />
              <span>{t(n.labelKey)}</span>
              <span className="count">{counts[n.key]}</span>
            </button>
          ))}
        </div>

        <div className="nav-section tag-section">
          <div className="nav-title">
            <span>{t('nav.section.tags')}</span>
            <div className="tag-actions">
              {/* 新建标签平时收着：管理态才露出 + 。
                  两个按钮天天摆在标题行，看着像常驻功能，其实新建是低频操作 */}
              {managing && (
                <button
                  className="tag-add"
                  onClick={() => { setCreating(true); setDraft(''); setEditing(null); setConfirming(null) }}
                  title={t('nav.tag.add')}
                  aria-label={t('nav.tag.add')}
                >
                  <Icon name="plus" size={12} />
                </button>
              )}
              <button
                className={`tag-add ${managing ? 'on' : ''}`}
                onClick={() => setManaging((v) => !v)}
                title={managing ? t('nav.tag.manageOff') : t('nav.tag.manage')}
                aria-label={managing ? t('nav.tag.manageOff') : t('nav.tag.manage')}
                aria-pressed={managing}
              >
                <Icon name="settings" size={12} />
              </button>
            </div>
          </div>
          {creating && (
            <input
              className="tag-edit"
              autoFocus
              value={draft}
              placeholder={t('nav.tag.placeholder')}
              onChange={(e) => setDraft(e.target.value)}
              onBlur={commitCreate}
              onKeyDown={(e) => {
                if (isImeKeyEvent(e)) return
                if (e.key === 'Enter') { e.preventDefault(); commitCreate() }
                else if (e.key === 'Escape') { setCreating(false); setDraft('') }
              }}
            />
          )}
          {pinnedTags.map(tagRow)}
          {pinnedTags.length > 0 && otherTags.length > 0 && <div style={{ height: 6 }} />}
          {otherTags.map(tagRow)}
          {tags.length === 0 && !creating && <div className="tag-empty">{t('nav.tag.empty')}</div>}
        </div>

        <div className="sync-card">
          {/* 标题行只说「配好了没有」：缺 git 时写「已连接」是假话，
              而 sync.error 那行已经把原因说清楚了（与设置页同一套文案） */}
          <div className="sync-title-row">
            <span><span className={`dot ${sync.error ? 'error' : ''}`} />{sync.configured ? t('nav.sync.configured') : t('nav.sync.unconfigured')}</span>
            <span className={`auto-sync-badge ${autoSync ? 'on' : 'off'}`}>{autoSync ? t('nav.sync.autoOn') : t('nav.sync.autoOff')}</span>
          </div>
          <div style={{ color: 'var(--ll-ink-muted)' }}>
            {sync.last_sync
              ? t('nav.sync.lastAt', { time: new Date(sync.last_sync).toLocaleString(locale, { hour: '2-digit', minute: '2-digit', month: 'numeric', day: 'numeric' }) })
              : t('nav.sync.linkHint')}
          </div>
          {sync.error && <div style={{ color: 'var(--ll-red)' }}>{syncErrorText(sync.error, t)}</div>}
          <div style={{ display: 'flex', gap: 6, marginTop: 8 }}>
            {/* 没配仓库或缺 git 时按了也是白按：同步必然失败，直接禁用并靠上面那行说明原因 */}
            <Button size="xs" variant="outline" onClick={onSync} disabled={syncing || !!sync.error}>
              <Icon name="rotate-cw" size={12} className={syncing ? 'spin' : undefined} /> {syncing ? t('nav.sync.running') : t('nav.sync.now')}
            </Button>
            <Button size="xs" variant="ghost" onClick={onSettings}><Icon name="settings" size={12} /> {t('nav.settings')}</Button>
          </div>
          {version && (
            <div className="sync-version">
              <span>{t('nav.version', { version })}</span>
              {updateAvailable && (
                <button className="version-badge" onClick={onOpenUpdate} title={t('update.available', { version: updateVersion })}>
                  {t('nav.version.hasUpdate')}
                </button>
              )}
            </div>
          )}
        </div>
      </div>

      {/* 收拢态整层：独立的窄轨，和展开态交叉淡入淡出 */}
      <div className={`sidebar-layer sidebar-rail ${collapsed ? 'is-on' : ''}`} inert={!collapsed}>
        <div className="brand">
          <div className="brand-mark" title={version ? t('nav.version', { version }) : 'Crab'}>
            <img src="/icon.png" alt="Crab" />
          </div>
        </div>
        <button className="icon-btn plain rail-toggle" onClick={onToggleCollapse} title={t('nav.expand')}>
          <Icon name="panel-left-open" size={15} />
        </button>
        <button className="icon-btn plain rail-toggle" onClick={onNew} title={t('app.newNote')}>
          <Icon name="pencil" size={16} />
        </button>
        <div className="rail-nav">
          {NAV.map((n) => (
            <button
              key={n.key}
              className={`icon-btn plain rail-toggle ${isActive(n.key) ? 'active' : ''}`}
              onClick={() => onFilter({ kind: n.key })}
              title={`${t(n.labelKey)} · ${counts[n.key]}`}
            >
              <Icon name={n.icon} size={16} />
            </button>
          ))}
        </div>
        <div style={{ flex: 1 }} />
        <div className="rail-foot">
          <button className="icon-btn plain rail-toggle" onClick={onSync} disabled={syncing} title={syncing ? t('nav.sync.running') : t('nav.sync.now')}>
            <Icon name="rotate-cw" size={15} className={syncing ? 'spin' : undefined} />
          </button>
          <button className="icon-btn plain rail-toggle" onClick={onSettings} title={t('nav.settings')}>
            <Icon name="settings" size={15} />
          </button>
        </div>
      </div>
    </aside>
  )
}
