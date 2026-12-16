import { useMemo, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { useTranslation } from 'react-i18next'
import { HugeiconsIcon } from '@hugeicons/react'
import {
  Add01Icon,
  ArrowDown01Icon,
  ArrowUp01Icon,
  Delete02Icon,
  Edit02Icon,
  Search01Icon,
} from '@hugeicons/core-free-icons'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Switch } from '@/components/ui/switch'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog'
import { Delayed } from '@/components/ui/delayed'
import { Spinner } from '@/components/ui/spinner'
import { t } from '@/i18n'
import type { MailRule, RuleDirection } from '@/generated/accounts'
import type { MailxClient } from '@/lib/mailx-client'
import { useMailTags } from '@/features/mail/use-mail-tags'
import { useMailRules } from '@/features/mail/use-mail-rules'
import { SettingsGroup, SettingsLoadError } from './settings-layout'
import { RuleDialog } from './rule-dialog'

function describeRule(rule: MailRule): { conditions: string; actions: string } {
  const fieldLabels: Record<string, string> = {
    subject: t('settings:autoRulesFieldSubject'),
    from: t('settings:autoRulesFieldFrom'),
    body: t('settings:autoRulesFieldBody'),
  }
  const opLabels: Record<string, string> = {
    contains: t('settings:autoRulesOperatorContains'),
    equals: t('settings:autoRulesOperatorEquals'),
    notEquals: t('settings:autoRulesOperatorNotEquals'),
    regex: t('settings:autoRulesOperatorRegex'),
  }
  const actionLabels: Record<string, string> = {
    tag: t('settings:autoRulesActionTag'),
    move: t('settings:autoRulesActionMove'),
    star: t('settings:autoRulesActionStar'),
  }
  const conditions = rule.conditions.length
    ? rule.conditions
        .map((c) => `${fieldLabels[c.field] ?? c.field} ${opLabels[c.operator] ?? c.operator}「${c.value}」`)
        .join(rule.matchMode === 'all' ? ` ${t('settings:autoRulesMatchAll')} ` : ` ${t('settings:autoRulesMatchAny')} `)
    : t('settings:autoRulesDraftConditions')
  const actions = rule.actions
    .map((a) => (a.kind === 'star' ? actionLabels.star : `${actionLabels[a.kind] ?? a.kind}「${a.target}」`))
    .join('、')
  return { conditions, actions }
}

