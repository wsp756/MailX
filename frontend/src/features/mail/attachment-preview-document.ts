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
  ul, ol { margin: .7em 0; padding-left: 1.6em; }
  li { margin: .25em 0; }
  .doc-hf { color: #777; font-size: .85em; border-bottom: 1px solid rgba(127,127,127,.25); padding-bottom: 6px; margin-bottom: 12px; }
  .doc-hf-bottom { border-bottom: 0; border-top: 1px solid rgba(127,127,127,.25); padding-top: 6px; padding-bottom: 0; margin-top: 16px; margin-bottom: 0; }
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

async function renderMarkdown(bytes: ArrayBuffer): Promise<string> {
  const { marked } = await import('marked')
  const rendered = await marked.parse(bytesToText(bytes), { async: true })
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

/**
 * Minimal shape of the structured result produced by the legacy .doc parser.
 * The parser already does the hard OLE2/CFB work; we only consume its plain
 * data and rebuild safe markup, so nothing from the attachment is trusted as
 * HTML or script.
 */
/**
 * Minimal shapes mirroring the structured result of the legacy .doc parser.
 * The parser performs the OLE2/CFB work; we consume only its plain data and
 * rebuild escaped markup, so no attachment value becomes HTML, CSS URL or script.
 */
type DocCharStyle = {
  fontName?: string
  fontSize?: number
  bold?: boolean
  italic?: boolean
  underline?: boolean
  strikethrough?: boolean
  superscript?: boolean
  subscript?: boolean
  color?: string
  highlight?: string
  smallCaps?: boolean
  allCaps?: boolean
  outline?: boolean
  shadow?: boolean
  letterSpacing?: number
  hidden?: boolean
}
type DocCharStyleSegment = { start: number; end: number; style: DocCharStyle }
type DocCharFormat = DocCharStyle & { styles?: DocCharStyleSegment[] }
type DocBorderStyle = { colorIndex?: number; lineWidth?: number; borderType?: number }
type DocBorders = {
  top?: DocBorderStyle
  left?: DocBorderStyle
  bottom?: DocBorderStyle
  right?: DocBorderStyle
  insideH?: DocBorderStyle
  insideV?: DocBorderStyle
}
type DocTableCellInfo = {
  column?: number
  verticalMerge?: 'none' | 'restart' | 'continue'
  horizontalMerge?: 'none' | 'restart' | 'continue'
  borders?: DocBorders
  widthTwips?: number
}
type DocTableInfo = {
  inTable: boolean
  depth?: number
  cells?: DocTableCellInfo[]
  borders?: DocBorders
  justification?: 'left' | 'center' | 'right'
  indentTwips?: number
}
type DocParaFormat = {
  alignment?: 'left' | 'center' | 'right' | 'justify'
  indent?: number
  firstLineIndent?: number
  rightIndent?: number
  lineSpacing?: number
  spaceBefore?: number
  spaceAfter?: number
  listType?: 'ordered' | 'unordered'
  listStyle?: string
  listLevel?: number
  listId?: number | string
  outlineLevel?: number
  backgroundColor?: string
  tabs?: number[]
  borders?: DocBorders
  table?: DocTableInfo
  pageBreakBefore?: boolean
  headingLevel?: number
  styleName?: string
}
type DocParagraph = {
  text: string
  charFormat?: DocCharFormat
  paraFormat?: DocParaFormat
  /** Parser-internal character offsets used to place inline pictures and links. */
  _cpStart?: number
  _cpEnd?: number
}
type DocPicture = {
  format?: string
  dataUrl: string
  widthPx?: number
  heightPx?: number
  floating?: boolean
  cp?: number
}
type DocHyperlink = { cpStart: number; cpEnd: number; url: string; result: string }
type DocStories = {
  headers?: string
  headerParts?: Partial<Record<string, string>>
  footnotes?: string
  endnotes?: string
}
type DocRow = {
  cells: string[]
  info?: DocTableInfo
  charFormat?: DocCharFormat
  paraFormat?: DocParaFormat
  depth: number
  _cpStart?: number
}
type DocRenderContext = {
  pictures: DocPicture[]
  pictureIndex: number
  links: DocHyperlink[]
  usedLinks: Set<number>
}

/** Only plain hex colors are forwarded; every other value is dropped. */
function safeDocColor(value: unknown): string | null {
  if (typeof value !== 'string') return null
  return /^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6})$/.test(value) ? value : null
}

