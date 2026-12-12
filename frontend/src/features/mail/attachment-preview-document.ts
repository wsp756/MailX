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
  .mailx-mermaid { display: block; max-width: 100%; height: auto; margin: 1em 0; }
`

/**
 * Spreadsheet previews mimic a real worksheet: column letters across the top,
 * row numbers down the left, cell borders, and a tab strip pinned to the bottom.
 * Sheet switching is pure CSS (radio + label) because the sandbox disables scripts.
 */
const SPREADSHEET_STYLE = `
  body { padding: 0; background: #fff; }
  .workbook { display: flex; flex-direction: column; height: 100vh; }
  .sheet-state { position: absolute; width: 1px; height: 1px; opacity: 0; pointer-events: none; }
  .sheet-scroll { flex: 1; min-height: 0; overflow: auto; }
  .sheet-page { display: none; }
  .sheet-scroll table { display: table; width: max-content; min-width: 100%; margin: 0; border-collapse: separate; border-spacing: 0; font-size: 12px; table-layout: auto; }
  .sheet-scroll th, .sheet-scroll td { min-width: 68px; max-width: 420px; height: 22px; padding: 3px 7px; border-right: 1px solid #d6d6d6; border-bottom: 1px solid #d6d6d6; text-align: left; vertical-align: middle; line-height: 1.4; white-space: pre-wrap; overflow-wrap: anywhere; background: #fff; }
  .sheet-scroll thead th { position: sticky; top: 0; z-index: 2; height: 20px; padding: 2px 6px; background: #f2f2f2; color: #555; text-align: center; font-weight: 400; }
  .sheet-scroll tbody th { position: sticky; left: 0; z-index: 1; min-width: 40px; width: 40px; padding: 2px 6px; background: #f2f2f2; color: #888; text-align: center; font-weight: 400; }
  .sheet-scroll thead th.corner { position: sticky; left: 0; z-index: 3; min-width: 40px; width: 40px; }
  .sheet-tabs { position: sticky; bottom: 0; z-index: 4; display: flex; flex: none; align-items: center; gap: 0; height: 32px; padding: 0 8px; border-top: 1px solid #d0d7de; background: #f6f8fa; overflow-x: auto; }
  .sheet-tab { flex: none; padding: 5px 14px; margin-top: 4px; border: 1px solid #d0d7de; border-bottom: 0; border-radius: 4px 4px 0 0; color: #444; cursor: pointer; font-size: 12px; white-space: nowrap; user-select: none; }
  .sheet-tab:hover { background: #eef1f4; }
  .sheet-tab-active { background: #fff; color: #1f6feb; font-weight: 600; box-shadow: inset 0 2px 0 #1f6feb; }
`

function escapeHtml(value: string): string {
  return value
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
}

/**
 * Workbook links need the host to hand the URL to the system browser. A
 * script-disabled sandbox iframe cannot call the host directly, so spreadsheet
 * documents carry this fixed bridge: it only forwards clicks on anchors that
 * our own renderer marked with `data-mailx-link`, and never reads cell text.
 * The host validates the URL with the same allow-list before opening it.
 */
export const WORKBOOK_LINK_BRIDGE_SCRIPT = `(function(){var d=document,p=window.parent;if(!p||typeof p.postMessage!=='function')return;function open(a){if(!a)return;var href=a.getAttribute('data-mailx-link');if(!href)return;p.postMessage({type:'mailx:workbook-link',href:href},'*');}d.addEventListener('click',function(e){var t=e.target;while(t&&t.nodeType!==1)t=t.parentNode;var a=t&&typeof t.closest==='function'?t.closest('a[data-mailx-link]'):null;if(a)e.preventDefault();open(a);},false);d.addEventListener('keydown',function(e){if(e.key!=='Enter'&&e.key!==' ')return;var t=e.target;while(t&&t.nodeType!==1)t=t.parentNode;var a=t&&typeof t.closest==='function'?t.closest('a[data-mailx-link]'):null;if(!a)return;e.preventDefault();open(a);},false);})();`

/**
 * A workbook link is allowed to reach the system browser, so only ordinary web
 * and mail addresses pass. Script/data schemes, credentials and control
 * characters are rejected before the value ever reaches an `href` attribute.
 */
function safeWorkbookHref(value: unknown): string | null {
  if (typeof value !== 'string' || value.length > 2048) return null
  if (value !== value.trim() || /[\r\n]/.test(value)) return null
  try {
    const url = new URL(value)
    if (url.username || url.password) return null
    if (url.protocol === 'mailto:') return url.toString()
    if (url.protocol !== 'http:' && url.protocol !== 'https:') return null
    if (!url.hostname) return null
    return url.toString()
  } catch {
    return null
  }
}

function wrapDocument(body: string, extraStyle = ''): string {
  return `<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><style>${DOCUMENT_STYLE}${extraStyle}</style></head><body>${body}</body></html>`
}

export type PreparedDocument = {
  /** HTML string for the sandbox iframe `srcDoc`. */
  html?: string
  /** Raw bytes for binary formats (PDF) that the browser renders itself. */
  bytes?: ArrayBuffer
  /** Whether the browser-native renderer is used instead of an HTML doc. */
  native: boolean
  /** Spreadsheet docs carry a fixed link bridge that needs `allow-scripts`. */
  linkBridge?: boolean
}

function bytesToText(bytes: ArrayBuffer): string {
  // All supported text formats are UTF-8 (or ASCII-compatible). Replace
  // malformed sequences instead of throwing, matching mail clients.
  return new TextDecoder('utf-8', { fatal: false }).decode(bytes)
}

const MERMAID_FENCE = /```mermaid[ \t]*\r?\n([\s\S]*?)```/gi

/**
 * Mermaid diagrams are rendered to a static SVG data image, never mounted as
 * live SVG markup. The preview iframe is already script-disabled; this keeps
 * the generated diagram inert even if the renderer ever emits active content.
 */
async function renderMarkdown(bytes: ArrayBuffer): Promise<string> {
  const { marked } = await import('marked')
  const diagrams: string[] = []
  const source = bytesToText(bytes).replace(MERMAID_FENCE, (_match, code: string) => {
    const index = diagrams.length
    diagrams.push(code.trim())
    return `<!--mailx-mermaid-${index}-->`
  })
  let rendered = await marked.parse(source, { async: true })
  if (diagrams.length > 0) {
    const { default: mermaid } = await import('mermaid')
    mermaid.initialize({ startOnLoad: false, securityLevel: 'strict' })
    for (const [index, code] of diagrams.entries()) {
      let replacement: string
      try {
        const { svg } = await mermaid.render(`mailx-mermaid-${index}`, code)
        const src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`
        replacement = `<img class="mailx-mermaid" alt="Mermaid diagram" src="${src}">`
      } catch {
        replacement = `<pre><code>${escapeHtml(code)}</code></pre>`
      }
      rendered = rendered.replace(`<!--mailx-mermaid-${index}-->`, replacement)
    }
  }
  return wrapDocument(rendered)
}

/** Converts a zero-based column index to spreadsheet letters (0 -> A, 26 -> AA). */
function columnLabel(index: number): string {
  let label = ''
  let rest = index
  do {
    label = String.fromCharCode(65 + (rest % 26)) + label
    rest = Math.floor(rest / 26) - 1
  } while (rest >= 0)
  return label
}

/** Reads a SheetJS color object (`{ rgb }`) and returns a safe `#rrggbb` value. */
function cssColor(value: unknown): string | null {
  if (!value || typeof value !== 'object') return null
  const rgb = (value as Record<string, unknown>).rgb
  return typeof rgb === 'string' && /^[0-9a-fA-F]{6,8}$/.test(rgb) ? `#${rgb.slice(-6)}` : null
}

/**
 * Best-effort inline fill/font style from a SheetJS cell, confined to safe CSS
 * values. BIFF `.xls` parsers expose `s.fgColor` directly while OOXML readers
 * use `s.fill.fgColor`, so both shapes are handled.
 */
export function spreadsheetCellStyle(cell: { s?: unknown } | undefined): string {
  const style = cell?.s
  if (!style || typeof style !== 'object') return ''
  const record = style as Record<string, unknown>
  const rules: string[] = []
  const fill = record.fill && typeof record.fill === 'object'
    ? (record.fill as Record<string, unknown>)
    : record
  const background = cssColor(fill.fgColor) ?? cssColor(fill.bgColor)
  if (background) rules.push(`background:${background}`)

  const font = record.font && typeof record.font === 'object'
    ? (record.font as Record<string, unknown>)
    : record
  if (font.bold === true) rules.push('font-weight:700')
  const color = (font as Record<string, unknown>).color
  const foreground = cssColor(color)
  if (foreground) rules.push(`color:${foreground}`)
  return rules.length ? ` style="${rules.join(';')}"` : ''
}

function spreadsheetTable(XLSX: typeof import('xlsx'), sheet: import('xlsx').WorkSheet): string {
  const range = sheet['!ref'] ? XLSX.utils.decode_range(sheet['!ref']) : { s: { r: 0, c: 0 }, e: { r: 0, c: 0 } }
  const rowCount = range.e.r - range.s.r + 1
  const colCount = range.e.c - range.s.c + 1
  const header = ['<thead><tr><th class="corner"></th>']
  for (let col = 0; col < colCount; col += 1) {
    header.push(`<th>${columnLabel(range.s.c + col)}</th>`)
  }
  header.push('</tr></thead>')
  const body: string[] = ['<tbody>']
  for (let row = 0; row < rowCount; row += 1) {
    body.push('<tr>')
    body.push(`<th>${range.s.r + row + 1}</th>`)
    for (let col = 0; col < colCount; col += 1) {
      const address = XLSX.utils.encode_cell({ r: range.s.r + row, c: range.s.c + col })
      const cell = sheet[address]
      const raw = cell?.w ?? (cell?.v === undefined || cell?.v === null ? '' : String(cell.v))
      const href = safeWorkbookHref(cell?.l?.Target)
      const content = escapeHtml(raw)
      // A hyperlink cell has no real `href`: the fixed bridge turns the click
      // into a host message. Keeping an `href` would let the browser navigate
      // (and show WebView2's blocked-content page) if the bridge ever fails.
      body.push(href
        ? `<td${spreadsheetCellStyle(cell)}><a role="button" tabindex="0" data-mailx-link="${escapeHtml(href)}" style="color:#2563eb;cursor:pointer">${content}</a></td>`
        : `<td${spreadsheetCellStyle(cell)}>${content}</td>`)
    }
    body.push('</tr>')
  }
  body.push('</tbody>')
  return `<table>${header.join('')}${body.join('')}</table>`
}

async function renderSpreadsheet(bytes: ArrayBuffer): Promise<string> {
  const XLSX = await import('xlsx')
  // cellStyles lets SheetJS keep fills/fonts where the file format exposes them.
  // Keep the default sparse sheet so `sheet[address]` lookups resolve each cell.
  const workbook = XLSX.read(bytes, { type: 'array', cellStyles: true })
  const names = workbook.SheetNames.filter((name) => Boolean(workbook.Sheets[name]))
  const states: string[] = []
  const pages: string[] = []
  const tabs: string[] = []
  const rules: string[] = []
  names.forEach((name, index) => {
    const id = `mailx-sheet-${index}`
    states.push(`<input class="sheet-state" type="radio" name="mailx-sheet" id="${id}"${index === 0 ? ' checked' : ''}>`)
    pages.push(`<div class="sheet-page" data-sheet="${index}">${spreadsheetTable(XLSX, workbook.Sheets[name]!)}</div>`)
    tabs.push(`<label class="sheet-tab" for="${id}">${escapeHtml(name)}</label>`)
    rules.push(
      `#${id}:checked ~ .sheet-scroll .sheet-page[data-sheet="${index}"] { display: block; }`,
      `#${id}:checked ~ .sheet-tabs label[for="${id}"] { background:#fff; color:#1f6feb; font-weight:600; box-shadow:inset 0 2px 0 #1f6feb; }`,
    )
  })
  const workbookHtml = names.length
    ? `<div class="workbook">${states.join('')}<div class="sheet-scroll">${pages.join('')}</div><nav class="sheet-tabs">${tabs.join('')}</nav></div>`
    : '<p>&nbsp;</p>'
  return wrapDocument(workbookHtml, `${SPREADSHEET_STYLE}${rules.join('\n')}`)
}

/** Returns the spreadsheet document with its fixed, host-only link bridge. */
async function renderSpreadsheetDocument(bytes: ArrayBuffer): Promise<PreparedDocument> {
  const html = await renderSpreadsheet(bytes)
  // The bridge is fixed text we author, not attachment data, so it is safe to
  // enable scripts for this one generated document. Only the host receives the
  // message, and the host re-validates the URL against the allow-list.
  const withBridge = html.replace('</head>', `<script>${WORKBOOK_LINK_BRIDGE_SCRIPT}</script></head>`)
  return { html: withBridge, native: false, linkBridge: true }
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
      return renderSpreadsheetDocument(bytes)
    case 'text':
      return { html: wrapDocument(`<pre>${escapeHtml(bytesToText(bytes))}</pre>`), native: false }
  }
}
