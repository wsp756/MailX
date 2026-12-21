import { useCallback, useMemo } from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { toast } from '@/components/ui/toast'
import { t } from '@/i18n'
import { errorText } from '@/i18n/errors'
import type { Contact, ContactEmailInput, ContactGroup, UpsertContactInput } from '@/generated/accounts'
import type { MailxClient } from '@/lib/mailx-client'
import { contactKeys } from '@/lib/query-client'

/** The address shown when a saved contact is inserted into a recipient row. */
export function primaryEmail(contact: Contact): string {
  return (contact.emails.find((email) => email.isPrimary) ?? contact.emails[0])?.address ?? ''
}

/** Saved group names resolved from the contact's group IDs. */
export function groupNamesFor(contact: Contact, groups: readonly ContactGroup[]): string[] {
  const byId = new Map(groups.map((group) => [group.id, group.name]))
  return contact.groupIds
    .map((id) => byId.get(id))
    .filter((name): name is string => Boolean(name))
}

/**
 * Saved contacts backed by the shared `contacts` store. The legacy per-account
 * address book is intentionally not used here; groups come from the same store
 * and are created through the contact-group API.
 */
export function useMailContacts(client: MailxClient) {
  const queryClient = useQueryClient()

  const contactsQuery = useQuery({
    queryKey: contactKeys.list(),
    queryFn: () => client.listContacts(),
  })
  const groupsQuery = useQuery({
    queryKey: contactKeys.groups(),
    queryFn: () => client.listContactGroups(),
  })

  const invalidate = useCallback(() => {
    void queryClient.invalidateQueries({ queryKey: contactKeys.all })
  }, [queryClient])

  const saveMutation = useMutation({
    mutationFn: (request: UpsertContactInput) => client.upsertContact(request),
    onSuccess: invalidate,
  })
  const deleteMutation = useMutation({
    mutationFn: (id: string) => client.deleteContact(id),
    onSuccess: invalidate,
  })
  const groupMutation = useMutation({
    mutationFn: (name: string) => client.upsertContactGroup({ name }),
    onSuccess: invalidate,
  })

  const fail = useCallback((error: unknown) => {
    toast.error(t('settings:addressBookSaveFailed'), { description: errorText(error) })
  }, [])

  const saveContact = useCallback(async (request: UpsertContactInput) => {
    try {
      return await saveMutation.mutateAsync(request)
    } catch (error) {
      fail(error)
      throw error
    }
  }, [fail, saveMutation])

  const deleteContact = useCallback(async (id: string) => {
    try {
      await deleteMutation.mutateAsync(id)
    } catch (error) {
      toast.error(t('settings:addressBookDeleteFailed'), { description: errorText(error) })
      throw error
    }
  }, [deleteMutation])

  const contacts = useMemo(() => contactsQuery.data ?? [], [contactsQuery.data])
  const groups = useMemo(() => groupsQuery.data ?? [], [groupsQuery.data])
  const groupNames = useMemo(() => groups.map((group) => group.name), [groups])

  /** Reuses an existing group or creates it; returns the stored group ID. */
  const addGroup = useCallback(async (name: string): Promise<string | null> => {
    const trimmed = name.trim()
    if (!trimmed) return null
    const existing = groups.find((group) => group.name.toLowerCase() === trimmed.toLowerCase())
    if (existing) return existing.id
    try {
      const created = await groupMutation.mutateAsync(trimmed)
      return created.id
    } catch (error) {
      fail(error)
      throw error
    }
  }, [fail, groupMutation, groups])

  const emailsFor = useCallback((contact: Contact, address: string): ContactEmailInput[] => {
    const primary = contact.emails.find((email) => email.isPrimary)
    const first: ContactEmailInput = {
      address,
      label: primary?.label ?? '',
      isPrimary: true,
    }
    return [
      first,
      ...contact.emails
        .filter((email) => !email.isPrimary)
        .map((email) => ({ address: email.address, label: email.label, isPrimary: false })),
    ]
  }, [])

  return {
    contacts,
    groups,
    groupNames,
    isPending: contactsQuery.isPending || groupsQuery.isPending,
    isError: contactsQuery.isError,
    error: contactsQuery.error,
    refetch: contactsQuery.refetch,
    busy: saveMutation.isPending || deleteMutation.isPending || groupMutation.isPending,
    saveContact,
    deleteContact,
    addGroup,
    emailsFor,
  }
}

export type MailContactsController = ReturnType<typeof useMailContacts>