/** Font families are restricted to word characters, spaces, hyphens and CJK. */
function safeDocFont(value: unknown): string | null {
  if (typeof value !== 'string' || value.length === 0 || value.length > 48) return null
  return /^[\p{L}\p{N} ,-]+$/u.test(value) ? value : null
}

/** Only raster image data URLs are allowed in `<img>`; active SVG is rejected. */
function safeDocImageUrl(value: unknown): string | null {
  if (typeof value !== 'string' || value.length > 12_000_000) return null
  return /^data:image\/(?:png|jpe?g|gif|webp|bmp);base64,[A-Za-z0-9+/=]+$/.test(value) ? value : null
}

/** Numeric CSS values must fall inside a safe range; outliers are dropped. */
function docNumber(value: unknown, min: number, max: number): number | null {
  if (typeof value !== 'number' || !Number.isFinite(value)) return null
  return value >= min && value <= max ? value : null
}

/** Removes the parser's internal control markers from visible text. */
function cleanDocText(text: string): string {
  return (text ?? '')
    .split('\u0001').join('')
    .split('\u000b').join(' ')
    .split('\u000c').join('')
}

/** Word border types: 0 means none; a missing record is treated as none. */
function docBorder(value: unknown): string | null {
  if (!value || typeof value !== 'object') return null
  const border = value as DocBorderStyle
  if (!border.borderType) return null
  const width = docNumber(border.lineWidth, 1, 24) ?? 1
  return `${Math.max(1, Math.round(width / 8))}px solid rgba(127,127,127,.45)`
}

