import { describe, expect, it, vi } from 'vitest'
import { act, render, screen, waitFor } from '@/test/render'
import userEvent from '@testing-library/user-event'
import type { NewMail, NewMailMessage } from '@/generated/accounts'
import { testClient } from '@/features/accounts/test-fixtures'
import { OPEN_UNREAD_EVENT } from './mail-navigation'
import { NewMailToasts } from './new-mail-toast'

const message = (id: string, name: string, subject: string): NewMailMessage => ({
  emailId: id,
  from: { name, address: `${id}@example.com` },
  subject,
  receivedAt: '2026-12-10T08:00:00.000Z',
})

const arrival = (messages: NewMailMessage[]): NewMail => ({
  accountId: 'acc-1',
  accountName: '工作邮箱',
  count: messages.length,
  messages,
})

function setup() {
  let emit: (value: NewMail) => void = () => undefined
  const client = {
    ...testClient(),
    onNewMail: vi.fn((listener: (value: NewMail) => void) => {
      emit = listener
      return () => undefined
    }),
  }
  render(<NewMailToasts client={client} />)
  return { client, emit: (value: NewMail) => act(() => emit(value)) }
}

describe('new mail toast', () => {
  it('shows each arrival with its sender and subject, and marks one read', async () => {
    const { client, emit } = setup()
    await waitFor(() => expect(client.onNewMail).toHaveBeenCalled())
    emit(arrival([message('e1', '林', '周报'), message('e2', '陈', '周会纪要')]))

    expect(await screen.findByText('周报')).toBeTruthy()
    // Sender name appears once as the row label (and also as the avatar initial).
    expect(screen.getAllByText('林').length).toBeGreaterThan(0)
    expect(screen.getByText('周会纪要')).toBeTruthy()
    expect(screen.getAllByText('陈').length).toBeGreaterThan(0)

    const markRead = screen.getAllByRole('button', { name: '标为已读' })
    await userEvent.click(markRead[0])
    await waitFor(() => expect(client.setFlag).toHaveBeenCalledWith('e1', 'read', true))
    expect(client.setFlag).toHaveBeenCalledTimes(1)
    // The remaining row stays in the digest.
    expect(screen.getByText('周会纪要')).toBeTruthy()
  })

  it('lists three arrivals in full and only collapses from the fourth onward', async () => {
    const { client, emit } = setup()
    await waitFor(() => expect(client.onNewMail).toHaveBeenCalled())
    emit(arrival(Array.from({ length: 3 }, (_, index) => message(`s${index}`, `列表${index}`, `列表主题${index}`))))

    expect(await screen.findByText('列表0')).toBeTruthy()
    expect(screen.getByText('列表1')).toBeTruthy()
    expect(screen.getByText('列表2')).toBeTruthy()
    expect(screen.queryByText(/全部未读/)).toBeNull()
  })

  it('keeps three rows and offers a tap to the whole unread list', async () => {
    const dispatched = vi.spyOn(window, 'dispatchEvent')
    const { client, emit } = setup()
    await waitFor(() => expect(client.onNewMail).toHaveBeenCalled())
    const messages = Array.from({ length: 6 }, (_, index) => message(`e${index}`, `发件人${index}`, `主题${index}`))
    emit(arrival(messages))

    expect(await screen.findByText('发件人0')).toBeTruthy()
    expect(screen.getByText('发件人1')).toBeTruthy()
    expect(screen.getByText('发件人2')).toBeTruthy()
    expect(screen.queryByText('发件人3')).toBeNull()
    expect(screen.getByRole('button', { name: '全部未读：6条' })).toBeTruthy()

    await userEvent.click(screen.getByRole('button', { name: '全部未读：6条' }))
    expect(dispatched).toHaveBeenCalledWith(expect.objectContaining({ type: OPEN_UNREAD_EVENT }))
    expect(screen.queryByRole('button', { name: '全部未读：6条' })).toBeNull()
    dispatched.mockRestore()
  })

  it('still offers to mark the hidden remainder read', async () => {
    const { client, emit } = setup()
    await waitFor(() => expect(client.onNewMail).toHaveBeenCalled())
    const messages = Array.from({ length: 6 }, (_, index) => message(`e${index}`, `发件人${index}`, `主题${index}`))
    emit(arrival(messages))

    expect(await screen.findByText('发件人0')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: '全部标为已读' }))
    await waitFor(() => expect(client.setFlag).toHaveBeenCalledWith('e3', 'read', true))
    expect(client.setFlag).toHaveBeenCalledWith('e4', 'read', true)
    expect(client.setFlag).toHaveBeenCalledWith('e5', 'read', true)
  })

  it('deletes just the arrival whose delete button was clicked', async () => {
    const { client, emit } = setup()
    await waitFor(() => expect(client.onNewMail).toHaveBeenCalled())
    emit(arrival([message('e1', '林', '周报'), message('e2', '陈', '周会纪要')]))

    const deletes = screen.getAllByRole('button', { name: '删除' })
    await userEvent.click(deletes[1])
    await waitFor(() => expect(client.deleteEmails).toHaveBeenCalledWith(['e2'], false))
    expect(screen.getByText('周报')).toBeTruthy()
    expect(screen.queryByText('周会纪要')).toBeNull()
  })

  it('closes the bubble with its close button', async () => {
    const { emit } = setup()
    await waitFor(() => expect(screen.queryByText('周报')).toBeNull())
    emit(arrival([message('e1', '林', '周报')]))
    expect(await screen.findByText('周报')).toBeTruthy()

    await userEvent.click(screen.getByRole('button', { name: '关闭提醒' }))
    expect(screen.queryByText('周报')).toBeNull()
  })

  it('keeps the bubble for 10s by default, not the old 9s', async () => {
    vi.useFakeTimers()
    try {
      const { client, emit } = setup()
      await vi.waitFor(() => expect(client.onNewMail).toHaveBeenCalled())
      emit(arrival([message('d1', '杜', '停留测试')]))
      expect(screen.getByText('停留测试')).toBeTruthy()

      act(() => vi.advanceTimersByTime(9500))
      // Still visible past the old 9s hardcode, thanks to the 10s default.
      expect(screen.getByText('停留测试')).toBeTruthy()

      act(() => vi.advanceTimersByTime(1000))
      expect(screen.queryByText('停留测试')).toBeNull()
    } finally {
      vi.useRealTimers()
    }
  })
})
