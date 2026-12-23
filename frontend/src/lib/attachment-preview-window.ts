/**
 * Attachment previews open in their own native window on the desktop, like a
 * webmail client's attachment viewer. The window loads the same bundle with a
 * small query payload; only the id and a display filename cross the boundary.
 */
import { invoke } from '@tauri-apps/api/core'
import type { ApiResult, AttachmentSummary } from '@/generated/accounts'
import { onDesktopShell } from './host'

export const ATTACHMENT_PREVIEW_LABEL = 'attachment-preview'

/** Host event used to swap the attachment in an already-mounted preview view. */
export const ATTACHMENT_PREVIEW_REQUEST_EVENT = 'mailx:attachment-preview-request'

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
    // The host navigates an existing preview window instead of creating a new
    // WebView; a failure still falls back to the modal in the main window.
    const result = await invoke<ApiResult<null>>('attachments_preview_window_open', { request })
    return result.ok !== false
  } catch {
    return false
  }
}
