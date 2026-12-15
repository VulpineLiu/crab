import { useEffect, useRef, useState } from 'react'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Switch } from '@/components/ui/switch'
import {
  Dialog, DialogBody, DialogContent, DialogFooter, DialogHeader, DialogTitle,
} from '@/components/ui/dialog'
import { commands, type GitStatus, type Settings, type SyncStatus, type UpdateInfo } from '@/lib/api'
import { ReleaseNotes } from '@/components/ReleaseNotes'
import { syncErrorText, useI18n, type Lang, type TKey } from '@/lib/i18n'

interface Props {
  open: boolean
  onOpenChange: (v: boolean) => void
  settings: Settings
  version: string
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

export function SettingsDialog({ open, onOpenChange, settings, version, onSave, sync, syncing, onSyncNow, update, checking, onCheckUpdate }: Props) {
  const { t, locale } = useI18n()
  const [draft, setDraft] = useState(settings)
  const [saving, setSaving] = useState(false)
  const [updateError, setUpdateError] = useState('')
  const [installing, setInstalling] = useState(false)
  const [git, setGit] = useState<GitStatus | null>(null)
  const [gitInstalling, setGitInstalling] = useState(false)
  const [gitError, setGitError] = useState('')

  // 对话框是程序化打开的（侧栏按钮），Radix 不会触发 onOpenChange，
  // 所以必须在 open 变 true 时主动把草稿对齐到最新设置；
  // 否则字段是挂载时的空值，一点保存就把仓库地址/令牌清空。
  const latest = useRef(settings)
  latest.current = settings

  useEffect(() => {
    if (!open) return
    setDraft(latest.current)
    setUpdateError('')
    setGitError('')
    checkGit()
  }, [open])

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

  const checkGit = () => void commands.gitStatus().then(setGit).catch(() => setGit(null))

  const installGit = async () => {
    setGitInstalling(true)
    setGitError('')
    try {
      setGit(await commands.installGit())
    } catch (e) {
      setGitError(gitInstallMessage(String(e), t))
      // 失败也要复验一次：安装器可能已经把事情办成了，只是回报的方式我们没认出来
      void commands.gitStatus().then(setGit).catch(() => {})
    } finally { setGitInstalling(false) }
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
              {/* 仓库地址与分支同一行（4:1）：两者是一对，分开摆反而看不出关系 */}
              <div className="settings-repo-row">
                <div>
                  <label className="field-label">{t('settings.repo')}</label>
                  <Input
                    className="field-input"
                    value={draft.repo_url}
                    onChange={(e) => setDraft({ ...draft, repo_url: e.target.value })}
                    placeholder={t('settings.repoPlaceholder')}
                  />
                </div>
                <div>
                  <label className="field-label">{t('settings.branch')}</label>
                  <Input className="field-input" value={draft.branch} onChange={(e) => setDraft({ ...draft, branch: e.target.value })} placeholder="main" />
                </div>
              </div>
              <div className="settings-row-2">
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
                    inputMode="text"
                  />
                </div>
              </div>
              <div className="settings-inline">
                <Switch checked={draft.auto_sync} onCheckedChange={(v) => setDraft({ ...draft, auto_sync: v })} id="auto-sync" />
                <label htmlFor="auto-sync" style={{ fontSize: 13 }}>{t('settings.autoSync')}</label>
                <Input className="field-input field-num" type="number" min={1} value={draft.sync_interval} onChange={(e) => setDraft({ ...draft, sync_interval: Number(e.target.value) })} />
                <span style={{ fontSize: 12, color: 'var(--ll-ink-muted)' }}>{t('settings.minutes')}</span>
              </div>
            </div>

            <div style={{ border: '1.5px dashed var(--ll-pencil-mark)', borderRadius: '8px 13px 9px 12px', padding: 10, fontSize: 12 }}>
              {/* git 是同步与升级的地基。缺了它光说「未检测到」没用，
                  得给一个能按的按钮，并且告诉他装的是哪一份 —— 排查时第一个要问的就是这个 */}
              {/* 三态：探测还在路上（或本身失败）时什么都不说。
                  以前 null 会落到「未检测到」那一支，于是每次打开设置都先闪一句红色的
                  「未检测到 Git」；探测真失败时更是长期说假话 */}
              {!git ? null : git.available ? (
                <div style={{ color: 'var(--ll-ink-muted)', marginBottom: 6 }}>
                  <div>{t('settings.gitReady', { version: git.version || '?' })}</div>
                  {git.path && <div style={{ fontSize: 11 }}>{t('settings.gitReadyPath', { path: git.path })}</div>}
                </div>
              ) : (
                <div style={{ marginBottom: 6 }}>
                  <div style={{ color: 'var(--ll-red)' }}>{t('settings.gitMissing')}</div>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginTop: 6 }}>
                    {git.installer && (
                      <Button size="xs" onClick={installGit} disabled={gitInstalling}>
                        {gitInstalling ? t('settings.gitInstalling') : t('settings.gitInstall')}
                      </Button>
                    )}
                    <Button size="xs" variant="outline" onClick={checkGit} disabled={gitInstalling}>
                      {t('settings.gitRetry')}
                    </Button>
                    {gitInstalling && <span style={{ fontSize: 11, color: 'var(--ll-ink-muted)' }}>{t('settings.gitInstallingHint')}</span>}
                  </div>
                  {gitError && <div style={{ color: 'var(--ll-red)', marginTop: 6 }}>{gitError}</div>}
                </div>
              )}
              <div>{t('settings.status', { state: sync.configured ? t('settings.connected') : t('settings.unconfigured') })}</div>
              <div style={{ color: 'var(--ll-ink-muted)' }}>{sync.repo || t('settings.noRepo')}</div>
              {sync.last_sync && <div style={{ color: 'var(--ll-ink-muted)' }}>{t('settings.lastSync', { time: new Date(sync.last_sync).toLocaleString(locale) })}</div>}
              {/* 缺 git 时上面那张卡已经说了，别再复述一遍同样的话 */}
              {sync.error && !(git && !git.available && sync.error === 'crab:git-missing') && (
                <div style={{ color: 'var(--ll-red)' }}>{syncErrorText(sync.error, t)}</div>
              )}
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

/**
 * 安装失败的错误码翻成人话。
 *
 * Rust 侧只报码不报句子：这句提示得跟着界面语言走，而且「装成功了却仍说找不到」
 * 这类情况必须给出能照着做的下一步（重启 Crab、再点一次），不能只甩一句「失败」。
 */
function gitInstallMessage(code: string, t: (key: TKey, vars?: Record<string, string | number>) => string): string {
  if (code === 'homebrew-missing') return t('settings.gitNeedsHomebrew')
  if (code === 'winget-missing' || code === 'winget-unavailable' || code === 'winget-launch-failed') return t('settings.gitNeedsWinget')
  if (code === 'winget-elevation-declined') return t('settings.gitElevationDeclined')
  if (code === 'install-missing-binary') return t('settings.gitMissingBinary')
  if (code === 'timed-out' || code === 'winget-install-timeout') return t('settings.gitTimeout')
  // 剩下的是安装器自己的失败（非零退出、进程起不来、日志写不了）。
  // 原样带上码：用户截图来问的时候，不用再让他复现一次
  return t('settings.gitFailed', { error: code })
}
