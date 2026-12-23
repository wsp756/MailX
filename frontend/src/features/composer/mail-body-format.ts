import { t } from '@/i18n'
/** Storage names shared by the editor, toolbar and browser preview client. */
export const MAIL_COLORS = [
  { name: 'gray', get label() { return t('composer:color.gray') } },
  { name: 'red', get label() { return t('composer:color.red') } },
  { name: 'orange', get label() { return t('composer:color.orange') } },
  { name: 'yellow', get label() { return t('composer:color.yellow') } },
  { name: 'green', get label() { return t('composer:color.green') } },
  { name: 'blue', get label() { return t('composer:color.blue') } },
  { name: 'purple', get label() { return t('composer:color.purple') } },
  { name: 'pink', get label() { return t('composer:color.pink') } },
] as const

export const MAIL_HIGHLIGHTS = [
  { name: 'gray', get label() { return t('composer:color.gray') } },
  { name: 'red', get label() { return t('composer:color.red') } },
  { name: 'yellow', get label() { return t('composer:color.yellow') } },
  { name: 'green', get label() { return t('composer:color.green') } },
  { name: 'blue', get label() { return t('composer:color.blue') } },
] as const

/** Controlled pastel backgrounds for table cells (mirrored in `core/src/drafts/body.rs`). */
export const MAIL_CELL_BACKGROUNDS = [
  { name: 'gray', hex: '#f3f4f6', get label() { return t('composer:color.gray') } },
  { name: 'blue', hex: '#eff6ff', get label() { return t('composer:color.blue') } },
  { name: 'green', hex: '#f0fdf4', get label() { return t('composer:color.green') } },
  { name: 'yellow', hex: '#fefce8', get label() { return t('composer:color.yellow') } },
  { name: 'red', hex: '#fef2f2', get label() { return t('composer:color.red') } },
  { name: 'purple', hex: '#faf5ff', get label() { return t('composer:color.purple') } },
] as const

export const MAIL_TEXT_COLOR_HEX: Record<string, MailColor> = {
  '#6b7280': 'gray',
  '#dc2626': 'red',
  '#ea580c': 'orange',
  '#ca8a04': 'yellow',
  '#16a34a': 'green',
  '#2563eb': 'blue',
  '#9333ea': 'purple',
  '#db2777': 'pink',
}

export const MAIL_HIGHLIGHT_HEX: Record<string, MailHighlight> = {
  '#e5e7eb': 'gray',
  '#fecaca': 'red',
  '#fef08a': 'yellow',
  '#bbf7d0': 'green',
  '#bfdbfe': 'blue',
}

export const MAIL_CELL_BG_HEX: Record<string, MailCellBg> = {
  '#f3f4f6': 'gray',
  '#eff6ff': 'blue',
  '#f0fdf4': 'green',
  '#fefce8': 'yellow',
  '#fef2f2': 'red',
  '#faf5ff': 'purple',
}

/** Cross-platform email-safe font stacks; storage keeps the short key only. */
export const MAIL_FONTS = [
  { name: 'sans', get label() { return t('composer:font.sans') } },
  { name: 'serif', get label() { return t('composer:font.serif') } },
  { name: 'fangsong', get label() { return t('composer:font.fangsong') } },
  { name: 'kai', get label() { return t('composer:font.kai') } },
  { name: 'mono', get label() { return t('composer:font.mono') } },
  { name: 'arial', get label() { return t('composer:font.arial') } },
  { name: 'georgia', get label() { return t('composer:font.georgia') } },
  { name: 'times', get label() { return t('composer:font.times') } },
  { name: 'verdana', get label() { return t('composer:font.verdana') } },
] as const

export const CUSTOM_MAIL_FONT_PREFIX = 'family:'
export const MAX_CUSTOM_MAIL_FONT_CHARS = 80

