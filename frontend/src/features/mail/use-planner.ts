import { useCallback, useEffect } from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { toast } from '@/components/ui/toast'
import { t } from '@/i18n'
import { errorText } from '@/i18n/errors'
import type {
  CreatePlannerItemRequest,
  PlannerItem,
  UpdatePlannerItemRequest,
} from '@/generated/accounts'
import type { MailxClient } from '@/lib/mailx-client'
import { plannerKeys } from '@/lib/query-client'

/** Local planner items (calendar events & to-dos) with CRUD. */
export function usePlanner(client: MailxClient) {
  const queryClient = useQueryClient()

  const query = useQuery({
    queryKey: plannerKeys.list(),
    queryFn: () => client.listPlannerItems(),
  })

  const invalidate = useCallback(() => {
    void queryClient.invalidateQueries({ queryKey: plannerKeys.all })
  }, [queryClient])

  // The agent, MCP and remote sync write planner items in the core, outside
  // this hook's mutations. Refetch on those events so their changes appear
  // immediately instead of only after a restart. Local UI writes also emit,
  // and the duplicate invalidation is harmless.
  useEffect(() => client.onPlannerChanged(invalidate), [client, invalidate])

  const createMutation = useMutation({
    mutationFn: (request: CreatePlannerItemRequest) => client.createPlannerItem(request),
    onSuccess: invalidate,
  })
  const updateMutation = useMutation({
    mutationFn: (request: UpdatePlannerItemRequest) => client.updatePlannerItem(request),
    onSuccess: invalidate,
  })
  const deleteMutation = useMutation({
    mutationFn: (id: string) => client.deletePlannerItem(id),
    onSuccess: invalidate,
  })

  const fail = useCallback((message: string, error: unknown) => {
    toast.error(message, { description: errorText(error) })
  }, [])

  const createItem = useCallback(async (request: CreatePlannerItemRequest) => {
    try {
      return await createMutation.mutateAsync(request)
    } catch (error) {
      fail(t('mail:plannerSaveFailed'), error)
      throw error
    }
  }, [createMutation, fail])

  const updateItem = useCallback(async (request: UpdatePlannerItemRequest) => {
    try {
      return await updateMutation.mutateAsync(request)
    } catch (error) {
      fail(t('mail:plannerSaveFailed'), error)
      throw error
    }
  }, [updateMutation, fail])

  const deleteItem = useCallback(async (id: string) => {
    try {
      await deleteMutation.mutateAsync(id)
    } catch (error) {
      fail(t('mail:plannerDeleteFailed'), error)
      throw error
    }
  }, [deleteMutation, fail])

  const toggleDone = useCallback(async (item: PlannerItem) => {
    await updateItem({
      id: item.id,
      title: null,
      startAt: null,
      endAt: null,
      allDay: null,
      remindAt: null,
      location: null,
      url: null,
      notes: null,
      done: !item.done,
    })
  }, [updateItem])

  return {
    items: query.data ?? [],
    isPending: query.isPending,
    isError: query.isError,
    createItem,
    updateItem,
    deleteItem,
    toggleDone,
    invalidate,
  }
}
