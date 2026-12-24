import { useEffect, useState } from 'react'
import { HugeiconsIcon } from '@hugeicons/react'
import { Cancel01Icon, Mail01Icon } from '@hugeicons/core-free-icons'
import { Button } from '@/components/ui/button'
import { t } from '@/i18n'
import type { ToastPayload, ToastRequest } from '@/lib/notification-toast-window'
import { closeToastWindow, openToastTarget, resolveToastPayload } from '@/lib/notification-toast-window'

/**
 * Windows-only desktop toast. It shows the same digest the in-app bubble uses,
 * but in a borderless always-on-top window so the reminder stays visible while
 * the main window is minimized to tray. A failure here never touches reading.
 */
export function NotificationToastWindow({ request }: { request: ToastRequest }) {
  const [payload, setPayload] = useState<ToastPayload | null>(null)
  const [resolved, setResolved] = useState(false)

  useEffect(() => {
    let alive = true
    void resolveToastPayload(request).then((value) => {
      if (!alive) return
      setPayload(value)
      setResolved(true)
    })
    return () => {
      alive = false
    }
  }, [request])

  // Auto-dismiss with the same delay the in-app bubble uses.
  useEffect(() => {
    if (!payload) return
    const delay = Math.min(120_000, Math.max(2000, payload.dismissMs || 10_000))
    const timer = window.setTimeout(() => void closeToastWindow(), delay)
    return () => window.clearTimeout(timer)
  }, [payload])

  const dismiss = () => void closeToastWindow()
  const open = () => void openToastTarget(request)
  const lines = payload?.body.split('\n').filter((line) => line.trim() !== '') ?? []

  return (
    <div className="flex h-svh w-svh items-center justify-center bg-transparent p-1">
      <div className="new-mail-bubble pointer-events-auto w-full overflow-hidden rounded-xl border border-border bg-background shadow-2xl">
        <div
          className="flex cursor-pointer items-center justify-between gap-2 border-b border-border/60 px-3 py-2"
          onClick={open}
          role="button"
          tabIndex={0}
          onKeyDown={(event) => {
            if (event.key === 'Enter' || event.key === ' ') open()
          }}
        >
          <span className="flex min-w-0 items-center gap-2 text-xs font-semibold">
            <HugeiconsIcon icon={Mail01Icon} className="size-4 shrink-0 text-primary" />
            <span className="truncate">{payload?.title || t('mail:notificationToastTitle')}</span>
          </span>
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            aria-label={t('mail:newMailToastClose')}
            onClick={(event) => {
              event.stopPropagation()
              dismiss()
            }}
          >
            <HugeiconsIcon icon={Cancel01Icon} className="size-3.5" />
          </Button>
        </div>
        <div className="px-3 py-2 text-xs text-foreground/80">
          {!resolved ? null : !payload ? (
            <p className="py-1 text-muted-foreground">{t('mail:notificationToastUnavailable')}</p>
          ) : lines.length === 0 ? (
            <p className="truncate py-1">{t('mail:newMailToastCount', { count: 1 })}</p>
          ) : (
            lines.map((line, index) => (
              <p key={`${line}-${index}`} className="truncate py-0.5">{line}</p>
            ))
          )}
        </div>
        {payload?.emailId && (
          <div className="border-t border-border/60 px-3 py-1.5">
            <Button type="button" size="xs" variant="ghost" onClick={open}>
              {t('mail:notificationToastOpen')}
            </Button>
          </div>
        )}
      </div>
    </div>
  )
}
