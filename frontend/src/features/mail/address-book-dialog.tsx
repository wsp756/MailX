import { useMemo, useState, type FormEvent } from 'react'
import { useTranslation } from 'react-i18next'
import { HugeiconsIcon } from '@hugeicons/react'
import { Add01Icon, Delete02Icon, PencilEdit02Icon, UserIcon } from '@hugeicons/core-free-icons'
import type { MailContact, MailContactFields } from '@/generated/accounts'
import { Avatar, AvatarFallback } from '@/components/ui/avatar'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Input } from '@/components/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Spinner } from '@/components/ui/spinner'
import { t } from '@/i18n'
import { useMailContacts } from './use-mail-contacts'
import { useContactGroups } from './use-contact-groups'
import { avatarHue, initials } from './format'

const EMPTY_FIELDS: MailContactFields = {
  name: '',
  email: '',
  phone: '',
  address: '',
  groupName: '',
  groupNames: [],
  company: '',
  department: '',
  position: '',
  role: '',
  notes: '',
}

const TEXT_FIELDS: Array<{
  key: keyof MailContactFields
  label: string
  placeholder?: string
}> = [
  { key: 'name', label: 'settings:addressBookFieldName', placeholder: 'settings:addressBookFieldNamePlaceholder' },
  { key: 'email', label: 'settings:addressBookFieldEmail', placeholder: 'settings:addressBookFieldEmailPlaceholder' },
  { key: 'phone', label: 'settings:addressBookFieldPhone' },
  { key: 'address', label: 'settings:addressBookFieldAddress' },
  { key: 'company', label: 'settings:addressBookFieldCompany' },
  { key: 'department', label: 'settings:addressBookFieldDepartment' },
  { key: 'position', label: 'settings:addressBookFieldPosition' },
  { key: 'role', label: 'settings:addressBookFieldRole' },
  { key: 'notes', label: 'settings:addressBookFieldNotes' },
]

/** Localized field label; `t` is typed to literal keys, so cast once here. */
function label(key: string, options?: Record<string, string | number>): string {
  return (t as (value: string, values?: Record<string, string | number>) => string)(key, options)
}

function contactGroups(contact: MailContact): string[] {
  if (contact.groupNames?.length) return contact.groupNames
  return contact.groupName.trim() ? [contact.groupName.trim()] : []
}

function fieldsFrom(contact: MailContact): MailContactFields {
  return {
    name: contact.name,
    email: contact.email,
    phone: contact.phone,
    address: contact.address,
    groupName: contact.groupName,
    groupNames: contactGroups(contact),
    company: contact.company,
    department: contact.department,
    position: contact.position,
    role: contact.role,
    notes: contact.notes,
  }
}

export type AddressBookAccount = {
  id: string
  displayName: string
  emailAddress?: string
}

