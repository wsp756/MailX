import { beforeEach, describe, expect, it, vi } from 'vitest'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { openAttachmentPreviewWindow } from './attachment-preview-window'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(), isTauri: vi.fn() }))

const attachment = {
  id: 'att-1',
  filename: 'report.pdf',
  mimeType: 'application/pdf',
  size: 12,
  isInline: false,
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(isTauri).mockReturnValue(true)
})

describe('attachment preview window', () => {
  it('asks the host to open or reuse the window with only the preview request', async () => {
    vi.mocked(invoke).mockResolvedValue({ ok: true, data: null, requestId: 'request' })

    await expect(openAttachmentPreviewWindow('email-1', attachment)).resolves.toBe(true)
    expect(invoke).toHaveBeenCalledWith('attachments_preview_window_open', {
      request: {
        emailId: 'email-1',
        attachmentId: 'att-1',
        filename: 'report.pdf',
        size: 12,
      },
    })
  })

  it('falls back to the modal when the host refuses the window', async () => {
    vi.mocked(invoke).mockResolvedValue({
      ok: false,
      error: { code: 'validation', message: 'caller', requestId: 'request' },
      requestId: 'request',
    })

    await expect(openAttachmentPreviewWindow('email-1', attachment)).resolves.toBe(false)
  })

  it('does not call the host outside the desktop shell', async () => {
    vi.mocked(isTauri).mockReturnValue(false)

    await expect(openAttachmentPreviewWindow('email-1', attachment)).resolves.toBe(false)
    expect(invoke).not.toHaveBeenCalled()
  })
})
