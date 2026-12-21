# Usage Guide

[中文](USAGE.md) | **English**

## Install

| Platform | How to install |
| --- | --- |
| Windows | Run `Crab_<version>_x64-setup.exe` |
| macOS | Open `Crab_<version>_universal.dmg` and drag Crab into Applications |

If Gatekeeper blocks the app on first launch, right-click the app → Open, or run
`xattr -dr com.apple.quarantine /Applications/Crab.app`.

## Set up the sync repository

1. Prepare a Git repository (GitHub / GitLab / Gitea / local bare repository).
2. Open **Settings → Git Sync** and enter the repository URL and branch (default `main`).
3. Click "Sync Now".

- For private repositories, fill in "Repository account / Access token"; leave empty to use the system Git credential manager or SSH key.
- If Git is not installed, use the one-click installer in Settings (Homebrew on macOS / winget on Windows).

## Notes and editing

- `⌘/Ctrl + N` creates a note; a leading `# ` becomes the title; content is saved automatically.
- Write / Preview / Split views; the toolbar inserts headings, bold, italic, todo, lists, quotes, code, LaTeX, Mermaid, tables, links and images.
- Paste or drag images into the editor; they are stored in `assets/` in the notes repository and synced with your notes.

## Tags and search

- Type `#tag` in the note text; nested tags such as `#work/project` are supported.
- With tag management enabled in the sidebar, tags can be created, renamed and deleted; renaming updates all references.
- `⌘/Ctrl + F` searches titles, content and tags.

## Archive and delete

- Pin and archive notes.
- Deleted notes go to Trash and can be restored; permanent deletion asks for confirmation.

## Import and export

- Export a note as Markdown (with images), plain text or HTML.
- Export a category as a zip archive.
- Import `.md` files together with images in the same folder.

## Multi-device sync

- Point multiple devices at the same repository to sync.
- If both sides edit the same note, the remote version wins and the local version is saved as `<title> (local copy)`, so nothing is lost.
- Branch name case differences are resolved in favor of the remote.
- Supports manual sync and automatic sync with a configurable interval.

## Themes and language

- Themes: Paper / Sepia / Ink.
- Density: Comfortable / Calm / Compact.
- Language: Chinese / English.

## Updates

- Updates are checked automatically on launch, or manually in **Settings → Version & Updates**.
- Updates are installed in-app; save your work before updating.

## Shortcuts

| Shortcut | Action |
| --- | --- |
| `⌘/Ctrl + N` | New note |
| `⌘/Ctrl + F` | Search |
| `⌘/Ctrl + S` | Sync now |
| `⌘/Ctrl + Alt + B/I/C/L/M` | Bold / Italic / Inline code / LaTeX / Mermaid |

## FAQ

**Git not found**: click "Install Git" in Settings.
**Credential error**: fill in the repository account / access token, or check your system credentials / SSH key.
**macOS cannot open the app**: right-click the app → Open.
