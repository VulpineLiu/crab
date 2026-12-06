import { useCallback, useEffect, useRef, useState } from 'react'
import { InkProvider } from '@/lib/ink/react'
import { Sidebar } from '@/components/Sidebar'
import { NoteList } from '@/components/NoteList'
import { Editor } from '@/components/Editor'
import { SettingsDialog } from '@/components/SettingsDialog'
import { commands, extractTags, type Heading, type Note, type NoteFilter, type Settings, type SyncStatus, type Tag } from '@/lib/api'

export default function App() {
  const [filter, setFilter] = useState<NoteFilter>({ kind: 'notes' })
  const [query, setQuery] = useState('')
  const [notes, setNotes] = useState<Note[]>([])
  const [allNotes, setAllNotes] = useState<Note[]>([])
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [note, setNote] = useState<Note | null>(null)
  const [headings, setHeadings] = useState<Heading[]>([])
  const [tags, setTags] = useState<Tag[]>([])
  const [settings, setSettings] = useState<Settings>({ theme: 'paper', density: 'comfortable', auto_sync: false, sync_interval: 15, repo_url: '', branch: 'main', git_user: '', git_token: '' })
  const [sync, setSync] = useState<SyncStatus>({ configured: false, repo: '', last_sync: null, pending: 0, error: null, running: false })
  const [collapsed, setCollapsed] = useState(false)
  const [dense, setDense] = useState<boolean>(() => {
    try { return localStorage.getItem('crab.listDense') === '1' } catch { return false }
  })
  const [settingsOpen, setSettingsOpen] = useState(false)
  const [toast, setToast] = useState('')
  const pending = useRef<Partial<Note>>({})
  const timer = useRef<number | null>(null)

  const notify = useCallback((msg: string) => {
    setToast(msg)
    window.setTimeout(() => setToast(''), 2600)
  }, [])

  const refreshNotes = useCallback(async () => {
    let list: Note[]
    if (query.trim()) list = await commands.searchNotes(query)
    else list = await commands.listNotes(filter)
    setNotes(list)
    setAllNotes(await commands.listNotes({ kind: 'notes' }))
    setSelectedId((cur) => (cur && list.some((n) => n.id === cur)) ? cur : list[0]?.id ?? null)
  }, [filter, query])

  useEffect(() => {
    void (async () => {
      const [t, s, y] = await Promise.all([commands.listTags(), commands.getSettings(), commands.syncStatus()])
      setTags(t); setSettings(s); setSync(y)
      await refreshNotes()
    })()
  }, [refreshNotes])

  useEffect(() => {
    if (!selectedId) { setNote(null); setHeadings([]); return }
    void (async () => {
      const n = await commands.getNote(selectedId)
      setNote(n)
      setHeadings(await commands.getOutline(selectedId))
    })()
  }, [selectedId])

  useEffect(() => {
    document.documentElement.dataset.theme = settings.theme
    document.documentElement.dataset.density = settings.density
  }, [settings.theme, settings.density])

  useEffect(() => {
    if (!settings.auto_sync) return
    const id = window.setInterval(() => { void doSync(false) }, Math.max(1, settings.sync_interval) * 60000)
    return () => window.clearInterval(id)
  }, [settings.auto_sync, settings.sync_interval, settings.repo_url])

  const onUpdate = (patch: Partial<Note>) => {
    if (!note) return
    setNote({ ...note, ...patch })
    Object.assign(pending.current, patch)
    if (timer.current) window.clearTimeout(timer.current)
    timer.current = window.setTimeout(async () => {
      const id = note.id
      const p = { ...pending.current }
      pending.current = {}
      const saved = await commands.updateNote(id, p)
      setNote((cur) => cur && cur.id === saved.id ? saved : cur)
      await refreshNotes()
      setHeadings(await commands.getOutline(id))
    }, 550)
  }

  const newNote = async () => {
    if (timer.current) { window.clearTimeout(timer.current); pending.current = {} }
    const n = await commands.createNote()
    setQuery('')
    setFilter({ kind: 'notes' })
    await refreshNotes()
    setSelectedId(n.id)
    notify('已创建新笔记')
  }

  const doSync = async (showToast = true) => {
    const s = await commands.syncNow()
    setSync(s)
    if (showToast) notify(s.error ? `同步失败：${s.error}` : '同步完成')
  }

  const saveSettings = async (patch: Partial<Settings>) => {
    const next = await commands.updateSettings(patch)
    setSettings(next)
    if (patch.repo_url !== undefined || patch.branch !== undefined || patch.git_user !== undefined || patch.git_token !== undefined) {
      const s = await commands.configureSync({ repo_url: next.repo_url, branch: next.branch })
      setSync(s)
    }
    notify('设置已保存')
  }

  const counts = {
    notes: allNotes.filter((n) => !n.archived && !n.trashed).length,
    pinned: allNotes.filter((n) => n.pinned && !n.archived && !n.trashed).length,
    archived: allNotes.filter((n) => n.archived && !n.trashed).length,
    trash: allNotes.filter((n) => n.trashed).length,
  }

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey)) return
      const k = e.key.toLowerCase()
      if (k === 'n') { e.preventDefault(); void newNote() }
      if (k === 'f') { e.preventDefault(); document.querySelector<HTMLInputElement>('input[aria-label="搜索笔记"]')?.focus() }
      if (k === 's') { e.preventDefault(); void doSync() }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [doSync])

  const toggleDense = () => {
    setDense((d) => {
      const next = !d
      try { localStorage.setItem('crab.listDense', next ? '1' : '0') } catch { /* 忽略隐私模式写入失败 */ }
      return next
    })
  }

  const applyTagChange = (nextContent: string) => onUpdate({ content: nextContent, tags: extractTags(nextContent) })

  return (
    <InkProvider density={settings.density} theme={settings.theme} textures>
      <div className="app-shell">
        <Sidebar
          filter={filter}
          onFilter={setFilter}
          tags={tags}
          counts={counts}
          sync={sync}
          collapsed={collapsed}
          onToggleCollapse={() => setCollapsed((c) => !c)}
          onNew={() => void newNote()}
          onSync={() => void doSync()}
          onSettings={() => setSettingsOpen(true)}
        />
        <NoteList
          notes={notes}
          filter={filter}
          query={query}
          onQuery={setQuery}
          selectedId={selectedId}
          onSelect={setSelectedId}
          onNew={() => void newNote()}
          dense={dense}
          onToggleDense={toggleDense}
        />
        <Editor
          note={note}
          headings={headings}
          onUpdate={onUpdate}
          onTogglePin={() => { void commands.togglePin(note!.id).then(() => refreshNotes()) }}
          onToggleArchive={() => { void commands.toggleArchive(note!.id).then(() => refreshNotes()) }}
          onDelete={() => { void commands.deleteNote(note!.id).then(() => { notify('已移入废纸篓'); return refreshNotes() }) }}
          onRestore={() => { void commands.restoreNote(note!.id).then(() => refreshNotes()) }}
          onPurge={() => { void commands.purgeNote(note!.id).then(() => { setSelectedId(null); return refreshNotes() }) }}
          onExport={(format) => { void commands.exportNote(note!.id, format).then(() => notify(`已导出 ${format.toUpperCase()}`)) }}
          onAddTag={(t) => { if (!note) return; applyTagChange(`${note.content.replace(/\s+$/, '')}\n\n#${t}`); notify(`已添加标签 #${t}`) }}
          onRemoveTag={(t) => { if (!note) return; applyTagChange(note.content.replace(new RegExp(`(^|\\s)#${t.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}(?=\\s|$)`, 'g'), '').trim()) }}
        />
      </div>
      <SettingsDialog
        open={settingsOpen}
        onOpenChange={setSettingsOpen}
        settings={settings}
        onSave={saveSettings}
        sync={sync}
        onSyncNow={() => void doSync()}
      />
      {toast && <div style={{ position: 'fixed', bottom: 22, left: '50%', transform: 'translateX(-50%)', padding: '9px 18px', background: 'var(--ll-ink)', color: 'var(--ll-paper)', borderRadius: '8px 14px 9px 13px', fontSize: 13, zIndex: 2000, boxShadow: '3px 3px 0 color-mix(in srgb, var(--ll-marker) 70%, transparent)' }}>{toast}</div>}
    </InkProvider>
  )
}