const DISALLOWED_CUSTOM_MAIL_FONTS = new Set([
  'inherit', 'initial', 'unset', 'revert', 'revert-layer', 'default',
  'serif', 'sans-serif', 'monospace', 'cursive', 'fantasy', 'system-ui',
  'math', 'emoji', 'fangsong',
  'ui-serif', 'ui-sans-serif', 'ui-monospace', 'ui-rounded',
  '-apple-system', 'blinkmacsystemfont',
])

/** Fixed pixel sizes for inline runs; default body (14px) has no stored attribute. */
export const MAIL_FONT_SIZES = [
  { name: '12', label: '12px' },
  { name: '14', label: '14px' },
  { name: '16', label: '16px' },
  { name: '18', label: '18px' },
  { name: '20', label: '20px' },
  { name: '24', label: '24px' },
  { name: '28', label: '28px' },
] as const

export type MailColor = (typeof MAIL_COLORS)[number]['name']
export type MailHighlight = (typeof MAIL_HIGHLIGHTS)[number]['name']
export type MailCellBg = (typeof MAIL_CELL_BACKGROUNDS)[number]['name']
export type MailPresetFont = (typeof MAIL_FONTS)[number]['name']
export type MailCustomFont = `${typeof CUSTOM_MAIL_FONT_PREFIX}${string}`
export type MailFont = MailPresetFont | MailCustomFont
export type MailFontSize = (typeof MAIL_FONT_SIZES)[number]['name']
export type MailTextAlign = 'left' | 'center' | 'right'
export type MailStoredTextAlign = Exclude<MailTextAlign, 'left'>
export const MAIL_MAX_INDENT = 6
export type MailIndent = 1 | 2 | 3 | 4 | 5 | 6
export const MAIL_MAX_COLSPAN = 50
export const MAIL_MAX_ROWSPAN = 200
export const MAIL_MIN_COLWIDTH = 48
export const MAIL_MAX_COLWIDTH = 2000
export const MAIL_CORE_MIN_COLWIDTH = 24

/**
 * First-line paragraph indent (`text-indent: 2em`), stored as `data-first-indent="1"`.
 * One level only: a paragraph starts two characters in, the way Chinese body text does.
 */
export const MAIL_FIRST_INDENT = '1'
export type MailFirstIndent = typeof MAIL_FIRST_INDENT

export function isMailColor(value: unknown): value is MailColor {
  return MAIL_COLORS.some((color) => color.name === value)
}

export function isMailHighlight(value: unknown): value is MailHighlight {
  return MAIL_HIGHLIGHTS.some((color) => color.name === value)
}

export function isMailCellBg(value: unknown): value is MailCellBg {
  return MAIL_CELL_BACKGROUNDS.some((color) => color.name === value)
}

export function parseMailSpan(value: unknown, max: number): number {
  const num = typeof value === 'number' ? value : typeof value === 'string' && /^\d+$/.test(value.trim()) ? Number(value.trim()) : 1
  return Number.isInteger(num) && num >= 1 && num <= max ? num : 1
}

export function parseMailColwidth(raw: string | null | undefined, colspan = 1): number[] | null {
  if (!raw) return null
  const limit = Math.max(1, Math.min(colspan, MAIL_MAX_COLSPAN))
  const parts = raw.split(',')
  if (parts.length === 0 || parts.length > limit) return null
  const widths: number[] = []
  for (const part of parts) {
    const trimmed = part.trim()
    if (!/^\d+$/.test(trimmed)) return null
    const width = Number(trimmed)
    if (!Number.isInteger(width)) return null
    if (width !== 0 && (width < MAIL_CORE_MIN_COLWIDTH || width > MAIL_MAX_COLWIDTH)) return null
    widths.push(width)
  }
  return widths.length > 0 && widths.some((width) => width > 0) ? widths : null
}

export function formatMailColwidth(widths: unknown): string | null {
  if (!Array.isArray(widths) || widths.length === 0 || widths.length > MAIL_MAX_COLSPAN) return null
  const normalized: number[] = []
  for (const entry of widths) {
    const num = typeof entry === 'number' ? Math.round(entry) : Number.NaN
    if (!Number.isFinite(num) || num < 0) return null
    if (num === 0) {
      normalized.push(0)
    } else {
      normalized.push(Math.min(MAIL_MAX_COLWIDTH, Math.max(MAIL_CORE_MIN_COLWIDTH, num)))
    }
  }
  return normalized.some((width) => width > 0) ? normalized.join(',') : null
}

