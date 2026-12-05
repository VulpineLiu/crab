/**
 * 从 Looseleaf 官方 shadcn registry 拉取组件源码到本项目。
 * 等价于 `npx shadcn add @looseleaf/...`，但不依赖交互式 CLI。
 * 用法: node scripts/install-looseleaf.mjs
 */
import fs from 'node:fs/promises'
import path from 'node:path'

const BASE = 'https://kevintngo.github.io/looseleaf/r'
const ROOT = path.resolve(import.meta.dirname, '..')
const SEEDS = [
  'button', 'input', 'textarea', 'badge', 'switch', 'tabs', 'dialog',
  'sidebar', 'scroll-area', 'separator', 'tooltip', 'dropdown-menu',
  'looseleaf-theme', 'font-kevin-sans', 'ink', 'paper', 'icon', 'field-class',
]
const seen = new Set()
const deps = new Set()
const devDeps = new Set()
let cssText = ''

function serializeCss(obj) {
  let out = ''
  for (const [key, value] of Object.entries(obj || {})) {
    if (value === null || value === undefined || value === '') {
      out += `${key};\n`
    } else if (typeof value !== 'object') {
      out += `${key}: ${value};\n`
    } else if (Object.keys(value).length === 0) {
      // 空规则：@import / @custom-variant 输出语句，其他选择器跳过（避免生成非法 CSS）
      out += key.startsWith('@') ? `${key};\n` : ''
    } else {
      out += `${key} {\n${serializeCss(value).split('\n').map(l => l ? '  ' + l : l).join('\n')}}\n`
    }
  }
  return out
}

async function fetchItem(name) {
  if (seen.has(name)) return
  seen.add(name)
  const url = `${BASE}/${name}.json`
  const res = await fetch(url)
  if (!res.ok) {
    console.warn(`[skip] ${name}: HTTP ${res.status}`)
    return
  }
  const item = await res.json()
  for (const d of item.dependencies || []) deps.add(d)
  for (const d of item.devDependencies || []) devDeps.add(d)
  if (item.css) cssText += `/* ---- ${name} ---- */\n${serializeCss(item.css)}\n`

  for (const file of item.files || []) {
    const target = path.join(ROOT, file.path)
    await fs.mkdir(path.dirname(target), { recursive: true })
    await fs.writeFile(target, file.content, 'utf8')
    console.log(`[file] ${file.path}`)
  }
  for (const dep of item.registryDependencies || []) {
    const depName = decodeURIComponent(dep.split('/').pop().replace(/\.json$/, ''))
    await fetchItem(depName)
  }
}

for (const seed of SEEDS) await fetchItem(seed)

await fs.mkdir(path.join(ROOT, 'src/styles'), { recursive: true })
await fs.writeFile(path.join(ROOT, 'src/styles/looseleaf-theme.css'), cssText, 'utf8')
await fs.writeFile(
  path.join(ROOT, '.tmp/looseleaf-deps.json'),
  JSON.stringify({ dependencies: [...deps].sort(), devDependencies: [...devDeps].sort() }, null, 2),
  'utf8'
)
console.log('DONE. deps:', [...deps].sort().join(', '))
