/**
 * Last-resort boot diagnostics for packaged desktop builds.
 *
 * A module that throws during evaluation can leave the React root empty with
 * no visible reason. This module must be imported before anything else in the
 * entry point so the handlers exist while the remaining modules evaluate.
 * The overlay uses inline styles on purpose: it has to remain readable even
 * when the application stylesheet never loads.
 */
function show(source: string, error: unknown): void {
  try {
    const detail = error instanceof Error
      ? `${error.message}\n${error.stack ?? ''}`
      : String(error)
    let node = document.getElementById('boot-error-overlay')
    if (!node) {
      node = document.createElement('pre')
      node.id = 'boot-error-overlay'
      node.setAttribute(
        'style',
        'position:fixed;inset:0;z-index:2147483647;margin:0;padding:16px;overflow:auto;' +
          'background:#fff;color:#9b111e;font:12px/1.5 monospace;white-space:pre-wrap;word-break:break-word',
      )
      document.body.appendChild(node)
    }
    const previous = node.textContent ?? ''
    node.textContent = previous ? `${previous}\n\n${source}: ${detail}` : `${source}: ${detail}`
  } catch {
    // Diagnostics must never make the boot failure worse.
  }
}

window.addEventListener('error', (event) => show('error', event.error ?? event.message))
window.addEventListener('unhandledrejection', (event) => show('unhandledrejection', event.reason))
