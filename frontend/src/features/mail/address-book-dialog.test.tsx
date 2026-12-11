import { render, screen, waitFor } from '@/test/render'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import userEvent from '@testing-library/user-event'
import { exampleAccount, testClient } from '@/features/accounts/test-fixtures'
import type { MailContact } from '@/generated/accounts'
import { AddressBookDialog } from './address-book-dialog'

const first = exampleAccount({ id: '60c68647-7498-46d5-8c11-111111111111', displayName: '60c68647-7498-46d5-8c11-111111111111', emailAddress: 'first@example.com' })
const second = exampleAccount({ id: 'aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee', displayName: '个人邮箱', emailAddress: 'second@example.com' })

const contact: MailContact = {
  id: 'contact-1', accountId: first.id, name: '唐海娟', email: 'tanghj@star-net.cn',
  phone: '', address: '', groupName: '同事', groupNames: ['同事'], company: '', department: '', position: '', role: '', notes: '',
  createdAt: '2026-12-10T00:00:00Z', updatedAt: '2026-12-10T00:00:00Z',
}

describe('address book filters', () => {
  beforeEach(() => {
    localStorage.clear()
  })

  it('shows readable account names and localized group labels', async () => {
    const client = testClient([first, second])
    client.listMailContacts.mockResolvedValue([contact])
    render(
      <AddressBookDialog
        open
        client={client}
        accountId={first.id}
        accounts={[first, second].map((account) => ({ id: account.id, displayName: account.displayName, emailAddress: account.emailAddress }))}
        onClose={vi.fn()}
      />,
    )

    expect(await screen.findByRole('combobox', { name: '邮箱账号' })).toHaveTextContent('first@example.com')
    expect(screen.getByRole('combobox', { name: '分组' })).toHaveTextContent('全部分组')
  })

  it('creates a group and offers it in the group filter', async () => {
    const client = testClient([first])
    client.listMailContacts.mockResolvedValue([])
    render(
      <AddressBookDialog open client={client} accountId={first.id} onClose={vi.fn()} />,
    )
    await userEvent.click(await screen.findByRole('button', { name: '新建分组' }))
    const input = screen.getByRole('textbox', { name: '输入分组名称' })
    await userEvent.type(input, '家人')
    await userEvent.click(screen.getByRole('button', { name: '保存' }))

    const groupFilter = screen.getByRole('combobox', { name: '分组' })
    await waitFor(() => expect(groupFilter).toHaveTextContent('家人'))
  })

  it('pre-fills the selected group when creating a contact', async () => {
    const client = testClient([first])
    client.listMailContacts.mockResolvedValue([contact])
    render(
      <AddressBookDialog open client={client} accountId={first.id} onClose={vi.fn()} />,
    )
    const groupFilter = await screen.findByRole('combobox', { name: '分组' })
    await userEvent.click(groupFilter)
    await userEvent.click(await screen.findByRole('option', { name: '同事' }))
    await userEvent.click(screen.getByRole('button', { name: '新建联系人' }))
    expect(screen.getByRole('button', { name: '移除分组「同事」' })).toBeTruthy()
  })
})
