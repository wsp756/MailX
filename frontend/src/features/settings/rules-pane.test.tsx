import { describe, expect, it } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@/test/render'
import type { MailRule } from '@/generated/accounts'
import { exampleAccount, testClient } from '@/features/accounts/test-fixtures'
import { RulesPane } from './rules-pane'

const ACCOUNT_ID = exampleAccount().id

function makeRule(overrides: Partial<MailRule> = {}): MailRule {
  return {
    id: 'rule-1',
    accountId: ACCOUNT_ID,
    name: 'Deployment notices',
    enabled: true,
    direction: 'incoming',
    matchMode: 'any',
    sortOrder: 0,
    conditions: [
      { id: 'cond-1', field: 'subject', operator: 'contains', value: 'release', sortOrder: 0 },
    ],
    actions: [
      { id: 'action-1', kind: 'tag', target: 'tag-1', sortOrder: 0 },
    ],
    createdAt: '2026-01-01T00:00:00Z',
    updatedAt: '2026-01-01T00:00:00Z',
    ...overrides,
  }
}

describe('RulesPane', () => {
  it('renders the automatic rule section and a rule with its condition and action', async () => {
    const client = testClient([exampleAccount()])
    client.listMailRules.mockResolvedValue([makeRule()])
    render(<RulesPane client={client} />)

    expect(await screen.findByText('Deployment notices')).toBeTruthy()
    expect(screen.getByText(/主题.*包含.*release/)).toBeTruthy()
    expect(screen.getByRole('button', { name: '新建规则' })).toBeTruthy()
    expect(screen.getByRole('button', { name: '应用到历史邮件' })).toBeTruthy()
  })

  it('shows the empty state when the account has no rules', async () => {
    const client = testClient([exampleAccount()])
    client.listMailRules.mockResolvedValue([])
    render(<RulesPane client={client} />)
    expect(await screen.findByText(/还没有任何规则/)).toBeTruthy()
  })

  it('toggles a rule enabled state', async () => {
    const client = testClient([exampleAccount()])
    client.listMailRules.mockResolvedValue([makeRule()])
    render(<RulesPane client={client} />)
    await screen.findByText('Deployment notices')

    const switcher = document.querySelector<HTMLButtonElement>('#rule-enabled-rule-1')
    expect(switcher).toBeTruthy()
    fireEvent.click(switcher!)
    await waitFor(() => expect(client.setMailRuleEnabled).toHaveBeenCalled())
  })
})
