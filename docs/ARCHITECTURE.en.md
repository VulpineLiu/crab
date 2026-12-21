# Architecture

[中文](ARCHITECTURE.md) | **English**

## Overview

Crab is a Tauri v2 desktop app (Windows / macOS):

- Frontend: React 19 + TypeScript + Vite + Looseleaf (Tailwind v4).
- Backend: Rust, handling SQLite storage, Git sync, Markdown parsing, in-app updates and IPC.
- Data: local SQLite is the source of truth; notes are exported as Markdown with frontmatter into your Git repository when syncing.

```
┌──────────────────────────────────────────────────────┐
│ Tauri v2 Window (Windows / macOS)                    │
│ React 19 + TypeScript + Vite + Looseleaf             │
│ Sidebar  │  Note list  │  Editor / Preview / Outline │
│                   │ Tauri IPC                       │
├───────────────────▼──────────────────────────────────┤
│ Rust Core                                            │
│ commands.rs  db.rs  models.rs  markdown.rs           │
│ sync.rs  gitsetup.rs  updater.rs  chrome.rs          │
└───────────────────┬──────────────────────────────────┘
                    │ git fetch / commit / push
            ┌───────▼────────┐
            │ User's Git     │
            │ repository     │
            └────────────────┘
```

## Modules

- `commands.rs` — IPC command layer (including import/export)
- `db.rs` — SQLite storage
- `models.rs` — data models
- `markdown.rs` — tag extraction, word count, outline
- `sync.rs` — Git sync engine
- `gitsetup.rs` — Git detection and installation
- `updater.rs` — in-app updates
- `chrome.rs` — window title bar colors
- `src/` — React frontend components, styles and Tauri wrappers

## Local data

App data directory (Tauri `app_data_dir`):

| Path | Content |
| --- | --- |
| `crab.db` | SQLite main database |
| `sync/` | Git workspace (Markdown notes, `assets/` images) |
| `settings.json` | Local settings |
| `updates/` | Update cache |

### Main tables

- `notes` — notes
- `tags` — tags
- `attachments` — attachments
- `sync_state` — sync configuration and status
- `conflicts` — conflict records

## Note file format

YAML frontmatter + Markdown body:

```markdown
---
crab_id: 9f1c...
crab_title: Weekly plan
crab_tags: [work, plan]
crab_pinned: true
crab_archived: false
crab_deleted: false
crab_updated: 2026-12-05T21:00:00Z
crab_device: MAC-01
---
Body...
```

## Sync flow

1. Align the remote branch name.
2. Prepare and lock the sync workspace.
3. Fetch the remote and parse notes.
4. Merge by `crab_updated`: use the existing side when only one exists; remote overwrites local when newer; local is written when newer; if both changed, the remote version wins and the local one is saved as `<title> (local copy)`.
5. Write tombstones for deleted notes.
6. Commit and push; merge and retry on push conflicts.

## In-app updates

Fetch `latest.json` and the current platform installer from the official release channel, verify `sha256`, then install silently and restart.
