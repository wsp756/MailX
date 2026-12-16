import { useState, type FormEvent } from 'react'
import { useTranslation } from 'react-i18next'
import { HugeiconsIcon } from '@hugeicons/react'
import { Add01Icon, Delete02Icon } from '@hugeicons/core-free-icons'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Field, FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { t } from '@/i18n'
import { errorText } from '@/i18n/errors'
import type {
  MailRule,
  MailTag,
  RuleActionInput,
  RuleConditionField,
  RuleConditionInput,
  RuleConditionOperator,
  RuleDirection,
  RuleMatchMode,
} from '@/generated/accounts'
import type { Folder } from '@/generated/accounts'

type DraftCondition = RuleConditionInput
type DraftAction = RuleActionInput & { target: string }

const FIELD_ITEMS: Record<string, string> = {
  subject: 'settings:autoRulesFieldSubject',
  from: 'settings:autoRulesFieldFrom',
  body: 'settings:autoRulesFieldBody',
}
const OPERATOR_ITEMS: Record<string, string> = {
  contains: 'settings:autoRulesOperatorContains',
  equals: 'settings:autoRulesOperatorEquals',
  notEquals: 'settings:autoRulesOperatorNotEquals',
  regex: 'settings:autoRulesOperatorRegex',
}
const ACTION_ITEMS: Record<string, string> = {
  tag: 'settings:autoRulesActionTag',
  move: 'settings:autoRulesActionMove',
  star: 'settings:autoRulesActionStar',
}
const MATCH_ITEMS: Record<string, string> = {
  any: 'settings:autoRulesMatchAny',
  all: 'settings:autoRulesMatchAll',
}
const DIRECTION_ITEMS: Record<string, string> = {
  incoming: 'settings:autoRulesDirectionIncoming',
  outgoing: 'settings:autoRulesDirectionOutgoing',
}

function localized(items: Record<string, string>): Record<string, string> {
  const translate = t as (key: string) => string
  return Object.fromEntries(Object.entries(items).map(([value, key]) => [value, translate(key)]))
}

