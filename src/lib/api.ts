import { invoke as tauriInvoke } from '@tauri-apps/api/core'
import { extractTags, mergeTags } from '@/lib/tags'
import { version as APP_VERSION } from '../../package.json'

export interface Note {
  id: string
  title: string
  content: string
  tags: string[]
  pinned: boolean
  archived: boolean
  trashed: boolean
  created_at: string
  updated_at: string
  device_id: string
  word_count: number
}

export interface Tag {
  name: string
  icon: string
  pinned: boolean
  color: string
  /** 该标签下的可见笔记数，由后端统计；0 或缺失时侧栏不显示 */
  count?: number
}

export interface Heading {
  level: number
  text: string
  line: number
}

/** 侧边栏四个入口的计数（由后端直接统计，前端不再从列表结果反推） */
/** 导入结果：成功几篇、失败的是哪些文件（失败原因要能让用户自己查） */
export interface ImportReport {
  imported: number
  failed: string[]
}

export interface NoteCounts {
  notes: number
  pinned: number
  archived: number
  trash: number
}

export interface SyncStatus {
  configured: boolean
  repo: string
  last_sync: string | null
  pending: number
  error: string | null
  running: boolean
}

/** git 运行环境：路径与版本用于排查（Apple / Homebrew / Git for Windows 行为确有差异），
 *  installer 非空表示缺 git 且这台机器有自动安装通道 */
export interface GitStatus {
  available: boolean
  path: string | null
  version: string | null
  installer: 'homebrew' | 'winget' | ''
}

export interface UpdateInfo {
  current: string
  latest: string
  notes: string
  asset: string
  size: number
  has_update: boolean
}

export interface Settings {
  theme: 'paper' | 'sepia' | 'ink'
  density: 'comfortable' | 'calm' | 'compact'
  auto_sync: boolean
  sync_interval: number
  repo_url: string
  branch: string
  git_user: string
  git_token: string
  language: 'zh' | 'en'
}

export type NoteFilter =
  | { kind: 'notes' | 'pinned' | 'archived' | 'trash' }
  | { kind: 'tag'; tag: string }

export const isTauri = '__TAURI_INTERNALS__' in window

/* ------------------------------------------------------------------ */
/* 浏览器预览用本地 mock（无 Rust 工具链时验收 UI）                       */
/* ------------------------------------------------------------------ */

const KEY = 'crab-preview-v1'
const now = () => new Date().toISOString()
const uid = () => Math.random().toString(36).slice(2, 10) + Date.now().toString(36).slice(-4)

function wordCount(text: string) {
  return (text.match(/[\p{L}\p{N}]+/gu) || []).length
}

