/* eslint-disable react-refresh/only-export-components -- resolver helpers are deliberately colocated with the provider */
import { createContext, useCallback, useContext, useMemo, type ReactNode } from 'react'
import { useQuery } from '@tanstack/react-query'
import type { MailAddress } from '@/generated/accounts'
import type { MailxClient } from '@/lib/mailx-client'
import { contactKeys } from '@/lib/query-client'

export type ContactNameResolver = (person: MailAddress, accountId?: string | null) => string | null

const NO_NAME: ContactNameResolver = () => null
const ContactNameContext = createContext<ContactNameResolver>(NO_NAME)

function emailKey(value: string): string {
  return value.trim().toLowerCase()
}

/**
 * Resolves a display name from the shared saved-contact store. The store is
 * global, so the resolver no longer needs a per-account address book; the
 * optional account argument is kept for existing call sites.
 */
export function useContactNameResolver(client: MailxClient): ContactNameResolver {
  const query = useQuery({
    queryKey: contactKeys.list(),
    queryFn: () => client.listContacts(),
  })

  // React Query returns a new result object on each render. Keying the memo on
  // the data version prevents needless resolver changes and consumer rerenders.
  const dataSignature = `${query.dataUpdatedAt ?? 0}:${query.data?.length ?? 0}`
  const names = useMemo(() => {
    const byAddress = new Map<string, string>()
    for (const contact of query.data ?? []) {
      const name = contact.displayName.trim()
      if (!name) continue
      for (const email of contact.emails) {
        const address = emailKey(email.address)
        if (address && !byAddress.has(address)) byAddress.set(address, name)
      }
    }
    return byAddress
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [dataSignature])

  return useCallback((person: MailAddress) => {
    const address = emailKey(person.address)
    return address ? names.get(address) ?? null : null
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