/** Create / edit dialog for one automatic mail rule. */
export function RuleDialog({
  open,
  rule,
  accountId,
  tags,
  folders,
  defaultDirection,
  submitLabel,
  onClose,
  onSubmit,
}: {
  open: boolean
  rule: MailRule | null
  accountId: string
  tags: MailTag[]
  folders: Folder[]
  defaultDirection: RuleDirection
  submitLabel: string
  onClose: () => void
  onSubmit: (values: {
    name: string
    direction: RuleDirection
    matchMode: RuleMatchMode
    conditions: RuleConditionInput[]
    actions: RuleActionInput[]
  }) => Promise<void>
}) {
  useTranslation('settings')
  const [name, setName] = useState(rule?.name ?? '')
  const [direction, setDirection] = useState<RuleDirection>(rule?.direction ?? defaultDirection)
  const [matchMode, setMatchMode] = useState<RuleMatchMode>(rule?.matchMode ?? 'any')
  const [conditions, setConditions] = useState<DraftCondition[]>(
    rule?.conditions.length
      ? rule.conditions.map((c) => ({ field: c.field, operator: c.operator, value: c.value }))
      : [{ field: 'subject', operator: 'contains', value: '' }],
  )
  const [actions, setActions] = useState<DraftAction[]>(
    rule?.actions.map((a) => ({ kind: a.kind, target: a.target }))
      ?? [{ kind: 'tag', target: tags[0]?.id ?? '' }],
  )
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  void accountId

  const updateCondition = (index: number, patch: Partial<DraftCondition>) => {
    setConditions((current) => current.map((c, i) => (i === index ? { ...c, ...patch } : c)))
  }
  const updateAction = (index: number, patch: Partial<DraftAction>) => {
    setActions((current) => current.map((a, i) => (i === index ? { ...a, ...patch } : a)))
  }

  const handleSubmit = (event: FormEvent) => {
    event.preventDefault()
    const trimmed = name.trim()
    const cleanedConditions = conditions
      .map((c) => ({ ...c, value: c.value.trim() }))
      .filter((c) => c.value.length > 0)
    const cleanedActions = actions.filter((a) => a.kind === 'star' || a.target.trim().length > 0)
    if (!trimmed || cleanedConditions.length === 0 || cleanedActions.length === 0 || busy) return
    setBusy(true)
    setError(null)
    void onSubmit({ name: trimmed, direction, matchMode, conditions: cleanedConditions, actions: cleanedActions })
      .then(() => onClose())
      .catch((cause) => setError(errorText(cause)))
      .finally(() => setBusy(false))
  }

  const fieldItems = localized(FIELD_ITEMS)
  const operatorItems = localized(OPERATOR_ITEMS)
  const actionItems = localized(ACTION_ITEMS)
  const matchItems = localized(MATCH_ITEMS)
  const directionItems = localized(DIRECTION_ITEMS)
  const tagItems = Object.fromEntries(tags.map((tag) => [tag.id, tag.name]))
  const folderItems = Object.fromEntries(folders.map((folder) => [folder.id, folder.name]))

  return (
    <Dialog open={open} onOpenChange={(next) => !next && !busy && onClose()}>
      <DialogContent className="sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle>{submitLabel}</DialogTitle>
          <DialogDescription>{t('settings:autoRulesDescription')}</DialogDescription>
        </DialogHeader>
        <form onSubmit={handleSubmit} className="flex flex-col gap-4">
          <div className="grid grid-cols-2 gap-3">
            <Field>
              <FieldLabel>{t('settings:autoRulesNameLabel')}</FieldLabel>
              <Input
                value={name}
                onChange={(event) => setName(event.target.value)}
                placeholder={t('settings:autoRulesNamePlaceholder')}
                disabled={busy}
              />
            </Field>
            <Field>
              <FieldLabel>{t('settings:autoRulesDirectionIncoming')} / {t('settings:autoRulesDirectionOutgoing')}</FieldLabel>
              <Select value={direction} items={directionItems} disabled={busy} onValueChange={(v: string | null) => v && setDirection(v as RuleDirection)}>
                <SelectTrigger className="w-full"><SelectValue /></SelectTrigger>
                <SelectContent>{Object.entries(directionItems).map(([value, label]) => <SelectItem key={value} value={value}>{label}</SelectItem>)}</SelectContent>
              </Select>
            </Field>
          </div>

          <Field>
            <FieldLabel>{t('settings:autoRulesMatchModeLabel')}</FieldLabel>
            <Select value={matchMode} items={matchItems} disabled={busy} onValueChange={(v: string | null) => v && setMatchMode(v as RuleMatchMode)}>
              <SelectTrigger className="w-full"><SelectValue /></SelectTrigger>
              <SelectContent>{Object.entries(matchItems).map(([value, label]) => <SelectItem key={value} value={value}>{label}</SelectItem>)}</SelectContent>
            </Select>
          </Field>

          <div className="flex flex-col gap-2">
            <div className="flex items-center justify-between">
              <FieldLabel>{t('settings:autoRulesConditionsLabel')}</FieldLabel>
              <Button type="button" variant="ghost" size="sm" disabled={busy} onClick={() => setConditions((c) => [...c, { field: 'subject', operator: 'contains', value: '' }])}>
                <HugeiconsIcon icon={Add01Icon} />{t('settings:autoRulesAddCondition')}
              </Button>
            </div>
            {conditions.map((condition, index) => (
              <div key={index} className="grid grid-cols-[1fr_1fr_2fr_auto] items-center gap-2">
                <Select value={condition.field} items={fieldItems} disabled={busy} onValueChange={(v: string | null) => v && updateCondition(index, { field: v as RuleConditionField })}>
                  <SelectTrigger className="w-full"><SelectValue /></SelectTrigger>
                  <SelectContent>{Object.entries(fieldItems).map(([value, label]) => <SelectItem key={value} value={value}>{label}</SelectItem>)}</SelectContent>
                </Select>
                <Select value={condition.operator} items={operatorItems} disabled={busy} onValueChange={(v: string | null) => v && updateCondition(index, { operator: v as RuleConditionOperator })}>
                  <SelectTrigger className="w-full"><SelectValue /></SelectTrigger>
                  <SelectContent>{Object.entries(operatorItems).map(([value, label]) => <SelectItem key={value} value={value}>{label}</SelectItem>)}</SelectContent>
                </Select>
                <Input value={condition.value} onChange={(e) => updateCondition(index, { value: e.target.value })} placeholder={t('settings:autoRulesConditionValue')} disabled={busy} />
                <Button type="button" variant="ghost" size="icon-sm" disabled={busy || conditions.length === 1} aria-label={t('settings:autoRulesRemoveCondition')} onClick={() => setConditions((c) => c.filter((_, i) => i !== index))}>
                  <HugeiconsIcon icon={Delete02Icon} />
                </Button>
              </div>
            ))}
          </div>

          <div className="flex flex-col gap-2">
            <div className="flex items-center justify-between">
              <FieldLabel>{t('settings:autoRulesActionsLabel')}</FieldLabel>
              <Button type="button" variant="ghost" size="sm" disabled={busy} onClick={() => setActions((a) => [...a, { kind: 'tag', target: tags[0]?.id ?? '' }])}>
                <HugeiconsIcon icon={Add01Icon} />{t('settings:autoRulesAddAction')}
              </Button>
            </div>
            {actions.map((action, index) => (
              <div key={index} className="grid grid-cols-[1fr_2fr_auto] items-center gap-2">
                <Select value={action.kind} items={actionItems} disabled={busy} onValueChange={(v: string | null) => v && updateAction(index, { kind: v as RuleActionInput['kind'], target: v === 'star' ? '' : (v === 'tag' ? (tags[0]?.id ?? '') : (folders[0]?.id ?? '')) })}>
                  <SelectTrigger className="w-full"><SelectValue /></SelectTrigger>
                  <SelectContent>{Object.entries(actionItems).map(([value, label]) => <SelectItem key={value} value={value}>{label}</SelectItem>)}</SelectContent>
                </Select>
                {action.kind === 'tag' ? (
                  <Select value={action.target} items={tagItems} disabled={busy || tags.length === 0} onValueChange={(v: string | null) => v && updateAction(index, { target: v })}>
                    <SelectTrigger className="w-full"><SelectValue /></SelectTrigger>
                    <SelectContent>{tags.map((tag) => <SelectItem key={tag.id} value={tag.id}>{tag.name}</SelectItem>)}</SelectContent>
                  </Select>
                ) : action.kind === 'move' ? (
                  <Select value={action.target} items={folderItems} disabled={busy || folders.length === 0} onValueChange={(v: string | null) => v && updateAction(index, { target: v })}>
                    <SelectTrigger className="w-full"><SelectValue /></SelectTrigger>
                    <SelectContent>{folders.map((folder) => <SelectItem key={folder.id} value={folder.id}>{folder.name}</SelectItem>)}</SelectContent>
                  </Select>
                ) : <span className="text-sm text-muted-foreground">—</span>}
                <Button type="button" variant="ghost" size="icon-sm" disabled={busy || actions.length === 1} aria-label={t('settings:autoRulesRemoveAction')} onClick={() => setActions((a) => a.filter((_, i) => i !== index))}>
                  <HugeiconsIcon icon={Delete02Icon} />
                </Button>
              </div>
            ))}
          </div>

          {error && <p className="text-sm text-destructive">{error}</p>}
          <DialogFooter>
            <Button type="button" variant="ghost" disabled={busy} onClick={onClose}>{t('mail:cancel')}</Button>
            <Button type="submit" disabled={busy}>{submitLabel}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
