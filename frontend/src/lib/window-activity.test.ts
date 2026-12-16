import { afterEach, describe, expect, it, vi } from 'vitest'
import { INACTIVE_ATTRIBUTE, installWindowActivityTracking } from './window-activity'

let teardown: (() => void) | undefined
const originalHidden = document.hidden

afterEach(() => {
  teardown?.()
  teardown = undefined
  document.documentElement.removeAttribute(INACTIVE_ATTRIBUTE)
  // Restore the global so a test that ends while hidden cannot affect later files.
  Object.defineProperty(document, 'hidden', { configurable: true, value: originalHidden })
})

/** jsdom reports document.hidden as false; override it for the visibility test. */
function setHidden(hidden: boolean) {
  Object.defineProperty(document, 'hidden', { configurable: true, value: hidden })
  document.dispatchEvent(new Event('visibilitychange'))
}

describe('window activity tracking', () => {
  it('starts active and marks the root inactive on blur, active again on focus', () => {
    teardown = installWindowActivityTracking()
    expect(document.documentElement.hasAttribute(INACTIVE_ATTRIBUTE)).toBe(false)

    window.dispatchEvent(new Event('blur'))
    expect(document.documentElement.hasAttribute(INACTIVE_ATTRIBUTE)).toBe(true)

    window.dispatchEvent(new Event('focus'))
    expect(document.documentElement.hasAttribute(INACTIVE_ATTRIBUTE)).toBe(false)
  })

  it('marks inactive while the page is hidden and restores it when visible', () => {
    teardown = installWindowActivityTracking()
    setHidden(true)
    expect(document.documentElement.hasAttribute(INACTIVE_ATTRIBUTE)).toBe(true)

    setHidden(false)
    expect(document.documentElement.hasAttribute(INACTIVE_ATTRIBUTE)).toBe(false)
  })

  it('stays inactive if only focus returns while the page is still hidden', () => {
    teardown = installWindowActivityTracking()
    setHidden(true)
    window.dispatchEvent(new Event('focus'))
    expect(document.documentElement.hasAttribute(INACTIVE_ATTRIBUTE)).toBe(true)
  })

  it('removes listeners and the attribute on teardown', () => {
    const remove = vi.spyOn(window, 'removeEventListener')
    teardown = installWindowActivityTracking()
    window.dispatchEvent(new Event('blur'))
    expect(document.documentElement.hasAttribute(INACTIVE_ATTRIBUTE)).toBe(true)

    teardown()
    teardown = undefined
    expect(document.documentElement.hasAttribute(INACTIVE_ATTRIBUTE)).toBe(false)
    expect(remove).toHaveBeenCalledWith('blur', expect.any(Function))
    remove.mockRestore()

    // No listener left: a blur after teardown must not touch the attribute.
    window.dispatchEvent(new Event('blur'))
    expect(document.documentElement.hasAttribute(INACTIVE_ATTRIBUTE)).toBe(false)
  })
})
