import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/components/ui/tooltip'
import { Toaster } from '@/components/ui/toast'
import { withTitleBar } from '@/test/title-bar'
import { plannerKeys } from '@/lib/query-client'
import { testClient } from '@/features/accounts/test-fixtures'
import { Workbench } from './workbench'

describe('Workbench planner refresh from outside the planner page', () => {
  it('invalidates the planner cache when the agent adds an item while another page is open', async () => {
    const client = testClient()
    const queryClient = new QueryClient({
      defaultOptions: { queries: { staleTime: Infinity, retry: false }, mutations: { retry: false } },
    })
    const invalidate = vi.spyOn(queryClient, 'invalidateQueries')

    let plannerListener: (() => void) | undefined
    client.onPlannerChanged.mockImplementation(((listener: () => void) => {
      plannerListener = listener
      return () => undefined
    }) as typeof client.onPlannerChanged)

    render(
      <QueryClientProvider client={queryClient}>
        <TooltipProvider>
          {withTitleBar(<Workbench client={client} />)}
          <Toaster />
        </TooltipProvider>
      </QueryClientProvider>,
    )

    await screen.findByRole('button', { name: /收件箱/ })
    expect(client.onPlannerChanged).toHaveBeenCalled()

    // Simulate the core emitting PlannerChanged while we are NOT on the planner page.
    invalidate.mockClear()
    plannerListener?.()

    expect(invalidate).toHaveBeenCalledWith({ queryKey: plannerKeys.all })
  })
})