/** Settings → Mail → Tags: automatic rule management under the local tag list. */
export function RulesPane({ client }: { client: MailxClient }) {
  useTranslation(['settings', 'mail'])
  const accountsQuery = useQuery({
    queryKey: ['settings', 'auto-rules', 'accounts'],
    queryFn: () => client.listAccounts(),
  })
  const accounts = useMemo(
    () => accountsQuery.data ?? [],
    [accountsQuery.data],
  )
  const [accountId, setAccountId] = useState<string>('')
  const activeAccountId = accountId || accounts[0]?.id || ''
  const [direction, setDirection] = useState<RuleDirection>('incoming')
  const [search, setSearch] = useState('')
  const [editing, setEditing] = useState<MailRule | null>(null)
  const [creating, setCreating] = useState(false)
  const [removing, setRemoving] = useState<MailRule | null>(null)
  const [deleting, setDeleting] = useState(false)
  const [applyConfirm, setApplyConfirm] = useState(false)
  const [applyDone, setApplyDone] = useState<string | null>(null)

  const mailTags = useMailTags(client)
  const rules = useMailRules(client, activeAccountId || null)
  const foldersQuery = useQuery({
    queryKey: ['settings', 'auto-rules', 'folders', activeAccountId],
    queryFn: () => client.listFolders(activeAccountId),
    enabled: Boolean(activeAccountId),
  })

  const accountItems = useMemo(
    () => Object.fromEntries(accounts.map((account) => [account.id, account.emailAddress])),
    [accounts],
  )
  const directionItems = useMemo(() => ({
    incoming: t('settings:autoRulesDirectionIncoming'),
    outgoing: t('settings:autoRulesDirectionOutgoing'),
  }), [])

  const filtered = useMemo(() => {
    const needle = search.trim().toLowerCase()
    const all = rules.rules.filter((rule) => rule.direction === direction)
    return needle
      ? all.filter((rule) => {
          const { conditions, actions } = describeRule(rule)
          return rule.name.toLowerCase().includes(needle)
            || conditions.toLowerCase().includes(needle)
            || actions.toLowerCase().includes(needle)
        })
      : all
  }, [rules.rules, direction, search])

  const busy = rules.busy || deleting

  const handleMove = (index: number, offset: number) => {
    const list = [...filtered]
    const target = index + offset
    if (target < 0 || target >= list.length) return
    ;[list[index], list[target]] = [list[target], list[index]]
    void rules.reorderRules({
      accountId: activeAccountId,
      direction,
      ruleIds: list.map((rule) => rule.id),
    }).catch(() => undefined)
  }

  return (
    <SettingsGroup title={t('settings:autoRulesTitle')} description={t('settings:autoRulesDescription')}>
      <div className="flex flex-col gap-3 py-3">
        <div className="flex flex-wrap items-center gap-2">
          <FieldSelect
            label={t('settings:autoRulesAccountLabel')}
            value={activeAccountId}
            items={accountItems}
            disabled={busy || accountsQuery.isPending}
            onChange={setAccountId}
          />
          <FieldSelect
            label={t('settings:autoRulesDirectionIncoming')}
            value={direction}
            items={directionItems}
            disabled={busy}
            onChange={(value) => setDirection(value as RuleDirection)}
          />
          <div className="relative min-w-48 flex-1">
            <HugeiconsIcon icon={Search01Icon} className="absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" aria-hidden />
            <Input
              value={search}
              onChange={(event) => setSearch(event.target.value)}
              placeholder={t('settings:autoRulesSearchPlaceholder')}
              className="pl-8"
            />
          </div>
        </div>

        {applyDone && <p className="text-sm text-muted-foreground">{applyDone}</p>}

        {!activeAccountId ? (
          <p className="text-sm text-muted-foreground">{t('settings:autoRulesEmpty')}</p>
        ) : rules.isPending ? (
          <Delayed><div className="flex justify-center p-6"><Spinner className="size-5 text-muted-foreground" /></div></Delayed>
        ) : rules.isError ? (
          <SettingsLoadError message={t('settings:autoRulesSaveFailed')} error={rules.error} onRetry={() => void rules.refetch()} disabled={busy} />
        ) : filtered.length === 0 ? (
          <p className="text-sm text-muted-foreground">{t('settings:autoRulesEmpty')}</p>
        ) : (
          <ul className="flex flex-col gap-1.5">
            {filtered.map((rule, index) => {
              const { conditions, actions } = describeRule(rule)
              return (
                <li key={rule.id} className="flex flex-col gap-1 rounded-lg bg-(--settings-card) px-3 py-2 ring-1 ring-foreground/[0.06]">
                  <div className="flex items-center gap-2">
                    <Switch
                      id={`rule-enabled-${rule.id}`}
                      checked={rule.enabled}
                      disabled={busy}
                      onCheckedChange={(enabled) => void rules.setRuleEnabled(rule.id, enabled).catch(() => undefined)}
                    />
                    <span className="min-w-0 flex-1 truncate text-sm font-medium">{rule.name}</span>
                    <Button variant="ghost" size="icon-sm" aria-label={t('settings:autoRulesMoveUp', { name: rule.name })} disabled={busy || index === 0} onClick={() => handleMove(index, -1)}>
                      <HugeiconsIcon icon={ArrowUp01Icon} />
                    </Button>
                    <Button variant="ghost" size="icon-sm" aria-label={t('settings:autoRulesMoveDown', { name: rule.name })} disabled={busy || index === filtered.length - 1} onClick={() => handleMove(index, 1)}>
                      <HugeiconsIcon icon={ArrowDown01Icon} />
                    </Button>
                    <Button variant="ghost" size="icon-sm" aria-label={t('settings:autoRulesEdit')} disabled={busy} onClick={() => setEditing(rule)}>
                      <HugeiconsIcon icon={Edit02Icon} />
                    </Button>
                    <Button variant="ghost" size="icon-sm" className="text-destructive hover:text-destructive" aria-label={t('settings:autoRulesDelete')} disabled={busy} onClick={() => setRemoving(rule)}>
                      <HugeiconsIcon icon={Delete02Icon} />
                    </Button>
                  </div>
                  <p className="pl-8 text-xs text-muted-foreground">{conditions}</p>
                  <p className="pl-8 text-xs text-muted-foreground">{actions}</p>
                </li>
              )
            })}
          </ul>
        )}

        <div className="flex flex-wrap items-center gap-2">
          <Button variant="outline" size="sm" disabled={busy || !activeAccountId} onClick={() => setCreating(true)}>
            <HugeiconsIcon icon={Add01Icon} />{t('settings:autoRulesNew')}
          </Button>
          <Button variant="outline" size="sm" disabled={busy || !activeAccountId || rules.rules.length === 0} onClick={() => setApplyConfirm(true)}>
            {t('settings:autoRulesApplyHistory')}
          </Button>
        </div>
      </div>

      {(creating || editing) && (
        <RuleDialog
          open
          rule={editing}
          accountId={activeAccountId}
          tags={mailTags.tags}
          folders={foldersQuery.data ?? []}
          defaultDirection={direction}
          submitLabel={editing ? t('settings:autoRulesSave') : t('settings:autoRulesCreate')}
          onClose={() => { setCreating(false); setEditing(null) }}
          onSubmit={async (values) => {
            if (editing) {
              await rules.updateRule({ id: editing.id, ...values })
            } else {
              await rules.createRule({ accountId: activeAccountId, ...values })
            }
          }}
        />
      )}

      <AlertDialog open={removing !== null} onOpenChange={(open) => !open && !deleting && setRemoving(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t('settings:autoRulesDeleteTitle', { name: removing?.name ?? '' })}</AlertDialogTitle>
            <AlertDialogDescription>{t('settings:autoRulesDeleteHint')}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={deleting}>{t('mail:cancel')}</AlertDialogCancel>
            <AlertDialogAction variant="destructive" disabled={deleting} onClick={() => {
              if (!removing) return
              setDeleting(true)
              void rules.deleteRule(removing.id).catch(() => undefined).finally(() => {
                setDeleting(false)
                setRemoving(null)
              })
            }}>{t('settings:autoRulesDelete')}</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog open={applyConfirm} onOpenChange={setApplyConfirm}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t('settings:autoRulesApplyHistoryTitle', { direction: directionItems[direction] })}</AlertDialogTitle>
            <AlertDialogDescription>{t('settings:autoRulesApplyHistoryHint')}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={rules.applying}>{t('mail:cancel')}</AlertDialogCancel>
            <AlertDialogAction disabled={rules.applying} onClick={() => {
              void rules.applyToHistory({ accountId: activeAccountId, direction })
                .then((outcome) => setApplyDone(t('settings:autoRulesApplyHistoryDone', {
                  scanned: outcome.scanned, matched: outcome.matched, applied: outcome.applied,
                })))
                .catch(() => undefined)
            }}>{t('settings:autoRulesApplyHistory')}</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </SettingsGroup>
  )
}

function FieldSelect({ label, value, items, disabled, onChange }: {
  label: string
  value: string
  items: Record<string, string>
  disabled?: boolean
  onChange: (value: string) => void
}) {
  return (
    <Select value={value} items={items} disabled={disabled} onValueChange={(next: string | null) => next && onChange(next)}>
      <SelectTrigger className="w-auto min-w-32" aria-label={label}><SelectValue /></SelectTrigger>
      <SelectContent>{Object.entries(items).map(([itemValue, itemLabel]) => <SelectItem key={itemValue} value={itemValue}>{itemLabel}</SelectItem>)}</SelectContent>
    </Select>
  )
}
