import { useEffect, useRef, useState } from 'react'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Switch } from '@/components/ui/switch'
import {
  Dialog, DialogBody, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle,
} from '@/components/ui/dialog'
import { commands, type Settings, type SyncStatus, type UpdateInfo } from '@/lib/api'
import { ReleaseNotes } from '@/components/ReleaseNotes'
import { useI18n, type Lang } from '@/lib/i18n'

interface Props {
  open: boolean
  onOpenChange: (v: boolean) => void
  settings: Settings
  onSave: (patch: Partial<Settings>) => Promise<void>
  sync: SyncStatus
  syncing: boolean
  onSyncNow: () => void
  /** 启动时已经查过一次，结果由 App 持有，打开设置直接显示 */
  update: UpdateInfo | null
  checking: boolean
  /** 手动检查：返回错误文案，成功返回空串 */
  onCheckUpdate: () => Promise<string>
}

export function SettingsDialog({ open, onOpenChange, settings, onSave, sync, syncing, onSyncNow, update, checking, onCheckUpdate }: Props) {
  const { t, locale } = useI18n()
  const [draft, setDraft] = useState(settings)
  const [saving, setSaving] = useState(false)
  const [version, setVersion] = useState('')
  const [updateError, setUpdateError] = useState('')
  const [installing, setInstalling] = useState(false)

  // 对话框是程序化打开的（侧栏按钮），Radix 不会触发 onOpenChange，
  // 所以必须在 open 变 true 时主动把草稿对齐到最新设置；
  // 否则字段是挂载时的空值，一点保存就把仓库地址/令牌清空。
  const latest = useRef(settings)
  latest.current = settings

  useEffect(() => {
    if (!open) return
    setDraft(latest.current)
    setUpdateError('')
  }, [open])

  useEffect(() => {
    void commands.appVersion().then(setVersion).catch(() => setVersion(''))
  }, [])

  // 更新说明排在设置最底下，从首页提示点进来时直接滚过去，省得用户自己找
  useEffect(() => {
    if (!open || !update?.has_update) return
    const id = window.setTimeout(() => {
      document.querySelector('.update-notes')?.scrollIntoView({ block: 'center', behavior: 'smooth' })
    }, 80)
    return () => window.clearTimeout(id)
  }, [open, update])

  const checkUpdate = async () => {
    setUpdateError('')
    const error = await onCheckUpdate()
    if (error) setUpdateError(error)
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
    if (v) { setDraft(settings); setUpdateError('') }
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
      <DialogContent className="max-w-xl">
        <DialogHeader>
          <DialogTitle>{t('settings.title')}</DialogTitle>
          <DialogDescription>{t('settings.desc')}</DialogDescription>
        </DialogHeader>
        <DialogBody className="max-h-[min(74dvh,44rem)] overflow-x-hidden">
          <div className="settings-grid">
            <div className="settings-options">
              <div className="settings-option-row">
                <label className="field-label">{t('settings.theme')}</label>
                <div className="segmented">
                  {(['paper', 'sepia', 'ink'] as const).map((value) => (
                    <Button key={value} size="sm" variant={draft.theme === value ? 'default' : 'outline'} onClick={() => setDraft({ ...draft, theme: value })}>{t(`settings.theme.${value}` as const)}</Button>
                  ))}
                </div>
              </div>
              <div className="settings-option-row">
                <label className="field-label">{t('settings.density')}</label>
                <div className="segmented">
                  {(['comfortable', 'calm', 'compact'] as const).map((value) => (
                    <Button key={value} size="sm" variant={draft.density === value ? 'default' : 'outline'} onClick={() => setDraft({ ...draft, density: value })}>{t(`settings.density.${value}` as const)}</Button>
                  ))}
                </div>
              </div>
              <div className="settings-option-row">
                <label className="field-label">{t('settings.language')}</label>
                <div className="segmented">
                  {([['zh', '中文'], ['en', 'English']] as const).map(([value, label]) => (
                    <Button key={value} size="sm" variant={draft.language === value ? 'default' : 'outline'} onClick={() => setDraft({ ...draft, language: value as Lang })}>{label}</Button>
                  ))}
                </div>
              </div>
            </div>

            <div className="settings-block">
              <label className="field-label">{t('settings.repo')}</label>
              <Input
                className="field-input"
                value={draft.repo_url}
                onChange={(e) => setDraft({ ...draft, repo_url: e.target.value })}
                placeholder={t('settings.repoPlaceholder')}
              />
              <div className="settings-row-3">
                <div>
                  <label className="field-label">{t('settings.user')}</label>
                  <Input
                    className="field-input"
                    value={draft.git_user}
                    onChange={(e) => setDraft({ ...draft, git_user: e.target.value })}
                    placeholder={t('settings.userPlaceholder')}
                    autoComplete="off"
                  />
                </div>
                <div>
                  <label className="field-label">{t('settings.token')}</label>
                  <Input
                    className="field-input"
                    type="password"
                    value={draft.git_token}
                    onChange={(e) => setDraft({ ...draft, git_token: e.target.value })}
                    placeholder={t('settings.tokenPlaceholder')}
                    autoComplete="off"
                  />
                </div>
                <div>
                  <label className="field-label">{t('settings.branch')}</label>
                  <Input className="field-input" value={draft.branch} onChange={(e) => setDraft({ ...draft, branch: e.target.value })} placeholder="main" />
                </div>
              </div>
              <p className="field-hint">{t('settings.repoHint')}</p>
              <p className="field-hint">{t('settings.tokenHint')}</p>
              <div className="settings-inline">
                <Switch checked={draft.auto_sync} onCheckedChange={(v) => setDraft({ ...draft, auto_sync: v })} id="auto-sync" />
                <label htmlFor="auto-sync" style={{ fontSize: 13 }}>{t('settings.autoSync')}</label>
                <Input className="field-input field-num" type="number" min={1} value={draft.sync_interval} onChange={(e) => setDraft({ ...draft, sync_interval: Number(e.target.value) })} />
                <span style={{ fontSize: 12, color: 'var(--ll-ink-muted)' }}>{t('settings.minutes')}</span>
              </div>
            </div>

            <div style={{ border: '1.5px dashed var(--ll-pencil-mark)', borderRadius: '8px 13px 9px 12px', padding: 10, fontSize: 12 }}>
              <div>{t('settings.status', { state: sync.configured ? t('settings.connected') : t('settings.unconfigured') })}</div>
              <div style={{ color: 'var(--ll-ink-muted)' }}>{sync.repo || t('settings.noRepo')}</div>
              {sync.last_sync && <div style={{ color: 'var(--ll-ink-muted)' }}>{t('settings.lastSync', { time: new Date(sync.last_sync).toLocaleString(locale) })}</div>}
              {sync.error && <div style={{ color: 'var(--ll-red)' }}>{sync.error}</div>}
              <div style={{ marginTop: 8 }}>
                <Button size="xs" variant="outline" onClick={onSyncNow} disabled={syncing}>
                  {syncing ? t('settings.syncing') : t('settings.syncNow')}
                </Button>
              </div>
            </div>

            <div className="settings-block">
              <label className="field-label">{t('settings.update')}</label>
              <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
                <span style={{ fontSize: 12 }}>{t('settings.currentVersion')} <strong>v{version || '—'}</strong></span>
                <Button size="xs" variant="outline" onClick={() => void checkUpdate()} disabled={checking}>
                  {checking ? t('settings.checking') : t('settings.check')}
                </Button>
                {update?.has_update && (
                  <Button size="xs" onClick={() => void installUpdate()} disabled={installing}>
                    {installing ? t('settings.installing') : t('settings.upgradeTo', { version: update.latest })}
                  </Button>
                )}
              </div>
              {update && !update.has_update && !updateError && (
                <p style={{ fontSize: 11, color: 'var(--ll-ink-muted)', margin: '6px 0 0' }}>{t('settings.upToDate', { version: update.latest })}</p>
              )}
              {update?.has_update && (
                <div className="update-notes">
                  <div className="update-notes-title">
                    {t('settings.newVersion', { version: update.latest })}
                    {update.size > 0 ? ` · ${(update.size / 1048576).toFixed(1)} MB` : ''}
                  </div>
                  {update.notes
                    ? <ReleaseNotes text={update.notes} />
                    : <p className="update-notes-empty">{t('settings.noNotes')}</p>}
                </div>
              )}
              {updateError && <p style={{ fontSize: 11, color: 'var(--ll-red)', margin: '6px 0 0' }}>{updateError}</p>}
            </div>
          </div>
        </DialogBody>
        <DialogFooter>
          <Button variant="ghost" onClick={() => onOpenChange(false)}>{t('settings.cancel')}</Button>
          <Button onClick={save} disabled={saving}>{saving ? t('settings.saving') : t('settings.save')}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
