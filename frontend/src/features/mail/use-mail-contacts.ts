import { useCallback, useMemo } from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { toast } from '@/components/ui/toast'
import { t } from '@/i18n'
import { errorText } from '@/i18n/errors'
import type {
  CreateMailContactRequest,
  UpdateMailContactRequest,
} from '@/generated/accounts'
import type { MailxClient } from '@/lib/mailx-client'
import { addressBookKeys } from '@/lib/query-client'

/** Local address-book entries for one account, with CRUD and mail-card import. */
export function useMailContacts(client: MailxClient, accountId: string | null) {
  const queryClient = useQueryClient()

  const query = useQuery({
    queryKey: addressBookKeys.list(accountId ?? ''),
    queryFn: () => client.listMailContacts(accountId ?? ''),
    enabled: Boolean(accountId),
  })

  const invalidate = useCallback(() => {
    void queryClient.invalidateQueries({ queryKey: addressBookKeys.all })
  }, [queryClient])

  const createMutation = useMutation({
    mutationFn: (request: CreateMailContactRequest) => client.createMailContact(request),
    onSuccess: invalidate,
  })
  const updateMutation = useMutation({
    mutationFn: (request: UpdateMailContactRequest) => client.updateMailContact(request),
    onSuccess: invalidate,
  })
  const deleteMutation = useMutation({
    mutationFn: (id: string) => client.deleteMailContact(id),
    onSuccess: invalidate,
  })
  const upsertMutation = useMutation({
    mutationFn: (request: CreateMailContactRequest) => client.upsertMailContact(request),
    onSuccess: invalidate,
  })

  const fail = useCallback((error: unknown) => {
    toast.error(t('settings:addressBookSaveFailed'), { description: errorText(error) })
  }, [])

  const createContact = useCallback(async (request: CreateMailContactRequest) => {
    try {
      return await createMutation.mutateAsync(request)
    } catch (error) {
      fail(error)
      throw error
    }
  }, [createMutation, fail])

  const updateContact = useCallback(async (request: UpdateMailContactRequest) => {
    try {
      return await updateMutation.mutateAsync(request)
    } catch (error) {
      fail(error)
      throw error
    }
  }, [updateMutation, fail])

  const deleteContact = useCallback(async (id: string) => {
    try {
      await deleteMutation.mutateAsync(id)
    } catch (error) {
      toast.error(t('settings:addressBookDeleteFailed'), { description: errorText(error) })
      throw error
    }
  }, [deleteMutation])

  const upsertContact = useCallback(async (request: CreateMailContactRequest) => {
    try {
      return await upsertMutation.mutateAsync(request)
    } catch (error) {
      fail(error)
      throw error
    }
  }, [upsertMutation, fail])

  const contacts = useMemo(() => query.data ?? [], [query.data])

  return {
    contacts,
    isPending: query.isPending,
    isError: query.isError,
    error: query.error,
    refetch: query.refetch,
    busy:
      createMutation.isPending
      || updateMutation.isPending
      || deleteMutation.isPending
      || upsertMutation.isPending,
    createContact,
    updateContact,
    deleteContact,
    upsertContact,
  }
}

export type MailContactsController = ReturnType<typeof useMailContacts>
