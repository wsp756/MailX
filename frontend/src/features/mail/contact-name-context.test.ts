import { describe, expect, it } from 'vitest'
import type { MailAddress } from '@/generated/accounts'
import { envelopeResolver, withContactName, withEnvelopeName } from './contact-name-context'

const sender: MailAddress = { name: 'mailsoft@star-net.cn', address: 'mailsoft@star-net.cn' }

describe('withContactName', () => {
  it('uses the address-book name when the email matches', () => {
    const resolver = (person: MailAddress) => person.address === 'mailsoft@star-net.cn' ? '戴宏安' : null
    expect(withContactName(sender, resolver).name).toBe('戴宏安')
    expect(sender.name).toBe('mailsoft@star-net.cn')
  })

  it('keeps the envelope name when the address is unknown', () => {
    expect(withContactName(sender, () => null)).toBe(sender)
  })
})

describe('withEnvelopeName', () => {
  const anonymous: MailAddress = { name: null, address: 'chengyou@star-net.cn' }

  it('prefers the address-book name', () => {
    const resolver = () => '程友'
    expect(withEnvelopeName(anonymous, resolver).name).toBe('程友')
  })

  it('falls back to the email local part when no contact matches', () => {
    expect(withEnvelopeName(anonymous, () => null).name).toBe('chengyou')
    expect(anonymous.name).toBeNull()
  })

  it('exposes the same fallback through the wrapped resolver', () => {
    expect(envelopeResolver(() => null)(anonymous)).toBe('chengyou')
  })
})
