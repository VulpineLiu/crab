# 技术架构

**中文** | [English](ARCHITECTURE.en.md)

## 总览

Crab 是基于 Tauri v2 的桌面应用（Windows / macOS）：

- 前端：React 19 + TypeScript + Vite + Looseleaf（Tailwind v4）。
- 后端：Rust，负责 SQLite 存储、Git 同步、Markdown 解析、应用内升级与 IPC。
- 数据：本地 SQLite 为权威数据，同步时导出为带 frontmatter 的 Markdown 存入用户 Git 仓库。

```
┌──────────────────────────────────────────────────────┐
│ Tauri v2 窗口 (Windows / macOS)                      │
│ React 19 + TypeScript + Vite + Looseleaf             │
│ 侧栏  │  笔记列表  │  编辑器 / 预览 / 大纲            │
│                   │ Tauri IPC                       │
├───────────────────▼──────────────────────────────────┤
│ Rust Core                                            │
│ commands.rs  db.rs  models.rs  markdown.rs           │
│ sync.rs  gitsetup.rs  updater.rs  chrome.rs          │
└───────────────────┬──────────────────────────────────┘
                    │ git fetch / commit / push
            ┌───────▼────────┐
            │ 用户指定的 Git  │
            │ 仓库            │
            └────────────────┘
```

## 模块

- `commands.rs` — IPC 命令层（含导入导出）
- `db.rs` — SQLite 存储
- `models.rs` — 数据模型
- `markdown.rs` — 标签提取、字数、大纲
- `sync.rs` — Git 同步引擎
- `gitsetup.rs` — Git 探测与安装
- `updater.rs` — 应用内升级
- `chrome.rs` — 窗口标题栏配色
- `src/` — React 前端组件、样式与 Tauri 调用封装

## 本地数据

应用数据目录（Tauri `app_data_dir`）：

| 路径 | 内容 |
| --- | --- |
| `crab.db` | SQLite 主库 |
| `sync/` | Git 工作区（Markdown 笔记、`assets/` 图片） |
| `settings.json` | 本地设置 |
| `updates/` | 升级缓存 |

### 主要数据表

- `notes` — 笔记
- `tags` — 标签
- `attachments` — 附件
- `sync_state` — 同步配置与状态
- `conflicts` — 冲突记录

## 笔记文件格式

YAML frontmatter + Markdown 正文：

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

## 同步流程

1. 对齐远端分支名。
2. 准备同步工作区并加锁。
3. 拉取远端并解析笔记。
4. 按 `crab_updated` 合并：仅一侧存在取存在侧；远端较新覆盖本地；本地较新写回；双方同时修改时远端生效，本机另存为「原标题（本地副本）」。
5. 写入删除标记（tombstone）。
6. 提交并推送；推送冲突时合并重试。

## 应用内升级

从官方发布渠道获取 `latest.json` 与当前平台安装包，校验 `sha256` 后静默安装并重启。