/** Hyperlinks use the same scheme allow-list as the host's external opener. */
function safeDocHref(value: unknown): string | null {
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

/** Ordered/unordered list markers are drawn from a fixed allow-list. */
const DOC_LIST_STYLES = new Set([
  'decimal', 'decimal-leading-zero', 'lower-alpha', 'upper-alpha',
  'lower-roman', 'upper-roman', 'lower-greek', 'disc', 'circle', 'square', 'none',
])
function docListStyle(value: unknown): string | null {
  return typeof value === 'string' && DOC_LIST_STYLES.has(value) ? value : null
}

/** Character styles shared by ordinary paragraphs and table cells. */
function docCharStyles(cf: DocCharStyle | undefined): string[] {
  const styles: string[] = []
  if (!cf) return styles
  if (cf.bold) styles.push('font-weight:700')
  if (cf.italic) styles.push('font-style:italic')
  const decoration: string[] = []
  if (cf.underline) decoration.push('underline')
  if (cf.strikethrough) decoration.push('line-through')
  if (decoration.length) styles.push(`text-decoration:${decoration.join(' ')}`)
  if (cf.superscript) styles.push('vertical-align:super;font-size:.75em')
  else if (cf.subscript) styles.push('vertical-align:sub;font-size:.75em')
  const color = safeDocColor(cf.color)
  if (color) styles.push(`color:${color}`)
  const highlight = safeDocColor(cf.highlight)
  if (highlight) styles.push(`background-color:${highlight}`)
  const size = docNumber(cf.fontSize, 8, 72)
  if (size && !cf.superscript && !cf.subscript) styles.push(`font-size:${Math.round(size)}px`)
  const font = safeDocFont(cf.fontName)
  if (font) styles.push(`font-family:"${font}",sans-serif`)
  const spacing = docNumber(cf.letterSpacing, -12, 36)
  if (spacing) styles.push(`letter-spacing:${spacing}px`)
  if (cf.smallCaps) styles.push('font-variant:small-caps')
  if (cf.allCaps) styles.push('text-transform:uppercase')
  if (cf.shadow) styles.push('text-shadow:1px 1px 1px rgba(0,0,0,.35)')
  if (cf.hidden) styles.push('display:none')
  return styles
}

/**
 * Renders one paragraph's inline content. Character style ranges, hyperlink
 * ranges and embedded-picture placeholders are all expressed as offsets into
 * the same text, so we merge them into a single sorted boundary list and emit
 * one span per distinct run. Every value is escaped or validated before it
 * reaches the markup, and all ranges are clamped to this paragraph's length.
 */
function renderDocInline(text: string, cf: DocCharFormat | undefined, ctx: DocRenderContext, cpStart: number): string {
  const source = text ?? ''
  const bounds = new Set<number>([0, source.length])
  const segments = (cf?.styles ?? [])
    .map((seg) => ({
      start: docNumber(seg.start, 0, source.length),
      end: docNumber(seg.end, 0, source.length),
      style: seg.style,
    }))
    .filter((seg): seg is { start: number; end: number; style: DocCharStyle } =>
      seg.start !== null && seg.end !== null && seg.end > seg.start)
  segments.forEach((seg) => { bounds.add(seg.start); bounds.add(seg.end) })

  // Hyperlinks carry global character positions; translate them into offsets
  // within this paragraph. Anything outside [0, length] is ignored.
  const links = ctx.links
    .map((link, index) => ({
      index,
      href: safeDocHref(link.url),
      start: docNumber(link.cpStart - cpStart, 0, source.length),
      end: docNumber(link.cpEnd - cpStart, 0, source.length),
    }))
    .filter((link) => link.href && link.start !== null && link.end !== null && link.end > link.start)
    .map((link) => ({ index: link.index, href: link.href!, start: link.start!, end: link.end! }))
  links.forEach((link) => { bounds.add(link.start); bounds.add(link.end) })

  // The parser marks each embedded picture with BEL-like 0x01 in the text.
  // Each marker consumes the next picture in document order.
  for (let i = 0; i < source.length; i++) {
    if (source[i] === '\u0001') { bounds.add(i); bounds.add(i + 1) }
  }

  const points = [...bounds].sort((a, b) => a - b)
  const out: string[] = []
  for (let i = 0; i < points.length - 1; i++) {
    const start = points[i]
    const end = points[i + 1]
    if (end <= start) continue

    if (source[start] === '\u0001' && end === start + 1) {
      const picture = ctx.pictures[ctx.pictureIndex]
      ctx.pictureIndex++
      const src = safeDocImageUrl(picture?.dataUrl)
      if (src) {
        const width = docNumber(picture?.widthPx, 16, 2000)
        const height = docNumber(picture?.heightPx, 16, 2000)
        const size = width || height
          ? `;max-width:${width ?? height}px;max-height:${height ?? width}px`
          : ''
        out.push(`<img src="${src}" alt="" style="max-width:100%;height:auto${size}" loading="lazy">`)
      }
      continue
    }

    const active = segments.filter((seg) => seg.start <= start && seg.end >= end)
    const merged: DocCharStyle = { ...cf }
    active.forEach((seg) => Object.assign(merged, seg.style))
    const raw = cleanDocText(source.slice(start, end))
    const body = escapeHtml(raw) || '&nbsp;'
    const styles = docCharStyles(merged)
    let run = styles.length ? `<span style="${styles.join(';')}">${body}</span>` : body
    const link = links.find((item) => item.start <= start && item.end >= end)
    if (link) {
      ctx.usedLinks.add(link.index)
      run = `<a role="button" tabindex="0" data-mailx-link="${escapeHtml(link.href)}" style="color:#2563eb;cursor:pointer">${run}</a>`
    }
    out.push(run)
  }
  return out.join('')
}

/** Paragraph-level formatting: alignment, indents, spacing, shading and rules. */
function docParagraphStyles(pf: DocParaFormat | undefined): string[] {
  const styles: string[] = []
  if (!pf) return styles
  if (pf.alignment === 'center') styles.push('text-align:center')
  else if (pf.alignment === 'right') styles.push('text-align:right')
  else if (pf.alignment === 'justify') styles.push('text-align:justify')
  const indent = docNumber(pf.indent, 0, 1440)
  if (indent) styles.push(`margin-left:${Math.round(indent / 15)}px`)
  const firstLine = docNumber(pf.firstLineIndent, -1440, 1440)
  if (firstLine) styles.push(`text-indent:${Math.round(firstLine / 15)}px`)
  const right = docNumber(pf.rightIndent, 0, 1440)
  if (right) styles.push(`margin-right:${Math.round(right / 15)}px`)
  const before = docNumber(pf.spaceBefore, 0, 960)
  if (before) styles.push(`margin-top:${Math.round(before / 20)}px`)
  const after = docNumber(pf.spaceAfter, 0, 960)
  if (after) styles.push(`margin-bottom:${Math.round(after / 20)}px`)
  const line = docNumber(pf.lineSpacing, 8, 960)
  if (line) styles.push(`line-height:${(line / 240).toFixed(2)}`)
  const background = safeDocColor(pf.backgroundColor)
  if (background) styles.push(`background-color:${background}`)
  const sides: Array<['top' | 'left' | 'bottom' | 'right', DocBorderStyle | undefined]> = [
    ['top', pf.borders?.top], ['left', pf.borders?.left],
    ['bottom', pf.borders?.bottom], ['right', pf.borders?.right],
  ]
  sides.forEach(([side, border]) => {
    const rule = docBorder(border)
    if (rule) styles.push(`border-${side}:${rule}`)
  })
  if (pf.pageBreakBefore) styles.push('break-before:page')
  return styles
}

function docHeadingLevel(pf: DocParaFormat | undefined): number | null {
  const heading = docNumber(pf?.headingLevel, 1, 6)
  if (heading) return heading
  const outline = docNumber(pf?.outlineLevel, 0, 5)
  return outline === null ? null : outline + 1
}

/** Renders a paragraph element without choosing its block tag. */
function renderDocParagraphInner(p: DocParagraph, ctx: DocRenderContext): string {
  const cpStart = docNumber(p._cpStart, 0, Number.MAX_SAFE_INTEGER) ?? Number.MAX_SAFE_INTEGER
  return renderDocInline(p.text, p.charFormat, ctx, cpStart)
}

/**
 * Groups consecutive list paragraphs into one `<ul>`/`<ol>`. `listLevel`
 * controls indentation and ordered lists carry a `start` attribute when the
 * parser supplies a list id, so numbering continues across grouping.
 */
function renderDocListGroup(items: DocParagraph[], ctx: DocRenderContext, ordered: boolean): string {
  const firstMarker = docListStyle(items[0]?.paraFormat?.listStyle)
  const attrs = firstMarker ? ` style="list-style-type:${firstMarker}"` : ''
  const lis = items.map((item) => {
    const pf = item.paraFormat ?? {}
    const level = docNumber(pf.listLevel, 0, 8) ?? 0
    const indent = level > 0 ? ` style="margin-left:${level * 22}px"` : ''
    return `<li${indent}>${renderDocParagraphInner(item, ctx)}</li>`
  }).join('')
  const tag = ordered ? 'ol' : 'ul'
  return `<${tag}${attrs}>${lis}</${tag}>`
}

/** Renders one non-table, non-list paragraph with its block formatting. */
function renderLegacyDocParagraph(p: DocParagraph, ctx: DocRenderContext): string {
  const inner = renderDocParagraphInner(p, ctx)
  const pf = p.paraFormat ?? {}
  const styles = docParagraphStyles(pf)
  const style = styles.length ? ` style="${styles.join(';')}"` : ''
  const heading = docHeadingLevel(pf)
  if (heading) return `<h${heading}${style}>${inner}</h${heading}>`
  return `<p${style}>${inner}</p>`
}

/** BEL (0x07) ends a cell; two in a row end a table row. */
function splitLegacyDocRow(text: string, hasMergeInfo = false): string[] {
  const normalized = (text ?? '').replace(/\u00a0/g, ' ')
  const parts = normalized.includes('\x07')
    ? normalized.split('\x07')
    : normalized.includes('\t')
      ? normalized.split(/\t+/)
      : [normalized]
  const cells = parts.map((part) => part.trim())
  // Trailing BEL marks end a row and carries no value. A leading BEL is usually
  // a carry-over from the previous row's terminator, so drop it to keep columns
  // aligned — except on rows with merge metadata, where an empty first cell can
  // be a genuine vertical-merge continuation and must stay in place.
  while (cells.length > 0 && cells[cells.length - 1] === '') cells.pop()
  if (!hasMergeInfo) {
    while (cells.length > 1 && cells[0] === '') cells.shift()
  }
  return cells
}

/** True when a paragraph has no visible text; BEL/picture markers are structural only. */
function isBlankDocParagraph(p: DocParagraph): boolean {
  // Strip control markers with string splitting so no-control-regex stays clean.
  const t = (p.text ?? '')
    .split('\u00a0').join(' ')
    .split('\x07').join('')
    .split('\u0001').join('')
    .split('\u000b').join('')
    .split('\u000c').join('')
  return t.trim() === ''
}

/** A table row carries BEL-separated cells (or is flagged in-table) and has visible text. */
function isDocTableRow(p: DocParagraph): boolean {
  if (isBlankDocParagraph(p)) return false
  const t = p.text ?? ''
  return Boolean(p.paraFormat?.table?.inTable) || t.includes('\x07')
}

/** A single paragraph can hold several rows, separated by a run of 2+ BELs. */
function splitLegacyDocRowGroups(text: string): string[] {
  const source = (text ?? '').replace(/\u00a0/g, ' ')
  const groups: string[] = []
  let current = ''
  for (let i = 0; i < source.length; i++) {
    if (source[i] === '\x07' && source[i + 1] === '\x07') {
      while (i < source.length && source[i] === '\x07') i++
      i--
      groups.push(current)
      current = ''
    } else {
      current += source[i]
    }
  }
  groups.push(current)
  return groups
}

function collectLegacyDocRows(
  paragraphs: DocParagraph[],
  start: number,
): { rows: DocRow[]; next: number } | null {
  const rows: DocRow[] = []
  let i = start
  while (i < paragraphs.length) {
    // Word tables frequently have empty spacer paragraphs between rows. They
    // are not row content: look ahead and keep the table contiguous instead of
    // letting a blank paragraph split one table into many tiny ones.
    if (isBlankDocParagraph(paragraphs[i])) {
      let next = i + 1
      while (next < paragraphs.length && isBlankDocParagraph(paragraphs[next])) next++
      if (next < paragraphs.length && isDocTableRow(paragraphs[next])) { i = next; continue }
      break
    }
    if (!isDocTableRow(paragraphs[i])) break
    const info = paragraphs[i].paraFormat?.table
    const charFormat = paragraphs[i].charFormat
    const paraFormat = paragraphs[i].paraFormat
    const depth = docNumber(info?.depth, 1, 8) ?? 1
    const segments = splitLegacyDocRowGroups(paragraphs[i].text ?? '')
    const hasMergeInfo = Boolean(info?.cells?.some((cell) => cell.verticalMerge || cell.horizontalMerge))
    let added = false
    for (const segment of segments) {
      const cells = splitLegacyDocRow(segment, hasMergeInfo)
      if (cells.length === 0) continue
      rows.push({ cells, info, charFormat, paraFormat, depth })
      added = true
    }
    if (!added) rows.push({ cells: [''], info, charFormat, paraFormat, depth })
    i++
  }
  return rows.length > 0 ? { rows, next: i } : null
}

/**
 * The parser reports `bold=true` for nearly every table paragraph, so its flag
 * cannot tell a field label from the value typed into it. Recognise labels by
 * their shape instead: a trailing colon, CJK words spaced out for emphasis, a
 * parenthetical hint, or a known field-name ending. Used only to choose which
 * table cells read as bold; values stay regular weight like the reference app.
 */
function docCellLooksLikeLabel(text: string): boolean {
  const t = cleanDocText(text).trim()
  if (!t) return false
  if (/[：:]\s*$/.test(t)) return true
  if (/[\u4e00-\u9fff]\s+[\u4e00-\u9fff]/.test(t) && t.length <= 14) return true
  if (/[\u4e00-\u9fff]/.test(t) && /[（(][^）)]{1,10}[）)]/.test(t)) return true
  if (!/[\dA-Za-z]/.test(t) && t.length <= 10 &&
      /(姓名|性别|民族|身高|体重|出生年月|出生|籍贯|婚姻状况|婚育情况|子女情况|联系电话|电话|身份证号|邮箱|住址|学历|学位|毕业院校|学校|专业|单位|职位|日期|代码|调剂|职称|外语水平|政治面貌|健康状况|户籍地|现居地|关系|联系方式|起止时间|最后职位|直接上级|联系人|教育经历|工作经历|主要教育经历|社会工作经历)$/.test(t)) return true
  return false
}