export function isMailPresetFont(value: unknown): value is MailPresetFont {
  return MAIL_FONTS.some((font) => font.name === value)
}

export function isValidCustomMailFontFamily(family: string): boolean {
  if (!family || family !== family.trim()) return false
  if ([...family].length > MAX_CUSTOM_MAIL_FONT_CHARS) return false
  for (const ch of family) {
    const code = ch.codePointAt(0) ?? 0
    if (code <= 0x1f || (code >= 0x7f && code <= 0x9f)) return false
    if (',"\'\\;{}()<>'.includes(ch)) return false
  }
  return !DISALLOWED_CUSTOM_MAIL_FONTS.has(family.toLowerCase())
}

export function parseCustomMailFontFamily(value: unknown): string | null {
  if (typeof value !== 'string' || !value.startsWith(CUSTOM_MAIL_FONT_PREFIX)) return null
  const family = value.slice(CUSTOM_MAIL_FONT_PREFIX.length)
  return isValidCustomMailFontFamily(family) ? family : null
}

export function formatCustomMailFont(family: string): MailCustomFont | null {
  const trimmed = family.trim()
  return isValidCustomMailFontFamily(trimmed) ? `${CUSTOM_MAIL_FONT_PREFIX}${trimmed}` : null
}

export function isMailFont(value: unknown): value is MailFont {
  return isMailPresetFont(value) || parseCustomMailFontFamily(value) !== null
}

export function isMailFontSize(value: unknown): value is MailFontSize {
  return MAIL_FONT_SIZES.some((size) => size.name === value)
}

/** Left alignment is represented by the absence of a stored attribute. */
export function isMailTextAlign(value: unknown): value is MailStoredTextAlign {
  return value === 'center' || value === 'right'
}

export function isMailIndent(value: unknown): value is MailIndent {
  return typeof value === 'number' && Number.isInteger(value) && value >= 1 && value <= MAIL_MAX_INDENT
}

export function parseMailIndent(value: unknown): MailIndent | null {
  if (isMailIndent(value)) return value
  if (typeof value === 'string' && /^[1-6]$/.test(value)) return Number(value) as MailIndent
  return null
}

/** Whether a value is the first-line-indent marker used by the editor/schema. */
export function isMailFirstIndent(value: unknown): value is MailFirstIndent {
  return value === MAIL_FIRST_INDENT
}

/** Nearest fixed editor color for CSS handed over by pasted/source HTML. */
const CSS_COLOR_TARGETS: ReadonlyArray<[MailColor, number, number, number]> = [
  ['gray', 107, 114, 128],
  ['red', 220, 38, 38],
  ['orange', 194, 55, 13],
  ['yellow', 234, 179, 8],
  ['green', 21, 128, 61],
  ['blue', 37, 99, 235],
  ['purple', 147, 51, 234],
  ['pink', 219, 39, 119],
]

