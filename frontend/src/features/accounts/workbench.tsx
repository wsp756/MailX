import { useState, useCallback, useEffect } from 'react'
import { useTranslation } from 'react-i18next'
import { HugeiconsIcon } from '@hugeicons/react'
import {
  Add01Icon,
  Delete02Icon,
  PencilEdit02Icon,
  Clock01Icon,
  Alert01Icon,
  StarIcon,
  Flag01Icon,
} from '@hugeicons/core-free-icons'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Textarea } from '@/components/ui/textarea'
import { Checkbox } from '@/components/ui/checkbox'
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogFooter } from '@/components/ui/dialog'
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { cn } from '@/lib/utils'
import type { MailxClient } from '@/lib/mailx-client'
import type { WorkbenchItem as WorkbenchItemType } from '@/generated/accounts'

// ── Types ──────────────────────────────────────────────────

export type WorkStatus = 'todo' | 'doing' | 'done'
export type WorkPriority = 'low' | 'normal' | 'high'
export type WorkItem = WorkbenchItemType

// ── Helpers ────────────────────────────────────────────────

function todayStr(): string {
  return new Date().toISOString().slice(0, 10)
}

function newWorkItem(date: string): WorkItem {
  return {
    id: crypto.randomUUID(),
    title: '',
    status: 'todo',
    priority: 'normal',
    important: false,
    urgent: false,
    date,
    notes: '',
    checklist: [],
    createdAt: Date.now(),
    updatedAt: Date.now(),
  }
}

// ── Quadrant helpers ────────────────────────────────────────

function quadrantOf(item: WorkItem): 'q1' | 'q2' | 'q3' | 'q4' {
  if (item.important && item.urgent) return 'q1'
  if (item.important && !item.urgent) return 'q2'
  if (!item.important && item.urgent) return 'q3'
  return 'q4'
}

// ── Item card ──────────────────────────────────────────────

function ItemCard({
  item,
  onEdit,
  onDelete,
  onToggleImportant,
  onToggleUrgent,
}: {
  item: WorkItem
  onEdit: (item: WorkItem) => void
  onDelete: (id: string) => void
  onToggleImportant: (id: string) => void
  onToggleUrgent: (id: string) => void
}) {
  const { t: tt } = useTranslation('accounts')
  const doneCount = item.checklist.filter((c) => c.done).length
  const total = item.checklist.length
  return (
    <Card className={cn('group relative transition-shadow hover:shadow-md', item.status === 'done' && 'opacity-60')}>
      <CardContent className="flex items-start gap-2 p-3">
        <div className="flex min-w-0 flex-1 flex-col gap-1.5">
          <div className="flex items-center gap-1.5">
            {item.important && <HugeiconsIcon icon={StarIcon} className="size-3.5 shrink-0 text-amber-500" />}
            {item.urgent && <HugeiconsIcon icon={Flag01Icon} className="size-3.5 shrink-0 text-red-500" />}
            <span className={cn('text-sm font-medium', item.status === 'done' && 'line-through text-muted-foreground')}>
              {item.title || tt('wbUntitled')}
            </span>
          </div>
          {total > 0 && (
            <div className="flex items-center gap-1.5">
              <span className="text-xs text-muted-foreground">{doneCount}/{total}</span>
            </div>
          )}
          {item.notes && <p className="text-xs text-muted-foreground line-clamp-2">{item.notes}</p>}
        </div>
        <div className="flex shrink-0 items-center gap-0.5">
          <Button variant="ghost" size="icon-xs" onClick={() => onToggleImportant(item.id)} title={tt('wbImportant')}>
            <HugeiconsIcon icon={StarIcon} className={cn('size-3.5', item.important ? 'text-amber-500' : 'text-muted-foreground')} />
          </Button>
          <Button variant="ghost" size="icon-xs" onClick={() => onToggleUrgent(item.id)} title={tt('wbUrgent')}>
            <HugeiconsIcon icon={Flag01Icon} className={cn('size-3.5', item.urgent ? 'text-red-500' : 'text-muted-foreground')} />
          </Button>
          <Button variant="ghost" size="icon-xs" onClick={() => onEdit(item)} title={tt('wbEdit')}>
            <HugeiconsIcon icon={PencilEdit02Icon} className="size-3.5" />
          </Button>
          <Button variant="ghost" size="icon-xs" onClick={() => onDelete(item.id)} title={tt('wbDelete')}>
            <HugeiconsIcon icon={Delete02Icon} className="size-3.5" />
          </Button>
        </div>
      </CardContent>
    </Card>
  )
}

