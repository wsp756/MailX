import { useEffect, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { HugeiconsIcon } from '@hugeicons/react'
import { Alert02Icon, Download04Icon, SquareArrowUpRightIcon } from '@hugeicons/core-free-icons'
import type { AttachmentSummary } from '@/generated/accounts'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { ErrorNotice } from '@/components/error-notice'
import { Spinner } from '@/components/ui/spinner'
import { t } from '@/i18n'
import { errorText } from '@/i18n/errors'
import type { MailxClient } from '@/lib/mailx-client'
import { formatSize } from './format'
import { classifyAttachmentPreview, type AttachmentPreviewKind } from './attachment-format'
import { prepareAttachmentDocument, type PreparedDocument } from './attachment-preview-document'

type PreviewState =
  | { kind: 'loading' }
  | { kind: 'ready'; document: PreparedDocument; objectUrl: string | null }
  | { kind: 'error'; message: string }

/**
 * In-app attachment preview for documents and PDFs. All HTML-bearing content is
 * rendered inside a `sandbox=""` iframe (no allow-scripts, no allow-same-origin)
 * so untrusted attachment markup can never execute or reach the host origin.
 */
export function AttachmentPreviewDialog({
  client,
  emailId,
  attachment,
  open,
  onOpenChange,
  onSave,
  onOpenSystem,
}: {
  client: MailxClient
  emailId: string
  attachment: AttachmentSummary | null
  open: boolean
  onOpenChange: (open: boolean) => void
  onSave?: (attachment: AttachmentSummary) => void
  onOpenSystem?: (attachment: AttachmentSummary) => void
}) {
  useTranslation()
  const kind = useMemo<AttachmentPreviewKind | null>(
    () => (attachment ? classifyAttachmentPreview(attachment) : null),
    [attachment],
  )
  const [state, setState] = useState<PreviewState>({ kind: 'loading' })

  useEffect(() => {
    if (!open || !attachment || !kind || !client.attachmentRead) {
      setState({ kind: 'loading' })
      return
    }
    let active = true
    let createdUrl: string | null = null
    setState({ kind: 'loading' })
    void client.attachmentRead(emailId, attachment.id).then(
      async (bytes) => {
        try {
          const document = await prepareAttachmentDocument(kind, bytes)
          if (document.native && document.bytes) {
            const blob = new Blob([document.bytes], { type: 'application/pdf' })
            createdUrl = URL.createObjectURL(blob)
          }
          if (active) setState({ kind: 'ready', document, objectUrl: createdUrl })
          else if (createdUrl) URL.revokeObjectURL(createdUrl)
        } catch (cause) {
          if (active) setState({ kind: 'error', message: errorText(cause) })
        }
      },
      (cause: unknown) => {
        if (active) setState({ kind: 'error', message: errorText(cause) })
      },
    )
    return () => {
      active = false
      if (createdUrl) URL.revokeObjectURL(createdUrl)
    }
  }, [client, emailId, attachment, kind, open])

  const filename = attachment?.filename || t('mail:unnamedAttachment')

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="flex h-[88vh] max-h-[900px] max-w-4xl flex-col gap-3 p-0">
        <DialogHeader className="border-b px-5 py-3 pr-12">
          <DialogTitle className="truncate text-sm" title={filename}>{filename}</DialogTitle>
          <DialogDescription className="text-xs text-muted-foreground">
            {t('mail:previewTitle')} · {formatSize(attachment?.size ?? 0)}
          </DialogDescription>
        </DialogHeader>
        <div className="flex min-h-0 flex-1 items-center justify-center bg-muted/30 px-4">
          {state.kind === 'loading' && (
            <div className="flex items-center gap-2 text-sm text-muted-foreground">
              <Spinner className="size-4" aria-label={t('mail:previewLoading')} />
              {t('mail:previewLoading')}
            </div>
          )}
          {state.kind === 'error' && (
            <div className="flex max-w-md flex-col items-center gap-3 text-center">
              <ErrorNotice message={state.message} />
              <p className="text-sm text-muted-foreground">{t('mail:previewUnsupported')}</p>
              {attachment && onOpenSystem && (
                <Button variant="outline" size="sm" onClick={() => onOpenSystem(attachment)}>
                  <HugeiconsIcon icon={SquareArrowUpRightIcon} className="size-4" />
                  {t('mail:previewOpenSystem')}
                </Button>
              )}
            </div>
          )}
          {state.kind === 'ready' && state.document.native && state.objectUrl && (
            <iframe
              title={filename}
              src={state.objectUrl}
              className="size-full rounded-md border-0 bg-white"
            />
          )}
          {state.kind === 'ready' && !state.document.native && state.document.html && (
            <iframe
              title={filename}
              srcDoc={state.document.html}
              sandbox=""
              referrerPolicy="no-referrer"
              className="size-full rounded-md border-0 bg-white dark:bg-neutral-900"
            />
          )}
        </div>
        {attachment && (onSave || onOpenSystem) && (
          <div className="flex items-center justify-end gap-2 border-t px-5 py-2.5">
            {onOpenSystem && (
              <Button variant="ghost" size="sm" onClick={() => onOpenSystem(attachment)}>
                <HugeiconsIcon icon={SquareArrowUpRightIcon} className="size-4" />
                {t('mail:previewOpenSystem')}
              </Button>
            )}
            {onSave && (
              <Button variant="outline" size="sm" onClick={() => onSave(attachment)}>
                <HugeiconsIcon icon={Download04Icon} className="size-4" />
                {t('mail:previewDownload')}
              </Button>
            )}
          </div>
        )}
      </DialogContent>
    </Dialog>
  )
}

/** Icon used when a preview fails, kept exported for tests/consumers. */
export const PreviewErrorIcon = Alert02Icon
