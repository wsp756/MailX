import { useMemo, useState } from 'react'
import { HugeiconsIcon } from '@hugeicons/react'
import { Add01Icon } from '@hugeicons/core-free-icons'
import { Button } from '@/components/ui/button'
import { t } from '@/i18n'
import type { PlannerItem } from '@/generated/accounts'
import { cn } from '@/lib/utils'

export type PlannerView = 'month' | 'week'

function key(date: Date): string {
  const pad = (value: number) => String(value).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`
}

function parseKey(value: string): Date {
  const [year, month, day] = value.split('-').map(Number)
  return new Date(year, (month ?? 1) - 1, day ?? 1)
}

function addDays(date: Date, amount: number): Date {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate() + amount)
}

function mondayOf(date: Date): Date {
  const weekday = (date.getDay() + 6) % 7
  return addDays(date, -weekday)
}

function eventDay(item: PlannerItem): string {
  if (!item.startAt) return ''
  if (item.allDay || item.startAt.length <= 10) return item.startAt.slice(0, 10)
  const date = new Date(item.startAt)
  return Number.isNaN(date.getTime()) ? item.startAt.slice(0, 10) : key(date)
}

function eventTime(item: PlannerItem): string {
  if (!item.startAt || item.allDay || item.startAt.length <= 10) return ''
  const date = new Date(item.startAt)
  if (Number.isNaN(date.getTime())) return ''
  return date.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' })
}

function label(view: PlannerView, anchor: Date): string {
  if (view === 'month') {
    return new Intl.DateTimeFormat(undefined, { year: 'numeric', month: 'long' }).format(anchor)
  }
  const start = mondayOf(anchor)
  const end = addDays(start, 6)
  const month = new Intl.DateTimeFormat(undefined, { month: 'short' }).format
  return `${month(start)} ${start.getDate()} – ${month(end)} ${end.getDate()}, ${end.getFullYear()}`
}

export function PlannerCalendar({
  items,
  selectedDate,
  onSelectDate,
  onCreateAt,
  onEditItem,
}: {
  items: PlannerItem[]
  selectedDate: string
  onSelectDate: (date: string) => void
  onCreateAt: (date: string) => void
  onEditItem: (item: PlannerItem) => void
}) {
  const [view, setView] = useState<PlannerView>('month')
  const [anchor, setAnchor] = useState(() => parseKey(selectedDate))
  const today = key(new Date())

  const byDay = useMemo(() => {
    const map = new Map<string, PlannerItem[]>()
    for (const item of items) {
      // The schedule tab shows calendar events only; to-dos live in their own tab.
      if (item.kind !== 'event') continue
      const day = eventDay(item)
      if (!day) continue
      const list = map.get(day) ?? []
      list.push(item)
      map.set(day, list)
    }
    for (const list of map.values()) list.sort((a, b) => (a.startAt ?? '').localeCompare(b.startAt ?? ''))
    return map
  }, [items])

  const days = useMemo(() => {
    if (view === 'month') {
      const first = mondayOf(new Date(anchor.getFullYear(), anchor.getMonth(), 1))
      return Array.from({ length: 42 }, (_, index) => addDays(first, index))
    }
    const first = mondayOf(anchor)
    return Array.from({ length: 7 }, (_, index) => addDays(first, index))
  }, [view, anchor])

  const move = (direction: number) => {
    setAnchor((current) => view === 'month'
      ? new Date(current.getFullYear(), current.getMonth() + direction, 1)
      : addDays(current, direction * 7))
  }

  const goToday = () => {
    const now = new Date()
    setAnchor(now)
    onSelectDate(key(now))
  }

  const cell = (date: Date) => {
    const day = key(date)
    const events = byDay.get(day) ?? []
    const outside = view === 'month' && date.getMonth() !== anchor.getMonth()
    return (
      <div
        key={day}
        data-slot="planner-day"
        data-date={day}
        data-selected={day === selectedDate}
        role="button"
        tabIndex={0}
        aria-pressed={day === selectedDate}
        aria-label={new Intl.DateTimeFormat(undefined, { dateStyle: 'full' }).format(date)}
        onClick={() => onSelectDate(day)}
        onDoubleClick={() => onCreateAt(day)}
        onKeyDown={(event) => {
          if (event.key === 'Enter' || event.key === ' ') {
            event.preventDefault()
            onSelectDate(day)
          }
        }}
        className={cn(
          'group relative min-h-14 cursor-pointer rounded-md border border-border/60 px-1.5 py-1 text-left transition-colors',
          day === today && 'bg-muted/60',
          day === selectedDate && 'ring-1 ring-primary',
          outside && 'opacity-50',
          'hover:bg-muted/50',
        )}
      >
        <span className={cn('block text-left text-xs', day === today && 'font-medium text-primary')}>
          {date.getDate()}
        </span>
        <button
          type="button"
          className="absolute right-1 top-1 hidden size-5 items-center justify-center rounded bg-secondary text-secondary-foreground group-hover:flex focus:flex"
          aria-label={t('mail:plannerAddOnDay')}
          onClick={(event) => { event.stopPropagation(); onSelectDate(day); onCreateAt(day) }}
          onDoubleClick={(event) => event.stopPropagation()}
        >
          <HugeiconsIcon icon={Add01Icon} className="size-3" />
        </button>
        {/* Month cells use a compact dot instead of the title: selecting a day
            shows its details in the side pane. The whole cell is the click
            target, so the dot and empty space are clickable too. */}
        {events.length > 0 && (
          <div className="pointer-events-none mt-1 flex items-center justify-center" aria-hidden="true">
            <span className="size-1.5 rounded-full bg-primary" />
          </div>
        )}
      </div>
    )
  }

  const weekdayNames = useMemo(() => {
    const formatter = new Intl.DateTimeFormat(undefined, { weekday: 'short' })
    return Array.from({ length: 7 }, (_, index) => formatter.format(addDays(mondayOf(anchor), index)))
  }, [anchor])

  return (
    <div data-slot="planner-calendar" className="flex min-h-0 flex-col gap-2 p-2">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1">
          <Button type="button" size="icon" variant="ghost" className="size-7" aria-label={t('mail:plannerPrevious')} onClick={() => move(-1)}>‹</Button>
          <span className="min-w-36 text-center text-sm font-medium">{label(view, anchor)}</span>
          <Button type="button" size="icon" variant="ghost" className="size-7" aria-label={t('mail:plannerNext')} onClick={() => move(1)}>›</Button>
          <Button type="button" size="sm" variant="ghost" onClick={goToday}>{t('mail:plannerToday')}</Button>
        </div>
        <div className="flex rounded-md border border-border/60 p-0.5 text-xs">
          {(['month', 'week'] as const).map((option) => (
            <button
              key={option}
              type="button"
              className={cn('rounded px-2 py-1', view === option ? 'bg-secondary text-secondary-foreground' : 'text-muted-foreground')}
              onClick={() => setView(option)}
            >
              {t(option === 'month' ? 'mail:plannerViewMonth' : 'mail:plannerViewWeek')}
            </button>
          ))}
        </div>
      </div>
      <div className="flex items-center gap-3 px-1 text-[11px] text-muted-foreground">
        <span className="flex items-center gap-1"><span className="size-1.5 rounded-full bg-primary" />{t('mail:plannerLegendEvent')}</span>
      </div>
      {view === 'month' ? (
        <div className="grid min-h-0 flex-1 grid-cols-7 gap-1 overflow-y-auto">
          {weekdayNames.map((name, index) => <div key={index} className="pb-1 text-center text-[11px] text-muted-foreground">{name}</div>)}
          {days.map(cell)}
        </div>
      ) : (
        <div className="grid min-h-0 flex-1 grid-cols-7 gap-1 overflow-y-auto">
          {days.map((date, index) => {
            const day = key(date)
            const events = byDay.get(day) ?? []
            return (
              <div
                key={day}
                data-slot="planner-day"
                data-date={day}
                data-selected={day === selectedDate}
                role="button"
                tabIndex={0}
                aria-pressed={day === selectedDate}
                aria-label={new Intl.DateTimeFormat(undefined, { dateStyle: 'full' }).format(date)}
                onClick={() => onSelectDate(day)}
                onDoubleClick={(event) => { if (event.target === event.currentTarget) onCreateAt(day) }}
                onKeyDown={(event) => {
                  if (event.key === 'Enter' || event.key === ' ') {
                    event.preventDefault()
                    onSelectDate(day)
                  }
                }}
                className={cn('flex min-h-40 cursor-pointer flex-col gap-1 rounded-md border border-border/60 p-1', day === selectedDate && 'ring-1 ring-primary')}
              >
                <span className={cn('text-center text-xs', day === today && 'font-medium text-primary')}>
                  {weekdayNames[index]} {date.getDate()}
                </span>
                {events.map((item) => (
                  <button
                    key={item.id}
                    type="button"
                    className="truncate rounded bg-secondary px-1 py-1 text-left text-[11px] text-secondary-foreground"
                    onClick={(event) => { event.stopPropagation(); onSelectDate(day); onEditItem(item) }}
                  >
                    {eventTime(item) && <span className="mr-1 text-muted-foreground">{eventTime(item)}</span>}
                    {item.title}
                  </button>
                ))}
                <button type="button" className="mt-auto text-[11px] text-muted-foreground" aria-label={t('mail:plannerAddOnDay')} onClick={(event) => { event.stopPropagation(); onSelectDate(day); onCreateAt(day) }}>+ {t('mail:plannerNew')}</button>
              </div>
            )
          })}
        </div>
      )}
    </div>
  )
}
