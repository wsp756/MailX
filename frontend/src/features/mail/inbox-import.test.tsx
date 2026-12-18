import { fireEvent, render, screen, waitFor, within } from '@/test/render'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { exampleAccount } from '@/features/accounts/test-fixtures'
import { testClient } from '@/features/accounts/test-fixtures'
import type { Folder } from '@/generated/accounts'
import { TooltipProvider } from '@/components/ui/tooltip'
import { MailSidebar } from './mail-sidebar'

const account = exampleAccount({ id: 'acc-1', displayName: '工作邮箱', mailboxSourceId: 'source-a' })

const inboxFolder: Folder = {
  id: 'inbox-1', accountId: 'acc-1', parentId: null, name: 'INBOX', role: 'inbox', origin: 'remote',
  selectable: true, countsKnown: true, unreadCount: 0, totalCount: 0, archivedCount: 0, archivedUnreadCount: 0,
}

function sidebar() {
  const client = testClient([account])
  render(
    <TooltipProvider>
      <MailSidebar
        accounts={[account]}
        folders={[inboxFolder]}
        loading={false}
        syncStates={{}}
        mailbox={{ kind: 'unified', role: 'inbox' }}
        onSelect={vi.fn()} onOpenAccounts={vi.fn()} onOpenSettings={vi.fn()} onCompose={vi.fn()}
        draftCount={0} outboxCount={0} onRefresh={vi.fn().mockResolvedValue(undefined)}
        client={client} onFoldersChanged={vi.fn()}
      />
    </TooltipProvider>,
  )
  return { client }
}

describe('Inbox import', () => {
  it('offers an import action on the unified Inbox row and imports into that account Inbox folder', async () => {
    const { client } = sidebar()
    const inboxRow = screen.getByRole('button', { name: '收件箱' })
    fireEvent.contextMenu(inboxRow)
    expect(await screen.findByRole('menuitem', { name: '导入邮件到收件箱…' })).toBeInTheDocument()

    client.importLocalMessages.mockResolvedValue({ batchId: 'batch', folderId: 'inbox-1', imported: 1, duplicates: 0, failed: 0 })
    await userEvent.click(screen.getByRole('menuitem', { name: '导入邮件到收件箱…' }))

    const dialog = await screen.findByRole('dialog')
    expect(within(dialog).getByText('工作邮箱')).toBeInTheDocument()
    await userEvent.click(within(dialog).getByRole('radio', { name: /工作邮箱/ }))
    await userEvent.click(within(dialog).getByRole('button', { name: '选择邮件文件…' }))

    await waitFor(() => expect(client.importLocalMessages).toHaveBeenCalledWith('inbox-1', 'files'))
  })
})