function parseCssRgb(value: string): [number, number, number] | null {
  const hex = value.trim().match(/^#([0-9a-f]{3}|[0-9a-f]{6})$/i)?.[1]
  if (hex) {
    const full = hex.length === 3 ? Array.from(hex).map((ch) => ch + ch).join('') : hex
    return [parseInt(full.slice(0, 2), 16), parseInt(full.slice(2, 4), 16), parseInt(full.slice(4, 6), 16)]
  }
  const rgb = value.trim().match(/^rgba?\(\s*(\d+)[,\s]+(\d+)[,\s]+(\d+)/i)
  if (!rgb) return null
  return [Number(rgb[1]), Number(rgb[2]), Number(rgb[3])]
}

export function mailColorFromCss(value: string | null | undefined): MailColor | null {
  const direct = value?.trim().toLowerCase()
  if (direct && isMailColor(direct)) return direct
  const rgb = parseCssRgb(value ?? '')
  if (!rgb) return null
  let best: MailColor = 'gray'
  let distance = Number.POSITIVE_INFINITY
  for (const [name, r, g, b] of CSS_COLOR_TARGETS) {
    const next = (rgb[0] - r) ** 2 + (rgb[1] - g) ** 2 + (rgb[2] - b) ** 2
    if (next < distance) { best = name; distance = next }
  }
  return best
}

export function mailFontFromCss(value: string | null | undefined): MailFont | null {
  const font = (value ?? '').toLowerCase()
  if (!font) return null
  if (font.includes('kaiti') || font.includes('kai')) return 'kai'
  if (font.includes('courier') || font.includes('mono')) return 'mono'
  if (font.includes('songti') || font.includes('simsun') || font.includes('serif')) return 'serif'
  if (font.includes('georgia')) return 'georgia'
  if (font.includes('times')) return 'times'
  if (font.includes('verdana')) return 'verdana'
  if (font.includes('arial') || font.includes('helvetica')) return 'arial'
  if (font.includes('sans')) return 'sans'
  return null
}

export function mailFontSizeFromCss(value: string | null | undefined): MailFontSize | null {
  const px = Number((value ?? '').trim().match(/^(\d+(?:\.\d+)?)px$/i)?.[1])
  if (!Number.isFinite(px) || px <= 0) return null
  let best: MailFontSize = '14'
  let distance = Number.POSITIVE_INFINITY
  for (const size of MAIL_FONT_SIZES) {
    const next = Math.abs(px - Number(size.name))
    if (next < distance) { best = size.name; distance = next }
  }
  return best
}

/** A horizontal rule's colour as `#rrggbb`; hex and `rgb()` / opaque `rgba()` are accepted, anything else is dropped. */
export function normalizeMailRuleColor(value: string | null | undefined): string | null {
  const text = (value ?? '').trim().toLowerCase()
  if (!text || text.length > 40) return null
  const hex = /^#([0-9a-f]{3}|[0-9a-f]{6})$/.exec(text)
  if (hex) return `#${hex[1].length === 3 ? [...hex[1]].map((character) => character + character).join('') : hex[1]}`
  const match = /^(rgba?)\((.*)\)$/.exec(text)
  if (!match) return null
  const parts = match[2].split(/[\s,]+/).filter(Boolean)
  if (parts.length !== (match[1] === 'rgba' ? 4 : 3)) return null
  const channels = parts.slice(0, 3).map((part) => (/^\d{1,3}$/.test(part) ? Number(part) : Number.NaN))
  if (channels.some((channel) => !Number.isInteger(channel) || channel > 255)) return null
  // Transparency cannot be represented by a solid `#rrggbb` rule; drop it rather than paint it black.
  if (match[1] === 'rgba' && !['1', '1.0', '100%'].includes(parts[3])) return null
  return `#${channels.map((channel) => channel.toString(16).padStart(2, '0')).join('')}`
}

/** A horizontal rule's length: 1–4096 px (a bare number counts as pixels) or 1–100 %. */
export function normalizeMailRuleWidth(value: string | null | undefined): string | null {
  const text = (value ?? '').trim().toLowerCase()
  const percent = /^(\d+)%$/.exec(text)
  if (percent) {
    const number = Number(percent[1])
    return number >= 1 && number <= 100 ? `${number}%` : null
  }
  const pixels = /^(\d+)(?:px)?$/.exec(text)
  if (!pixels) return null
  const number = Number(pixels[1])
  return number >= 1 && number <= 4096 ? `${number}px` : null
}

/** A horizontal rule's thickness: 1–10 px (a bare number counts as pixels; fractions round to whole pixels). */
export function normalizeMailRuleHeight(value: string | null | undefined): string | null {
  const text = (value ?? '').trim().toLowerCase()
  const pixels = /^(\d+(?:\.\d+)?)(?:px)?$/.exec(text)
  if (!pixels) return null
  const number = Math.round(Number(pixels[1]))
  return number >= 1 && number <= 10 ? `${number}px` : null
}
