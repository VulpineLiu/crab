#!/usr/bin/env node
/**
 * 发布安装包到 release 分支。
 *
 * 用法：
 *   node scripts/release.mjs                 # 构建 + 发布当前平台
 *   node scripts/release.mjs --skip-build    # 只发布已构建好的产物
 *   node scripts/release.mjs --notes "第一行\n- 条目"        # 支持 \n 换行与 - 列表
 *   node scripts/release.mjs --notes-file notes.md           # 从文件读多行说明
 *
 * 产物目录：src-tauri/target/release/bundle/
 * 发布分支结构：
 *   latest.json
 *   Crab_0.1.0_x64-setup.exe
 *   Crab_0.1.0_aarch64.dmg
 */
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import process from 'node:process'

const ROOT = path.resolve(import.meta.dirname, '..')
const BUNDLE = path.join(ROOT, 'src-tauri', 'target', 'release', 'bundle')
const WORK = path.join(ROOT, '.release-work')
const BRANCH = 'release'

const args = process.argv.slice(2)
const skipBuild = args.includes('--skip-build')
const notesIdx = args.indexOf('--notes')
const notesFileIdx = args.indexOf('--notes-file')

// 更新说明是多行纯文本：命令行里写 \n 转成真换行，也可以直接用文件，
// 免得在 shell 里为了换行反复折腾引号
function readNotes() {
  if (notesFileIdx >= 0) {
    const file = args[notesFileIdx + 1]
    if (!file) throw new Error('--notes-file 后面要跟文件路径')
    return fs.readFileSync(path.resolve(ROOT, file), 'utf8')
  }
  if (notesIdx >= 0) {
    const raw = args[notesIdx + 1]
    if (!raw) throw new Error('--notes 后面要跟说明文字')
    return raw.replace(/\\n/g, '\n').replace(/\\t/g, '\t')
  }
  return ''
}
const notes = readNotes()

const sh = (cmd, cmdArgs, opts = {}) =>
  execFileSync(cmd, cmdArgs, { cwd: ROOT, stdio: 'inherit', ...opts })

function readVersion() {
  const conf = JSON.parse(fs.readFileSync(path.join(ROOT, 'src-tauri', 'tauri.conf.json'), 'utf8'))
  return conf.version
}

function remoteUrl() {
  const out = execFileSync('git', ['remote', 'get-url', 'origin'], { cwd: ROOT, encoding: 'utf8' }).trim()
  return out
}

function collectAssets(version) {
  const found = []
  const add = (dir, match) => {
    const full = path.join(BUNDLE, dir)
    if (!fs.existsSync(full)) return
    for (const f of fs.readdirSync(full)) {
      if (match.test(f)) found.push({ dir, file: f, path: path.join(full, f) })
    }
  }
  // Windows 只发 NSIS 的 setup.exe（msi 已不再构建，也不上传）
  add('nsis', /-setup\.exe$/i)
  add('dmg', /\.dmg$/i)
  add('macos', /\.app\.tar\.gz$/i)
  // 只发布本次版本的产物：bundle 目录里可能残留旧版本安装包
  const current = found.filter((a) => a.file.includes(version))
  if (current.length === 0) {
    throw new Error(`没有在 ${BUNDLE} 找到 v${version} 的安装包，请先执行 npm run tauri build`)
  }
  found.length = 0
  found.push(...current)
  // 文件名带上版本号，便于多版本共存
  for (const a of found) {
    if (!a.file.includes(version)) {
      const ext = a.file.endsWith('.app.tar.gz') ? '.app.tar.gz' : path.extname(a.file)
      const base = a.file.slice(0, a.file.length - ext.length)
      a.target = `${base.replace(/_\d+\.\d+\.\d+$/, '')}_${version}${ext}`
    } else {
      a.target = a.file
    }
  }
  return found
}