// ── Quadrant column ────────────────────────────────────────

function QuadrantColumn({
  title,
  icon,
  tone,
  items,
  onEdit,
  onDelete,
  onToggleImportant,
  onToggleUrgent,
}: {
  title: string
  icon: Parameters<typeof HugeiconsIcon>[0]['icon']
  tone: string
  items: WorkItem[]
  onEdit: (item: WorkItem) => void
  onDelete: (id: string) => void
  onToggleImportant: (id: string) => void
  onToggleUrgent: (id: string) => void
}) {
  const { t: tt } = useTranslation('accounts')
  return (
    <Card className={cn('flex flex-col', tone)}>
      <CardHeader className="pb-2">
        <CardTitle className="flex items-center gap-1.5 text-sm">
          <HugeiconsIcon icon={icon} className="size-4" />
          {title}
          <span className="ml-auto text-xs font-normal text-muted-foreground">{items.length}</span>
        </CardTitle>
      </CardHeader>
      <CardContent className="flex flex-1 flex-col gap-2 pt-0">
        {items.length === 0 ? (
          <p className="py-4 text-center text-xs text-muted-foreground/60">{tt('wbEmpty')}</p>
        ) : (
          items.map((item) => (
            <ItemCard
              key={item.id}
              item={item}
              onEdit={onEdit}
              onDelete={onDelete}
              onToggleImportant={onToggleImportant}
              onToggleUrgent={onToggleUrgent}
            />
          ))
        )}
      </CardContent>
    </Card>
  )
}

// ── Edit dialog ────────────────────────────────────────────

