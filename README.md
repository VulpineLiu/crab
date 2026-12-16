# Crab

一款手绘纸感的 Markdown 笔记软件。底层 Rust，前端 React + Looseleaf 样式库，用你自己的 Git 仓库做多端同步。

- 界面支持中文 / English 切换（设置 → 语言）
- 功能规格：[docs/FEATURES.md](docs/FEATURES.md)
- 技术架构：[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
- 使用帮助：[docs/USAGE.md](docs/USAGE.md)
- 版本说明：[CHANGELOG.md](CHANGELOG.md)
- 开源协议：[GPL-3.0](LICENSE)（Copyright © 2026 mula.liu）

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
- 执行过 `scripts/release.mjs` 之后，本次发布的安装包还会按平台归档到
  `dist-release/macos/`、`dist-release/windows/`（构建目录埋得深，这里方便直接取用）

### 在 Mac 上交叉构建 Windows 安装包

不需要虚拟机，装齐 LLVM 工具链与 NSIS 即可：

```bash
brew install lld llvm makensis
cargo install cargo-xwin          # 拉取 Windows SDK / CRT（首次会下载）

export RUSTUP_TOOLCHAIN=stable    # 用 rustup 的工具链，Homebrew 的 rust 没有 Windows target
export PATH="$HOME/.cargo/bin:$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:/opt/homebrew/opt/llvm/bin:$PATH"
cd src-tauri && eval "$(cargo xwin env --target x86_64-pc-windows-msvc)" && cd ..
npx tauri build --target x86_64-pc-windows-msvc --bundles nsis
```

产物在 `src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis/`。
链接器换成 `lld-link`、CRT/SDK 由 `cargo-xwin` 提供，链接告警（找不到微软的 `.pdb`）可以忽略。
交叉编译时安装包本身不会签名（需要在 Windows 上用 `sign_command`），
`--target universal-apple-darwin` 的 mac 包另建。

### macOS 构建

Windows 无法交叉编译出可用的 `.app` / `.dmg`。在 Mac 上执行：

```bash
chmod +x scripts/build-macos.sh
./scripts/build-macos.sh
```

需要自签名（不上 Apple 开发者账号）时，先把签名身份放进钥匙串，再用环境变量传给构建：

```bash
security find-identity -v -p codesigning          # 查看本机可用的签名身份
APPLE_SIGNING_IDENTITY="Shift Local Signing" ./scripts/build-macos.sh
```

`.app` 与 `.dmg` 都会用这个身份签名（含 hardened runtime）。自签名没有 Apple 公证，
Gatekeeper 仍然会拦一次：首次打开用右键 →「打开」，或 `xattr -dr com.apple.quarantine /Applications/Crab.app`。

或推送 `v*` 标签 / 手动触发 `.github/workflows/build.yml`，由 GitHub Actions 在 macOS 上产出 Intel + Apple Silicon 通用包。

## 应用图标

图标为原创设计：圆角暖橙底 + 奶白色小螃蟹。源文件只有 `scripts/icon/crab.svg` 一份，改完直接重新生成全套：

```bash
npx tauri icon -o src-tauri/icons scripts/icon/crab.svg
```

`tauri icon` 自带 SVG 栅格化，不需要本机装 Chrome / rsvg。两条尺寸约定：

- **画布 1024，图块 820**（留白 20%）。macOS 的 Dock 靠留白决定图标的视觉大小，
  画满一圈就会比旁边的应用大一截。这个比例与 nex_shift 的 `TILE = 820` 对齐。
- **底色 `#FF6B35` 平涂**，不用渐变。同样与 shift 的 `TILE_INK` 一致：
  分层渐变会让两个产品看起来不像一家的。

## Git 同步设置

1. 新建一个空仓库（GitHub / GitLab / 自建 Git / 本地裸仓库均可）。
2. 打开 Crab → 设置 → 填写仓库地址与分支（默认 `main`）。
3. 点击「立即同步」。

Crab 自己不内置 git，**笔记同步**调用系统里的 git（应用内升级不用 git，见下文）。检测不到时设置页会给出
「安装 Git」按钮：macOS 走 Homebrew，Windows 走 winget（免管理员优先，实在需要才弹一次 UAC）。
装完立刻复验并接着同步，状态卡上会显示用的是哪一份 git 及版本号——Apple 自带、Homebrew、
Git for Windows 三者行为确有差异，排查同步问题时这是第一个要看的信息。
本机没有 Homebrew / winget 时按不动按钮，给的是对应的手动安装指引。
左下角的同步卡与设置页说同一件事：没填仓库就说没填，缺 git 就直接写明缺 git 并把「同步」按钮置灰，
不会再出现「同步已连接」和「未检测到 Git」同时挂着的情况。

标签是笔记的独立元数据（存在 frontmatter 的 `crab_tags` 里），在编辑器的标签栏增删不会改动正文；
正文里手写 `#标签` 也仍然会被识别。左侧栏标签区平时只摆一个管理开关，点开才会出现新建 `+` 与
重命名 / 删除入口（同时隐藏计数）；重命名会同步更新所有引用该标签的笔记，删除只摘掉标签、不删笔记。

### 编辑器渲染能力

预览与大纲对齐 leaf（RivoLink/leaf）的 viewer 能力：

- **表格**：GFM 分隔行的对齐（`:---:` / `---:`）生效，列宽按内容分配，超宽横向滚动
- **代码块**：语言别名映射（`py`/`ts`/`sh` 等）、行号、语言角标、悬停「复制代码」
- **LaTeX**：行内 `$…$`、块级 `$$…$$` 与 `latex`/`tex` 代码块都渲染成公式（KaTeX）；
  `$100 和 $200` 这类货币金额不会被误判成公式
- **Mermaid**：`mermaid` 代码块渲染成 SVG 图，主题跟随界面（墨夜用暗色配色），
  渲染失败时退回显示源码
- **大纲**：侧栏大纲按「层级 + 文字」对齐预览标题，滚动时高亮当前小节，
  点击跳转编辑区与预览区；围栏代码块里的 `# 注释` 不会被当成标题

### 图片

编辑区（编写 / 分屏）支持直接粘贴或拖入图片：文件会存到本机 `assets/` 目录，正文里只写相对路径
`![](assets/xxxx.png)`。同步时 `assets/` 目录随笔记一起提交，其它设备拉取后即可看到图片。
预览里点击图片会浮出「复制图片 / 复制图片链接」，复制的图片可以直接粘贴到其它应用。

工作原理：笔记被导出为带 frontmatter 的 Markdown 文件（`crab_id`、`crab_updated`、`crab_device` 等），提交到你的仓库。同步时先拉取远端、按时间戳合并，再把本地权威库重新生成文件并提交。双方同时修改时以远端为准，被覆盖的本机那一版会另存成一条 `原标题（本地副本）` 笔记，不丢数据。

多台设备（例如一台 Mac + 一台 Windows 指向同一个仓库）同时同步是被支持的：对端刚推过一次时会自动合并再推，
分支名大小写不一致时以远端为准，多个客户端也不会同时写同一个同步目录。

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
  "assets": {
    "windows": { "file": "Crab_0.2.0_x64-setup.exe", "size": 12345678, "sha256": "…" }
  }
}
```

`sha256` 是客户端校验安装包用的指纹，缺这个字段时校验退化成只比大小。

一次构建只产出当前平台的安装包，所以在一台机器上只能刷新一个平台：脚本只替换自己构建到的平台，
另一个平台在 `release` 分支上已有的安装包与清单条目会原样保留（在 Mac 上发布不会弄坏 Windows 的升级）。
通用二进制（`--target universal-apple-darwin`）的产物在 `target/universal-apple-darwin/release/bundle/`，脚本一并扫描。

Windows 只发 NSIS 的 `setup.exe`（`bundle.targets` 里已去掉 msi），安装包与清单都只有一份。

升级全程在应用内完成，不需要用户碰安装包：

- **Windows**：应用先退出，由升级助手静默执行 `setup.exe /S`，装完拉起新版本，不出现任何安装向导。
- **macOS**：应用先退出，升级助手 `hdiutil attach` 挂载 dmg，用 `ditto` 把新 `.app`
  原地覆盖到当前安装位置（`ditto` 会保留符号链接、扩展属性与代码签名），卸载镜像后拉起新版本。
  替换前先把旧版本挪到一边，失败就回滚，不会出现「新旧都不在」的真空；
  实在替换不了（例如装在不可写的目录）才退回挂载 dmg 让用户自己拖。

助手是 Crab 自己复制出来的一份程序（放在数据目录），不经过任何脚本解释器——
生成 `.bat`/`.ps1` 再交给系统解释器执行，会被杀软当成高危行为拦下。
每一步都记在数据目录的 `update.log` 里，出问题可查。

> 早期版本用 `cmd` 批处理里的 `start` 启动安装程序，某些环境下会弹出
> 「Windows 找不到 '\\' 文件」的系统对话框，0.1.5 起已彻底去掉这条路径。

当前版本号常驻左下角的同步面板（收拢态挂在 logo 提示里）。「设置 → 版本与更新」里点「检查更新」时，固定从官方仓库
`https://git.unissense.tech/mula/nex_crab.git` 的 `release` 分支拉取 `latest.json` 比较版本号
——**与用户自己的笔记同步仓库无关**，改了同步地址也不影响升级；发现新版本即可直接下载并启动安装程序
（安装前请保存工作）。升级不走第三方服务器，只要该仓库能访问就能升级。

