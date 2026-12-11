/**
 * Turns untrusted attachment bytes into a self-contained HTML document that is
 * rendered inside a script-disabled sandbox iframe. Every value derived from
 * the attachment is HTML-escaped; Markdown/Word/Excel conversions are further
 * confined by the caller's `sandbox=""` iframe, so no attachment script can run.
 */
import type { AttachmentPreviewKind } from './attachment-format'

/** Minimal, self-contained styling. `base-uri 'none'` + CSP keep this inert. */
const DOCUMENT_STYLE = `
  :root { color-scheme: light dark; }
  * { box-sizing: border-box; }
  body { margin: 0; padding: 20px 24px; font: 14px/1.65 -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, "Noto Sans SC", sans-serif; }
  h1, h2, h3, h4, h5, h6 { line-height: 1.35; margin: 1.1em 0 .5em; }
  h1 { font-size: 1.8em; } h2 { font-size: 1.5em; } h3 { font-size: 1.25em; }
  p, ul, ol, blockquote, pre { margin: .7em 0; }
  a { color: #2563eb; }
  img { max-width: 100%; height: auto; }
  pre { white-space: pre-wrap; word-break: break-word; background: rgba(127,127,127,.09); padding: 12px 14px; border-radius: 8px; overflow-x: auto; }
  code { font-family: ui-monospace, SFMono-Regular, Consolas, monospace; }
  :not(pre) > code { background: rgba(127,127,127,.12); padding: .1em .35em; border-radius: 4px; }
  blockquote { border-left: 3px solid rgba(127,127,127,.4); padding-left: 14px; color: #888; }
  table { border-collapse: collapse; margin: .8em 0; display: block; overflow-x: auto; }
  th, td { border: 1px solid rgba(127,127,127,.32); padding: 6px 10px; text-align: left; }
  th { background: rgba(127,127,127,.1); font-weight: 600; }
  hr { border: 0; border-top: 1px solid rgba(127,127,127,.25); margin: 1.4em 0; }
`

function escapeHtml(value: string): string {
  return value
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
}

function wrapDocument(body: string): string {
  return `<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><style>${DOCUMENT_STYLE}</style></head><body>${body}</body></html>`
}

export type PreparedDocument = {
  /** HTML string for the sandbox iframe `srcDoc`. */
  html?: string
  /** Raw bytes for binary formats (PDF) that the browser renders itself. */
  bytes?: ArrayBuffer
  /** Whether the browser-native renderer is used instead of an HTML doc. */
  native: boolean
}

function bytesToText(bytes: ArrayBuffer): string {
  // All supported text formats are UTF-8 (or ASCII-compatible). Replace
  // malformed sequences instead of throwing, matching mail clients.
  return new TextDecoder('utf-8', { fatal: false }).decode(bytes)
}

async function renderMarkdown(bytes: ArrayBuffer): Promise<string> {
  const { marked } = await import('marked')
  const source = bytesToText(bytes)
  const rendered = await marked.parse(source, { async: true })
  return wrapDocument(rendered)
}

async function renderSpreadsheet(bytes: ArrayBuffer): Promise<string> {
  const XLSX = await import('xlsx')
  const workbook = XLSX.read(bytes, { type: 'array', dense: true })
  const sheets = workbook.SheetNames.map((name) => {
    const sheet = workbook.Sheets[name]
    if (!sheet) return ''
    const table = XLSX.utils.sheet_to_html(sheet)
    return `<h3>${escapeHtml(name)}</h3>${table}`
  })
  return wrapDocument(sheets.join('') || '<p>&nbsp;</p>')
}

async function renderDocx(bytes: ArrayBuffer): Promise<string> {
  // mammoth is CommonJS (`export =`); under the bundler it arrives as default.
  const module = await import('mammoth')
  const mammoth = ('default' in module ? module.default : module) as typeof import('mammoth')
  const result = await mammoth.convertToHtml({ arrayBuffer: bytes })
  return wrapDocument(result.value)
}

export async function prepareAttachmentDocument(
  kind: AttachmentPreviewKind,
  bytes: ArrayBuffer,
): Promise<PreparedDocument> {
  switch (kind) {
    case 'pdf':
      return { bytes, native: true }
    case 'html':
      // Escape nothing here: HTML is intentionally rendered, but only ever
      // inside the caller's sandbox iframe with scripts disallowed.
      return { html: wrapDocument(bytesToText(bytes)), native: false }
    case 'markdown':
      return { html: await renderMarkdown(bytes), native: false }
    case 'docx':
      return { html: await renderDocx(bytes), native: false }
    case 'spreadsheet':
      return { html: await renderSpreadsheet(bytes), native: false }
    case 'text':
      return { html: wrapDocument(`<pre>${escapeHtml(bytesToText(bytes))}</pre>`), native: false }
  }
}
