import { useEffect, useRef, useState } from 'react'
import { errorText } from '@/i18n/errors'
import type { MailxClient } from '@/lib/mailx-client'
import type { AttachmentPreviewKind } from './attachment-format'
import {
  prepareAttachmentDocument,
  preloadAttachmentDocumentModule,
  type PreparedDocument,
} from './attachment-preview-document'

/**
 * Re-validates a forwarded workbook link in the host before it reaches the
 * system browser. The iframe bridge is trusted, but the href still comes from
 * attachment data, so the same scheme allow-list applies here.
 */
export function safeWorkbookLink(href: unknown): string | null {
  if (typeof href !== 'string' || href.length > 2048) return null
  if (href !== href.trim() || /[\r\n]/.test(href)) return null
  try {
    const url = new URL(href)
    if (url.username || url.password) return null
    if (url.protocol !== 'https:' && url.protocol !== 'http:' && url.protocol !== 'mailto:') return null
    if (url.protocol !== 'mailto:' && !url.hostname) return null
    return url.toString()
  } catch {
    return null
  }
}

/**
 * Listens for the fixed workbook-link bridge and opens validated links through
 * the host browser opener. Returns a ref to attach to the preview iframe so a
 * message from any other frame is ignored.
 */
export function useWorkbookLinkBridge(client: MailxClient, enabled: boolean) {
  const iframeRef = useRef<HTMLIFrameElement | null>(null)
  useEffect(() => {
    if (!enabled) return
    const onMessage = (event: MessageEvent) => {
      if (event.source !== iframeRef.current?.contentWindow) return
      const data = event.data as { type?: unknown; href?: unknown } | null
      if (!data || data.type !== 'mailx:workbook-link') return
      const href = safeWorkbookLink(data.href)
      if (href) void client.openExternalLink(href).catch(() => undefined)
    }
    window.addEventListener('message', onMessage)
    return () => window.removeEventListener('message', onMessage)
  }, [client, enabled])
  return iframeRef
}

export type AttachmentPreviewState =
  | { kind: 'loading' }
  | { kind: 'ready'; document: PreparedDocument; objectUrl: string | null }
  | { kind: 'error'; message: string }

/**
 * Loads untrusted attachment bytes and prepares them for the inert preview iframe.
 * Used by both the in-app modal fallback and the standalone preview window.
 */
export function useAttachmentPreview(
  client: MailxClient,
  emailId: string | null,
  attachmentId: string | null,
  previewKind: AttachmentPreviewKind | null,
  open: boolean,
): AttachmentPreviewState {
  const requestKey = open && emailId && attachmentId && previewKind && client.attachmentRead
    ? `${emailId}\u0000${attachmentId}\u0000${previewKind}`
    : 'idle'
  const [loaded, setLoaded] = useState<{ key: string; state: AttachmentPreviewState }>({
    key: 'initial',
    state: { kind: 'loading' },
  })

  useEffect(() => {
    // Drop the previous document as soon as the preview closes so large PDF
    // buffers do not stay resident until the next attachment is opened.
    // Deferred to a microtask so closing does not trigger a synchronous
    // cascading render inside the effect.
    if (requestKey === 'idle') {
      queueMicrotask(() => {
        setLoaded((current) => (current.key === 'idle' ? current : { key: 'idle', state: { kind: 'loading' } }))
      })
    }
  }, [requestKey])

  useEffect(() => {
    const read = client.attachmentRead
    if (requestKey === 'idle' || !read || !emailId || !attachmentId || !previewKind) return
    let active = true
    let createdUrl: string | null = null
    // Overlap the heavy viewer module download with the IPC byte read.
    preloadAttachmentDocumentModule(previewKind)
    void read(emailId, attachmentId).then(
      async (bytes) => {
        try {
          const document = await prepareAttachmentDocument(previewKind, bytes)
          if (document.native && document.bytes) {
            const blob = new Blob([document.bytes], { type: 'application/pdf' })
            createdUrl = URL.createObjectURL(blob)
            // The Blob now owns the bytes; keeping them on the React state
            // object would pin a second copy for the whole preview session.
            delete document.bytes
          }
          if (active) setLoaded({ key: requestKey, state: { kind: 'ready', document, objectUrl: createdUrl } })
          else if (createdUrl) URL.revokeObjectURL(createdUrl)
        } catch (cause) {
          if (active) setLoaded({ key: requestKey, state: { kind: 'error', message: errorText(cause) } })
        }
      },
      (cause: unknown) => {
        if (active) setLoaded({ key: requestKey, state: { kind: 'error', message: errorText(cause) } })
      },
    )
    return () => {
      active = false
      if (createdUrl) URL.revokeObjectURL(createdUrl)
    }
  }, [client, emailId, attachmentId, previewKind, open, requestKey])

  return loaded.key === requestKey ? loaded.state : { kind: 'loading' }
}