/** Some imported profiles still carry a UUID as their display name. */
const UUID_PATTERN = /^[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i

function accountLabel(account: AddressBookAccount): string {
  const name = account.displayName.trim()
  if (name && !UUID_PATTERN.test(name)) return name
  return account.emailAddress?.trim() || name || account.id
}

export type AddressBookDialogProps = {
  open: boolean
  client: Parameters<typeof useMailContacts>[0]
  accountId: string | null
  /** Accounts offered in the picker; the first one is used when none is selected. */
  accounts?: AddressBookAccount[]
  mode?: 'manage' | 'pick'
  onClose: () => void
  onPick?: (contact: MailContact) => void
}

/**
 * Three-pane address book matching the familiar mail-client layout: search and
 * group filter above an alphabetical list, with the selected contact's details
 * on the right. In `pick` mode a click inserts the contact into a recipient row.
 */
export function AddressBookDialog({
  open,
  client,
  accountId,
  accounts = [],
  mode = 'manage',
  onClose,
  onPick,
}: AddressBookDialogProps) {
  useTranslation()
  const accountKey = accounts.map((account) => account.id).join(',')
  const [activeAccountId, setActiveAccountId] = useState<string | null>(accountId ?? accounts[0]?.id ?? null)
  const contacts = useMailContacts(client, open ? activeAccountId : null)
  const [query, setQuery] = useState('')
  const [group, setGroup] = useState('')
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [editing, setEditing] = useState<MailContactFields | null>(null)
  const [editingId, setEditingId] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [confirmDelete, setConfirmDelete] = useState(false)
  const [newGroup, setNewGroup] = useState('')
  const [newGroupOpen, setNewGroupOpen] = useState(false)
  const savedGroups = useContactGroups(activeAccountId)

  // Reset when the dialog opens or the account scope changes. Like the
  // settings panes, this runs during render so opening never flashes stale
  // selections from the previous visit.
  const resetKey = `${open ? 'open' : 'closed'}:${accountId ?? ''}:${accountKey}`
  const [appliedResetKey, setAppliedResetKey] = useState(resetKey)
  if (resetKey !== appliedResetKey) {
    setAppliedResetKey(resetKey)
    setActiveAccountId(accountId ?? accounts[0]?.id ?? null)
    setQuery('')
    setGroup('')
    setSelectedId(null)
    setEditing(null)
    setEditingId(null)
    setError(null)
    setConfirmDelete(false)
    setNewGroup('')
    setNewGroupOpen(false)
  }

  const items = contacts.contacts
  const groups = useMemo(() => {
    const values = new Set<string>(savedGroups.groups)
    for (const contact of items) {
      for (const value of contactGroups(contact)) values.add(value)
    }
    return [...values].sort((a, b) => a.localeCompare(b, undefined, { sensitivity: 'base' }))
  }, [items, savedGroups.groups])

  const filtered = useMemo(() => {
    const needle = query.trim().toLocaleLowerCase()
    return items.filter((contact) => {
      const contactGroupList = contactGroups(contact)
      if (group && !contactGroupList.includes(group)) return false
      if (!needle) return true
      return [contact.name, contact.email, contact.company, ...contactGroupList]
        .some((value) => value.toLocaleLowerCase().includes(needle))
    })
  }, [items, query, group])

  const accountItems = useMemo(
    () => Object.fromEntries(accounts.map((account) => [account.id, accountLabel(account)])),
    [accounts],
  )
  const groupItems = useMemo(
    () => ({
      __all__: label('settings:addressBookAllGroups'),
      ...Object.fromEntries(groups.map((value) => [value, value])),
    }),
    [groups],
  )

  const selected = items.find((contact) => contact.id === selectedId) ?? null
  const startEdit = (contact: MailContact | null) => {
    setSelectedId(contact?.id ?? null)
    // A new contact inherits the group currently selected in the filter, so
    // creating a contact while a group is active adds it straight to that group.
    setEditing(contact ? fieldsFrom(contact) : { ...EMPTY_FIELDS, groupNames: group ? [group] : [] })
    setEditingId(contact?.id ?? null)
    setError(null)
    setConfirmDelete(false)
  }

  const choose = (contact: MailContact) => {
    if (mode === 'pick') {
      onPick?.(contact)
      onClose()
      return
    }
    setSelectedId(contact.id)
    setEditing(null)
    setEditingId(null)
    setConfirmDelete(false)
    setError(null)
  }

  const save = async (event: FormEvent) => {
    event.preventDefault()
    if (!editing || !activeAccountId) return
    const email = editing.email.trim()
    if (!email.includes('@')) {
      setError(label('settings:addressBookInvalidEmail'))
      return
    }
    setError(null)
    const groupNames = editing.groupNames.map((value) => value.trim()).filter(Boolean)
    const fields = { ...editing, groupNames, groupName: groupNames[0] ?? '' }
    try {
      const saved = editingId
        ? await contacts.updateContact({ id: editingId, ...fields })
        : await contacts.createContact({ accountId: activeAccountId, ...fields })
      for (const value of groupNames) savedGroups.addGroup(value)
      setSelectedId(saved.id)
      setEditing(null)
      setEditingId(null)
    } catch {
      // The hook already showed the localized failure toast.
    }
  }

  const remove = async () => {
    if (!selected) return
    try {
      await contacts.deleteContact(selected.id)
      setSelectedId(null)
      setConfirmDelete(false)
    } catch {
      // The hook already showed the localized failure toast.
    }
  }

  return (
    <Dialog open={open} onOpenChange={(next) => { if (!next) onClose() }}>
      {/* Esc closes the dialog; leaving focus on the sidebar trigger would
          paint a second "selected" row on top of the active mailbox. */}
      <DialogContent finalFocus={false} className="flex h-[min(84vh,780px)] w-[min(96vw,1160px)] max-w-[96vw] flex-col gap-0 p-0 sm:max-w-none">
        <DialogHeader className="border-b px-5 py-4">
          <DialogTitle>{label(mode === 'pick' ? 'settings:addressBookPickTitle' : 'settings:addressBookTitle')}</DialogTitle>
          <DialogDescription>
            {label('settings:addressBookDescription')}
          </DialogDescription>
        </DialogHeader>

        <div className="flex items-center gap-2 border-b px-5 py-3">
          <Input
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder={label('settings:addressBookSearchPlaceholder')}
            aria-label={label('settings:addressBookSearchPlaceholder')}
            className="max-w-64"
          />
          {accounts.length > 1 && (
            <Select value={activeAccountId ?? ''} items={accountItems} onValueChange={(value) => { if (value) setActiveAccountId(value) }}>
              <SelectTrigger className="w-44" aria-label={label('settings:addressBookAccount')}>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {accounts.map((account) => <SelectItem key={account.id} value={account.id}>{accountLabel(account)}</SelectItem>)}
              </SelectContent>
            </Select>
          )}
          <Select value={group || '__all__'} items={groupItems} onValueChange={(value) => setGroup(value === '__all__' ? '' : value ?? '')}>
            <SelectTrigger className="w-40" aria-label={label('settings:addressBookFieldGroup')}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="__all__">{label('settings:addressBookAllGroups')}</SelectItem>
              {groups.map((value) => <SelectItem key={value} value={value}>{value}</SelectItem>)}
            </SelectContent>
          </Select>
          {mode === 'manage' && !newGroupOpen && (
            <Button type="button" size="sm" variant="outline" onClick={() => setNewGroupOpen(true)} disabled={!activeAccountId}>
              <HugeiconsIcon icon={Add01Icon} />
              {label('settings:addressBookNewGroup')}
            </Button>
          )}
          {mode === 'manage' && newGroupOpen && (
            <form
              className="flex min-w-0 items-center gap-1"
              onSubmit={(event) => {
                event.preventDefault()
                const name = newGroup.trim()
                if (name && savedGroups.addGroup(name)) {
                  setGroup(name)
                  setNewGroup('')
                  setNewGroupOpen(false)
                }
              }}
            >
              <Input
                autoFocus
                value={newGroup}
                onChange={(event) => setNewGroup(event.target.value)}
                placeholder={label('settings:addressBookNewGroupPlaceholder')}
                aria-label={label('settings:addressBookNewGroupPlaceholder')}
                className="h-8 w-40"
              />
              <Button type="submit" size="sm" disabled={!newGroup.trim()}>{label('settings:addressBookSave')}</Button>
              <Button type="button" size="sm" variant="ghost" onClick={() => { setNewGroup(''); setNewGroupOpen(false) }}>
                {label('settings:addressBookCancel')}
              </Button>
            </form>
          )}
          {mode === 'manage' && (
            <Button type="button" size="sm" onClick={() => startEdit(null)} disabled={!activeAccountId || contacts.busy}>
              <HugeiconsIcon icon={Add01Icon} />
              {label('settings:addressBookNew')}
            </Button>
          )}
        </div>

        <div className="grid min-h-0 flex-1 grid-cols-[minmax(0,15rem)_minmax(0,1fr)]">
          <div className="min-h-0 overflow-y-auto border-r bg-muted/20 py-2" role="listbox" aria-label={label('settings:addressBookListLabel')}>
            {contacts.isPending ? (
              <div className="flex justify-center p-6"><Spinner className="size-5" /></div>
            ) : filtered.length === 0 ? (
              <p className="px-4 py-6 text-center text-xs text-muted-foreground">
                {label('settings:addressBookEmpty')}
              </p>
            ) : (
              filtered.map((contact) => (
                <button
                  key={contact.id}
                  type="button"
                  role="option"
                  aria-selected={contact.id === selectedId}
                  onClick={() => choose(contact)}
                  className="flex w-full items-center gap-2 px-3 py-2 text-left text-sm transition-colors hover:bg-accent data-[selected=true]:bg-accent"
                  data-selected={contact.id === selectedId}
                >
                  <Avatar className="size-7 shrink-0">
                    <AvatarFallback className="text-[10px] text-white" style={{ backgroundColor: `hsl(${avatarHue(contact.email)} 45% 42%)` }}>
                      {initials({ name: contact.name, address: contact.email })}
                    </AvatarFallback>
                  </Avatar>
                  <span className="flex min-w-0 flex-1 flex-col">
                    <span className="truncate font-medium">{contact.name}</span>
                    <span className="truncate text-xs text-muted-foreground">{contact.email}</span>
                  </span>
                </button>
              ))
            )}
          </div>

          <div className="min-h-0 overflow-y-auto p-5">
            {contacts.isError ? (
              <Empty className="py-10">
                <EmptyHeader>
                  <EmptyMedia variant="icon"><HugeiconsIcon icon={UserIcon} /></EmptyMedia>
                  <EmptyTitle>{label('settings:addressBookLoadFailed')}</EmptyTitle>
                  <EmptyDescription>{label('settings:addressBookDescription')}</EmptyDescription>
                </EmptyHeader>
              </Empty>
            ) : editing ? (
              <form onSubmit={(event) => void save(event)} className="flex w-full max-w-none flex-col gap-3">
                <h3 className="text-sm font-medium">
                  {label(editingId ? 'settings:addressBookEdit' : 'settings:addressBookNew')}
                </h3>
                <div className="grid grid-cols-1 gap-3 lg:grid-cols-2">
                  {TEXT_FIELDS.map((field) => (
                    <label key={field.key} className={`flex flex-col gap-1 text-xs ${field.key === 'notes' ? 'lg:col-span-2' : ''}`}>
                      <span className="text-muted-foreground">{label(field.label)}</span>
                      {field.key === 'notes' ? (
                        <textarea
                          value={editing.notes}
                          onChange={(event) => setEditing({ ...editing, notes: event.target.value })}
                          rows={3}
                          className="min-h-16 w-full rounded-md border border-input bg-background px-2 py-1.5 text-sm"
                        />
                      ) : (
                        <Input
                          value={editing[field.key]}
                          placeholder={field.placeholder ? label(field.placeholder) : undefined}
                          onChange={(event) => setEditing({ ...editing, [field.key]: event.target.value })}
                        />
                      )}
                    </label>
                  ))}
                  <div className="flex flex-col gap-1 text-xs lg:col-span-2">
                    <span className="text-muted-foreground">{label('settings:addressBookFieldGroup')}</span>
                    <div className="flex min-h-9 flex-wrap items-center gap-1 rounded-md border border-input bg-background px-2 py-1">
                      {editing.groupNames.length === 0 && (
                        <span className="text-xs text-muted-foreground">{label('settings:addressBookNoGroups')}</span>
                      )}
                      {editing.groupNames.map((value) => (
                        <span key={value} className="inline-flex items-center gap-1 rounded-full bg-accent px-2 py-0.5 text-xs text-accent-foreground">
                          {value}
                          <button
                            type="button"
                            aria-label={label('settings:addressBookRemoveGroup', { name: value })}
                            onClick={() => setEditing({ ...editing, groupNames: editing.groupNames.filter((item) => item !== value) })}
                            className="rounded-full p-0.5 hover:bg-background/50"
                          >
                            <HugeiconsIcon icon={Delete02Icon} className="size-3" />
                          </button>
                        </span>
                      ))}
                      <Select
                        value=""
                        items={Object.fromEntries(groups.map((value) => [value, value]))}
                        onValueChange={(value) => {
                          if (!value || editing.groupNames.includes(value)) return
                          setEditing({ ...editing, groupNames: [...editing.groupNames, value] })
                        }}
                      >
                        <SelectTrigger className="h-6 w-32 border-none bg-transparent px-1 text-xs shadow-none" aria-label={label('settings:addressBookAddGroup')}>
                          <SelectValue placeholder={label('settings:addressBookAddGroup')} />
                        </SelectTrigger>
                        <SelectContent>
                          {groups.map((value) => <SelectItem key={value} value={value}>{value}</SelectItem>)}
                        </SelectContent>
                      </Select>
                    </div>
                  </div>
                </div>
                {error && <p role="alert" className="text-xs text-destructive">{error}</p>}
                <div className="flex gap-2">
                  <Button type="submit" size="sm" disabled={contacts.busy}>{label('settings:addressBookSave')}</Button>
                  <Button type="button" size="sm" variant="outline" onClick={() => { setEditing(null); setError(null) }}>
                    {label('settings:addressBookCancel')}
                  </Button>
                </div>
              </form>
            ) : selected ? (
              <div className="flex flex-col gap-4">
                <div className="flex items-center gap-3">
                  <Avatar className="size-12">
                    <AvatarFallback className="text-sm text-white" style={{ backgroundColor: `hsl(${avatarHue(selected.email)} 45% 42%)` }}>
                      {initials({ name: selected.name, address: selected.email })}
                    </AvatarFallback>
                  </Avatar>
                  <div className="min-w-0">
                    <h3 className="truncate text-base font-medium">{selected.name}</h3>
                    <p className="truncate text-xs text-muted-foreground">{selected.email}</p>
                  </div>
                </div>
                <dl className="grid w-full grid-cols-1 gap-x-6 gap-y-2 text-sm lg:grid-cols-2">
                  {TEXT_FIELDS.filter((field) => field.key !== 'name' && field.key !== 'email').map((field) => (
                    <div key={field.key} className="flex min-w-0 items-start gap-3">
                      <dt className="w-20 shrink-0 text-xs text-muted-foreground">{label(field.label)}</dt>
                      <dd className="min-w-0 break-words">{selected[field.key] || '—'}</dd>
                    </div>
                  ))}
                  <div className="flex min-w-0 items-start gap-3 lg:col-span-2">
                    <dt className="w-20 shrink-0 text-xs text-muted-foreground">{label('settings:addressBookFieldGroup')}</dt>
                    <dd className="flex min-w-0 flex-wrap gap-1">
                      {contactGroups(selected).length === 0 ? '—' : contactGroups(selected).map((value) => (
                        <span key={value} className="rounded-full bg-accent px-2 py-0.5 text-xs text-accent-foreground">{value}</span>
                      ))}
                    </dd>
                  </div>
                </dl>
                <div className="flex gap-2">
                  <Button type="button" size="sm" onClick={() => startEdit(selected)} disabled={contacts.busy}>
                    <HugeiconsIcon icon={PencilEdit02Icon} />
                    {label('settings:addressBookEdit')}
                  </Button>
                  {!confirmDelete && (
                    <Button type="button" size="sm" variant="outline" onClick={() => setConfirmDelete(true)} disabled={contacts.busy}>
                      <HugeiconsIcon icon={Delete02Icon} />
                      {label('settings:addressBookDelete')}
                    </Button>
                  )}
                </div>
                {confirmDelete && (
                  <div className="flex items-center gap-2 rounded-md border border-destructive/40 bg-destructive/5 p-2 text-xs">
                    <span>{label('settings:addressBookDeleteConfirm')}</span>
                    <Button type="button" size="sm" variant="destructive" onClick={() => void remove()} disabled={contacts.busy}>
                      {label('settings:addressBookDelete')}
                    </Button>
                    <Button type="button" size="sm" variant="ghost" onClick={() => setConfirmDelete(false)}>
                      {label('settings:addressBookCancel')}
                    </Button>
                  </div>
                )}
              </div>
            ) : (
              <Empty className="h-full py-16">
                <EmptyHeader>
                  <EmptyMedia variant="icon"><HugeiconsIcon icon={UserIcon} /></EmptyMedia>
                  <EmptyTitle>{label('settings:addressBookEmptyTitle')}</EmptyTitle>
                  <EmptyDescription>{label('settings:addressBookDescription')}</EmptyDescription>
                </EmptyHeader>
              </Empty>
            )}
          </div>
        </div>

        <DialogFooter className="border-t px-5 py-3">
          <Button type="button" variant="outline" onClick={onClose}>{label('settings:addressBookClose')}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
