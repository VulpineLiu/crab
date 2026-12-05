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
│  │ export.rs      MD / TXT / HTML 导出            │   │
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
- `tags(name, icon, pinned, color, created_at, updated_at)`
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

1. 确保工作区存在：远程 URL → clone；本地路径 → 打开/初始化。
2. `fetch(origin)` + `pull --ff-only`（失败则保留本地状态并报告冲突，不覆盖）。
3. 遍历工作区 `*.md`，解析 frontmatter，得到远程笔记集合。
4. 对每条笔记比较 `updated_at`：
   - 仅一侧存在 → 以存在侧为准。
   - 两侧相同版本 → 跳过。
   - 远程更新且本地未改（本地 `updated_at <= last_sync`）→ 覆盖本地。
   - 本地更新 → 写文件。
   - 双方都更新 → 生成 `xxx.conflict.md` 保留远程版本，本地保留本地版本，标记为冲突。
5. 本地软删除/彻底删除 → 写入 tombstone（`crab_deleted: true`）。
6. `add -A` → `commit("crab sync <iso>")` → `push`。
7. 更新 `last_sync`、`pending_changes`、`sync_error`。

冲突不丢数据：用户可在「冲突」视图查看两份内容，手动选择保留哪份。

## IPC 命令一览

`list_notes` / `get_note` / `create_note` / `update_note` / `delete_note` / `restore_note` /
`purge_note` / `toggle_pin` / `toggle_archive` / `list_tags` / `update_tag` / `delete_tag` /
`search_notes` / `get_outline` / `export_note` / `get_settings` / `update_settings` /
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