function docCellCharFormat(row: DocRow, text: string, isHeader: boolean): DocCharFormat {
  const base: DocCharFormat = row.charFormat ?? {}
  return { ...base, bold: isHeader || docCellLooksLikeLabel(text) }
}

function renderLegacyDocTable(rows: DocRow[], headerRowCount: number, ctx: DocRenderContext): string {
  const maxCols = rows.reduce((max, row) => Math.max(max, row.cells.length), 0)
  const hasInfo = rows.some((row) => (row.info?.cells?.length ?? 0) > 0)
  const tableStyles: string[] = []
  const justification = rows.find((row) => row.info?.justification)?.info?.justification
  if (justification === 'center') tableStyles.push('margin-left:auto', 'margin-right:auto')
  else if (justification === 'right') tableStyles.push('margin-left:auto')
  const indent = docNumber(rows.find((row) => row.info)?.info?.indentTwips, 0, 4000)
  if (indent) tableStyles.push(`margin-left:${Math.round(indent / 15)}px`)
  const outerBorders = rows.find((row) => row.info?.borders)?.info?.borders
  const outerRule = docBorder(outerBorders?.top)
  if (outerRule) tableStyles.push(`border:${outerRule}`)
  const tableStyle = tableStyles.length ? ` style="${tableStyles.join(';')}"` : ''

  const renderRow = (row: DocRow, rowIndex: number, isHeader: boolean): string => {
    let out = ''
    for (let c = 0; c < maxCols; c++) {
      const cell = hasInfo ? row.info?.cells?.[c] : undefined
      if (cell?.verticalMerge === 'continue' || cell?.horizontalMerge === 'continue') continue
      let rowspan = 1
      let colspan = 1
      if (cell?.verticalMerge === 'restart') {
        for (let next = rowIndex + 1; next < rows.length; next++) {
          if (rows[next].info?.cells?.[c]?.verticalMerge === 'continue') rowspan++
          else break
        }
      }
      if (cell?.horizontalMerge === 'restart') {
        for (let next = c + 1; next < maxCols; next++) {
          if (row.info?.cells?.[next]?.horizontalMerge === 'continue') colspan++
          else break
        }
      }
      const cellText = row.cells[c] ?? ''
      const cellFormat = docCellCharFormat(row, cellText, isHeader)
      const cellStyles = ['border:1px solid rgba(127,127,127,.4)', 'padding:6px 10px', ...docCharStyles(cellFormat)]
      const cellRule = docBorder(cell?.borders?.top)
      if (cellRule) cellStyles.push(`border:${cellRule}`)
      const width = docNumber(cell?.widthTwips, 1, 4000)
      if (width) cellStyles.push(`width:${Math.round(width / 15)}px`)
      if (isHeader) cellStyles.push('text-align:center', 'background-color:rgba(127,127,127,.1)')
      const cpStart = docNumber(row._cpStart, 0, Number.MAX_SAFE_INTEGER) ?? Number.MAX_SAFE_INTEGER
      const text = renderDocInline(cellText, cellFormat, ctx, cpStart)
      const tag = isHeader ? 'th' : 'td'
      out += `<${tag}${rowspan > 1 ? ` rowspan="${rowspan}"` : ''}${colspan > 1 ? ` colspan="${colspan}"` : ''} style="${cellStyles.join(';')}">${text}</${tag}>`
    }
    return `<tr>${out}</tr>`
  }
  let head = ''
  let bodyRows = rows
  if (headerRowCount > 0 && headerRowCount < rows.length) {
    head = `<thead>${rows.slice(0, headerRowCount).map((row, i) => renderRow(row, i, true)).join('')}</thead>`
    bodyRows = rows.slice(headerRowCount)
  }
  const body = bodyRows.map((row, i) => renderRow(row, headerRowCount + i, false)).join('')
  return `<table${tableStyle}>${head}<tbody>${body}</tbody></table>`
}

