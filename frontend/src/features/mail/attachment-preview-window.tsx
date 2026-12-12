import { useMemo, useState } from 'react'
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow'
import { HugeiconsIcon } from '@hugeicons/react'
import { Alert02Icon, Download04Icon, SquareArrowUpRightIcon } from '@hugeicons/core-free-icons'
import { Button } from '@/components/ui/button'
import { ErrorNotice } from '@/components/error-notice'
import { Spinner } from '@/components/ui/spinner'
import { t } from '@/i18n'
import { errorText } from '@/i18n/errors'
import type { MailxClient } from '@/lib/mailx-client'
import type { AttachmentPreviewRequest } from '@/lib/attachment-preview-window'
import { formatSize } from './format'
import { classifyPreviewFromName, type AttachmentPreviewKind } from './attachment-format'
import { useAttachmentPreview, useWorkbookLinkBridge } from './use-attachment-preview'

/**
 * The standalone desktop preview window. It is intentionally dependency-free:
 * all bytes are read from the host and rendered either as a PDF blob or inside
 * a script-disabled sandbox iframe.
 */
export function AttachmentPreviewWindow({ client, request }: { client: MailxClient; request: AttachmentPreviewRequest }) {
  const [message, setMessage] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const kind = useMemo<AttachmentPreviewKind | null>(
    () => classifyPreviewFromName(request.filename),
    [request.filename],
  )
  const state = useAttachmentPreview(
    client,
    request.emailId,
    request.attachmentId,
    kind,
    true,
  )
  const bridgeEnabled = state.kind === 'ready' && state.document.linkBridge === true
  const bridgeRef = useWorkbookLinkBridge(client, bridgeEnabled)
  const filename = request.filename || t('mail:unnamedAttachment')

  const run = (action: () => Promise<unknown>) => {
    setBusy(true)
    setMessage(null)
    void action().catch((cause: unknown) => setMessage(errorText(cause))).finally(() => setBusy(false))
  }

  return (
    <div className="flex h-svh flex-col overflow-hidden bg-background text-foreground">
      <header className="flex shrink-0 items-center gap-3 border-b px-4 py-2.5">
        <div className="flex min-w-0 flex-1 flex-col">
          <h1 className="truncate text-sm font-medium" title={filename}>{filename}</h1>
          <p className="text-xs text-muted-foreground">
            {t('mail:previewTitle')} · {formatSize(request.size)}
          </p>
        </div>
        <Button
          variant="ghost"
          size="sm"
          disabled={busy || !client.openAttachment}
          onClick={() => run(() => client.openAttachment!(request.emailId, request.attachmentId))}
        >
          <HugeiconsIcon icon={SquareArrowUpRightIcon} className="size-4" />
          {t('mail:previewOpenSystem')}
        </Button>
        <Button
          variant="outline"
          size="sm"
          disabled={busy}
          onClick={() => run(() => client.saveAttachment(request.emailId, request.attachmentId))}
        >
          <HugeiconsIcon icon={Download04Icon} className="size-4" />
          {t('mail:previewDownload')}
        </Button>
        <Button variant="ghost" size="sm" onClick={() => { void getCurrentWebviewWindow().close() }}>
          {t('common:close')}
        </Button>
      </header>
      {message && <div className="border-b px-4 py-1.5 text-xs text-destructive">{message}</div>}
      <main className="flex min-h-0 flex-1 items-center justify-center overflow-auto bg-muted/25 p-3">
        {state.kind === 'loading' && (
          <div className="flex items-center gap-2 text-sm text-muted-foreground">
            <Spinner className="size-4" aria-label={t('mail:previewLoading')} />
            {t('mail:previewLoading')}
          </div>
        )}
        {state.kind === 'error' && (
          <div className="flex max-w-lg flex-col items-center gap-3 text-center">
            <ErrorNotice message={state.message} />
            <p className="text-sm text-muted-foreground">{t('mail:previewUnsupported')}</p>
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
            ref={bridgeRef}
            title={filename}
            srcDoc={state.document.html}
            sandbox={state.document.linkBridge ? 'allow-scripts' : ''}
            referrerPolicy="no-referrer"
            className="size-full rounded-md border-0 bg-white dark:bg-neutral-900"
          />
        )}
      </main>
    </div>
  )
}

/** Kept for consumers that need the same icon in an error state. */
export const PreviewWindowErrorIcon = Alert02Icon
