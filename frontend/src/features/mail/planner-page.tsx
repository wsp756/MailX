import { useMemo, useState } from 'react'
import { usePanelRef } from 'react-resizable-panels'
import { useQuery } from '@tanstack/react-query'
import { useTranslation } from 'react-i18next'
import { HugeiconsIcon } from '@hugeicons/react'
import {
  Add01Icon,
  Calendar03Icon,
  CheckmarkCircle02Icon,
  Delete02Icon,
  Edit02Icon,
  Mail01Icon,
  MoreHorizontalIcon,
} from '@hugeicons/core-free-icons'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { ResizableHandle, ResizablePanel, ResizablePanelGroup } from '@/components/ui/resizable'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { t } from '@/i18n'
import type { CreatePlannerItemRequest, PlannerItem, PlannerKind, UpdatePlannerItemRequest } from '@/generated/accounts'
import type { MailxClient } from '@/lib/mailx-client'
import { cn } from '@/lib/utils'
import { PlannerCalendar } from './planner-calendar'
import { PlannerItemDialog } from './planner-item-dialog'
import { OPEN_EMAIL_BY_ID_EVENT, type OpenEmailByIdRequest } from './mail-navigation'
import { loadMailTree } from './mail-tree'
import { usePlanner } from './use-planner'
import { mailKeys } from '@/lib/query-client'