function prepareWorktree(url) {
  if (!fs.existsSync(path.join(WORK, '.git'))) {
    fs.rmSync(WORK, { recursive: true, force: true })
    try {
      execFileSync('git', ['clone', '--branch', BRANCH, '--single-branch', url, WORK], { cwd: ROOT, stdio: 'pipe' })
    } catch {
      fs.mkdirSync(WORK, { recursive: true })
      execFileSync('git', ['init'], { cwd: WORK, stdio: 'pipe' })
      execFileSync('git', ['checkout', '--orphan', BRANCH], { cwd: WORK, stdio: 'pipe' })
      execFileSync('git', ['remote', 'add', 'origin', url], { cwd: WORK, stdio: 'pipe' })
    }
  } else {
    execFileSync('git', ['fetch', 'origin', BRANCH], { cwd: WORK, stdio: 'pipe' })
    execFileSync('git', ['reset', '--hard', 'FETCH_HEAD'], { cwd: WORK, stdio: 'pipe' })
  }
  execFileSync('git', ['config', 'user.email', 'release@crab.local'], { cwd: WORK, stdio: 'pipe' })
  execFileSync('git', ['config', 'user.name', 'Crab Release'], { cwd: WORK, stdio: 'pipe' })
}

const version = readVersion()
console.log(`\n▸ 发布 Crab v${version}`)

if (!skipBuild) {
  console.log('▸ 构建安装包（npm run tauri build）')
  sh('npm', ['run', 'tauri', 'build'])
}

const assets = collectAssets(version)
console.log(`▸ 找到 ${assets.length} 个安装包`)
for (const a of assets) console.log(`   · ${a.file} (${(fs.statSync(a.path).size / 1048576).toFixed(1)} MB)`)

const url = remoteUrl()
console.log(`▸ 准备 ${BRANCH} 分支（${url}）`)
prepareWorktree(url)

const manifestPath = path.join(WORK, 'latest.json')
const previous = fs.existsSync(manifestPath) ? JSON.parse(fs.readFileSync(manifestPath, 'utf8')) : { assets: {} }
const manifest = {
  version,
  notes: notes || previous.notes || '',
  released_at: new Date().toISOString(),
  assets: {},
}

// 发布分支只保留本次的安装包：清掉上一版残留（尤其是已不再发布的 msi）
const keep = new Set(assets.map((a) => a.target))
for (const f of fs.readdirSync(WORK)) {
  if (/\.(exe|msi|dmg)$/i.test(f) || /\.app\.tar\.gz$/i.test(f)) {
    if (!keep.has(f)) fs.rmSync(path.join(WORK, f), { force: true })
  }
}

// 同一平台可能有多个产物，优先取 setup.exe：它支持 /S 静默安装，应用内升级才能做到无感
const rank = (file) => (/-setup\.exe$/i.test(file) ? 3 : /\.msi$/i.test(file) ? 2 : 1)
for (const a of assets) {
  fs.copyFileSync(a.path, path.join(WORK, a.target))
  const key = a.target.endsWith('.dmg') || a.target.endsWith('.app.tar.gz') ? 'macos' : 'windows'
  const prevRank = manifest.assets[key] ? rank(manifest.assets[key].file) : 0
  if (rank(a.target) >= prevRank) {
    manifest.assets[key] = { file: a.target, size: fs.statSync(a.path).size }
  }
}

fs.writeFileSync(manifestPath, JSON.stringify(manifest, null, 2) + '\n')
fs.writeFileSync(path.join(WORK, 'README.md'), `# Crab 发布分支\n\n本分支只存放安装包与 latest.json，由 \`scripts/release.mjs\` 自动维护。\n\n- 当前版本：v${version}\n- 更新时间：${manifest.released_at}\n`)

execFileSync('git', ['add', '-A'], { cwd: WORK, stdio: 'inherit' })
execFileSync('git', ['commit', '-m', `release v${version}`], { cwd: WORK, stdio: 'inherit' })
execFileSync('git', ['push', '-u', 'origin', BRANCH], { cwd: WORK, stdio: 'inherit' })
console.log(`\n✓ v${version} 已发布到 ${BRANCH} 分支\n`)
