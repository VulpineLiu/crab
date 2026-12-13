# Crab 技术架构

## 总览

```
┌─────────────────────────────────────────────────────┐
│  Tauri v2 窗口 (Windows / macOS)                    │
│                                                     │
│  React 19 + TypeScript + Vite                       │
│  Looseleaf 手绘纸感组件（源码引入，Tailwind v4）      │
│  ┌──────────┬────────────┬────────────────────────┐ │
│  │ 侧栏标签  │  笔记列表   │  编辑器 / 预览 / 大纲    │ │
│  └──────────┴────────────┴────────────────────────┘ │
│                    │ Tauri IPC (invoke)             │
├────────────────────┼────────────────────────────────┤
│  Rust Core         ▼                                │
│  ┌──────────────────────────────────────────────┐   │
│  │ commands.rs    IPC 命令层                     │   │
│  │ db.rs          SQLite (rusqlite, bundled)     │   │
│  │ models.rs      Note / Tag / SyncConfig        │   │
│  │ markdown.rs    标签提取 / 字数 / 大纲          │   │
│  │ sync.rs        git2 同步引擎                   │   │
│  │ export.rs      MD / TXT / HTML / zip          │   │
│  │ gitsetup.rs    git 探测与自动安装             │   │
│  └──────────────────────────────────────────────┘   │
└─────────────────────┬───────────────────────────────┘
                      │ git fetch / pull / commit / push
              ┌───────▼────────┐
              │ 用户指定的 Git  │
              │ 仓库（中转）     │
              └────────────────┘
```

## 为什么选 Tauri

- 后端必须是 Rust ✅
- 前端可直接用 Looseleaf（React + Tailwind v4 + Radix）✅
- 打包体积远小于 Electron，Windows / macOS 原生 WebView
- 后续移动端可复用 Rust core（Tauri v2 支持 iOS / Android）

## 本地数据

应用数据目录（Tauri `app_data_dir`）：

```
crab/
├── crab.db              # SQLite 主库
├── sync/                # Git 工作区（clone 或 init）
│   ├── 2026-...-uuid.md # 笔记文件（YAML frontmatter）
│   ├── assets/<note-id> # 附件
│   └── .git/
└── settings.json        # 本地设置（主题、密度、同步配置）
```

### SQLite 表

- `notes(id, title, content, tags, pinned, archived, trashed, created_at, updated_at, device_id, deleted, sync_rev)`
- `tags(name, icon, pinned, color)`（`list_tags` 另返回按 `notes.tags` 现算的 `count`，
  不是表里的列：口径与标签筛选同一条 SQL，避免计数和点进去看到的条数不一致）
- `attachments(id, note_id, filename, path, mime, created_at)`
- `sync_state(key, value)` — 同步配置与状态
- `conflicts(id, note_id, local_content, remote_content, created_at)`

## Git 同步协议

笔记文件格式（YAML frontmatter + Markdown 正文）：

```markdown
---
crab_id: 9f1c...
crab_title: 周计划
crab_tags: [工作, 计划]
crab_pinned: true
crab_archived: false
crab_deleted: false
crab_updated: 2026-12-05T21:00:00Z
crab_device: MAC-01
---
正文...
```

同步算法（每次 `sync_now`）：

1. 分支名对齐远端：`ls-remote` 列出远端分支，忽略大小写找到真实名字（远端是 `crab`
   而设置里写成 `Crab` 时按远端为准并写回设置）。Git 的 ref 区分大小写，而
   macOS / Windows 的文件系统不区分，`refs/remotes/origin/crab` 与 `.../Crab` 会撞进
   同一个文件，因此拉取一律显式指定分支并读 `FETCH_HEAD`，不依赖 remote-tracking ref。
2. 确保工作区存在：远程 URL → clone；本地路径 → 打开/初始化。
   随后抢一把同步目录锁（`<data_dir>/sync.lock`，放在仓库外，否则会被提交进仓库）。
3. `fetch origin refs/heads/<branch>`，远端领先时 `reset --mixed` + `checkout -- .`
   （不用 `--hard`，为了保住工作区里未跟踪的冲突副本）。
4. 遍历工作区 `*.md`，解析 frontmatter，得到远程笔记集合。
5. 对每条笔记比较 `updated_at`：
   - 仅一侧存在 → 以存在侧为准。
   - 两侧相同版本 → 跳过。
   - 远程更新且本地未改（本地 `updated_at <= last_sync`）→ 覆盖本地。
   - 本地更新 → 写文件。
   - 双方都更新（且来自不同设备、内容确实不同）→ 远端版本胜出，同时把本机那一版
     存成一条 `<原标题>（本地副本）` 笔记，并在 `conflicts` 表留一份记录。
     界面里没有冲突视图，只写表的话用户看不见，所以必须落成一条能打开的笔记。
6. 本地软删除/彻底删除 → 写入 tombstone（`crab_deleted: true`）。
7. `add -A` → `commit("crab sync <iso>")` → `push`。
   push 被拒（对端刚推过一次）时：`fetch` + `merge --no-edit -X ours FETCH_HEAD` 再接着推，
   最多三轮。多端各自提交是常态，不把它当成错误抛给用户。
8. 更新 `last_sync`、`pending_changes`、`sync_error`。

冲突不丢数据：远端版本胜出，被覆盖的本机那一版以「（本地副本）」笔记的形式留在列表里，
两份内容都能打开、都能继续编辑，删掉多余的那份即可。

## IPC 命令一览

`list_notes` / `get_note` / `create_note` / `update_note` / `delete_note` / `restore_note` /
`purge_note` / `toggle_pin` / `toggle_archive` / `list_tags` / `update_tag` / `delete_tag` /
`search_notes` / `get_outline` / `export_note` / `export_category` / `import_markdown` /
`git_status` / `install_git` / `get_settings` / `update_settings` /
`sync_status` / `configure_sync` / `sync_now` / `open_attachment`

## 前端模块

- `src/App.tsx` — 三栏布局与全局状态
- `src/lib/api.ts` — Tauri invoke 类型化封装（含浏览器预览 mock）
- `src/components/Sidebar.tsx` — 导航、标签、同步状态
- `src/components/NoteList.tsx` — 列表与搜索
- `src/components/Editor.tsx` — Markdown 编辑、工具栏、预览、大纲
- `src/components/SettingsDialog.tsx` — Git 同步设置、主题、密度
- `src/styles/` — Looseleaf 官方主题变量 + 自定义纸感样式

浏览器预览模式下 `api.ts` 自动切到 localStorage mock，便于无 Rust 环境验收 UI。
