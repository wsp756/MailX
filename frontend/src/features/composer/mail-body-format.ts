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

/** Cross-platform email-safe font stacks; storage keeps the short key only. */
export const MAIL_FONTS = [
  { name: 'sans', get label() { return t('composer:font.sans') } },
  { name: 'serif', get label() { return t('composer:font.serif') } },
  { name: 'kai', get label() { return t('composer:font.kai') } },
  { name: 'mono', get label() { return t('composer:font.mono') } },
  { name: 'arial', get label() { return t('composer:font.arial') } },
  { name: 'georgia', get label() { return t('composer:font.georgia') } },
  { name: 'times', get label() { return t('composer:font.times') } },
  { name: 'verdana', get label() { return t('composer:font.verdana') } },
] as const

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
export type MailFont = (typeof MAIL_FONTS)[number]['name']
export type MailFontSize = (typeof MAIL_FONT_SIZES)[number]['name']
export type MailTextAlign = 'left' | 'center' | 'right'
export type MailStoredTextAlign = Exclude<MailTextAlign, 'left'>
export const MAIL_MAX_INDENT = 6
export type MailIndent = 1 | 2 | 3 | 4 | 5 | 6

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

export function isMailFont(value: unknown): value is MailFont {
  return MAIL_FONTS.some((font) => font.name === value)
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
