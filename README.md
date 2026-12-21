# Crab

**中文** | [English](README.en.md)

一款手绘纸感的 Markdown 笔记软件。底层 Rust，前端 React + Looseleaf 样式库，用你自己的 Git 仓库做多端同步。

## 特性

- **Markdown 编辑**：编写 / 预览 / 分屏三种视图；支持表格对齐、代码块行号与一键复制、LaTeX 公式、Mermaid 图表与大纲同步。
- **多端同步**：笔记以带 frontmatter 的 Markdown 存入你自己的 Git 仓库（GitHub / GitLab / Gitea / 本地裸仓库均可）；双方同时修改时保留本机副本，不丢数据。
- **标签与搜索**：正文 `#标签` 即时识别，支持层级标签、标签管理与全文搜索。
- **图片与导入导出**：粘贴或拖入图片并随仓库同步；单篇导出 Markdown / 纯文本 / HTML，分类打包 zip 导出，Markdown 文件导入。
- **外观与语言**：纸张白 / 羊皮纸 / 墨夜三套主题，三档界面密度，中文 / English 切换。
- **应用内升级**：启动自动检查更新，Windows / macOS 均在应用内完成静默升级。

## 下载与安装

安装包发布在 [GitHub Releases](https://github.com/VulpineLiu/crab/releases)：

- Windows：`Crab_<版本>_x64-setup.exe`
- macOS：`Crab_<版本>_universal.dmg`（Intel + Apple Silicon 通用包）

macOS 首次打开如被 Gatekeeper 拦截，请右键应用 →「打开」。完整操作说明见 [使用帮助](docs/USAGE.md)。

## 文档

- 使用帮助：[中文](docs/USAGE.md) · [English](docs/USAGE.en.md)
- 功能说明：[中文](docs/FEATURES.md) · [English](docs/FEATURES.en.md)
- 技术架构：[中文](docs/ARCHITECTURE.md) · [English](docs/ARCHITECTURE.en.md)
- 版本说明：[中文](CHANGELOG.md) · [English](CHANGELOG.en.md)

## 从源码构建

前置依赖：

- 通用：Node.js 20+、Rust toolchain、Git
- Windows：VS Build Tools 2022（C++ 桌面开发）、WebView2 Runtime
- macOS：Xcode Command Line Tools

```bash
npm install
npm run tauri dev      # 开发模式
npm run tauri build    # 生成当前平台安装包
```

## 项目结构

```
src/            React 前端（组件、样式、Tauri 命令封装）
src-tauri/      Rust 核心（SQLite 存储、Git 同步、Markdown 解析、IPC 命令）
docs/           使用帮助、功能说明与技术架构
scripts/        构建与发布脚本
```

## 许可

本项目以 [GPL-3.0](LICENSE) 协议开源，版权归 [mula.liu](https://github.com/VulpineLiu) 所有。

Looseleaf 的组件、插画与 Kevin Sans 字体为 MIT 许可（来自 [kevintngo/looseleaf](https://github.com/kevintngo/looseleaf)）。
