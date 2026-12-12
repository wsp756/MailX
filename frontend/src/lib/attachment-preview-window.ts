/**
 * Attachment previews open in their own native window on the desktop, like a
 * webmail client's attachment viewer. The window loads the same bundle with a
 * small query payload; only the id and a display filename cross the boundary.
 */
import { WebviewWindow } from '@tauri-apps/api/webviewWindow'
import type { AttachmentSummary } from '@/generated/accounts'
import { onDesktopShell } from './host'

export const ATTACHMENT_PREVIEW_LABEL = 'attachment-preview'

export type AttachmentPreviewRequest = {
  emailId: string
  attachmentId: string
  filename: string
  size: number
}

export function attachmentPreviewRequest(search: string = globalThis.location?.search ?? ''): AttachmentPreviewRequest | null {
  const params = new URLSearchParams(search)
  if (params.get('attachmentPreview') !== '1') return null
  const emailId = params.get('emailId') ?? ''
  const attachmentId = params.get('attachmentId') ?? ''
  if (!emailId || !attachmentId) return null
  const size = Number(params.get('size') ?? '0')
  return {
    emailId,
    attachmentId,
    filename: params.get('filename') ?? '',
    size: Number.isFinite(size) && size > 0 ? size : 0,
  }
}

export function attachmentPreviewUrl(request: AttachmentPreviewRequest): string {
  const params = new URLSearchParams({
    attachmentPreview: '1',
    emailId: request.emailId,
    attachmentId: request.attachmentId,
    filename: request.filename,
    size: String(request.size),
  })
  // A relative URL keeps the Tauri `tauri://localhost` origin intact.
  return `?${params}`
}

/** Opens (or reuses) the standalone preview window. Returns false so callers can fall back to the modal. */
export async function openAttachmentPreviewWindow(emailId: string, attachment: AttachmentSummary): Promise<boolean> {
  if (!onDesktopShell()) return false
  const request: AttachmentPreviewRequest = {
    emailId,
    attachmentId: attachment.id,
    filename: attachment.filename || '',
    size: attachment.size,
  }
  try {
    const existing = await WebviewWindow.getByLabel(ATTACHMENT_PREVIEW_LABEL)
    if (existing) await existing.close()
    const win = new WebviewWindow(ATTACHMENT_PREVIEW_LABEL, {
      url: attachmentPreviewUrl(request),
      title: request.filename || '附件预览',
      width: 1280,
      height: 860,
      minWidth: 720,
      minHeight: 520,
      center: true,
      resizable: true,
      decorations: true,
    })
    // The OS window has its own controls; surface creation failures as a modal fallback instead.
    void win.once('tauri://error', () => undefined)
    return true
  } catch {
    return false
  }
}