升级通道是**两个 HTTP GET**，不再是 `git clone`：清单取
`/raw/branch/release/latest.json`（几百字节），安装包只取当前平台那一个文件，地址由清单地址推导
（`CRAB_UPDATE_URL` 可整条覆盖，测试与生产因此走同一条代码路径）。这样没有 git 的机器也能升级，
每次检查更新也不再搬整条分支的历史（旧的 git 缓存实测长到 143 MB）。
HTTP 客户端用系统自带的那一个（macOS/Linux `curl`，Windows `Invoke-WebRequest`），
不引入额外的 TLS 依赖。下载完按清单里的 `sha256` 与大小核对，装之前再核一次——
中间那段时间安装包躺在一个可写目录里；校验不过就地删掉，下次重新下载。
缓存目录只保留当前要装的包，旧的随下载完成一并清走。

## 快捷键

| 快捷键 | 功能 |
| --- | --- |
| `⌘/Ctrl + N` | 编写（新建笔记） |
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

本项目以 [GPL-3.0](LICENSE) 协议开源，版权归 [mula.liu](https://github.com/VulpineLiu) 所有。

Looseleaf 的组件、插画与 Kevin Sans 字体为 MIT 许可（来自 [kevintngo/looseleaf](https://github.com/kevintngo/looseleaf)）。
