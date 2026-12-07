/**
 * 更新说明的排版渲染。
 *
 * release 分支的 latest.json 里 notes 是一段纯文本，之前直接塞进一行 `<p>`，
 * 换行会被 HTML 压成空格，`- 条目` 也只是普通字符。这里按行解析成
 * 标题 / 段落 / 无序列表 / 有序列表，并支持 **粗体** 与 `代码` 两种行内标记。
 */

type Block =
  | { kind: 'heading'; text: string }
  | { kind: 'p'; text: string }
  | { kind: 'ul'; items: string[] }
  | { kind: 'ol'; items: string[] }

const BULLET = /^\s*[-*+·•]\s+(.*)$/
const ORDERED = /^\s*\d+[.)]\s+(.*)$/
const HEADING = /^\s*#{1,6}\s+(.*)$/

export function parseReleaseNotes(raw: string): Block[] {
  // 先逐行定性，再合并同类列表项，避免「上一行是列表」这类跨行状态
  const lines = raw.replace(/\r\n?/g, '\n').split('\n')
  const blocks: Block[] = []

  for (const line of lines) {
    const text = line.trim()
    if (!text) continue

    const heading = HEADING.exec(text)
    if (heading) {
      blocks.push({ kind: 'heading', text: heading[1].trim() })
      continue
    }

    const bullet = BULLET.exec(text)
    if (bullet) {
      const last = blocks[blocks.length - 1]
      if (last && last.kind === 'ul') last.items.push(bullet[1].trim())
      else blocks.push({ kind: 'ul', items: [bullet[1].trim()] })
      continue
    }

    const ordered = ORDERED.exec(text)
    if (ordered) {
      const last = blocks[blocks.length - 1]
      if (last && last.kind === 'ol') last.items.push(ordered[1].trim())
      else blocks.push({ kind: 'ol', items: [ordered[1].trim()] })
      continue
    }

    blocks.push({ kind: 'p', text })
  }
  return blocks
}

/** 只认 **粗体** 与 `代码`，其余原样输出——更新说明没必要上完整的 Markdown */
function inline(text: string) {
  const nodes: Array<{ bold?: string; code?: string; plain?: string }> = []
  let rest = text
  const re = /\*\*([^*]+)\*\*|`([^`]+)`/
  while (rest) {
    const m = re.exec(rest)
    if (!m) break
    if (m.index > 0) nodes.push({ plain: rest.slice(0, m.index) })
    nodes.push(m[1] !== undefined ? { bold: m[1] } : { code: m[2] })
    rest = rest.slice(m.index + m[0].length)
  }
  if (rest) nodes.push({ plain: rest })
  return nodes.map((n, i) => {
    if (n.bold !== undefined) return <strong key={i}>{n.bold}</strong>
    if (n.code !== undefined) return <code key={i}>{n.code}</code>
    return <span key={i}>{n.plain}</span>
  })
}

export function ReleaseNotes({ text }: { text: string }) {
  const blocks = parseReleaseNotes(text)
  if (!blocks.length) return null
  return (
    <div className="release-notes">
      {blocks.map((b, i) => {
        if (b.kind === 'heading') return <p key={i} className="release-notes-head">{inline(b.text)}</p>
        if (b.kind === 'p') return <p key={i}>{inline(b.text)}</p>
        const items = b.items.map((it, j) => <li key={j}>{inline(it)}</li>)
        return b.kind === 'ul' ? <ul key={i}>{items}</ul> : <ol key={i}>{items}</ol>
      })}
    </div>
  )
}