function EditDialog({
  item,
  open,
  onOpenChange,
  onSave,
}: {
  item: WorkItem | null
  open: boolean
  onOpenChange: (open: boolean) => void
  onSave: (item: WorkItem) => void
}) {
  const { t: tt } = useTranslation('accounts')
  const [title, setTitle] = useState(item?.title ?? '')
  const [notes, setNotes] = useState(item?.notes ?? '')
  const [status, setStatus] = useState<WorkStatus>(item?.status ?? 'todo')
  const [priority, setPriority] = useState<WorkPriority>(item?.priority ?? 'normal')
  const [important, setImportant] = useState(item?.important ?? false)
  const [urgent, setUrgent] = useState(item?.urgent ?? false)
  const [checklistText, setChecklistText] = useState('')
  const [checklist, setChecklist] = useState<{ text: string; done: boolean }[]>(item?.checklist ?? [])

  if (!item) return null

  const addChecklistItem = () => {
    const text = checklistText.trim()
    if (!text) return
    setChecklist([...checklist, { text, done: false }])
    setChecklistText('')
  }

  const removeChecklistItem = (index: number) => {
    setChecklist(checklist.filter((_, i) => i !== index))
  }

  const toggleChecklistItem = (index: number) => {
    setChecklist(checklist.map((c, i) => (i === index ? { ...c, done: !c.done } : c)))
  }

  const handleSave = () => {
    if (!title.trim()) return
    onSave({
      ...item,
      title: title.trim(),
      notes: notes.trim(),
      status,
      priority,
      important,
      urgent,
      checklist,
    })
    onOpenChange(false)
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-md">
        <DialogHeader>
          <DialogTitle>{tt('wbEditTitle')}</DialogTitle>
        </DialogHeader>
        <div className="flex flex-col gap-3">
          <Input
            autoFocus
            placeholder={tt('wbTitlePlaceholder')}
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            onKeyDown={(e) => { if (e.key === 'Enter' && title.trim()) handleSave() }}
          />
          <div className="flex gap-2">
            <select
              className="h-8 rounded-md border border-input bg-background px-2 text-sm"
              value={status}
              onChange={(e) => setStatus(e.target.value as WorkStatus)}
            >
              <option value="todo">{tt('wbTodo')}</option>
              <option value="doing">{tt('wbDoing')}</option>
              <option value="done">{tt('wbDone')}</option>
            </select>
            <select
              className="h-8 rounded-md border border-input bg-background px-2 text-sm"
              value={priority}
              onChange={(e) => setPriority(e.target.value as WorkPriority)}
            >
              <option value="low">{tt('wbLowPriority')}</option>
              <option value="normal">{tt('wbNormalPriority')}</option>
              <option value="high">{tt('wbHighPriority')}</option>
            </select>
          </div>
          <div className="flex gap-4">
            <label className="flex items-center gap-1.5 text-sm">
              <Checkbox checked={important} onCheckedChange={(v) => setImportant(v === true)} />
              <HugeiconsIcon icon={StarIcon} className="size-3.5 text-amber-500" />
              {tt('wbImportant')}
            </label>
            <label className="flex items-center gap-1.5 text-sm">
              <Checkbox checked={urgent} onCheckedChange={(v) => setUrgent(v === true)} />
              <HugeiconsIcon icon={Flag01Icon} className="size-3.5 text-red-500" />
              {tt('wbUrgent')}
            </label>
          </div>
          <Textarea
            placeholder={tt('wbNotesPlaceholder')}
            value={notes}
            onChange={(e) => setNotes(e.target.value)}
            rows={2}
          />
          <div className="flex flex-col gap-1.5">
            <div className="flex items-center gap-1.5">
              <Input
                placeholder={tt('wbChecklistPlaceholder')}
                value={checklistText}
                onChange={(e) => setChecklistText(e.target.value)}
                onKeyDown={(e) => { if (e.key === 'Enter') { e.preventDefault(); addChecklistItem() } }}
                className="h-8"
              />
              <Button variant="outline" size="sm" onClick={addChecklistItem}>{tt('wbAdd')}</Button>
            </div>
            {checklist.length > 0 && (
              <div className="flex flex-col gap-1">
                {checklist.map((c, i) => (
                  <div key={i} className="flex items-center gap-1.5">
                    <Checkbox checked={c.done} onCheckedChange={() => toggleChecklistItem(i)} />
                    <span className={cn('text-sm', c.done && 'line-through text-muted-foreground')}>{c.text}</span>
                    <Button variant="ghost" size="icon-xs" onClick={() => removeChecklistItem(i)}>
                      <HugeiconsIcon icon={Delete02Icon} className="size-3" />
                    </Button>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={() => onOpenChange(false)}>{tt('wbCancel')}</Button>
          <Button onClick={handleSave} disabled={!title.trim()}>{tt('wbSave')}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

// ── Main component ─────────────────────────────────────────

export function Workbench({ client }: { client: MailxClient }) {
  const { t: tt } = useTranslation('accounts')
  const [items, setItems] = useState<WorkItem[]>([])
  const [editing, setEditing] = useState<WorkItem | null>(null)
  const [dialogOpen, setDialogOpen] = useState(false)
  const [quickTitle, setQuickTitle] = useState('')
  const [loading, setLoading] = useState(true)

  useEffect(() => {
    client.listWorkbenchItems()
      .then(setItems)
      .catch(() => {})
      .finally(() => setLoading(false))
  }, [client])

  const refresh = useCallback(() => {
    client.listWorkbenchItems().then(setItems).catch(() => {})
  }, [client])

  if (loading) return <div className="py-8 text-center text-sm text-muted-foreground">{tt('wbTodayTasks')}</div>

  const handleAdd = () => {
    const title = quickTitle.trim()
    if (!title) return
    const item = { ...newWorkItem(todayStr()), title }
    client.upsertWorkbenchItem(item)
      .then(() => { refresh(); setQuickTitle('') })
      .catch(() => {})
  }

  const handleEdit = (item: WorkItem) => {
    setEditing(item)
    setDialogOpen(true)
  }

  const handleSave = (item: WorkItem) => {
    client.upsertWorkbenchItem(item).then(refresh).catch(() => {})
  }

  const handleDelete = (id: string) => {
    client.deleteWorkbenchItem(id).then(refresh).catch(() => {})
  }

  const handleToggleImportant = (id: string) => {
    const item = items.find((i) => i.id === id)
    if (item) client.upsertWorkbenchItem({ ...item, important: !item.important }).then(refresh).catch(() => {})
  }

  const handleToggleUrgent = (id: string) => {
    const item = items.find((i) => i.id === id)
    if (item) client.upsertWorkbenchItem({ ...item, urgent: !item.urgent }).then(refresh).catch(() => {})
  }

  // Today's items grouped by status
  const todaysItems = items.filter((i) => i.date === todayStr())
  const todoItems = todaysItems.filter((i) => i.status === 'todo')
  const doingItems = todaysItems.filter((i) => i.status === 'doing')
  const doneItems = todaysItems.filter((i) => i.status === 'done')

  // All items for quadrants (exclude done)
  const activeItems = items.filter((i) => i.status !== 'done')
  const q1 = activeItems.filter((i) => quadrantOf(i) === 'q1')
  const q2 = activeItems.filter((i) => quadrantOf(i) === 'q2')
  const q3 = activeItems.filter((i) => quadrantOf(i) === 'q3')
  const q4 = activeItems.filter((i) => quadrantOf(i) === 'q4')

  return (
    <div className="flex flex-col gap-4">
      {/* Quick add */}
      <Card>
        <CardContent className="flex items-center gap-2 p-3">
          <Input
            placeholder={tt('wbQuickAddPlaceholder')}
            value={quickTitle}
            onChange={(e) => setQuickTitle(e.target.value)}
            onKeyDown={(e) => { if (e.key === 'Enter') handleAdd() }}
            className="h-8"
          />
          <Button size="sm" onClick={handleAdd} disabled={!quickTitle.trim()}>
            <HugeiconsIcon icon={Add01Icon} className="size-3.5" />
            {tt('wbAdd')}
          </Button>
        </CardContent>
      </Card>

      {/* Today's list */}
      <div className="flex flex-col gap-3">
        <h3 className="text-sm font-semibold">{tt('wbTodayTasks')}</h3>
        {todaysItems.length === 0 ? (
          <Empty>
            <EmptyHeader>
              <EmptyMedia variant="icon"><HugeiconsIcon icon={Clock01Icon} /></EmptyMedia>
              <EmptyTitle>{tt('wbNoTasks')}</EmptyTitle>
              <EmptyDescription>{tt('wbNoTasksDesc')}</EmptyDescription>
            </EmptyHeader>
          </Empty>
        ) : (
          <div className="flex flex-col gap-2">
            {todoItems.map((item) => (
              <ItemCard key={item.id} item={item} onEdit={handleEdit} onDelete={handleDelete}
                onToggleImportant={handleToggleImportant} onToggleUrgent={handleToggleUrgent} />
            ))}
            {doingItems.map((item) => (
              <ItemCard key={item.id} item={item} onEdit={handleEdit} onDelete={handleDelete}
                onToggleImportant={handleToggleImportant} onToggleUrgent={handleToggleUrgent} />
            ))}
            {doneItems.length > 0 && (
              <div className="mt-1 flex flex-col gap-2 border-t pt-2">
                <span className="text-xs text-muted-foreground">{tt('wbCompleted')}</span>
                {doneItems.map((item) => (
                  <ItemCard key={item.id} item={item} onEdit={handleEdit} onDelete={handleDelete}
                    onToggleImportant={handleToggleImportant} onToggleUrgent={handleToggleUrgent} />
                ))}
              </div>
            )}
          </div>
        )}
      </div>

      {/* Four quadrants */}
      <div className="flex flex-col gap-3">
        <h3 className="text-sm font-semibold">{tt('wbFourQuadrants')}</h3>
        <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
          <QuadrantColumn
            title={tt('wbQ1Title')}
            icon={Alert01Icon}
            tone="border-t-2 border-t-red-500"
            items={q1}
            onEdit={handleEdit}
            onDelete={handleDelete}
            onToggleImportant={handleToggleImportant}
            onToggleUrgent={handleToggleUrgent}
          />
          <QuadrantColumn
            title={tt('wbQ2Title')}
            icon={StarIcon}
            tone="border-t-2 border-t-amber-500"
            items={q2}
            onEdit={handleEdit}
            onDelete={handleDelete}
            onToggleImportant={handleToggleImportant}
            onToggleUrgent={handleToggleUrgent}
          />
          <QuadrantColumn
            title={tt('wbQ3Title')}
            icon={Flag01Icon}
            tone="border-t-2 border-t-blue-500"
            items={q3}
            onEdit={handleEdit}
            onDelete={handleDelete}
            onToggleImportant={handleToggleImportant}
            onToggleUrgent={handleToggleUrgent}
          />
          <QuadrantColumn
            title={tt('wbQ4Title')}
            icon={Clock01Icon}
            tone="border-t-2 border-t-gray-400"
            items={q4}
            onEdit={handleEdit}
            onDelete={handleDelete}
            onToggleImportant={handleToggleImportant}
            onToggleUrgent={handleToggleUrgent}
          />
        </div>
      </div>

      <EditDialog
        key={editing?.id}
        item={editing}
        open={dialogOpen}
        onOpenChange={setDialogOpen}
        onSave={handleSave}
      />
    </div>
  )
}