function titleOf(content: string) {
  const line = content.split('\n').find((l) => /^#\s+/.test(l))
  return line ? line.replace(/^#\s+/, '').trim() : content.split('\n').find((l) => l.trim())?.trim().slice(0, 40) || '无标题笔记'
}

function seedNotes(): Note[] {
  const samples: Array<[string, string[], boolean?]> = [
    ['# 欢迎使用 Crab\n\nCrab 是一款**手绘纸感**的 Markdown 笔记软件，底层由 Rust 驱动，通过你自己的 Git 仓库完成多端同步。\n\n## 开始之前\n\n- [x] 创建你的第一篇笔记\n- [ ] 在设置中链接 Git 仓库\n- [ ] 试试 `#标签` 的力量\n\n> 你的笔记只属于你。\n', ['指南'], true],
    ['# 本周计划\n\n## 周一\n\n- 完成 Crab 编辑器原型\n- 整理标签结构\n\n## 周三\n\n- Git 同步冲突策略 review\n- 导出格式确认\n\n| 事项 | 状态 | 负责人 |\n| --- | --- | --- |\n| 同步引擎 | 进行中 | 我 |\n| UI 主题 | 完成 | 我 |\n', ['工作', '计划']],
    ['# 阅读摘录：Rust 的所有权\n\n所有权是 Rust 最独特的特性。它让 Rust 无需垃圾回收也能保证内存安全。\n\n```rust\nfn main() {\n    let s = String::from("hello");\n    takes_ownership(s);\n}\n```\n\n三条规则：\n\n1. 一个值只能有一个所有者\n2. 同一时刻只能有一个可变引用\n3. 引用必须总是有效\n', ['阅读', '技术/Rust']],
    ['# 产品灵感\n\n把每一篇笔记当作一张**纸**，标签是贴在纸角的彩色贴纸。\n\n- 纸张质感\n- 手绘线条\n- 墨水印记\n\n![纸感](https://placehold.co/600x160/f8f5ee/2a2420?text=Paper+Texture)\n', ['灵感', '设计']],
    ['# 会议纪要 · 12 月\n\n## 议题\n\n1. 多端同步方案\n2. Markdown 兼容性\n3. 移动端排期\n\n## 结论\n\n采用 Git 仓库作为中转，桌面端先行，移动端复用 Rust core。\n', ['工作', '会议']],
    ['# 旅行清单\n\n- [x] 护照与证件\n- [x] 充电器\n- [ ] 相机\n- [ ] 雨伞\n\n> 出发前记得看天气。\n', ['生活', '旅行']],
  ]
  return samples.map(([content, tags, pinned], i) => ({
    id: uid(),
    title: titleOf(content),
    content,
    tags,
    pinned: !!pinned,
    archived: false,
    trashed: false,
    created_at: new Date(Date.now() - (i + 1) * 86400000).toISOString(),
    updated_at: new Date(Date.now() - i * 3600000).toISOString(),
    device_id: 'PREVIEW',
    word_count: wordCount(content),
  }))
}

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

interface MockStore {
  notes: Note[]
  tags: Tag[]
  settings: Settings
  sync: SyncStatus
}

function load(): MockStore {
  try {
    const raw = localStorage.getItem(KEY)
    if (raw) return JSON.parse(raw) as MockStore
  } catch { /* ignore */ }
  const store: MockStore = {
    notes: seedNotes(),
    tags: [
      { name: '指南', icon: '★', pinned: true, color: '#df6b3c' },
      { name: '工作', icon: '▣', pinned: true, color: '#2c4f9e' },
      { name: '阅读', icon: '◈', pinned: false, color: '#3b7a4b' },
      { name: '灵感', icon: '✦', pinned: false, color: '#8f6fd6' },
      { name: '生活', icon: '◇', pinned: false, color: '#c2412d' },
      { name: '设计', icon: '△', pinned: false, color: '#a87f0c' },
    ],
    settings: defaultSettings,
    sync: { configured: false, repo: '', last_sync: null, pending: 0, error: null, running: false },
  }
  save(store)
  return store
}

let store: MockStore | null = null
function db(): MockStore {
  if (!store) store = load()
  return store
}
function save(s: MockStore = db()) {
  localStorage.setItem(KEY, JSON.stringify(s))
}

function matches(note: Note, filter: NoteFilter) {
  if (filter.kind === 'trash') return note.trashed
  if (note.trashed) return false
  if (filter.kind === 'pinned') return note.pinned && !note.archived
  if (filter.kind === 'archived') return note.archived
  if (filter.kind === 'tag') return !note.archived && note.tags.includes(filter.tag)
  return !note.archived
}

/**
 * 浏览器预览里的「导入 Markdown」：没有系统对话框，退化成一个隐藏的文件选择框。
 * 导入的图片没法落盘，只把正文收进来（真机由 Rust 负责拷图与改写路径）。
 */
function pickMarkdownForPreview(): Promise<ImportReport> {
  return new Promise((resolve) => {
    const input = document.createElement('input')
    input.type = 'file'
    input.accept = '.md,.markdown,text/markdown'
    input.multiple = true
    // 挂到文档里：游离节点的 change 事件在部分 WebView 里不派发
    input.style.display = 'none'
    document.body.appendChild(input)
    input.onchange = async () => {
      const files = Array.from(input.files || [])
      const report: ImportReport = { imported: 0, failed: [] }
      const s = db()
      for (const file of files) {
        try {
          const raw = await file.text()
          const body = raw.startsWith('---') && raw.includes('\n---', 3)
            ? raw.slice(raw.indexOf('\n---', 3) + 4).replace(/^\s*\n/, '')
            : raw
          const title = (/^#\s+(.+)$/m.exec(body)?.[1] || file.name.replace(/\.(md|markdown)$/i, '')).trim()
          const t = now()
          s.notes.unshift({
            id: uid(), title, content: body, tags: [], pinned: false, archived: false, trashed: false,
            created_at: t, updated_at: t, device_id: 'PREVIEW', word_count: body.length,
          })
          report.imported += 1
        } catch (e) {
          report.failed.push(`${file.name}：${e}`)
        }
      }
      save(s)
      input.remove()
      resolve(report)
    }
    input.click()
  })
}

function mockInvoke(cmd: string, args: any = {}): Promise<any> {
  const s = db()
  const result = (() => {
    switch (cmd) {
      case 'list_notes': {
        const filter = args.filter as NoteFilter
        return s.notes
          .filter((n) => matches(n, filter))
          .sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.updated_at.localeCompare(a.updated_at))
      }
      case 'get_note': return s.notes.find((n) => n.id === args.id) ?? null
      case 'note_counts': {
        const live = s.notes.filter((n) => !n.archived && !n.trashed)
        return {
          notes: live.length,
          pinned: live.filter((n) => n.pinned).length,
          archived: s.notes.filter((n) => n.archived && !n.trashed).length,
          trash: s.notes.filter((n) => n.trashed).length,
        }
      }
      case 'create_note': {
        const t = now()
        const n: Note = { id: uid(), title: '无标题笔记', content: '', tags: [], pinned: false, archived: false, trashed: false, created_at: t, updated_at: t, device_id: 'PREVIEW', word_count: 0 }
        s.notes.unshift(n); save(); return n
      }
      case 'update_note': {
        const n = s.notes.find((x) => x.id === args.id)
        if (!n) return null
        const hasTags = Object.prototype.hasOwnProperty.call(args.patch, 'tags')
        Object.assign(n, args.patch, {
          updated_at: now(),
          word_count: wordCount(args.patch.content ?? n.content),
          // 标签是独立元数据：显式传入就用传入的，否则保留已有标签并并入正文里的 #标签
          tags: hasTags
            ? (args.patch.tags as string[])
            : mergeTags(n.tags, extractTags(args.patch.content ?? n.content)),
        })
        n.title = titleOf(n.content)
        save(); return n
      }
      case 'delete_note': {
        const n = s.notes.find((x) => x.id === args.id); if (n) n.trashed = true
        save(); return true
      }
      case 'restore_note': {
        const n = s.notes.find((x) => x.id === args.id); if (n) n.trashed = false
        save(); return true
      }
      case 'purge_note': { s.notes = s.notes.filter((x) => x.id !== args.id); save(); return true }
      case 'toggle_pin': {
        const n = s.notes.find((x) => x.id === args.id); if (n) n.pinned = !n.pinned
        save(); return n ?? null
      }
      case 'toggle_archive': {
        const n = s.notes.find((x) => x.id === args.id); if (n) n.archived = !n.archived
        save(); return n ?? null
      }
      case 'list_tags': {
        // 计数交给「笔记里到底有没有」现算，口径与后端一致（归档与废纸篓不计）
        const visible = s.notes.filter((n) => !n.trashed && !n.archived)
        return s.tags.map((t) => ({ ...t, count: visible.filter((n) => n.tags.includes(t.name)).length }))
      }
      case 'create_tag': {
        const name = String(args.name || '').trim().replace(/^#/, '')
        if (!name) return null
        const found = s.tags.find((x) => x.name === name)
        if (found) return found
        const colors = ['#df6b3c', '#2c4f9e', '#3b7a4b', '#8f6fd6', '#c2412d', '#a87f0c', '#2b7a78', '#b0567a']
        const tag: Tag = { name, icon: '', pinned: false, color: colors[[...name].reduce((a, c) => a + c.charCodeAt(0), 0) % colors.length] }
        s.tags.push(tag); save(); return tag
      }
      case 'update_tag': {
        const t = s.tags.find((x) => x.name === args.name)
        if (!t) return null
        if (args.patch.name && args.patch.name !== args.name) {
          const old = args.name, next = args.patch.name
          s.notes.forEach((n) => {
            n.tags = n.tags.map((x) => x === old ? next : x.startsWith(old + '/') ? next + x.slice(old.length) : x)
            n.content = n.content.replace(new RegExp(`#${old.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}`, 'g'), `#${next}`)
          })
          t.name = next
        }
        Object.assign(t, args.patch); save(); return t
      }
      case 'delete_tag': {
        s.tags = s.tags.filter((x) => x.name !== args.name)
        s.notes.forEach((n) => { n.tags = n.tags.filter((x) => x !== args.name) })
        save(); return true
      }
      case 'search_notes': {
        const q = String(args.query || '').trim().toLowerCase()
        if (!q) return []
        return s.notes.filter((n) => !n.trashed && (
          n.title.toLowerCase().includes(q) || n.content.toLowerCase().includes(q) || n.tags.some((t) => t.toLowerCase().includes(q))
        )).sort((a, b) => b.updated_at.localeCompare(a.updated_at))
      }
      case 'get_outline': {
        const n = s.notes.find((x) => x.id === args.id)
        if (!n) return []
        return n.content.split('\n').map((line, i) => {
          const m = /^(#{1,6})\s+(.+)$/.exec(line)
          return m ? { level: m[1].length, text: m[2].trim(), line: i } : null
        }).filter(Boolean)
      }
      case 'export_note': {
        const n = s.notes.find((x) => x.id === args.id)
        if (!n) return ''
        const fmt = args.format || 'md'
        const body = fmt === 'md' ? n.content : fmt === 'txt' ? n.content.replace(/[#*`>]/g, '') : `<h1>${n.title}</h1><pre>${n.content}</pre>`
        const blob = new Blob([body], { type: 'text/plain;charset=utf-8' })
        const a = document.createElement('a')
        a.href = URL.createObjectURL(blob); a.download = `${n.title || 'note'}.${fmt}`; a.click()
        URL.revokeObjectURL(a.href)
        // 浏览器里没法真的打开文件夹，返回一个像路径的字符串供调用方提示
        return `Crab Exports/${n.title || 'note'}.${fmt}`
      }
      case 'reveal_path': return true
      case 'get_settings': return s.settings
      case 'update_settings': { Object.assign(s.settings, args.patch); save(); return s.settings }
      // 与 Rust 侧同一条规则：先说没配仓库，再说没 git，两者都正常才不报错
      case 'sync_status': {
        const gitMissing = !!new URLSearchParams(window.location.search).get('nogit')
        Object.assign(s.sync, {
          configured: !!s.settings.repo_url,
          repo: s.settings.repo_url,
          error: !s.settings.repo_url ? 'crab:no-repo' : (gitMissing ? 'crab:git-missing' : null),
        })
        save()
        return s.sync
      }
      case 'configure_sync': {
        Object.assign(s.sync, { configured: !!args.config.repo_url, repo: args.config.repo_url, error: null })
        Object.assign(s.settings, { repo_url: args.config.repo_url, branch: args.config.branch || 'main' })
        save(); return s.sync
      }
      case 'sync_now': {
        s.sync.running = true; save()
        return new Promise((resolve) => setTimeout(() => {
          const x = db(); x.sync.running = false; x.sync.last_sync = now(); x.sync.pending = 0; x.sync.error = null; save(x)
          resolve(x.sync)
        }, 700))
      }
      case 'open_attachment': return true
      // 浏览器预览里没有系统对话框，退化成 <input type=file>，导入的图片无法落盘只做正文
      case 'import_markdown': return pickMarkdownForPreview()
      case 'export_category': {
        const blob = new Blob([String(args.name || 'notes')], { type: 'application/zip' })
        const a = document.createElement('a')
        a.href = URL.createObjectURL(blob); a.download = `${args.name || 'notes'}.zip`; a.click()
        URL.revokeObjectURL(a.href)
        return `Crab Exports/${args.name || 'notes'}.zip`
      }
      case 'assets_root': return 'preview'
      // 浏览器预览没有真实文件系统，直接存 data URL，预览同样能看到图片
      case 'save_image': return String(args.data || '')
      case 'image_data': return String(args.path || '')
      case 'app_version': return APP_VERSION
      // 浏览器里验收「没有 git」的界面：地址后面加 ?nogit=1
      case 'git_status': {
        const missing = !!new URLSearchParams(window.location.search).get('nogit')
        return missing
          ? { available: false, path: null, version: null, installer: 'homebrew' }
          : { available: true, path: 'preview', version: 'preview', installer: '' }
      }
      case 'install_git': {
        // 预览里装不了真东西，但要把「装完之后按钮消失」这步走通
        const params = new URLSearchParams(window.location.search)
        params.set('nogit', '')
        window.history.replaceState(null, '', `${window.location.pathname}?${params.toString()}`)
        return { available: true, path: 'preview', version: 'preview', installer: '' }
      }
      // 浏览器里验收「发现新版本」的界面：地址后面加 ?update=1
      case 'check_update': {
        if (!new URLSearchParams(window.location.search).get('update')) {
          return { current: APP_VERSION, latest: APP_VERSION, notes: '', asset: '', size: 0, has_update: false }
        }
        // 「下一个版本」按当前版本推出来，写死的话版本一涨预览里就会出现
        // 「发现新版本 v0.1.9」比当前还旧的怪事
        const [maj, min, patch] = APP_VERSION.split('.').map((n) => Number(n) || 0)
        const next = `${maj}.${min}.${patch + 1}`
        return {
          current: APP_VERSION,
          latest: next,
          asset: `Crab_${next}_x64-setup.exe`,
          size: 4_270_000,
          has_update: true,
          notes: '## 本次更新\n- 窗口颜色与主题一致\n- 启动时自动检查更新，有更新会在首页提示\n- 更新说明支持换行、列表等排版\n\n### 修复\n- 归档分类不再显示置顶按钮\n- 废纸篓只保留恢复与彻底删除',
        }
      }
      case 'install_update': return ''
      case 'set_window_chrome': return true
      default: throw new Error(`未知命令: ${cmd}`)
    }
  })()
  return Promise.resolve(result)
}

export async function api<T = any>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (isTauri) return tauriInvoke<T>(cmd, args)
  return mockInvoke(cmd, args) as Promise<T>
}

export const commands = {
  listNotes: (filter: NoteFilter) => api<Note[]>('list_notes', { filter }),
  noteCounts: () => api<NoteCounts>('note_counts'),
  getNote: (id: string) => api<Note | null>('get_note', { id }),
  createNote: () => api<Note>('create_note'),
  updateNote: (id: string, patch: Partial<Note>) => api<Note>('update_note', { id, patch }),
  deleteNote: (id: string) => api('delete_note', { id }),
  restoreNote: (id: string) => api('restore_note', { id }),
  purgeNote: (id: string) => api('purge_note', { id }),
  togglePin: (id: string) => api<Note>('toggle_pin', { id }),
  toggleArchive: (id: string) => api<Note>('toggle_archive', { id }),
  listTags: () => api<Tag[]>('list_tags'),
  createTag: (name: string) => api<Tag | null>('create_tag', { name }),
  updateTag: (name: string, patch: Partial<Tag>) => api<Tag>('update_tag', { name, patch }),
  deleteTag: (name: string) => api('delete_tag', { name }),
  searchNotes: (query: string) => api<Note[]>('search_notes', { query }),
  getOutline: (id: string) => api<Heading[]>('get_outline', { id }),
  exportNote: (id: string, format: string) => api<string>('export_note', { id, format }),
  exportCategory: (filter: NoteFilter, name: string) => api<string>('export_category', { filter, name }),
  importMarkdown: () => api<ImportReport>('import_markdown'),
  revealPath: (path: string) => api('reveal_path', { path }),
  getSettings: () => api<Settings>('get_settings'),
  updateSettings: (patch: Partial<Settings>) => api<Settings>('update_settings', { patch }),
  syncStatus: () => api<SyncStatus>('sync_status'),
  configureSync: (config: { repo_url: string; branch: string }) => api<SyncStatus>('configure_sync', { config }),
  syncNow: () => api<SyncStatus>('sync_now'),
  appVersion: () => api<string>('app_version'),
  gitStatus: () => api<GitStatus>('git_status'),
  installGit: () => api<GitStatus>('install_git'),
  checkUpdate: () => api<UpdateInfo>('check_update'),
  installUpdate: (asset: string) => api<string>('install_update', { asset }),
  setWindowChrome: (theme: string) => api<null>('set_window_chrome', { theme }),
  assetsRoot: () => api<string>('assets_root'),
  saveImage: (data: string, ext: string) => api<string>('save_image', { data, ext }),
  imageData: (path: string) => api<string>('image_data', { path }),
}