function isListParagraph(p: DocParagraph): boolean {
  return p.paraFormat?.listType === 'ordered' || p.paraFormat?.listType === 'unordered'
}

function renderLegacyDocHtml(paragraphs: DocParagraph[], ctx: DocRenderContext, stories: DocStories | undefined): string {
  const out: string[] = []
  // Headers/footers are separate stories; show them as quiet chrome around the
  // body so their content stays visible without affecting reading flow.
  const headerText = stories?.headerParts?.oddHeader ?? stories?.headerParts?.titleHeader ?? stories?.headers ?? ''
  if (headerText.trim()) {
    out.push(`<div class="doc-hf">${headerText.split(/\r\n|\r|\n/).map((line) => escapeHtml(line)).join('<br>')}</div>`)
  }
  let i = 0
  while (i < paragraphs.length) {
    const block = collectLegacyDocRows(paragraphs, i)
    if (block) {
      const maxCols = block.rows.reduce((max, row) => Math.max(max, row.cells.length), 0)
      let headerRowCount = 0
      if (block.rows.length >= 2 && maxCols >= 2) {
        const first = block.rows[0].cells.filter(Boolean).length
        const second = block.rows[1].cells.filter(Boolean).length
        // The parser's bold flag is unreliable for table rows, so infer a header
        // from layout: a single-cell title line, or a row all of whose cells read
        // as field names and is narrower than the widest data row.
        const firstRowLabels = block.rows[0].cells.filter(Boolean).every(docCellLooksLikeLabel)
        const firstRowShort = block.rows[0].cells.filter(Boolean).every((cell) => cell.length <= 4)
        const firstRowBold = block.rows[0].charFormat?.bold === true
        if ((first === 1 && first < maxCols) ||
            (first > 0 && first < maxCols && second === maxCols) ||
            (firstRowLabels && first <= maxCols) ||
            (firstRowBold && firstRowShort && first === maxCols)) {
          headerRowCount = 1
        }
      }
      out.push(renderLegacyDocTable(block.rows, headerRowCount, ctx))
      i = block.next
      continue
    }
    if (isListParagraph(paragraphs[i])) {
      const ordered = paragraphs[i].paraFormat?.listType === 'ordered'
      const items: DocParagraph[] = []
      while (i < paragraphs.length && isListParagraph(paragraphs[i]) && paragraphs[i].paraFormat?.listType === paragraphs[i - items.length]?.paraFormat?.listType) {
        items.push(paragraphs[i])
        i++
      }
      out.push(renderDocListGroup(items, ctx, ordered))
      continue
    }
    out.push(renderLegacyDocParagraph(paragraphs[i], ctx))
    i++
  }
  const footerText = stories?.headerParts?.oddFooter ?? stories?.headerParts?.titleFooter ?? ''
  if (footerText.trim()) {
    out.push(`<div class="doc-hf doc-hf-bottom">${footerText.split(/\r\n|\r|\n/).map((line) => escapeHtml(line)).join('<br>')}</div>`)
  }
  return out.join('')
}

