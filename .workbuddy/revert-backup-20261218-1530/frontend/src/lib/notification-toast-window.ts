/**
 * Windows new-mail toast. The host opens a borderless, always-on-top window
 * that loads the same bundle with `?notification=1&token=<uuid>`. Only the
 * opaque token crosses the URL boundary; the mail text is resolved in the host
 * by the `notification_toast` command. Nothing here runs on other platforms
 * or in a browser preview.
 */
import { invoke } from '@tauri-apps/api/core'
import type { ApiResult } from '@/generated/accounts'
import { onDesktopShell } from './host'

export type ToastPayload = {
  title: string
  body: string
  accountId: string
  emailId: string | null
  dismissMs: number
}

export type ToastRequest = { token: string }

const TOKEN = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/

/** The opaque token in `?notification=1&token=`, or null for any other window. */
export function notificationToastRequest(
  search: string = globalThis.location?.search ?? '',
): ToastRequest | null {
  const params = new URLSearchParams(search)
  if (params.get('notification') !== '1') return null
  const token = params.get('token') ?? ''
  return TOKEN.test(token) ? { token } : null
}

/** Resolve the one-shot payload. Returns null once consumed or on any failure. */
export async function resolveToastPayload(request: ToastRequest): Promise<ToastPayload | null> {
  if (!onDesktopShell()) return null
  try {
    const result = await invoke<ApiResult<ToastPayload | null>>('notification_toast', {
      token: request.token,
      action: 'payload',
    })
    return result.ok === false ? null : result.data ?? null
  } catch {
    return null
  }
}

/** Open the target mail in the main window and close the toast. */
export async function openToastTarget(request: ToastRequest): Promise<void> {
  if (!onDesktopShell()) return
  try {
    await invoke<ApiResult<unknown>>('notification_toast', {
      token: request.token,
      action: 'open',
    })
  } catch {
    // The host closes the toast on the happy path; fall back to a local close.
    void closeToastWindow()
  }
}

export async function closeToastWindow(): Promise<void> {
  try {
    const { getCurrentWebviewWindow } = await import('@tauri-apps/api/webviewWindow')
    await getCurrentWebviewWindow().close()
  } catch {
    // No-op outside a desktop window.
  }
}
