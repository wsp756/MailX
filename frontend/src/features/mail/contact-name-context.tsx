/* eslint-disable react-refresh/only-export-components -- resolver helpers are deliberately colocated with the provider */
import { createContext, useCallback, useContext, useMemo, type ReactNode } from 'react'
import { useQueries } from '@tanstack/react-query'
import type { MailAddress } from '@/generated/accounts'
import type { MailxClient } from '@/lib/mailx-client'
import { addressBookKeys } from '@/lib/query-client'

export type ContactNameResolver = (person: MailAddress, accountId?: string | null) => string | null

const NO_NAME: ContactNameResolver = () => null
const ContactNameContext = createContext<ContactNameResolver>(NO_NAME)

function emailKey(value: string): string {
  return value.trim().toLowerCase()
}

/**
 * Loads each account's local address book (through the shared query cache) and
 * resolves a display name by email address. The owning account wins; other
 * accounts are a fallback so a unified inbox still shows known contacts.
 */
export function useContactNameResolver(client: MailxClient, accountIds: readonly string[]): ContactNameResolver {
  const key = accountIds.join('|')
  const ids = useMemo(() => Array.from(new Set(key.split('|').filter(Boolean))), [key])
  const queries = useQueries({
    queries: ids.map((accountId) => ({
      queryKey: addressBookKeys.list(accountId),
      queryFn: () => client.listMailContacts(accountId),
      enabled: Boolean(accountId),
    })),
  })

  // `useQueries` returns a fresh result array on every render. Deriving from its
  // identity would rebuild the resolver constantly and re-render every consumer,
  // so key the memo on the underlying data versions instead.
  const dataSignature = queries.map((query) => `${query.dataUpdatedAt ?? 0}:${query.data?.length ?? 0}`).join('|')
  const names = useMemo(() => {
    const byAccount = new Map<string, Map<string, string>>()
    const fallback = new Map<string, string>()
    ids.forEach((accountId, index) => {
      const map = new Map<string, string>()
      for (const contact of queries[index]?.data ?? []) {
        const address = emailKey(contact.email)
        const name = contact.name.trim()
        if (!address || !name) continue
        if (!map.has(address)) map.set(address, name)
        if (!fallback.has(address)) fallback.set(address, name)
      }
      byAccount.set(accountId, map)
    })
    return { byAccount, fallback }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ids, dataSignature])

  return useCallback((person: MailAddress, accountId?: string | null) => {
    const address = emailKey(person.address)
    if (!address) return null
    const own = accountId ? names.byAccount.get(accountId)?.get(address) : null
    return own ?? names.fallback.get(address) ?? null
  }, [names])
}

export function ContactNameProvider({ resolve, children }: { resolve: ContactNameResolver; children: ReactNode }) {
  return <ContactNameContext.Provider value={resolve}>{children}</ContactNameContext.Provider>
}

export function useContactName(): ContactNameResolver {
  return useContext(ContactNameContext)
}

/** Applies a contact-book name to a mail address without mutating the original. */
export function withContactName(person: MailAddress, resolver: ContactNameResolver, accountId?: string | null): MailAddress {
  const name = resolver(person, accountId)?.trim()
  return name ? { ...person, name } : person
}

/**
 * Envelope-only display name. A contact-book name wins; otherwise fall back to
 * the local part of the address (`chengyou@star-net.cn` -> `chengyou`), matching
 * how desktop mail clients label correspondents who are not in the address book.
 */
export function withEnvelopeName(person: MailAddress, resolver: ContactNameResolver, accountId?: string | null): MailAddress {
  const named = withContactName(person, resolver, accountId)
  if (named.name?.trim()) return named
  const localPart = named.address.split('@')[0]?.trim()
  return localPart ? { ...named, name: localPart } : named
}

/** Wraps a resolver so `AddressListRow` uses the same envelope fallback. */
export function envelopeResolver(resolver: ContactNameResolver): ContactNameResolver {
  return (person, accountId) => withEnvelopeName(person, resolver, accountId).name ?? null
}
