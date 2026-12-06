# Crab

一款手绘纸感的 Markdown 笔记软件。底层 Rust，前端 React + Looseleaf 样式库，用你自己的 Git 仓库做多端同步。

- 界面支持中文 / English 切换（设置 → 语言）
- 功能规格：[docs/FEATURES.md](docs/FEATURES.md)
- 技术架构：[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)

## 界面预览（无需 Rust 环境）

```bash
npm install
npm run dev
```

打开 <http://localhost:5173>。浏览器模式使用 localStorage 模拟后端，方便先看界面与交互。

## 桌面端构建

### 前置依赖

- **通用**：Node.js 20+、Git
- **Windows**：[Rust toolchain](https://rustup.rs/)（MSVC target）、[VS Build Tools 2022](https://visualstudio.microsoft.com/visual-cpp-build-tools/)（勾选 “Desktop development with C++”）、WebView2 Runtime
- **macOS**：Rust toolchain、Xcode Command Line Tools（`xcode-select --install`）

```bash
npm install
npm run tauri dev      # 开发模式
npm run tauri build    # 生成安装包
```

产物位置：

- Windows：`.../bundle/nsis/Crab_<版本>_x64-setup.exe`（推荐分发）与 `.../bundle/msi/*.msi`
- macOS：`src-tauri/target/release/bundle/dmg/`、`.../macos/`

### macOS 构建

Windows 无法交叉编译出可用的 `.app` / `.dmg`。在 Mac 上执行：

```bash
chmod +x scripts/build-macos.sh
./scripts/build-macos.sh
```

或推送 `v*` 标签 / 手动触发 `.github/workflows/build.yml`，由 GitHub Actions 在 macOS 上产出 Intel + Apple Silicon 通用包。

## 应用图标

图标为原创设计：圆角暖橙底 + 奶白色小螃蟹，视觉语言参考本机 Squid 的扁平圆润风格，但不复制其标识。源文件在 `scripts/icon/crab.svg`，修改后重新生成：

```bash
"/c/Program Files/Google/Chrome/Application/chrome.exe" --headless --default-background-color=00000000 \
  --window-size=1024,1024 --screenshot=.tmp/crab-icon.png \
  "file:///<项目路径>/scripts/icon/index.html"
npx tauri icon .tmp/crab-icon.png
```

## Git 同步设置

1. 新建一个空仓库（GitHub / GitLab / 自建 Git / 本地裸仓库均可）。
2. 打开 Crab → 设置 → 填写仓库地址与分支（默认 `main`）。
3. 点击「立即同步」。

标签是笔记的独立元数据（存在 frontmatter 的 `crab_tags` 里），在编辑器的标签栏增删不会改动正文；
正文里手写 `#标签` 也仍然会被识别。左侧栏标签区的 `+` 可以新建标签，悬停标签会出现重命名 / 删除按钮，
重命名会同步更新所有引用该标签的笔记，删除只摘掉标签、不删笔记。

### 图片

编辑区（编写 / 分屏）支持直接粘贴或拖入图片：文件会存到本机 `assets/` 目录，正文里只写相对路径
`![](assets/xxxx.png)`。同步时 `assets/` 目录随笔记一起提交，其它设备拉取后即可看到图片。
预览里点击图片会浮出「复制图片 / 复制图片链接」，复制的图片可以直接粘贴到其它应用。

工作原理：笔记被导出为带 frontmatter 的 Markdown 文件（`crab_id`、`crab_updated`、`crab_device` 等），提交到你的仓库。同步时先拉取远端、按时间戳合并，再把本地权威库重新生成文件并提交。双方同时修改时保留冲突副本，不丢数据。

> 同步目录由程序管理，请不要手动编辑。

**私有仓库需要凭据**：设置里有「仓库账号 / 访问令牌」两个可选输入框，填了就会自动注入 HTTPS 地址，
不必配置系统级 git 凭据（凭据只存本机数据库，不会写进笔记仓库）。留空则回退到系统 Git 凭据管理器
（Windows Credential Manager / macOS Keychain）。SSH 地址仍走本机 SSH key。

## 分支约定

| 分支 | 用途 |
| --- | --- |
| `main` | 源代码 |
| `release` | 安装包与 `latest.json` 升级清单，由 `scripts/release.mjs` 维护 |
| `crab` | 真实同步联调用的笔记仓库分支（只放笔记与 assets，不放源码） |

## 发布与应用内升级

发布安装包到 `release` 分支：

```bash
node scripts/release.mjs --notes "本次更新说明"   # 构建 + 上传
node scripts/release.mjs --skip-build             # 只上传已构建产物
```

脚本会读取 `src-tauri/tauri.conf.json` 的版本号，把 `src-tauri/target/release/bundle/` 下的
`*-setup.exe`（macOS 上是 `*.dmg` / `*.app.tar.gz`）复制到 `release` 分支，并生成：

```json
{
  "version": "0.2.0",
  "notes": "本次更新说明",
  "assets": { "windows": { "file": "Crab_0.2.0_x64-setup.exe", "size": 12345678 } }
}
```

Windows 只发 NSIS 的 `setup.exe`（`bundle.targets` 里已去掉 msi），安装包与清单都只有一份。

升级过程是全静默的：下载 `setup.exe` 后，应用先退出，由升级助手（一个隐藏的 PowerShell 进程）
静默执行 `setup.exe /S`，装完再拉起新版本，全程不出现任何安装向导。助手脚本用
`-EncodedCommand` 传递，路径里有中文也不会乱码；每一步都记在数据目录的 `update.log` 里，出问题可查。

> 早期版本用 `cmd` 批处理里的 `start` 启动安装程序，某些环境下会弹出
> 「Windows 找不到 '\' 文件」的系统对话框，0.1.5 起已彻底去掉这条路径。

客户端在「设置 → 版本与更新」里点「检查更新」时，固定从官方仓库
`https://git.unissense.tech/mula/nex_crab.git` 的 `release` 分支拉取 `latest.json` 比较版本号
——**与用户自己的笔记同步仓库无关**，改了同步地址也不影响升级；发现新版本即可直接下载并启动安装程序
（安装前请保存工作）。升级不走第三方服务器，只要该仓库能访问就能升级。

## 快捷键

| 快捷键 | 功能 |
| --- | --- |
| `⌘/Ctrl + N` | 新建笔记 |
| `⌘/Ctrl + F` | 搜索 |
| `⌘/Ctrl + S` | 立即同步 |

## 项目结构

```
src/                      React 前端
  components/             三栏界面组件
  lib/api.ts              Tauri 命令封装 + 浏览器预览 mock
  styles/                 Looseleaf 官方主题与字体（MIT）
src-tauri/                Rust 核心
  src/db.rs               SQLite 存储
  src/sync.rs             Git 同步引擎
  src/markdown.rs         Markdown 解析与 frontmatter
  src/commands.rs         IPC 命令
docs/                     功能规格与架构说明
scripts/                  Looseleaf 组件同步脚本、图标生成脚本
```

## 许可

Looseleaf 的组件、插画与 Kevin Sans 字体为 MIT 许可（来自 [kevintngo/looseleaf](https://github.com/kevintngo/looseleaf)）。
