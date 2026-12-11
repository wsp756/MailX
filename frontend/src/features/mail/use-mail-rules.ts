import { useCallback, useMemo } from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { toast } from '@/components/ui/toast'
import { t } from '@/i18n'
import { errorText } from '@/i18n/errors'
import type {
  ApplyRulesToHistoryRequest,
  ApplyRulesOutcome,
  CreateMailRuleRequest,
  ReorderMailRulesRequest,
  UpdateMailRuleRequest,
} from '@/generated/accounts'
import type { MailxClient } from '@/lib/mailx-client'
import { ruleKeys } from '@/lib/query-client'

/** Local automatic mail rules for one account, with CRUD and history apply. */
export function useMailRules(client: MailxClient, accountId: string | null) {
  const queryClient = useQueryClient()

  const query = useQuery({
    queryKey: ruleKeys.list(accountId ?? ''),
    queryFn: () => client.listMailRules(accountId ?? ''),
    enabled: Boolean(accountId),
  })

  const invalidate = useCallback(() => {
    void queryClient.invalidateQueries({ queryKey: ruleKeys.all })
  }, [queryClient])

  const createMutation = useMutation({
    mutationFn: (request: CreateMailRuleRequest) => client.createMailRule(request),
    onSuccess: invalidate,
  })
  const updateMutation = useMutation({
    mutationFn: (request: UpdateMailRuleRequest) => client.updateMailRule(request),
    onSuccess: invalidate,
  })
  const deleteMutation = useMutation({
    mutationFn: (id: string) => client.deleteMailRule(id),
    onSuccess: invalidate,
  })
  const enabledMutation = useMutation({
    mutationFn: ({ id, enabled }: { id: string; enabled: boolean }) =>
      client.setMailRuleEnabled(id, enabled),
    onSuccess: invalidate,
  })
  const reorderMutation = useMutation({
    mutationFn: (request: ReorderMailRulesRequest) => client.reorderMailRules(request),
    onSuccess: invalidate,
  })
  const applyMutation = useMutation({
    mutationFn: (request: ApplyRulesToHistoryRequest) => client.applyRulesToHistory(request),
    onSuccess: invalidate,
  })

  const fail = useCallback((message: string, error: unknown) => {
    toast.error(message, { description: errorText(error) })
  }, [])

  const createRule = useCallback(async (request: CreateMailRuleRequest) => {
    try {
      return await createMutation.mutateAsync(request)
    } catch (error) {
      fail(t('settings:autoRulesSaveFailed'), error)
      throw error
    }
  }, [createMutation, fail])

  const updateRule = useCallback(async (request: UpdateMailRuleRequest) => {
    try {
      return await updateMutation.mutateAsync(request)
    } catch (error) {
      fail(t('settings:autoRulesSaveFailed'), error)
      throw error
    }
  }, [updateMutation, fail])

  const deleteRule = useCallback(async (id: string) => {
    try {
      await deleteMutation.mutateAsync(id)
    } catch (error) {
      fail(t('settings:autoRulesDeleteFailed'), error)
      throw error
    }
  }, [deleteMutation, fail])

  const setRuleEnabled = useCallback(async (id: string, enabled: boolean) => {
    try {
      await enabledMutation.mutateAsync({ id, enabled })
    } catch (error) {
      fail(t('settings:autoRulesSaveFailed'), error)
      throw error
    }
  }, [enabledMutation, fail])

  const reorderRules = useCallback(async (request: ReorderMailRulesRequest) => {
    try {
      return await reorderMutation.mutateAsync(request)
    } catch (error) {
      fail(t('settings:autoRulesSaveFailed'), error)
      throw error
    }
  }, [reorderMutation, fail])

  const applyToHistory = useCallback(async (request: ApplyRulesToHistoryRequest): Promise<ApplyRulesOutcome> => {
    try {
      return await applyMutation.mutateAsync(request)
    } catch (error) {
      fail(t('settings:autoRulesApplyFailed'), error)
      throw error
    }
  }, [applyMutation, fail])

  const rules = useMemo(() => query.data ?? [], [query.data])

  return {
    rules,
    isPending: query.isPending,
    isError: query.isError,
    error: query.error,
    refetch: query.refetch,
    busy:
      createMutation.isPending
      || updateMutation.isPending
      || deleteMutation.isPending
      || enabledMutation.isPending
      || reorderMutation.isPending
      || applyMutation.isPending,
    creating: createMutation.isPending,
    applying: applyMutation.isPending,
    createRule,
    updateRule,
    deleteRule,
    setRuleEnabled,
    reorderRules,
    applyToHistory,
  }
}

export type MailRulesController = ReturnType<typeof useMailRules>
