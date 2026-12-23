import { useState, type FormEvent } from 'react'
import { HugeiconsIcon } from '@hugeicons/react'
import { Calendar03Icon, CheckmarkCircle02Icon } from '@hugeicons/core-free-icons'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Textarea } from '@/components/ui/textarea'
import { t } from '@/i18n'
import type {
  CreatePlannerItemRequest,
  PlannerItem,
  PlannerKind,
  UpdatePlannerItemRequest,
} from '@/generated/accounts'

function toLocalValue(iso: string | null, allDay: boolean): string {
  if (!iso) return ''
  if (allDay || iso.length <= 10) return iso.slice(0, 10)
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return ''
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`
}

function fromLocalValue(value: string, allDay: boolean): string | null {
  const trimmed = value.trim()
  if (!trimmed) return null
  if (allDay) return trimmed.slice(0, 10)
  const date = new Date(trimmed)
  if (Number.isNaN(date.getTime())) return null
  return date.toISOString()
}

export function PlannerItemDialog({
  item,
  kind,
  initialDate,
  onClose,
  onSave,
}: {
  item: PlannerItem | null
  kind: PlannerKind
  /** Calendar day picked by the user, prefilled when creating a new item. */
  initialDate?: string | null
  onClose: () => void
  onSave: (input: { create?: CreatePlannerItemRequest; update?: UpdatePlannerItemRequest }) => Promise<void>
}) {
  const editing = item !== null
  const [title, setTitle] = useState(item?.title ?? '')
  const [allDay, setAllDay] = useState(item?.allDay ?? Boolean(initialDate))
  const [remindValue, setRemindValue] = useState(() => toLocalValue(item?.remindAt ?? null, false))
  const [startValue, setStartValue] = useState(() => toLocalValue(item?.startAt ?? null, item?.allDay ?? false) || (initialDate ?? ''))
  const [endValue, setEndValue] = useState(() => toLocalValue(item?.endAt ?? null, item?.allDay ?? false) || (initialDate ?? ''))
  const [location, setLocation] = useState(item?.location ?? '')
  const [url, setUrl] = useState(item?.url ?? '')
  const [notes, setNotes] = useState(item?.notes ?? '')
  const [done, setDone] = useState(item?.done ?? false)
  const [busy, setBusy] = useState(false)

  const canSave = title.trim().length > 0

  const save = async (event: FormEvent) => {
    event.preventDefault()
    if (!canSave || busy) return
    setBusy(true)
    try {
      if (editing && item) {
        await onSave({
          update: {
            id: item.id,
            title: title.trim(),
            startAt: fromLocalValue(startValue, allDay),
            endAt: kind === 'event' ? fromLocalValue(endValue, allDay) : null,
            allDay,
            remindAt: fromLocalValue(remindValue, false),
            location: kind === 'event' && location.trim() ? location.trim() : null,
            url: url.trim() || null,
            notes: notes.trim() || null,
            done,
          },
        })
      } else {
        await onSave({
          create: {
            kind,
            title: title.trim(),
            startAt: fromLocalValue(startValue, allDay),
            endAt: kind === 'event' ? fromLocalValue(endValue, allDay) : null,
            allDay,
            remindAt: fromLocalValue(remindValue, false),
            location: kind === 'event' && location.trim() ? location.trim() : null,
            url: url.trim() || null,
            notes: notes.trim() || null,
            matchedText: null,
            emailId: null,
            accountId: null,
          },
        })
      }
      onClose()
    } finally {
      setBusy(false)
    }
  }

  const eventKind = kind === 'event'

  return (
    <Dialog open onOpenChange={(open) => { if (!open && !busy) onClose() }}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>
            {editing
              ? t('mail:plannerEditTitle')
              : eventKind ? t('mail:plannerNewEvent') : t('mail:plannerNewTodo')}
          </DialogTitle>
        </DialogHeader>
        <form onSubmit={(event) => { void save(event) }} className="flex flex-col gap-3 text-sm">
          <div className="flex flex-col gap-1">
            <label htmlFor="planner-title" className="text-xs text-muted-foreground">
              {t('mail:plannerFieldTitle')}
            </label>
            <Input
              id="planner-title"
              value={title}
              onChange={(event) => setTitle(event.target.value)}
              disabled={busy}
              autoFocus
            />
          </div>

          <div className="flex items-center justify-between gap-2">
            <label htmlFor="planner-start" className="text-xs text-muted-foreground">
              {eventKind ? t('mail:plannerFieldStart') : t('mail:plannerFieldDue')}
            </label>
            <label className="flex cursor-pointer items-center gap-1.5 text-xs text-muted-foreground">
              <Checkbox
                checked={allDay}
                onCheckedChange={(checked) => {
                  const next = checked === true
                  setAllDay(next)
                  setStartValue((cur) => (next ? cur.slice(0, 10) : cur && cur.length === 10 ? `${cur}T09:00` : cur))
                  setEndValue((cur) => (next ? cur.slice(0, 10) : cur && cur.length === 10 ? `${cur}T10:00` : cur))
                }}
                disabled={busy}
              />
              {t('mail:actionItemAllDay')}
            </label>
          </div>
          <Input
            id="planner-start"
            type={allDay ? 'date' : 'datetime-local'}
            value={startValue}
            onChange={(event) => setStartValue(event.target.value)}
            disabled={busy}
          />
          <div className="flex flex-col gap-1">
            <label htmlFor="planner-remind" className="text-xs text-muted-foreground">
              {t('mail:plannerFieldRemind')}
            </label>
            <div className="flex items-center gap-2">
              <Input
                id="planner-remind"
                type="datetime-local"
                value={remindValue}
                onChange={(event) => setRemindValue(event.target.value)}
                disabled={busy}
                className="flex-1"
              />
              {remindValue && (
                <Button type="button" size="sm" variant="ghost" onClick={() => setRemindValue('')} disabled={busy}>
                  {t('mail:plannerClearRemind')}
                </Button>
              )}
            </div>
          </div>

          {eventKind && (
            <>
              <div className="flex flex-col gap-1">
                <label htmlFor="planner-end" className="text-xs text-muted-foreground">
                  {t('mail:actionItemFieldEnd')}
                </label>
                <Input
                  id="planner-end"
                  type={allDay ? 'date' : 'datetime-local'}
                  value={endValue}
                  onChange={(event) => setEndValue(event.target.value)}
                  disabled={busy}
                />
              </div>
              <div className="flex flex-col gap-1">
                <label htmlFor="planner-location" className="text-xs text-muted-foreground">
                  {t('mail:actionItemFieldLocation')}
                </label>
                <Input
                  id="planner-location"
                  value={location}
                  onChange={(event) => setLocation(event.target.value)}
                  disabled={busy}
                />
              </div>
            </>
          )}

          <div className="flex flex-col gap-1">
            <label htmlFor="planner-url" className="text-xs text-muted-foreground">
              {t('mail:actionItemFieldUrl')}
            </label>
            <Input
              id="planner-url"
              type="url"
              value={url}
              onChange={(event) => setUrl(event.target.value)}
              disabled={busy}
              placeholder="https://"
            />
          </div>

          <div className="flex flex-col gap-1">
            <label htmlFor="planner-notes" className="text-xs text-muted-foreground">
              {t('mail:plannerFieldNotes')}
            </label>
            <Textarea
              id="planner-notes"
              rows={3}
              value={notes}
              onChange={(event) => setNotes(event.target.value)}
              disabled={busy}
            />
          </div>

          {!eventKind && (
            <label className="flex cursor-pointer items-center gap-2 text-xs text-muted-foreground">
              <Checkbox checked={done} onCheckedChange={(checked) => setDone(checked === true)} disabled={busy} />
              {t('mail:plannerDone')}
            </label>
          )}

          <DialogFooter className="gap-2 pt-2">
            <Button type="button" variant="ghost" onClick={onClose} disabled={busy}>
              {t('mail:plannerCancel')}
            </Button>
            <Button type="submit" disabled={busy || !canSave}>
              {editing ? t('mail:plannerSaveBtn') : t('mail:plannerCreateBtn')}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

/** Small icon used in the planner list header. */
export function PlannerKindIcon({ kind }: { kind: PlannerKind }) {
  return (
    <HugeiconsIcon
      icon={kind === 'event' ? Calendar03Icon : CheckmarkCircle02Icon}
      className="size-4"
    />
  )
}
