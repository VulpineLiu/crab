import { useEffect, useState } from 'react'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Switch } from '@/components/ui/switch'
import {
  Dialog, DialogBody, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle,
} from '@/components/ui/dialog'
import { commands, type Settings, type SyncStatus, type UpdateInfo } from '@/lib/api'

interface Props {
  open: boolean
  onOpenChange: (v: boolean) => void
  settings: Settings
  onSave: (patch: Partial<Settings>) => Promise<void>
  sync: SyncStatus
  onSyncNow: () => void
}

export function SettingsDialog({ open, onOpenChange, settings, onSave, sync, onSyncNow }: Props) {
  const [draft, setDraft] = useState(settings)
  const [saving, setSaving] = useState(false)
  const [version, setVersion] = useState('')
  const [update, setUpdate] = useState<UpdateInfo | null>(null)
  const [updateError, setUpdateError] = useState('')
  const [checking, setChecking] = useState(false)
  const [installing, setInstalling] = useState(false)

  useEffect(() => {
    void commands.appVersion().then(setVersion).catch(() => setVersion(''))
  }, [])

  const checkUpdate = async () => {
    setChecking(true)
    setUpdateError('')
    try {
      const info = await commands.checkUpdate()
      setUpdate(info)
      if (!info.has_update) setUpdateError('')
    } catch (e) {
      setUpdate(null)
      setUpdateError(String(e))
    } finally { setChecking(false) }
  }

  const installUpdate = async () => {
    if (!update?.asset) return
    setInstalling(true)
    setUpdateError('')
    try {
      await commands.installUpdate(update.asset)
    } catch (e) {
      setUpdateError(String(e))
      setInstalling(false)
    }
  }

  const openDialog = (v: boolean) => {
    if (v) { setDraft(settings); setUpdate(null); setUpdateError('') }
    onOpenChange(v)
  }

  const save = async () => {
    setSaving(true)
    try {
      await onSave(draft)
      onOpenChange(false)
    } finally { setSaving(false) }
  }

  return (
    <Dialog open={open} onOpenChange={openDialog}>
      <DialogContent className="max-w-lg">
        <DialogHeader>
          <DialogTitle>设置</DialogTitle>
          <DialogDescription>外观、Git 同步与数据安全</DialogDescription>
        </DialogHeader>
        <DialogBody>
          <div className="settings-grid">
            <div>
              <label className="field-label">主题</label>
              <div className="segmented">
                {([['paper', '纸张白'], ['sepia', '羊皮纸'], ['ink', '墨夜']] as const).map(([value, label]) => (
                  <Button key={value} size="sm" variant={draft.theme === value ? 'default' : 'outline'} onClick={() => setDraft({ ...draft, theme: value })}>{label}</Button>
                ))}
              </div>
            </div>
            <div>
              <label className="field-label">界面密度</label>
              <div className="segmented">
                {([['comfortable', '舒适'], ['calm', '安静'], ['compact', '紧凑']] as const).map(([value, label]) => (
                  <Button key={value} size="sm" variant={draft.density === value ? 'default' : 'outline'} onClick={() => setDraft({ ...draft, density: value })}>{label}</Button>
                ))}
              </div>
            </div>

            <div style={{ borderTop: '1px dashed var(--ll-pencil-mark)', paddingTop: 14 }}>
              <label className="field-label">Git 仓库地址</label>
              <Input
                className="field-input"
                value={draft.repo_url}
                onChange={(e) => setDraft({ ...draft, repo_url: e.target.value })}
                placeholder="https://github.com/you/notes.git 或本地路径"
              />
              <p style={{ fontSize: 11, color: 'var(--ll-ink-muted)', margin: '6px 0 0' }}>
                每次同步会把笔记写成带 frontmatter 的 Markdown 文件，提交到你指定的仓库。支持 HTTPS / SSH / 本地裸仓库。
              </p>
            </div>
            <div>
              <label className="field-label">仓库账号（可选）</label>
              <Input
                className="field-input"
                value={draft.git_user}
                onChange={(e) => setDraft({ ...draft, git_user: e.target.value })}
                placeholder="GitHub / Gitea 用户名"
                autoComplete="off"
              />
            </div>
            <div>
              <label className="field-label">访问令牌 / 密码（可选）</label>
              <Input
                className="field-input"
                type="password"
                value={draft.git_token}
                onChange={(e) => setDraft({ ...draft, git_token: e.target.value })}
                placeholder="Personal Access Token"
                autoComplete="off"
              />
              <p style={{ fontSize: 11, color: 'var(--ll-ink-muted)', margin: '6px 0 0' }}>
                私有仓库才需要填写；留空时交给系统 Git 凭据管理器。凭据只存在本机数据库，不会写进笔记仓库。
              </p>
            </div>
            <div>
              <label className="field-label">分支</label>
              <Input className="field-input" value={draft.branch} onChange={(e) => setDraft({ ...draft, branch: e.target.value })} placeholder="main" />
            </div>
            <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
              <Switch checked={draft.auto_sync} onCheckedChange={(v) => setDraft({ ...draft, auto_sync: v })} id="auto-sync" />
              <label htmlFor="auto-sync" style={{ fontSize: 13 }}>自动同步</label>
              <Input className="field-input w-20" type="number" min={1} value={draft.sync_interval} onChange={(e) => setDraft({ ...draft, sync_interval: Number(e.target.value) })} />
              <span style={{ fontSize: 12, color: 'var(--ll-ink-muted)' }}>分钟</span>
            </div>

            <div style={{ border: '1.5px dashed var(--ll-pencil-mark)', borderRadius: '8px 13px 9px 12px', padding: 10, fontSize: 12 }}>
              <div>状态：<strong>{sync.configured ? '已连接' : '未配置'}</strong></div>
              <div style={{ color: 'var(--ll-ink-muted)' }}>{sync.repo || '尚未指定仓库'}</div>
              {sync.last_sync && <div style={{ color: 'var(--ll-ink-muted)' }}>上次同步：{new Date(sync.last_sync).toLocaleString('zh-CN')}</div>}
              {sync.error && <div style={{ color: 'var(--ll-red)' }}>{sync.error}</div>}
              <div style={{ marginTop: 8 }}><Button size="xs" variant="outline" onClick={onSyncNow} disabled={sync.running}>{sync.running ? '同步中…' : '立即同步'}</Button></div>
            </div>

            <div style={{ borderTop: '1px dashed var(--ll-pencil-mark)', paddingTop: 14 }}>
              <label className="field-label">版本与更新</label>
              <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
                <span style={{ fontSize: 12 }}>当前版本 <strong>v{version || '—'}</strong></span>
                <Button size="xs" variant="outline" onClick={checkUpdate} disabled={checking}>
                  {checking ? '检查中…' : '检查更新'}
                </Button>
                {update?.has_update && (
                  <Button size="xs" onClick={installUpdate} disabled={installing}>
                    {installing ? '正在启动安装…' : `升级到 v${update.latest}`}
                  </Button>
                )}
              </div>
              {update && !update.has_update && !updateError && (
                <p style={{ fontSize: 11, color: 'var(--ll-ink-muted)', margin: '6px 0 0' }}>已是最新版本（远端 v{update.latest}）。</p>
              )}
              {update?.has_update && (
                <p style={{ fontSize: 11, color: 'var(--ll-ink-muted)', margin: '6px 0 0' }}>
                  新版本 v{update.latest}{update.size > 0 ? ` · ${(update.size / 1048576).toFixed(1)} MB` : ''}
                  {update.notes ? ` · ${update.notes}` : ''}
                </p>
              )}
              {updateError && <p style={{ fontSize: 11, color: 'var(--ll-red)', margin: '6px 0 0' }}>{updateError}</p>}
              <p style={{ fontSize: 11, color: 'var(--ll-ink-muted)', margin: '6px 0 0' }}>
                升级固定从官方仓库的 <code>release</code> 分支读取，与上面的同步仓库无关。
              </p>
            </div>
          </div>
        </DialogBody>
        <DialogFooter>
          <Button variant="ghost" onClick={() => onOpenChange(false)}>取消</Button>
          <Button onClick={save} disabled={saving}>{saving ? '保存中…' : '保存'}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
