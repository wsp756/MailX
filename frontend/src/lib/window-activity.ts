/**
 * Tracks whether the window is both visible and focused, and mirrors that onto
 * `<html>` as `data-window-inactive` so CSS can pause animation while nobody is
 * looking.
 *
 * WebKit keeps compositing CSS animations at full speed for a window that is
 * open but has lost focus — `visibilitychange` never fires in that case, so
 * `document.hidden` stays false and every `infinite` animation keeps burning a
 * CPU core. Listening to window focus/blur closes that gap. Installed once from
 * main.tsx so the main window, composer and attachment previews all behave the
 * same way.
 */

export const INACTIVE_ATTRIBUTE = 'data-window-inactive'

/**
 * Starts tracking and returns a teardown that removes the listeners and the
 * attribute. Safe to call more than once: each call owns its own listeners.
 */
export function installWindowActivityTracking(): () => void {
  // Assume focused at startup: an optimistic first frame avoids suppressing
  // entrance animation before the browser has settled. A real blur corrects it.
  let focused = true
  let visible = typeof document === 'undefined' || !document.hidden

  const sync = () => {
    if (typeof document === 'undefined') return
    document.documentElement.toggleAttribute(INACTIVE_ATTRIBUTE, !focused || !visible)
  }
  sync()

  const onBlur = () => { focused = false; sync() }
  const onFocus = () => { focused = true; sync() }
  const onVisibility = () => { visible = !document.hidden; sync() }

  window.addEventListener('blur', onBlur)
  window.addEventListener('focus', onFocus)
  document.addEventListener('visibilitychange', onVisibility)

  return () => {
    window.removeEventListener('blur', onBlur)
    window.removeEventListener('focus', onFocus)
    document.removeEventListener('visibilitychange', onVisibility)
    document.documentElement.removeAttribute(INACTIVE_ATTRIBUTE)
  }
}
