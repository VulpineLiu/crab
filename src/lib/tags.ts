// 标签解析：与 Rust 端 markdown::extract_tags 保持一致的边界规则。
// 允许 #标签 出现在行首、空白之后，或紧跟在中文/中文标点之后（中文写作常不留空格）。
const BOUNDARY = '\\s\\p{Script=Han}，。、；：！？（）【】《》「」『』·…—'
const TAG_RE = new RegExp(`(?:^|[${BOUNDARY}])#([\\p{L}\\p{N}_/-]+)`, 'gu')

export function extractTags(content: string): string[] {
  const out: string[] = []
  TAG_RE.lastIndex = 0
  let m: RegExpExecArray | null
  while ((m = TAG_RE.exec(content))) {
    const tag = m[1]
    if (tag && !out.includes(tag)) out.push(tag)
    // 允许「#a#b」这种连续写法，回退一个字符继续找
    TAG_RE.lastIndex = m.index + m[0].length
  }
  return out
}

/** 合并标签：保留原有顺序，追加新出现的 */
export function mergeTags(current: string[], incoming: string[]): string[] {
  const out = [...current]
  for (const t of incoming) {
    if (t && !out.includes(t)) out.push(t)
  }
  return out
}

/** 从正文里摘掉某个标签（含中文边界），返回新正文 */
export function stripTag(content: string, tag: string): { content: string; removed: boolean } {
  const esc = tag.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
  const re = new RegExp(`(^|[${BOUNDARY}])#${esc}[ \\t]*(?=$|[${BOUNDARY}])`, 'gu')
  if (!re.test(content)) return { content, removed: false }
  const next = content.replace(re, '$1').replace(/[ \t]+$/gm, '').trimEnd()
  return { content: next, removed: true }
}
