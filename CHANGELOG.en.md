# Changelog

[中文](CHANGELOG.md) | **English**

The version number matches `src-tauri/tauri.conf.json`.

## [0.1.17] - 2026-12-17

- Editor supports inserting and rendering LaTeX formulas and Mermaid diagrams.
- Code blocks support line numbers and one-click copy; fixed line wrapping.
- Outline is indented by heading level and highlights the current section; preview supports in-document anchor links.
- Sync panel shows the auto-sync toggle state.
- Improved note rendering and typing performance; unified button hover style.

## [0.1.16] - 2026-12-15

- Consistent messaging between the sync status card and settings when Git is missing.
- Unified the pencil icon for Compose.

## [0.1.15] - 2026-12-13

- In-app updates download the update package directly and no longer depend on Git.
- One-click Git installation when Git is missing (Homebrew on macOS / winget on Windows).
- Renamed "New Note" to "Compose".

## [0.1.14] - 2026-12-10

- Category zip export and Markdown import; single-note Markdown export includes images.
- Saving sync settings no longer connects to the repository immediately.
- Category actions and view switching moved into secondary menus for a cleaner UI.

## [0.1.13] - 2026-12-10

- Fixed focus loss when typing mixed Chinese / English in tags.
- Added a tag management toggle; empty tags show count 0; category counts use a number-in-ring style.

## [0.1.12] - 2026-12-10

- Sidebar tag rows show note counts.
- Update badge appears next to the version number and links to release notes.
- Repository URL and branch share one row in settings.

## [0.1.11] - 2026-12-10

- In-app self-update on macOS.
- Automatic sync conflict handling; branch name case is aligned with the remote.
- Version number stays visible in the main panel; editor quick menu uses hand-drawn icon groups.

## [0.1.9] - 2026-12-08

- Window colors follow the active theme.
- Automatic update check on launch; release notes support multiple lines and lists.
- Trash simplified to Restore and Delete Permanently.

> 0.1.10 was not released separately.

## [0.1.8] - 2026-12-08

- Smoother sidebar collapse / expand animations; animated outline jumps.
- Archive and trash counts are computed by the backend; permanent delete asks for confirmation.

## [0.1.7] - 2026-12-07

- In-app updates install silently and relaunch automatically.
- Outline indents by heading level; exporting Markdown opens the destination folder.

## [0.1.6] - 2026-12-06

- `#tags` in note text update the tag bar immediately without overriding manual tags.
- Outline panel uses a directory-tree icon.

## [0.1.5] - 2026-12-06

- Fixed a system dialog error during in-app updates.
- Fixed settings dialog drafts that could lose sync repository information.
- Compact sync settings layout; Windows publishes NSIS installers only.

## [0.1.4] - 2026-12-06

- Outline navigation works in preview mode.
- Tags can be created, renamed and deleted.
- Images can be pasted, copied and synced through Git.
- Fixed the cursor jumping to the end of the note while editing.

## [0.1.3] - 2026-12-06

- NSIS installer and silent upgrades.
- Tags stored as independent metadata; toggleable outline panel; Chinese / English UI; synchronized split-view scrolling.

## [0.1.2] - 2026-12-06

- Fixed the console window; brief / detailed list view toggle.
- Support for repository account / token credentials; updates always come from the official repository.

## [0.1.1] - 2026-12-06

- Sync directory is rebuilt as a whole so source files never leak into the notes repository.

## [0.1.0] - 2026-12-06

- First release: desktop three-column notes, Markdown editing, tags, outline and search.
- Multi-device sync through your own Git repository.
- In-app updates.
