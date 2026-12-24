import { useEffect, useRef, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { useTranslation } from 'react-i18next'
import { HugeiconsIcon } from '@hugeicons/react'
import { Cancel01Icon, Delete02Icon, Tick02Icon } from '@hugeicons/core-free-icons'
import { Button } from '@/components/ui/button'
import { toast } from '@/components/ui/toast'
import { t } from '@/i18n'
import type { NewMail, NewMailMessage } from '@/generated/accounts'
import type { MailxClient } from '@/lib/mailx-client'
import { useSettings } from '@/features/settings/settings-queries'
import { OPEN_UNREAD_EVENT } from './mail-navigation'
import { SenderAvatar } from './sender-avatar'

type Bubble = {
  id: number
  mail: NewMail
  messages: NewMailMessage[]
}

const MAX_BUBBLES = 3
// NetEase-style digest: show up to three arrivals in full, then offer one tap
// to the whole unread list instead of piling rows on screen.
const MAX_PER_BUBBLE = 3
// Users can tune this in Settings → Notifications; 10s unless they changed it.
const DEFAULT_DISMISS_SECONDS = 10
const MIN_DISMISS_SECONDS = 2
const MAX_DISMISS_SECONDS = 120

/** Short in-app new-mail digest. A failure here never touches reading or sync. */
export function NewMailToasts({ client }: { client: MailxClient }) {
  useTranslation('mail')
  const queryClient = useQueryClient()
  const settings = useSettings(client)
  const notifications = settings.data?.settings.notifications
  const notificationsRef = useRef(notifications)
  const [items, setItems] = useState<Bubble[]>([])
  const nextId = useRef(1)

  const configuredSeconds = notifications?.toastDurationSeconds ?? DEFAULT_DISMISS_SECONDS
  const dismissMs = Math.min(MAX_DISMISS_SECONDS, Math.max(MIN_DISMISS_SECONDS, configuredSeconds)) * 1000

  useEffect(() => {
    notificationsRef.current = notifications
  }, [notifications])

  useEffect(() => {
    if (!client.onNewMail) return
    return client.onNewMail((mail) => {
      const prefs = notificationsRef.current
      if (prefs && !prefs.enabled) return
      const mutedAccounts = prefs?.mutedAccounts ?? []
      const mutedSenders = prefs?.mutedSenders ?? []
      if (mutedAccounts.some((id) => id.trim() === mail.accountId)) return
      const visible = mail.messages.filter(
        (message) => !mutedSenders.some((sender) => sender.trim().toLowerCase() === message.from.address.trim().toLowerCase()),
      )
      if (visible.length === 0) return
      const id = nextId.current++
      setItems((current) => [...current, { id, mail, messages: visible }].slice(-MAX_BUBBLES))
    })
  }, [client])

  useEffect(() => {
    if (items.length === 0) return
    const timers = items.map((item) => window.setTimeout(() => {
      setItems((current) => current.filter((entry) => entry.id !== item.id))
    }, dismissMs))
    return () => timers.forEach((timer) => window.clearTimeout(timer))
  }, [items, dismissMs])

  const dismiss = (id: number) => {
    setItems((current) => current.filter((entry) => entry.id !== id))
  }

  // Apply an action to a single arrival or a whole hidden remainder. Removing
  // the handled rows keeps the digest honest while the timer still runs.
  const act = async (item: Bubble, messages: NewMailMessage[], action: 'read' | 'delete') => {
    const ids = messages.map((message) => message.emailId)
    if (ids.length === 0) return
    try {
      if (action === 'read') {
        for (const id of ids) await client.setFlag(id, 'read', true)
      } else {
        await client.deleteEmails(ids, false)
      }
      setItems((current) => current.flatMap((entry) => {
        if (entry.id !== item.id) return [entry]
        const remaining = entry.messages.filter((message) => !ids.includes(message.emailId))
        return remaining.length ? [{ ...entry, messages: remaining }] : []
      }))
      void queryClient.invalidateQueries()
    } catch {
      toast.error(t('mail:newMailToastActionFailed'))
    }
  }

  if (items.length === 0) return null

  return (
    <div className="pointer-events-none fixed right-4 bottom-4 z-[70] flex w-[min(92vw,380px)] flex-col gap-2" aria-live="polite">
      {items.map((item) => {
        const showPreview = notifications?.showPreview ?? true
        const shown = item.messages.slice(0, MAX_PER_BUBBLE)
        const hidden = item.messages.slice(MAX_PER_BUBBLE)
        return (
          <div key={item.id} className="new-mail-bubble pointer-events-auto overflow-hidden rounded-xl border shadow-xl">
            <div className="flex items-center justify-between gap-2 border-b border-border/60 px-3 py-2">
              <span className="min-w-0 truncate text-xs font-medium text-muted-foreground">{item.mail.accountName}</span>
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                aria-label={t('mail:newMailToastClose')}
                onClick={() => dismiss(item.id)}
              >
                <HugeiconsIcon icon={Cancel01Icon} className="size-3.5" />
              </Button>
            </div>
            <div className="px-3">
              {shown.map((message) => {
                const sender = message.from.name?.trim() || message.from.address
                return (
                  <div key={message.emailId} className="flex items-center gap-2.5 border-b border-border/50 py-2 last:border-b-0">
                    <SenderAvatar sender={message.from} accountId={item.mail.accountId} size="sm" className="shrink-0" />
                    <div className="min-w-0 flex-1">
                      <p className="truncate text-xs font-semibold">{sender}</p>
                      <p className="truncate text-[11px] text-foreground/80">
                        {showPreview ? message.subject.trim() : t('mail:newMailToastCount', { count: 1 })}
                      </p>
                    </div>
                    <div className="flex shrink-0 items-center gap-1">
                      <Button type="button" size="xs" variant="ghost" onClick={() => void act(item, [message], 'read')}>
                        <HugeiconsIcon icon={Tick02Icon} className="size-3.5" />
                        {t('mail:newMailToastMarkRead')}
                      </Button>
                      <Button type="button" size="xs" variant="ghost" onClick={() => void act(item, [message], 'delete')}>
                        <HugeiconsIcon icon={Delete02Icon} className="size-3.5" />
                        {t('mail:newMailToastDelete')}
                      </Button>
                    </div>
                  </div>
                )
              })}
            </div>
            {hidden.length > 0 && (
              <div className="flex items-center justify-between gap-2 border-t border-border/60 bg-muted/40 px-3 py-1.5">
                <button
                  type="button"
                  className="min-w-0 truncate text-[11px] font-medium text-foreground underline-offset-2 hover:underline focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring/50"
                  onClick={() => {
                    window.dispatchEvent(new CustomEvent(OPEN_UNREAD_EVENT))
                    dismiss(item.id)
                  }}
                >
                  {t('mail:newMailToastAllUnread', { count: item.mail.count })}
                </button>
                <Button type="button" size="xs" variant="ghost" onClick={() => void act(item, hidden, 'read')}>
                  {t('mail:newMailToastMarkAllRead')}
                </Button>
              </div>
            )}
          </div>
        )
      })}
    </div>
  )
}
