import fs from 'node:fs'
import path from 'node:path'

const dir = 'src/lib/ink/art/icons'
const files = fs.readdirSync(dir).filter((f) => f.endsWith('.ts') && f !== 'index.ts' && f !== 'aliases.ts')
const names = new Set()
for (const f of files) {
  const s = fs.readFileSync(path.join(dir, f), 'utf8')
  const re = /^  '?([a-z0-9-]+)'?: \{/gm
  let m
  while ((m = re.exec(s))) names.add(m[1])
}
const aliasSrc = fs.readFileSync(path.join(dir, 'aliases.ts'), 'utf8')
const alias = new Map()
const aliasRe = /"([a-z0-9-]+)":\s*\[([^\]]*)\]/g
let m
while ((m = aliasRe.exec(aliasSrc))) {
  for (const v of m[2].split(',').map((s) => s.trim().replace(/"/g, '')).filter(Boolean)) alias.set(v, m[1])
}
const resolve = (n) => alias.get(n) || n

function walk(d, out = []) {
  for (const e of fs.readdirSync(d, { withFileTypes: true })) {
    const p = path.join(d, e.name)
    if (e.isDirectory()) walk(p, out)
    else if (/\.tsx?$/.test(e.name)) out.push(p)
  }
  return out
}

const used = new Map()
for (const f of walk('src')) {
  const s = fs.readFileSync(f, 'utf8')
  const re = /<Icon\s+name=(?:"([^"]+)"|'([^']+)'|\{([^}]+)\})/g
  let mm
  while ((mm = re.exec(s))) {
    const n = mm[1] || mm[2]
    if (n) used.set(n, f)
    else used.set(`(expr ${mm[3].trim()})`, f)
  }
}

for (const [n, f] of used) {
  if (n.startsWith('(expr')) {
    console.log('EXPR', n, f)
    continue
  }
  const r = resolve(n)
  if (!names.has(r)) console.log('MISSING', n, '->', r, f)
}
console.log('checked', used.size, 'icon names')
