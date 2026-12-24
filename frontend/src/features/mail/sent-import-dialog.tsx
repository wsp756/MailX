import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { t } from '@/i18n'
import { errorText } from '@/i18n/errors'
import { toast } from '@/components/ui/toast'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { AccountAvatar } from '@/features/accounts/account-avatar'
import { importIntoLocalFolder } from './local-folder-actions'
import type { Account, Folder } from '@/generated/accounts'
import type { MailxClient } from '@/lib/mailx-client'

/** A remote account paired with the Sent folder that will receive the import. */
export type SentImportTarget = { account: Account; folder: Folder }

/**
 * Imports external `.eml` / mbox mail into one of an account's folders. The
 * user first picks the account, then picks files or a folder of files; the
 * host's native picker is the only source of paths. The whole batch is undoable.
 * `kind` selects the wording (Sent vs Inbox); both share the same flow.
 */
export function SentImportDialog({ open, targets, client, refresh, onClose, kind = 'sent' }: {
  open: boolean
  targets: SentImportTarget[]
  client?: MailxClient
  refresh: () => void | Promise<unknown>
  onClose: () => void
  kind?: 'sent' | 'inbox'
}) {
  useTranslation()
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const ns = kind === 'inbox' ? 'inboxImport' : 'sentImport'

  const selected = targets.find((item) => item.account.id === selectedId) ?? null

  const run = async (source: 'files' | 'folder') => {
    if (!client || !selected || busy) return
    setBusy(true)
    try {
      await importIntoLocalFolder(client, selected.folder, refresh, source)
      onClose()
    } catch (cause) {
      toast.error(t('mail:localFolderFailed'), { description: errorText(cause) })
    } finally {
      setBusy(false)
    }
  }

  return (
    <Dialog open={open} onOpenChange={(next) => { if (!next && !busy) onClose() }}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{t(`mail:${ns}.title`)}</DialogTitle>
          <DialogDescription>{t(`mail:${ns}.description`)}</DialogDescription>
        </DialogHeader>
        <div className="flex flex-col gap-1" role="radiogroup" aria-label={t(`mail:${ns}.account`)}>
          {targets.map(({ account }) => (
            <button
              key={account.id}
              type="button"
              role="radio"
              aria-checked={selectedId === account.id}
              disabled={busy}
              onClick={() => setSelectedId(account.id)}
              className={selectedId === account.id
                ? 'flex items-center gap-2 rounded-md bg-accent px-3 py-2 text-left text-sm text-accent-foreground'
                : 'flex items-center gap-2 rounded-md px-3 py-2 text-left text-sm hover:bg-accent/60'}
            >
              <AccountAvatar displayName={account.displayName} color={account.color} providerId={account.providerId} useProviderIcon={account.useProviderIcon} className="size-5 text-[10px]" />
              <span className="min-w-0 truncate">{account.displayName}</span>
              <span className="ml-auto min-w-0 truncate text-muted-foreground">{account.emailAddress}</span>
            </button>
          ))}
        </div>
        <DialogFooter>
          <Button type="button" variant="ghost" onClick={onClose} disabled={busy}>{t('mail:cancel')}</Button>
          <Button type="button" disabled={busy || !selected} onClick={() => void run('files')}>{t(`mail:${ns}.fromFiles`)}</Button>
          <Button type="button" disabled={busy || !selected} onClick={() => void run('folder')}>{t(`mail:${ns}.fromFolder`)}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
