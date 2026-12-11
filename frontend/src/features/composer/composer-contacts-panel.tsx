import { useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { t } from '@/i18n'
import type { MailContact } from '@/generated/accounts'
import type { MailxClient } from '@/lib/mailx-client'
import { Avatar, AvatarFallback } from '@/components/ui/avatar'
import { Input } from '@/components/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Spinner } from '@/components/ui/spinner'
import { avatarHue, initials } from '@/features/mail/format'
import { useMailContacts } from '@/features/mail/use-mail-contacts'
import { useContactGroups } from '@/features/mail/use-contact-groups'
import { BUILTIN_TEMPLATES, type BuiltinTemplate } from './builtin-templates'
import type { RecipientRow } from './recipient-field'

const TARGETS: RecipientRow[] = ['to', 'cc', 'bcc']
const ALL_GROUPS = '__all__'

type ComposerContactsPanelProps = {
  client: MailxClient
  accountId: string | null
  target: RecipientRow
  onTargetChange: (target: RecipientRow) => void
  onPick: (contact: MailContact, target: RecipientRow) => void
  onApplyTemplate: (template: BuiltinTemplate) => void
}

/** Always-visible address book and starter templates beside the writing surface. */
export function ComposerContactsPanel({ client, accountId, target, onTargetChange, onPick, onApplyTemplate }: ComposerContactsPanelProps) {
  useTranslation()
  const translate = t as (key: string, options?: Record<string, string>) => string
  const contacts = useMailContacts(client, accountId)
  const savedGroups = useContactGroups(accountId)
  const [tab, setTab] = useState<'contacts' | 'templates'>('contacts')
  const [query, setQuery] = useState('')
  const [group, setGroup] = useState(ALL_GROUPS)

  const groups = useMemo(() => {
    const values = new Set<string>(savedGroups.groups)
    for (const contact of contacts.contacts) {
      const names = contact.groupNames?.length ? contact.groupNames : (contact.groupName ? [contact.groupName] : [])
      for (const name of names) values.add(name.trim())
    }
    values.delete('')
    return [...values].sort((a, b) => a.localeCompare(b, undefined, { sensitivity: 'base' }))
  }, [contacts.contacts, savedGroups.groups])

  const groupItems = useMemo(
    () => ({
      [ALL_GROUPS]: t('composer:contactsAllGroups'),
      ...Object.fromEntries(groups.map((value) => [value, value])),
    }),
    [groups],
  )

  const filtered = useMemo(() => {
    const needle = query.trim().toLocaleLowerCase()
    return contacts.contacts.filter((contact) => {
      const names = contact.groupNames?.length ? contact.groupNames : (contact.groupName ? [contact.groupName] : [])
      if (group !== ALL_GROUPS && !names.includes(group)) return false
      if (!needle) return true
      return [contact.name, contact.email, contact.company, ...names]
        .some((value) => value.toLocaleLowerCase().includes(needle))
    })
  }, [contacts.contacts, query, group])

  return (
    <aside data-slot="composer-contacts" aria-label={t('composer:contactsSidebar')}
      className="flex w-60 shrink-0 flex-col border-l bg-muted/10">
      <div className="flex border-b px-3 pt-2">
        <button
          type="button"
          aria-pressed={tab === 'contacts'}
          onClick={() => setTab('contacts')}
          className={`-mb-px border-b-2 px-2 pb-1.5 text-sm transition-colors ${tab === 'contacts' ? 'border-primary font-medium text-foreground' : 'border-transparent text-muted-foreground hover:text-foreground'}`}
        >
          {t('composer:sidePanelContacts')}
        </button>
        <button
          type="button"
          aria-pressed={tab === 'templates'}
          onClick={() => setTab('templates')}
          className={`-mb-px border-b-2 px-2 pb-1.5 text-sm transition-colors ${tab === 'templates' ? 'border-primary font-medium text-foreground' : 'border-transparent text-muted-foreground hover:text-foreground'}`}
        >
          {t('composer:sidePanelTemplates')}
        </button>
      </div>
      {tab === 'contacts' ? (
        <>
          <div className="flex flex-col gap-2 border-b p-2">
            <div className="flex items-center gap-1">
              <span className="shrink-0 text-xs text-muted-foreground">{t('composer:contactsTargetLabel')}</span>
              <div className="flex min-w-0 flex-1 rounded-md border bg-background p-0.5">
                {TARGETS.map((row) => (
                  <button
                    key={row}
                    type="button"
                    aria-pressed={target === row}
                    aria-label={translate('composer:contactsAddTo', { target: translate(`composer:field.${row}`) })}
                    onClick={() => onTargetChange(row)}
                    className={`min-w-0 flex-1 truncate rounded px-1.5 py-1 text-xs transition-colors ${target === row ? 'bg-accent font-medium text-accent-foreground' : 'text-muted-foreground hover:bg-muted'}`}
                  >
                    {translate(`composer:field.${row}`)}
                  </button>
                ))}
              </div>
            </div>
            <Input
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder={t('composer:contactsSearch')}
              aria-label={t('composer:contactsSearch')}
              className="h-8"
            />
            <Select value={group} items={groupItems} onValueChange={(value) => setGroup(value ?? ALL_GROUPS)}>
              <SelectTrigger className="h-8 w-full" aria-label={t('settings:addressBookFieldGroup')}>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {Object.entries(groupItems).map(([value, label]) => (
                  <SelectItem key={value} value={value}>{label}</SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto py-1" role="listbox" aria-label={t('composer:contactsSidebar')}>
            {contacts.isPending ? (
              <div className="flex justify-center p-6"><Spinner className="size-5" /></div>
            ) : filtered.length === 0 ? (
              <p className="px-3 py-8 text-center text-xs text-muted-foreground">{t('composer:contactsEmpty')}</p>
            ) : (
              filtered.map((contact) => (
                <button
                  key={contact.id}
                  type="button"
                  role="option"
                  aria-selected={false}
                  onClick={() => onPick(contact, target)}
                  className="flex w-full items-center gap-2 px-2 py-1.5 text-left transition-colors hover:bg-accent"
                >
                  <Avatar className="size-7 shrink-0">
                    <AvatarFallback className="text-[10px] text-white" style={{ backgroundColor: `hsl(${avatarHue(contact.email)} 45% 42%)` }}>
                      {initials({ name: contact.name, address: contact.email })}
                    </AvatarFallback>
                  </Avatar>
                  <span className="flex min-w-0 flex-1 flex-col">
                    <span className="truncate text-sm font-medium">{contact.name}</span>
                    <span className="truncate text-xs text-muted-foreground">{contact.email}</span>
                  </span>
                </button>
              ))
            )}
          </div>
        </>
      ) : (
        <div className="min-h-0 flex-1 overflow-y-auto py-1">
          <p className="px-3 py-1.5 text-xs text-muted-foreground">{t('composer:builtInTemplates')}</p>
          {BUILTIN_TEMPLATES.map((template) => (
            <button
              key={template.id}
              type="button"
              onClick={() => onApplyTemplate(template)}
              className="block w-full px-3 py-1.5 text-left text-sm transition-colors hover:bg-accent"
            >
              {translate(template.nameKey)}
            </button>
          ))}
        </div>
      )}
    </aside>
  )
}
