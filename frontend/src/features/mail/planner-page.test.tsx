import { afterEach, describe, expect, it, vi } from 'vitest'
import { cleanup, fireEvent, render, screen, waitFor } from '@/test/render'
import userEvent from '@testing-library/user-event'
import { within } from '@testing-library/react'
import { testClient } from '@/features/accounts/test-fixtures'
import type { PlannerItem } from '@/generated/accounts'
import { PlannerPage } from './planner-page'
import { OPEN_EMAIL_BY_ID_EVENT } from './mail-navigation'

afterEach(() => { cleanup() })

function item(overrides: Partial<PlannerItem> = {}): PlannerItem {
  return {
    id: 'item-1',
    kind: 'task',
    title: 'Follow up with Alice',
    startAt: '2026-12-20T09:00:00Z',
    endAt: null,
    allDay: false,
    remindAt: null,
    location: null,
    url: null,
    notes: 'Ask about the report',
    matchedText: null,
    emailId: 'email-1',
    accountId: 'acc-1',
    done: false,
    sortOrder: 0,
    createdAt: '2026-12-16T00:00:00Z',
    updatedAt: '2026-12-16T00:00:00Z',
    ...overrides,
  }
}

describe('PlannerPage', () => {
  it('lists to-dos, marks done, and jumps back to the source email', async () => {
    const client = testClient()
    client.listPlannerItems.mockResolvedValue([item()])
    client.updatePlannerItem.mockImplementation(async (request) => ({
      ...item(),
      done: request.done ?? false,
    }))
    const listener = vi.fn()
    window.addEventListener(OPEN_EMAIL_BY_ID_EVENT, listener)

    render(<PlannerPage client={client} tab="task" />)
    expect(await screen.findByText('Follow up with Alice')).toBeInTheDocument()

    // Toggle done.
    await userEvent.click(screen.getByRole('checkbox'))
    await waitFor(() => expect(client.updatePlannerItem).toHaveBeenCalled())

    // Open the source email (the row button; the detail pane repeats it once selected).
    const mailButton = screen.getAllByRole('button', { name: /查看原邮件|Open source email/ })[0]
    fireEvent.click(mailButton)
    expect(listener).toHaveBeenCalled()
    window.removeEventListener(OPEN_EMAIL_BY_ID_EVENT, listener)
  })

  it('creates a new to-do from the New button', async () => {
    const client = testClient()
    client.listPlannerItems.mockResolvedValue([])
    render(<PlannerPage client={client} tab="task" />)
    expect(await screen.findByText(/这里还没有事项|Nothing here yet/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: '新建' }))
    const input = screen.getByLabelText('标题')
    await userEvent.type(input, 'New task')
    await userEvent.click(screen.getByRole('button', { name: '创建' }))
    await waitFor(() => expect(client.createPlannerItem).toHaveBeenCalled())
  })

  it('marks event days with a dot and shows the day details in the side pane', async () => {
    const client = testClient()
    const today = new Date()
    const day = `${today.getFullYear()}-${String(today.getMonth() + 1).padStart(2, '0')}-${String(today.getDate()).padStart(2, '0')}`
    client.listPlannerItems.mockResolvedValue([
      item({ id: 'event-1', kind: 'event', title: 'Dentist', startAt: `${day}T09:00:00` }),
    ])

    render(<PlannerPage client={client} tab="event" />)
    // The month cell shows only a dot; the title appears in the selected-day pane.
    expect(await screen.findByText('Dentist')).toBeInTheDocument()
    expect(screen.getByText(/^月$|Month/)).toBeInTheDocument()
    const cell = document.querySelector('[data-slot="planner-day"][data-selected="true"]')
    expect(cell?.querySelector('.rounded-full')).not.toBeNull()
    expect(cell?.textContent).not.toContain('Dentist')
  })

  it('opens the editor by clicking an event in the week view', async () => {
    const client = testClient()
    const today = new Date()
    const day = `${today.getFullYear()}-${String(today.getMonth() + 1).padStart(2, '0')}-${String(today.getDate()).padStart(2, '0')}`
    client.listPlannerItems.mockResolvedValue([
      item({ id: 'event-1', kind: 'event', title: 'Dentist', startAt: `${day}T09:00:00` }),
    ])

    render(<PlannerPage client={client} tab="event" />)
    await screen.findByText('Dentist')
    await userEvent.click(screen.getByRole('button', { name: /^周$|Week/ }))
    const calendar = document.querySelector('[data-slot="planner-calendar"]') as HTMLElement
    await userEvent.click(within(calendar).getByRole('button', { name: /Dentist/ }))
    expect(screen.getByLabelText('标题')).toHaveValue('Dentist')
  })

  it('shows a selected to-do in full in the detail pane', async () => {
    const client = testClient()
    const longNotes = '第一行内容\n第二行内容，包含很长很长的描述用于验证不会被截断：' + '详细说明'.repeat(20)
    client.listPlannerItems.mockResolvedValue([
      item({ id: 'task-long', title: '标题很长很长的待办事项用于验证详情展示不被截断', notes: longNotes }),
    ])
    render(<PlannerPage client={client} tab="task" />)
    const row = await screen.findByText('标题很长很长的待办事项用于验证详情展示不被截断')
    await userEvent.click(row)

    // The detail pane repeats the title and the entire multi-line content.
    const titles = screen.getAllByText('标题很长很长的待办事项用于验证详情展示不被截断')
    expect(titles.length).toBeGreaterThan(1)
    const detail = document.querySelector('[data-slot="planner-detail"]') as HTMLElement
    expect(detail).not.toBeNull()
    expect(detail.textContent).toContain('第二行内容')
    expect(detail.textContent).toContain('详细说明'.repeat(20))
  })

  it('offers a draggable divider between the list/calendar and the detail pane in both tabs', async () => {
    const client = testClient()
    client.listPlannerItems.mockResolvedValue([])

    const tasks = render(<PlannerPage client={client} tab="task" />)
    await screen.findByText(/这里还没有事项|Nothing here yet/)
    expect(document.querySelectorAll('[data-slot="resizable-handle"]').length).toBe(1)
    tasks.unmount()

    render(<PlannerPage client={client} tab="event" />)
    await screen.findByText(/这里还没有事项|Nothing here yet/)
    expect(document.querySelectorAll('[data-slot="resizable-handle"]').length).toBe(1)
  })

  it('prefills the selected day when creating an event from the calendar', async () => {
    const client = testClient()
    client.listPlannerItems.mockResolvedValue([])
    render(<PlannerPage client={client} tab="event" />)
    await screen.findByText(/这里还没有事项|Nothing here yet/)

    await userEvent.click(screen.getByRole('button', { name: '新建' }))
    const today = new Date()
    const day = `${today.getFullYear()}-${String(today.getMonth() + 1).padStart(2, '0')}-${String(today.getDate()).padStart(2, '0')}`
    expect((document.getElementById('planner-start') as HTMLInputElement).value).toBe(day)
  })
})
