import { convertFileSrc } from '@tauri-apps/api/core'
import { isTauri } from './api'

/**
 * 图片存在本地 assets 目录，正文里只记相对路径（assets/xxx.png），
 * 这样同一份 Markdown 在任意设备、任意仓库路径下都能定位到图片。
 */
let root = ''

export function setAssetRoot(dir: string) {
  root = dir.trim()
}

export function assetRoot() {
  return root
}

const sepOf = (dir: string) => (dir.includes('\\') ? '\\' : '/')

/** 把正文里的相对图片路径换成 WebView 可加载的地址 */
export function assetUrl(rel: string): string {
  const clean = rel.replace(/^\.\//, '')
  if (!clean.startsWith('assets/')) return rel
  if (!isTauri || !root) return rel
  const sep = sepOf(root)
  const file = clean.slice('assets/'.length).replace(/\//g, sep)
  return convertFileSrc(`${root}${sep}${file}`)
}

export function isLocalAsset(rel: string): boolean {
  return /^\.?\/?assets\//.test(rel.trim())
}

/** 复制图片到剪贴板时必须交给系统一份可解码的 PNG；
 *  直接用 fetch 得到的 Blob 在 WebView2 里会被 ClipboardItem 拒绝，
 *  统一经 canvas 重编码一次最稳（顺带把 jpeg/webp 也转成 PNG）。 */
export async function toPngBlob(blob: Blob): Promise<Blob> {
  const url = URL.createObjectURL(blob)
  try {
    const img = new Image()
    await new Promise<void>((resolve, reject) => {
      img.onload = () => resolve()
      img.onerror = () => reject(new Error('图片解码失败'))
      img.src = url
    })
    const w = img.naturalWidth
    const h = img.naturalHeight
    if (!w || !h) throw new Error('图片尺寸无效')
    const canvas = document.createElement('canvas')
    canvas.width = w
    canvas.height = h
    const ctx = canvas.getContext('2d')
    if (!ctx) throw new Error('无法创建画布')
    ctx.drawImage(img, 0, 0)
    const out = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/png'))
    if (!out) throw new Error('图片转换失败')
    return out
  } finally {
    URL.revokeObjectURL(url)
  }
}

export async function copyImageToClipboard(src: string): Promise<void> {
  const blob = await (await fetch(src)).blob()
  const png = await toPngBlob(blob)
  if (typeof ClipboardItem === 'undefined' || !navigator.clipboard?.write) {
    throw new Error('当前系统不支持图片剪贴板')
  }
  await navigator.clipboard.write([new ClipboardItem({ 'image/png': png })])
}
export function readFileAsDataUrl(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result || ''))
    reader.onerror = () => reject(reader.error ?? new Error('读取文件失败'))
    reader.readAsDataURL(file)
  })
}

export function extFromMime(mime: string): string {
  const sub = (mime.split('/')[1] || 'png').toLowerCase()
  if (sub === 'jpeg') return 'jpg'
  if (sub === 'svg+xml') return 'svg'
  return /^[a-z0-9]{2,5}$/.test(sub) ? sub : 'png'
}
