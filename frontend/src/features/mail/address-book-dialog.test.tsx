import { render, screen, waitFor } from '@/test/render'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import userEvent from '@testing-library/user-event'
import { testClient } from '@/features/accounts/test-fixtures'
import type { Contact, ContactGroup } from '@/generated/accounts'
import { AddressBookDialog } from './address-book-dialog'

const group: ContactGroup = {
  id: 'group-1', bookId: 'local-default', name: '同事', sortOrder: 0, memberCount: 1, memberContactIds: ['contact-1'],
  createdAt: '2026-12-10T00:00:00Z', updatedAt: '2026-12-10T00:00:00Z',
}

const contact: Contact = {
  id: 'contact-1', bookId: 'local-default', displayName: '唐海娟',
  emails: [{ address: 'tanghj@star-net.cn', label: '', isPrimary: true }],
  company: '', title: '', phone: '', notes: '', isStarred: false, source: 'manual', groupIds: [group.id],
  createdAt: '2026-12-10T00:00:00Z', updatedAt: '2026-12-10T00:00:00Z',
}

describe('address book filters', () => {
  beforeEach(() => {
    localStorage.clear()
  })

  it('lists saved contacts with localized group labels', async () => {
    const client = testClient()
    client.listContacts.mockResolvedValue([contact])
    client.listContactGroups.mockResolvedValue([group])
    render(<AddressBookDialog open client={client} onClose={vi.fn()} />)

    expect(await screen.findByRole('option', { name: /唐海娟/ })).toBeTruthy()
    expect(screen.getByRole('combobox', { name: '分组' })).toHaveTextContent('全部分组')
  })

  it('creates a group through the contact API and offers it in the filter', async () => {
    const client = testClient()
    client.listContacts.mockResolvedValue([])
    client.listContactGroups
      .mockResolvedValueOnce([])
      .mockResolvedValue([{ ...group, id: 'group-2', name: '家人', memberCount: 0, memberContactIds: [] }])
    render(<AddressBookDialog open client={client} onClose={vi.fn()} />)
    await screen.findByRole('combobox', { name: '分组' })

    await userEvent.click(screen.getByRole('button', { name: '新建分组' }))
    await userEvent.type(screen.getByRole('textbox', { name: '输入分组名称' }), '家人')
    await userEvent.click(screen.getByRole('button', { name: '保存' }))

    await waitFor(() => expect(client.upsertContactGroup).toHaveBeenCalledWith({ name: '家人' }))
    const groupFilter = screen.getByRole('combobox', { name: '分组' })
    await waitFor(() => expect(groupFilter).toHaveTextContent('家人'))
  })

  it('pre-fills the selected group when creating a contact', async () => {
    const client = testClient()
    client.listContacts.mockResolvedValue([contact])
    client.listContactGroups.mockResolvedValue([group])
    render(<AddressBookDialog open client={client} onClose={vi.fn()} />)

    const groupFilter = await screen.findByRole('combobox', { name: '分组' })
    await userEvent.click(groupFilter)
    await userEvent.click(await screen.findByRole('option', { name: '同事' }))
    await userEvent.click(screen.getByRole('button', { name: '新建联系人' }))
    expect(screen.getByRole('button', { name: '移除分组「同事」' })).toBeTruthy()
  })
})
