import { useCallback, useEffect, useState } from 'react'

const STORAGE_PREFIX = 'mailx.addressBook.groups.'
const CHANGE_EVENT = 'mailx:contact-groups-changed'

function storageKey(accountId: string): string {
  return `${STORAGE_PREFIX}${accountId}`
}

function readGroups(accountId: string): string[] {
  if (!accountId || typeof localStorage === 'undefined') return []
  try {
    const raw = localStorage.getItem(storageKey(accountId))
    const parsed: unknown = raw ? JSON.parse(raw) : []
    if (!Array.isArray(parsed)) return []
    return parsed.filter((value): value is string => typeof value === 'string' && value.trim().length > 0)
  } catch {
    return []
  }
}

function writeGroups(accountId: string, names: string[]): void {
  if (!accountId || typeof localStorage === 'undefined') return
  try {
    localStorage.setItem(storageKey(accountId), JSON.stringify(names))
    window.dispatchEvent(new Event(CHANGE_EVENT))
  } catch {
    // Storage may be unavailable (private mode); in-memory state still updates.
  }
}

/**
 * Group names created by the user for one account. Groups are kept per account
 * in local storage, matching the address book's local-only nature. A group
 * exists independently of the contacts assigned to it, so it stays visible in
 * the filter even when empty. Contact-derived groups are merged by the caller.
 */
export function useContactGroups(accountId: string | null) {
  const [groups, setGroups] = useState<string[]>(() => readGroups(accountId ?? ''))

  useEffect(() => {
    const refresh = () => setGroups(readGroups(accountId ?? ''))
    refresh()
    window.addEventListener(CHANGE_EVENT, refresh)
    return () => window.removeEventListener(CHANGE_EVENT, refresh)
  }, [accountId])

  const addGroup = useCallback((name: string): boolean => {
    const trimmed = name.trim()
    if (!accountId || !trimmed) return false
    const current = readGroups(accountId)
    if (!current.some((value) => value.toLowerCase() === trimmed.toLowerCase())) {
      writeGroups(accountId, [...current, trimmed])
    }
    setGroups(readGroups(accountId))
    return true
  }, [accountId])

  const removeGroup = useCallback((name: string): void => {
    if (!accountId) return
    writeGroups(accountId, readGroups(accountId).filter((value) => value !== name))
    setGroups(readGroups(accountId))
  }, [accountId])

  return { groups, addGroup, removeGroup }
}

export type ContactGroupsController = ReturnType<typeof useContactGroups>