function localDay(date: Date): string {
  const pad = (value: number) => String(value).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`
}

function dayKey(value: string | null): string {
  if (!value) return ''
  if (value.length <= 10) return value.slice(0, 10)
  const date = new Date(value)
  return Number.isNaN(date.getTime()) ? value.slice(0, 10) : localDay(date)
}

function formatDue(value: string | null, allDay: boolean): string {
  if (!value) return t('mail:plannerNoDate')
  if (allDay || value.length <= 10) return value.slice(0, 10)
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) return value.slice(0, 16)
  return date.toLocaleString(undefined, {
    month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit',
  })
}

function isOverdue(item: PlannerItem): boolean {
  if (!item.startAt || item.done) return false
  const ts = item.allDay
    ? new Date(`${item.startAt.slice(0, 10)}T23:59:59`).getTime()
    : new Date(item.startAt).getTime()
  return !Number.isNaN(ts) && ts < Date.now()
}

type Group = { key: string; label: string; items: PlannerItem[] }

function taskGroups(items: PlannerItem[]): Group[] {
  const today = localDay(new Date())
  const visible = items.filter((item) => item.kind === 'task')
  const open = visible.filter((item) => !item.done)
  const groups: Group[] = [
    { key: 'overdue', label: t('mail:plannerOverdueGroup'), items: open.filter((item) => dayKey(item.startAt) && dayKey(item.startAt) < today) },
    { key: 'today', label: t('mail:plannerToday'), items: open.filter((item) => dayKey(item.startAt) === today) },
    { key: 'later', label: t('mail:plannerLater'), items: open.filter((item) => !dayKey(item.startAt) || dayKey(item.startAt) > today) },
    { key: 'done', label: t('mail:plannerCompleted'), items: visible.filter((item) => item.done) },
  ]
  return groups.filter((group) => group.items.length > 0)
}

function eventGroups(items: PlannerItem[], selectedDate: string): Group[] {
  const visible = items.filter((item) => item.kind === 'event' && !item.done)
  return [
    { key: 'selected', label: selectedDate, items: visible.filter((item) => dayKey(item.startAt) === selectedDate) },
    { key: 'unscheduled', label: t('mail:plannerUnscheduled'), items: visible.filter((item) => !item.startAt) },
  ].filter((group) => group.items.length > 0)
}

function PlannerRow({
  item,
  kind,
  selected,
  full,
  accountName,
  onSelect,
  onToggle,
  onEdit,
  onDelete,
  onOpenMail,
}: {
  item: PlannerItem
  kind: PlannerKind
  selected: boolean
  /** Detail pane rows show every field in full instead of a compact preview. */
  full: boolean
  /** Human-readable account name; internal account IDs are never shown. */
  accountName: string | null
  onSelect: () => void
  onToggle: () => void
  onEdit: () => void
  onDelete: () => void
  onOpenMail: () => void
}) {
  const overdue = isOverdue(item)
  return (
    <div
      data-slot="planner-row"
      data-selected={selected}
      role="button"
      tabIndex={0}
      aria-pressed={selected}
      onClick={onSelect}
      onKeyDown={(event) => {
        if (event.key === 'Enter' || event.key === ' ') {
          event.preventDefault()
          onSelect()
        }
      }}
      className={cn(
        'group flex cursor-pointer items-start gap-2 border-b border-border/60 px-3 py-2.5 last:border-b-0',
        'transition-colors hover:bg-muted/40',
        selected && 'bg-accent/60 hover:bg-accent/60',
      )}
    >
      {kind === 'task' && (
        <Checkbox
          checked={item.done}
          onCheckedChange={onToggle}
          aria-label={item.done ? t('mail:plannerMarkUndone') : t('mail:plannerMarkDone')}
          className="mt-0.5"
        />
      )}
      <div className="min-w-0 flex-1">
        <div className={cn('text-sm font-medium', full ? 'break-words' : 'truncate', item.done && 'line-through text-muted-foreground')}>
          {item.title}
        </div>
        <div className="mt-0.5 flex flex-wrap items-center gap-x-3 gap-y-0.5 text-xs text-muted-foreground">
          <span className={cn(overdue && 'text-destructive')}>
            {kind === 'event' ? t('mail:plannerFieldStart') : t('mail:plannerFieldDue')}: {formatDue(item.startAt, item.allDay)}
          </span>
          {overdue && <span className="text-destructive">{t('mail:plannerOverdue')}</span>}
          {item.remindAt && <span>{t('mail:plannerRemindAt')}: {formatDue(item.remindAt, false)}</span>}
          {accountName && <span className={full ? 'break-words' : 'max-w-40 truncate'}>{accountName}</span>}
        </div>
        {item.notes && (
          <p className={cn('mt-1 text-xs text-muted-foreground whitespace-pre-wrap', full ? 'break-words' : 'line-clamp-2')}>
            {item.notes}
          </p>
        )}
      </div>
      <div className="flex shrink-0 items-center gap-0.5 opacity-60 group-hover:opacity-100 transition-opacity">
        {item.emailId && (
          <Tooltip>
            <TooltipTrigger render={<Button type="button" size="icon" variant="ghost" className="size-7" aria-label={t('mail:plannerOpenMail')} onClick={onOpenMail} />}>
              <HugeiconsIcon icon={Mail01Icon} className="size-4" />
            </TooltipTrigger>
            <TooltipContent>{t('mail:plannerOpenMail')}</TooltipContent>
          </Tooltip>
        )}
        <DropdownMenu>
          <DropdownMenuTrigger
            render={<Button type="button" size="icon" variant="ghost" className="size-7" aria-label={t('mail:moreActions')} />}
          >
            <HugeiconsIcon icon={MoreHorizontalIcon} className="size-4" />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem onClick={onEdit}>
              <HugeiconsIcon icon={Edit02Icon} className="size-4" />
              {t('mail:plannerEdit')}
            </DropdownMenuItem>
            <DropdownMenuItem onClick={onDelete} variant="destructive">
              <HugeiconsIcon icon={Delete02Icon} className="size-4" />
              {t('mail:plannerDelete')}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
    </div>
  )
}

/** Right-hand detail pane: reads the whole item, never clips long content. */
function PlannerDetail({
  item,
  kind,
  accountName,
  onEdit,
  onToggle,
  onOpenMail,
}: {
  item: PlannerItem | null
  kind: PlannerKind
  /** Human-readable account name; internal account IDs are never shown. */
  accountName: string | null
  onEdit: () => void
  onToggle: () => void
  onOpenMail: () => void
}) {
  if (!item) {
    return (
      <div data-slot="planner-detail" className="flex h-full flex-col">
        <div className="border-b border-border/60 px-3 py-2 text-xs font-semibold text-muted-foreground">
          {t('mail:plannerDetailTitle')}
        </div>
        <div className="flex flex-1 items-center justify-center px-4 text-center text-xs text-muted-foreground">
          {t('mail:plannerDetailEmpty')}
        </div>
      </div>
    )
  }
  const overdue = isOverdue(item)
  return (
    <div data-slot="planner-detail" className="flex h-full min-h-0 flex-col">
      <div className="flex items-center justify-between gap-2 border-b border-border/60 px-3 py-2">
        <span className="text-xs font-semibold text-muted-foreground">{t('mail:plannerDetailTitle')}</span>
        <Button type="button" size="xs" variant="ghost" onClick={onEdit}>
          <HugeiconsIcon icon={Edit02Icon} className="size-3.5" />
          {t('mail:plannerEdit')}
        </Button>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-3 py-3">
        <h3 className={cn('break-words text-base font-semibold', item.done && 'line-through text-muted-foreground')}>
          {item.title}
        </h3>
        <dl className="mt-4 space-y-3 text-xs">
          <div>
            <dt className="text-muted-foreground">{t('mail:plannerDetailStatus')}</dt>
            <dd className="mt-0.5">
              <span className={cn(overdue && !item.done && 'text-destructive')}>
                {item.done ? t('mail:plannerCompleted') : overdue ? t('mail:plannerOverdue') : t('mail:plannerDetailPending')}
              </span>
            </dd>
          </div>
          <div>
            <dt className="text-muted-foreground">{kind === 'event' ? t('mail:plannerFieldStart') : t('mail:plannerFieldDue')}</dt>
            <dd className="mt-0.5 break-words">{formatDue(item.startAt, item.allDay)}</dd>
          </div>
          {item.endAt && (
            <div>
              <dt className="text-muted-foreground">{t('mail:plannerFieldEnd')}</dt>
              <dd className="mt-0.5 break-words">{formatDue(item.endAt, item.allDay)}</dd>
            </div>
          )}
          {item.remindAt && (
            <div>
              <dt className="text-muted-foreground">{t('mail:plannerRemindAt')}</dt>
              <dd className="mt-0.5 break-words">{formatDue(item.remindAt, false)}</dd>
            </div>
          )}
          {item.location && (
            <div>
              <dt className="text-muted-foreground">{t('mail:plannerDetailLocation')}</dt>
              <dd className="mt-0.5 break-words">{item.location}</dd>
            </div>
          )}
          {item.url && (
            <div>
              <dt className="text-muted-foreground">{t('mail:plannerDetailLink')}</dt>
              <dd className="mt-0.5 break-all">
                <a href={item.url} target="_blank" rel="noreferrer" className="text-primary underline-offset-2 hover:underline">{item.url}</a>
              </dd>
            </div>
          )}
          {accountName && (
            <div>
              <dt className="text-muted-foreground">{t('mail:plannerDetailAccount')}</dt>
              <dd className="mt-0.5 break-words">{accountName}</dd>
            </div>
          )}
          <div>
            <dt className="text-muted-foreground">{t('mail:plannerDetailSourceMail')}</dt>
            <dd className="mt-0.5">
              {item.emailId ? (
                <button type="button" onClick={onOpenMail} className="text-primary underline-offset-2 hover:underline">
                  {t('mail:plannerOpenMail')}
                </button>
              ) : (
                <span className="text-muted-foreground">{t('mail:plannerDetailNoEmail')}</span>
              )}
            </dd>
          </div>
          <div>
            <dt className="text-muted-foreground">{t('mail:plannerDetailContent')}</dt>
            <dd className="mt-1 whitespace-pre-wrap break-words text-foreground/90">
              {item.notes?.trim() || <span className="text-muted-foreground">{t('mail:plannerDetailNoNotes')}</span>}
            </dd>
          </div>
        </dl>
      </div>
      {kind === 'task' && (
        <div className="border-t border-border/60 p-2">
          <Button type="button" size="sm" variant="outline" className="w-full" onClick={onToggle}>
            {item.done ? t('mail:plannerMarkUndone') : t('mail:plannerMarkDone')}
          </Button>
        </div>
      )}
    </div>
  )
}

/** Full-pane planner: a calendar for events, a selectable list + detail for to-dos. */
const DETAIL_WIDTH_KEY_EVENT = 'mailx.planner.detailWidth.event'
const DETAIL_WIDTH_KEY_TASK = 'mailx.planner.detailWidth.task'
const DETAIL_WIDTH_DEFAULT_EVENT = 28
const DETAIL_WIDTH_DEFAULT_TASK = 24

function readDetailWidth(key: string, fallback: number): number {
  if (typeof window === 'undefined') return fallback
  try {
    const raw = window.localStorage.getItem(key)
    if (raw === null) return fallback
    const value = Number(raw)
    return Number.isFinite(value) && value >= 15 && value <= 60 ? value : fallback
  } catch {
    return fallback
  }
}

type LayoutMeta = { isUserInteraction?: boolean } | undefined

export function PlannerPage({
  client,
  tab,
}: {
  client: MailxClient
  tab: 'event' | 'task'
}) {
  useTranslation()
  const planner = usePlanner(client)
  // Map internal account IDs to human names; never surface the raw ID to users.
  const accounts = useQuery({
    queryKey: mailKeys.tree(),
    queryFn: () => loadMailTree(client),
    select: (tree) => tree.accounts,
  })
  const accountNameById = useMemo(() => {
    const map = new Map<string, string>()
    for (const account of accounts.data ?? []) {
      map.set(account.id, account.displayName || account.emailAddress)
    }
    return map
  }, [accounts.data])
  const nameFor = (item: PlannerItem): string | null =>
    item.accountId ? accountNameById.get(item.accountId) ?? null : null

  const [editing, setEditing] = useState<PlannerItem | null>(null)
  const [creating, setCreating] = useState(false)
  const [creatingAt, setCreatingAt] = useState<string | null>(null)
  const [selectedDate, setSelectedDate] = useState(() => localDay(new Date()))
  const [selectedTaskId, setSelectedTaskId] = useState<string | null>(null)
  const [eventDetailWidth, setEventDetailWidth] = useState(() => readDetailWidth(DETAIL_WIDTH_KEY_EVENT, DETAIL_WIDTH_DEFAULT_EVENT))
  const [taskDetailWidth, setTaskDetailWidth] = useState(() => readDetailWidth(DETAIL_WIDTH_KEY_TASK, DETAIL_WIDTH_DEFAULT_TASK))
  const eventDetailPanel = usePanelRef()
  const taskDetailPanel = usePanelRef()

  const saveDetailWidth = (key: string, panel: typeof eventDetailPanel, setter: (value: number) => void) => (_layout: unknown, meta: LayoutMeta) => {
    // Only persist widths that came from an actual drag; ignore the initial layout event.
    if (!meta?.isUserInteraction) return
    const detail = panel.current?.getSize().asPercentage
    if (detail === undefined || !Number.isFinite(detail)) return
    const clamped = Math.min(60, Math.max(15, detail))
    setter(clamped)
    try { window.localStorage.setItem(key, String(clamped)) } catch { /* storage unavailable: keep in-memory only */ }
  }

  const kind: PlannerKind = tab
  const selectedTask = useMemo(
    () => planner.items.find((item) => item.kind === 'task' && item.id === selectedTaskId) ?? null,
    [planner.items, selectedTaskId],
  )
  const groups = useMemo(
    () => kind === 'event' ? eventGroups(planner.items, selectedDate) : taskGroups(planner.items),
    [planner.items, kind, selectedDate],
  )
  const count = planner.items.filter((item) => item.kind === kind).length

  const openMail = (item: PlannerItem) => {
    if (!item.emailId || !item.accountId) return
    const request: OpenEmailByIdRequest = { accountId: item.accountId, emailId: item.emailId }
    window.dispatchEvent(new CustomEvent(OPEN_EMAIL_BY_ID_EVENT, { detail: request }))
  }

  const save = async (input: { create?: CreatePlannerItemRequest; update?: UpdatePlannerItemRequest }) => {
    if (input.create) await planner.createItem(input.create)
    else if (input.update) await planner.updateItem(input.update)
  }

  const closeDialog = () => { setCreating(false); setCreatingAt(null); setEditing(null) }
  const newItem = () => {
    if (kind === 'event') setCreatingAt(selectedDate)
    else setCreating(true)
  }

  const list = (
    <>
      {planner.isPending ? (
        <div className="p-4 text-sm text-muted-foreground">{t('common:loading')}</div>
      ) : count === 0 ? (
        <Empty className="m-4">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <HugeiconsIcon icon={kind === 'event' ? Calendar03Icon : CheckmarkCircle02Icon} />
            </EmptyMedia>
            <EmptyTitle>{kind === 'event' ? t('mail:plannerSchedule') : t('mail:plannerTodos')}</EmptyTitle>
            <EmptyDescription>{t('mail:plannerEmpty')}</EmptyDescription>
          </EmptyHeader>
        </Empty>
      ) : groups.length === 0 ? (
        <div className="p-4 text-sm text-muted-foreground">{t('mail:plannerEmptyDay')}</div>
      ) : (
        groups.map((group) => (
          <div key={group.key}>
            <div className="sticky top-0 z-10 border-b border-border/60 bg-mail-list/95 px-3 py-1.5 text-xs font-semibold text-muted-foreground backdrop-blur">
              {group.label}
            </div>
            {group.items.map((item) => (
              <PlannerRow
                key={item.id}
                item={item}
                kind={kind}
                full={kind === 'event'}
                selected={kind === 'task' && item.id === selectedTaskId}
                accountName={nameFor(item)}
                onSelect={() => { if (kind === 'task') setSelectedTaskId(item.id) }}
                onToggle={() => { void planner.toggleDone(item) }}
                onEdit={() => setEditing(item)}
                onDelete={() => {
                  if (window.confirm(t('mail:plannerDeleteConfirm'))) {
                    if (item.id === selectedTaskId) setSelectedTaskId(null)
                    void planner.deleteItem(item.id)
                  }
                }}
                onOpenMail={() => openMail(item)}
              />
            ))}
          </div>
        ))
      )}
    </>
  )

  return (
    <div data-slot="planner-page" className="flex h-full min-h-0 flex-col bg-mail-list">
      <div className="flex items-center justify-between gap-2 border-b border-border/60 px-3 py-2">
        <div className="flex items-center gap-2 text-sm font-medium">
          <HugeiconsIcon icon={kind === 'event' ? Calendar03Icon : CheckmarkCircle02Icon} className="size-4" />
          <span>{kind === 'event' ? t('mail:plannerSchedule') : t('mail:plannerTodos')}</span>
          <span className="text-muted-foreground">({count})</span>
        </div>
        <Button type="button" size="sm" variant="outline" onClick={newItem}>
          <HugeiconsIcon icon={Add01Icon} className="size-4" />
          {t('mail:plannerNew')}
        </Button>
      </div>

      {kind === 'event' ? (
        <ResizablePanelGroup
          orientation="horizontal"
          className="min-h-0 flex-1"
          onLayoutChanged={saveDetailWidth(DETAIL_WIDTH_KEY_EVENT, eventDetailPanel, setEventDetailWidth)}
        >
          <ResizablePanel defaultSize={`${100 - eventDetailWidth}%`} minSize="35%" className="min-h-0 min-w-0">
            <PlannerCalendar
              items={planner.items}
              selectedDate={selectedDate}
              onSelectDate={setSelectedDate}
              onCreateAt={(date) => setCreatingAt(date)}
              onEditItem={setEditing}
            />
          </ResizablePanel>
          <ResizableHandle withHandle />
          <ResizablePanel panelRef={eventDetailPanel} defaultSize={`${eventDetailWidth}%`} minSize="15%" maxSize="60%" className="flex min-h-0 flex-col border-l border-border/60">
            <div className="border-b border-border/60 px-3 py-2 text-xs font-semibold text-muted-foreground">
              {new Intl.DateTimeFormat(undefined, { month: 'long', day: 'numeric', weekday: 'short' }).format(new Date(`${selectedDate}T00:00:00`))}
            </div>
            <div className="min-h-0 flex-1 overflow-y-auto">{list}</div>
          </ResizablePanel>
        </ResizablePanelGroup>
      ) : (
        <ResizablePanelGroup
          orientation="horizontal"
          className="min-h-0 flex-1"
          onLayoutChanged={saveDetailWidth(DETAIL_WIDTH_KEY_TASK, taskDetailPanel, setTaskDetailWidth)}
        >
          <ResizablePanel defaultSize={`${100 - taskDetailWidth}%`} minSize="35%" className="min-h-0 min-w-0 overflow-y-auto">{list}</ResizablePanel>
          <ResizableHandle withHandle />
          <ResizablePanel panelRef={taskDetailPanel} defaultSize={`${taskDetailWidth}%`} minSize="15%" maxSize="60%" className="flex min-h-0 flex-col border-l border-border/60">
            <PlannerDetail
              item={selectedTask}
              kind="task"
              accountName={selectedTask ? nameFor(selectedTask) : null}
              onEdit={() => { if (selectedTask) setEditing(selectedTask) }}
              onToggle={() => { if (selectedTask) void planner.toggleDone(selectedTask) }}
              onOpenMail={() => { if (selectedTask) openMail(selectedTask) }}
            />
          </ResizablePanel>
        </ResizablePanelGroup>
      )}

      {(creating || editing || creatingAt) && (
        <PlannerItemDialog
          key={editing ? `edit:${editing.id}` : `create:${creatingAt ?? 'blank'}`}
          item={editing}
          kind={kind}
          initialDate={creatingAt}
          onClose={closeDialog}
          onSave={save}
        />
      )}
    </div>
  )
}
