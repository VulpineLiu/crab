# Crab

[中文](README.md) | **English**

A hand-drawn, paper-textured Markdown notebook. Built with Rust and React + Looseleaf, synced across devices through your own Git repository.

## Features

- **Markdown editing**: Write / Preview / Split views; table alignment, code block line numbers and one-click copy, LaTeX formulas, Mermaid diagrams and a synced outline.
- **Multi-device sync**: Notes are stored as Markdown with frontmatter in your own Git repository (GitHub / GitLab / Gitea / local bare repository); when both sides edit the same note, the local copy is preserved without data loss.
- **Tags & search**: `#tags` in note text are recognized instantly, with nested tags, tag management and full-text search.
- **Images & import/export**: Paste or drop images and sync them with your notes; export a note as Markdown / plain text / HTML, export categories as zip, import Markdown files.
- **Themes & language**: Paper / Sepia / Ink themes, three density levels, Chinese / English UI.
- **In-app updates**: Automatic update check on launch; silent updates on Windows and macOS.

## Download & Install

Installers are published on [GitHub Releases](https://github.com/VulpineLiu/crab/releases):

- Windows: `Crab_<version>_x64-setup.exe`
- macOS: `Crab_<version>_universal.dmg` (universal binary for Intel + Apple Silicon)

On first launch on macOS, if Gatekeeper blocks the app, right-click the app → Open. See the [Usage Guide](docs/USAGE.en.md) for details.

## Documentation

- Usage Guide: [中文](docs/USAGE.md) · [English](docs/USAGE.en.md)
- Features: [中文](docs/FEATURES.md) · [English](docs/FEATURES.en.md)
- Architecture: [中文](docs/ARCHITECTURE.md) · [English](docs/ARCHITECTURE.en.md)
- Changelog: [中文](CHANGELOG.md) · [English](CHANGELOG.en.md)

## Build from Source

Prerequisites:

- Common: Node.js 20+, Rust toolchain, Git
- Windows: VS Build Tools 2022 (Desktop development with C++), WebView2 Runtime
- macOS: Xcode Command Line Tools

```bash
npm install
npm run tauri dev      # development
npm run tauri build    # build installer for current platform
```

## Project Structure

```
src/            React frontend (components, styles, Tauri command wrappers)
src-tauri/      Rust core (SQLite storage, Git sync, Markdown parsing, IPC commands)
docs/           Usage guide, feature list and architecture
scripts/        Build and release scripts
```

## License

Licensed under [GPL-3.0](LICENSE). Copyright © 2026 [mula.liu](https://github.com/VulpineLiu).

Looseleaf components, illustrations and the Kevin Sans font are MIT licensed (from [kevintngo/looseleaf](https://github.com/kevintngo/looseleaf)).