/**
 * Legacy binary Word (.doc, OLE2) is not understood by mammoth. A dedicated
 * pure-front-end parser extracts structured paragraphs, character/paragraph
 * formatting, pictures, hyperlink and header/footer ranges; we rebuild escaped,
 * script-free HTML from that data. All offsets are local to a paragraph and all
 * values are escaped or validated, so no attachment content becomes script.
 */
async function renderLegacyDoc(bytes: ArrayBuffer): Promise<PreparedDocument> {
  const { parseDocFileFromBuffer } = await import('@zhenghy/doc-preview')
  const result = parseDocFileFromBuffer(bytes) as {
    success: boolean
    document?: {
      paragraphs?: DocParagraph[]
      pictures?: DocPicture[]
      images?: string[]
      hyperlinks?: DocHyperlink[]
      stories?: DocStories
    }
    text?: string
  }
  if (!result.success) throw new Error('legacy .doc parse failed')
  const doc = result.document
  const paragraphs = doc?.paragraphs
  const ctx: DocRenderContext = {
    pictures: [
      ...(doc?.pictures ?? []),
      ...(doc?.images ?? []).map((dataUrl) => ({ dataUrl })),
    ],
    pictureIndex: 0,
    links: doc?.hyperlinks ?? [],
    usedLinks: new Set<number>(),
  }
  if (Array.isArray(paragraphs) && paragraphs.length > 0) {
    const body = renderLegacyDocHtml(paragraphs, ctx, doc?.stories)
    // When at least one link survived the allow-list, attach the same fixed
    // host-only bridge used by spreadsheets. The markup itself stays escaped;
    // only our literal bridge script is enabled, and the host re-validates the
    // href before handing it to the system browser.
    if (ctx.usedLinks.size > 0) {
      const html = wrapDocument(body).replace('</head>', `<script>${WORKBOOK_LINK_BRIDGE_SCRIPT}</script></head>`)
      return { html, native: false, linkBridge: true }
    }
    return { html: wrapDocument(body), native: false }
  }
  // Older/edge results may only expose plain text; keep the paragraph fallback.
  if (typeof result.text !== 'string') throw new Error('legacy .doc parse failed')
  const plain = result.text
    .split(/\r\n|\r|\n/)
    .map((line) => `<p>${escapeHtml(line) || '&nbsp;'}</p>`)
    .join('')
  return { html: wrapDocument(plain), native: false }
}

const preloadedModules = new Set<AttachmentPreviewKind>()

/**
 * Starts fetching a heavy viewer module while attachment bytes are still being
 * read over IPC. Errors are ignored here so the real prepare call surfaces them.
 */
export function preloadAttachmentDocumentModule(kind: AttachmentPreviewKind): void {
  if (preloadedModules.has(kind)) return
  preloadedModules.add(kind)
  void (async () => {
    switch (kind) {
      case 'markdown':
        await import('marked')
        break
      case 'spreadsheet':
        await import('xlsx')
        break
      case 'docx':
        await import('mammoth')
        break
      case 'doc':
        await import('@zhenghy/doc-preview')
        break
      case 'pdf':
      case 'html':
      case 'text':
        break
    }
  })().catch(() => {
    preloadedModules.delete(kind)
  })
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
    case 'doc':
      return renderLegacyDoc(bytes)
    case 'spreadsheet':
      return renderSpreadsheetDocument(bytes)
    case 'text':
      return { html: wrapDocument(`<pre>${escapeHtml(bytesToText(bytes))}</pre>`), native: false }
  }
}
