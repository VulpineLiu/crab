import { useCallback, useEffect, useRef, useState } from 'react'
import { InkProvider } from '@/lib/ink/react'
import { Sidebar } from '@/components/Sidebar'
import { NoteList } from '@/components/NoteList'
import { Editor } from '@/components/Editor'
import { SettingsDialog } from '@/components/SettingsDialog'
import { I18nProvider, syncErrorText, useI18n, type Lang } from '@/lib/i18n'
import { setAssetRoot } from '@/lib/assets'
import { commands, type Heading, type Note, type NoteCounts, type NoteFilter, type Settings, type SyncStatus, type Tag, type UpdateInfo } from '@/lib/api'
import { extractTags, mergeTags, stripTag } from '@/lib/tags'

const defaultSettings: Settings = {
  theme: 'paper',
  density: 'comfortable',
  auto_sync: false,
  sync_interval: 15,
  repo_url: '',
  branch: 'main',
  git_user: '',
  git_token: '',
  language: 'zh',
}

function Workspace({ onLanguageChange }: { onLanguageChange: (lang: Lang) => void }) {
  const { t } = useI18n()
  const [filter, setFilter] = useState<NoteFilter>({ kind: 'notes' })
  const [query, setQuery] = useState('')
  const [notes, setNotes] = useState<Note[]>([])
  const [counts, setCounts] = useState<NoteCounts>({ notes: 0, pinned: 0, archived: 0, trash: 0 })
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [note, setNote] = useState<Note | null>(null)
  const [headings, setHeadings] = useState<Heading[]>([])
  const [tags, setTags] = useState<Tag[]>([])
  const [settings, setSettings] = useState<Settings>(defaultSettings)
  const [sync, setSync] = useState<SyncStatus>({ configured: false, repo: '', last_sync: null, pending: 0, error: null, running: false })
  const [syncing, setSyncing] = useState(false)
  const [collapsed, setCollapsed] = useState(false)
  const [dense, setDense] = useState<boolean>(() => {
    try { return localStorage.getItem('crab.listDense') === '1' } catch { return false }
  })
  const [settingsOpen, setSettingsOpen] = useState(false)
  const [version, setVersion] = useState('')
  // 启动自查的结果：有更新就在首页面板挂一条提示，关掉后本次运行不再打扰
  const [update, setUpdate] = useState<UpdateInfo | null>(null)
  const [checkingUpdate, setCheckingUpdate] = useState(false)
  const [updateDismissed, setUpdateDismissed] = useState(false)
  const [toast, setToast] = useState('')
  // 导入/导出要读写磁盘，跑完之前把菜单锁住，免得连点两下打出两个 zip
  const [fileBusy, setFileBusy] = useState(false)
  const pending = useRef<Partial<Note>>({})
  const timer = useRef<number | null>(null)
  const syncingRef = useRef(false)
  const loadedId = useRef<string | null>(null)

  const notify = useCallback((msg: string) => {
    setToast(msg)
    window.setTimeout(() => setToast(''), 2600)
  }, [])

  /** silent = 启动自查：失败不出声，没网或 release 分支还没建都很常见 */
  const checkUpdate = useCallback(async (silent = false) => {
    setCheckingUpdate(true)
    try {
      setUpdate(await commands.checkUpdate())
      return ''
    } catch (e) {
      return silent ? '' : String(e)
    } finally {
      setCheckingUpdate(false)
    }
  }, [])

  useEffect(() => {
    // 等首屏画完再查，别和首屏的数据库读取、Git 拉取抢时间
    const id = window.setTimeout(() => { void checkUpdate(true) }, 1500)
    return () => window.clearTimeout(id)
  }, [checkUpdate])

  const refreshNotes = useCallback(async () => {
    let list: Note[]
    if (query.trim()) list = await commands.searchNotes(query)
    else list = await commands.listNotes(filter)
    setNotes(list)
    // 计数单独问后端：列表查询各自带过滤条件，拿它反推会把归档/废纸篓算成 0
    setCounts(await commands.noteCounts())
    setSelectedId((cur) => (cur && list.some((n) => n.id === cur)) ? cur : list[0]?.id ?? null)
  }, [filter, query])

  useEffect(() => {
    void commands.appVersion().then(setVersion).catch(() => setVersion(''))
  }, [])

  useEffect(() => {
    void (async () => {
      const [tagList, loaded, status] = await Promise.all([commands.listTags(), commands.getSettings(), commands.syncStatus()])
      setTags(tagList)
      setSettings(loaded)
      setSync(status)
      try { setAssetRoot(await commands.assetsRoot()) } catch { /* 浏览器预览没有本地资源目录 */ }
      await refreshNotes()
    })()
  }, [refreshNotes])

  useEffect(() => {
    onLanguageChange(settings.language === 'en' ? 'en' : 'zh')
  }, [settings.language, onLanguageChange])

  useEffect(() => {
    // 切笔记前把上一篇还没落盘的改动先写掉，避免补丁串到下一篇
    const prevId = loadedId.current
    if (prevId && prevId !== selectedId && Object.keys(pending.current).length) {
      const p = { ...pending.current }
      pending.current = {}
      if (timer.current) { window.clearTimeout(timer.current); timer.current = null }
      void commands.updateNote(prevId, p)
    }
    loadedId.current = selectedId
    if (!selectedId) { setNote(null); setHeadings([]); return }
    void (async () => {
      const loaded = await commands.getNote(selectedId)
      setNote(loaded)
      setHeadings(await commands.getOutline(selectedId))
    })()
  }, [selectedId])

  useEffect(() => {
    document.documentElement.dataset.theme = settings.theme
    document.documentElement.dataset.density = settings.density
    document.documentElement.lang = settings.language === 'en' ? 'en' : 'zh-CN'
    // 原生标题栏与窗口底色是系统画的，CSS 管不到，得单独告诉窗口
    void commands.setWindowChrome(settings.theme)
  }, [settings.theme, settings.density, settings.language])

  // 同步之后刷新正在看的笔记。只依赖选中项的 id：编辑正文会让 note 变，
  // 若把它列进依赖，doSync 每次按键都换身份，自动同步的定时器会被一直重置。
  const noteId = note?.id ?? null
  const reloadCurrentNote = useCallback(async () => {
    if (!noteId || Object.keys(pending.current).length) return
    const fresh = await commands.getNote(noteId)
    setNote((cur) => (cur && cur.id === noteId ? fresh : cur))
    if (fresh) setHeadings(await commands.getOutline(noteId))
  }, [noteId])

  const doSync = useCallback(async (showToast = true) => {
    if (syncingRef.current) return
    syncingRef.current = true
    setSyncing(true)
    try {
      const result = await commands.syncNow()
      setSync(result)
      // 同步会把远端的笔记写进本地权威库，还可能顺手纠正分支名的大小写，
      // 列表、标签、设置都要重新问一遍，否则界面上看到的还是同步前的旧数据
      await Promise.all([refreshNotes(), reloadCurrentNote()])
      setTags(await commands.listTags())
      setSettings(await commands.getSettings())
      if (showToast) notify(result.error ? t('toast.syncFailed', { error: syncErrorText(result.error, t) }) : t('toast.synced'))
    } catch (e) {
      if (showToast) notify(t('toast.syncFailed', { error: String(e) }))
    } finally {
      syncingRef.current = false
      setSyncing(false)
    }
  }, [notify, t, refreshNotes, reloadCurrentNote])

  useEffect(() => {
    if (!settings.auto_sync) return
    const id = window.setInterval(() => { void doSync(false) }, Math.max(1, settings.sync_interval) * 60000)
    return () => window.clearInterval(id)
  }, [settings.auto_sync, settings.sync_interval, settings.repo_url, doSync])

  const onUpdate = (patch: Partial<Note>) => {
    if (!note) return
    setNote((prev) => {
      if (!prev) return prev
      const next = { ...prev, ...patch }
      // 改正文时立刻把正文里新出现的 #标签 并进标签栏，不等后端返回，
      // 否则要等一次保存往返，标签看起来「不更新」
      if (patch.content !== undefined && patch.tags === undefined) {
        next.tags = mergeTags(prev.tags, extractTags(patch.content))
      }
      return next
    })
    Object.assign(pending.current, patch)
    if (timer.current) window.clearTimeout(timer.current)
    timer.current = window.setTimeout(async () => {
      const id = note.id
      const p = { ...pending.current }
      pending.current = {}
      const saved = await commands.updateNote(id, p)
      // 保存期间用户可能又输入了内容，服务端返回的是旧快照：
      // 直接整体覆盖会把正文回退、光标跳到末尾，所以只在内容一致时才替换
      setNote((cur) => {
        if (!cur || cur.id !== saved.id) return cur
        if (cur.content !== saved.content) {
          return { ...cur, updated_at: saved.updated_at, word_count: saved.word_count }
        }
        return saved
      })
      await refreshNotes()
      setTags(await commands.listTags())
      setHeadings(await commands.getOutline(id))
    }, 550)
  }

  const newNote = async () => {
    if (timer.current) { window.clearTimeout(timer.current); pending.current = {} }
    const created = await commands.createNote()
    setQuery('')
    setFilter({ kind: 'notes' })
    await refreshNotes()
    setSelectedId(created.id)
    notify(t('toast.created'))
  }

  const saveSettings = async (patch: Partial<Settings>) => {
    const next = await commands.updateSettings(patch)
    setSettings(next)
    if (patch.repo_url !== undefined || patch.branch !== undefined || patch.git_user !== undefined || patch.git_token !== undefined) {
      const status = await commands.configureSync({ repo_url: next.repo_url, branch: next.branch })
      setSync(status)
    }
    notify(t('toast.settingsSaved'))
  }

  /** 当前分类的名字，用作导出文件名 */
  const categoryLabel = () => {
    if (filter.kind === 'tag') return `#${filter.tag || ''}`
    const titles: Record<NoteFilter['kind'], string> = {
      notes: t('nav.all'), pinned: t('nav.pinned'), archived: t('nav.archived'),
      trash: t('nav.trash'), tag: t('nav.section.tags'),
    }
    return titles[filter.kind]
  }

  const exportCategory = async () => {
    setFileBusy(true)
    try {
      const path = await commands.exportCategory(filter, categoryLabel())
      await refreshNotes()
      notify(t('toast.exportedZip', { n: notes.length }))
      // 打开所在目录并选中 zip，省得用户自己去 Documents 里翻
      if (path) void commands.revealPath(path)
    } catch (e) {
      notify(t('toast.exportFailed', { error: String(e) }))
    } finally { setFileBusy(false) }
  }

  const importMarkdown = async () => {
    setFileBusy(true)
    try {
      const report = await commands.importMarkdown()
      if (report.imported) {
        await refreshNotes()
        setTags(await commands.listTags())
        notify(t('toast.imported', { n: report.imported }))
      }
      if (report.failed.length) notify(t('toast.importFailed', { n: report.failed.length, error: report.failed[0] }))
    } catch (e) {
      notify(t('toast.importError', { error: String(e) }))
    } finally { setFileBusy(false) }
  }

  const createTag = async (name: string) => {
    const clean = name.replace(/^#/, '').trim()
    if (!clean) return
    try {
      await commands.createTag(clean)
      setTags(await commands.listTags())
      notify(t('toast.tagCreated', { tag: clean }))
    } catch (e) {
      notify(t('toast.tagFailed', { error: String(e) }))
    }
  }

  const renameTag = async (from: string, to: string) => {
    const clean = to.replace(/^#/, '').trim()
    if (!clean || clean === from) return
    try {
      await commands.updateTag(from, { name: clean })
      setTags(await commands.listTags())
      setFilter((f) => (f.kind === 'tag' && f.tag === from ? { kind: 'tag', tag: clean } : f))
      await refreshNotes()
      await reloadCurrentNote()
      notify(t('toast.tagRenamed', { tag: clean }))
    } catch (e) {
      notify(t('toast.tagFailed', { error: String(e) }))
    }
  }

  const deleteTag = async (name: string) => {
    try {
      await commands.deleteTag(name)
      setTags(await commands.listTags())
      setFilter((f) => (f.kind === 'tag' && f.tag === name ? { kind: 'notes' } : f))
      await refreshNotes()
      await reloadCurrentNote()
      notify(t('toast.tagDeleted', { tag: name }))
    } catch (e) {
      notify(t('toast.tagFailed', { error: String(e) }))
    }
  }

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey)) return
      const k = e.key.toLowerCase()
      if (k === 'n') { e.preventDefault(); void newNote() }
      if (k === 'f') { e.preventDefault(); document.querySelector<HTMLInputElement>('input[aria-label]')?.focus() }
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

  return (
    <InkProvider density={settings.density} theme={settings.theme} textures>
      <div className="app-shell">
        <Sidebar
          filter={filter}
          onFilter={setFilter}
          tags={tags}
          counts={counts}
          sync={sync}
          autoSync={settings.auto_sync}
          syncing={syncing}
          version={version}
          updateAvailable={!!update?.has_update}
          updateVersion={update?.latest ?? ''}
          onOpenUpdate={() => { setUpdateDismissed(false); setSettingsOpen(true) }}
          collapsed={collapsed}
          onToggleCollapse={() => setCollapsed((c) => !c)}
          onNew={() => void newNote()}
          onSync={() => void doSync()}
          onSettings={() => setSettingsOpen(true)}
          onCreateTag={(name) => void createTag(name)}
          onRenameTag={(from, to) => void renameTag(from, to)}
          onDeleteTag={(name) => void deleteTag(name)}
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
          update={update?.has_update && !updateDismissed ? update : null}
          onOpenUpdate={() => { setUpdateDismissed(false); setSettingsOpen(true) }}
          onDismissUpdate={() => setUpdateDismissed(true)}
          onExportCategory={() => void exportCategory()}
          onImportMarkdown={() => void importMarkdown()}
          busy={fileBusy}
        />
        <Editor
          note={note}
          headings={headings}
          onUpdate={onUpdate}
          onTogglePin={() => { void commands.togglePin(note!.id).then(() => refreshNotes()) }}
          onToggleArchive={() => { void commands.toggleArchive(note!.id).then(() => refreshNotes()) }}
          onDelete={() => { void commands.deleteNote(note!.id).then(() => { notify(t('toast.trashed')); return refreshNotes() }) }}
          onRestore={() => { void commands.restoreNote(note!.id).then(() => refreshNotes()) }}
          onPurge={() => { void commands.purgeNote(note!.id).then(() => { notify(t('toast.purged')); setSelectedId(null); return refreshNotes() }) }}
          onExport={(format) => {
            void commands.exportNote(note!.id, format).then((path) => {
              notify(t('toast.exported', { format: format.toUpperCase() }))
              // 导出后直接把文件夹打开并选中文件，省得用户自己去找
              if (typeof path === 'string' && path) void commands.revealPath(path)
            })
          }}
          onAddTag={(tag) => {
            if (!note) return
            const clean = tag.replace(/^#/, '').trim()
            const existing = mergeTags(note.tags, extractTags(note.content))
            if (!clean || existing.includes(clean)) return
            onUpdate({ tags: [...existing, clean] })
            notify(t('toast.tagAdded', { tag: clean }))
          }}
          onRemoveTag={(tag) => {
            if (!note) return
            const nextTags = note.tags.filter((x) => x !== tag)
            // 正文里如果手打过 #tag，一并清掉，否则下次编辑正文会被重新推导回来
            const stripped = stripTag(note.content, tag)
            if (stripped.removed) {
              onUpdate({ tags: nextTags, content: stripped.content })
            } else {
              onUpdate({ tags: nextTags })
            }
          }}
          onNotify={notify}
        />
      </div>
      <SettingsDialog
        open={settingsOpen}
        onOpenChange={setSettingsOpen}
        settings={settings}
        version={version}
        onSave={saveSettings}
        sync={sync}
        syncing={syncing}
        onSyncNow={() => void doSync()}
        update={update}
        checking={checkingUpdate}
        onCheckUpdate={() => checkUpdate(false)}
      />
      {toast && <div style={{ position: 'fixed', bottom: 22, left: '50%', transform: 'translateX(-50%)', padding: '9px 18px', background: 'var(--ll-ink)', color: 'var(--ll-paper)', borderRadius: '8px 14px 9px 13px', fontSize: 13, zIndex: 2000, boxShadow: '3px 3px 0 color-mix(in srgb, var(--ll-marker) 70%, transparent)' }}>{toast}</div>}
    </InkProvider>
  )
}

export default function App() {
  const [lang, setLang] = useState<Lang>('zh')
  return (
    <I18nProvider lang={lang}>
      <Workspace onLanguageChange={setLang} />
    </I18nProvider>
  )
}
