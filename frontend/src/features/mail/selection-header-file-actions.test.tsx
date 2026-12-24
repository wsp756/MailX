import { useEffect } from 'react'
import { fireEvent, render, screen } from '@/test/render'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import type { EmailSummary } from '@/generated/accounts'
import { useListSelection } from './use-list-selection'
import { SelectionHeader, type SelectionActions } from './selection-header'

const row = (id: string): EmailSummary => ({
  senderGroup: null,
  id,
  accountId: 'acc-1',
  folderId: 'sent',
  subject: `主题 ${id}`,
  from: { name: '我', address: 'me@example.com' },
  preview: '',
  receivedAt: '2026-12-17T00:00:00Z',
  isRead: true,
  isStarred: false,
  hasAttachment: true,
  bodyState: 'ready',
  previewState: 'ready',
  offlineState: 'offlineReady',
  pendingChanges: false,
  matchSnippet: null,
  to: { addresses: [], total: 0 },
  localOnly: false,
  archived: false,
})

const ROWS = [row('a'), row('b')]

function Harness({ actions }: { actions: Partial<SelectionActions> }) {
  const selection = useListSelection(ROWS, 'sent')
  const { enter, toggle } = selection
  useEffect(() => {
    enter()
    toggle(ROWS[0])
    toggle(ROWS[1])
  }, [enter, toggle])
  const base: SelectionActions = {
    onSelectAll: vi.fn(),
    onFlag: vi.fn(),
    archiveMode: 'archive',
    canArchiveItem: () => false,
    onArchive: vi.fn(),
    onDelete: vi.fn(),
    canMovePicked: false,
    canRestorePicked: false,
    canSavePicked: false,
    busy: false,
    ...actions,
  }
  return <SelectionHeader selection={selection} actions={base} />
}

describe('selection header file actions', () => {
  it('offers batch attachment download and email export for sent messages', async () => {
    const onDownloadAttachments = vi.fn()
    const onExportEmails = vi.fn()
    render(<Harness actions={{ onDownloadAttachments, onExportEmails }} />)

    await userEvent.click(screen.getByRole('button', { name: '更多操作' }))
    expect(await screen.findByRole('menuitem', { name: '批量下载附件' })).toBeInTheDocument()
    expect(screen.getByRole('menuitem', { name: '导出邮件' })).toBeInTheDocument()

    fireEvent.click(screen.getByRole('menuitem', { name: '批量下载附件' }))
    expect(onDownloadAttachments).toHaveBeenCalledTimes(1)
  })

  it('exports selected emails in one host call', async () => {
    const onExportEmails = vi.fn()
    render(<Harness actions={{ onExportEmails }} />)

    await userEvent.click(screen.getByRole('button', { name: '更多操作' }))
    fireEvent.click(await screen.findByRole('menuitem', { name: '导出邮件' }))
    expect(onExportEmails).toHaveBeenCalledTimes(1)
  })

  it('does not show file actions when the host provides none', async () => {
    render(<Harness actions={{}} />)
    expect(screen.queryByRole('button', { name: '更多操作' })).toBeNull()
  })
})
