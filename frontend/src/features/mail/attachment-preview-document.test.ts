import { describe, expect, it, vi } from 'vitest'
import { classifyAttachmentPreview } from './attachment-format'
import { prepareAttachmentDocument, spreadsheetCellStyle } from './attachment-preview-document'
import { safeWorkbookLink } from './use-attachment-preview'

vi.mock('mermaid', () => ({
  default: {
    initialize: vi.fn(),
    render: vi.fn(async (_id: string, code: string) => ({
      svg: `<svg xmlns="http://www.w3.org/2000/svg"><text>${code}</text></svg>`,
    })),
  },
}))

function bytes(text: string): ArrayBuffer {
  return new TextEncoder().encode(text).buffer
}

describe('classifyAttachmentPreview', () => {
  it('classifies supported document formats by extension and mime', () => {
    expect(classifyAttachmentPreview({ filename: 'a.pdf', mimeType: 'application/pdf' })).toBe('pdf')
    expect(classifyAttachmentPreview({ filename: 'a.docx', mimeType: '' })).toBe('docx')
    expect(classifyAttachmentPreview({ filename: 'a.xlsx', mimeType: '' })).toBe('spreadsheet')
    expect(classifyAttachmentPreview({ filename: 'a.csv', mimeType: 'text/csv' })).toBe('spreadsheet')
    expect(classifyAttachmentPreview({ filename: 'a.md', mimeType: '' })).toBe('markdown')
    expect(classifyAttachmentPreview({ filename: 'a.html', mimeType: '' })).toBe('html')
    expect(classifyAttachmentPreview({ filename: 'a.txt', mimeType: 'text/plain' })).toBe('text')
  })

  it('excludes images, active SVG and binary formats that need a system program', () => {
    expect(classifyAttachmentPreview({ filename: 'a.png', mimeType: 'image/png' })).toBeNull()
    expect(classifyAttachmentPreview({ filename: 'a.svg', mimeType: 'image/svg+xml' })).toBeNull()
    expect(classifyAttachmentPreview({ filename: 'a.pptx', mimeType: '' })).toBeNull()
    expect(classifyAttachmentPreview({ filename: 'a.zip', mimeType: '' })).toBeNull()
    // Legacy binary Word is not handled by mammoth.
    expect(classifyAttachmentPreview({ filename: 'a.doc', mimeType: 'application/msword' })).toBeNull()
  })
})

describe('prepareAttachmentDocument', () => {
  it('returns raw bytes for PDF to be rendered by the browser viewer', async () => {
    const raw = bytes('%PDF-1.7 fake')
    const result = await prepareAttachmentDocument('pdf', raw)
    expect(result.native).toBe(true)
    expect(result.bytes).toBe(raw)
    expect(result.html).toBeUndefined()
  })

  it('escapes plain text so markup is never interpreted', async () => {
    const result = await prepareAttachmentDocument('text', bytes('<script>alert(1)</script> & "x"'))
    expect(result.native).toBe(false)
    expect(result.html).toContain('&lt;script&gt;alert(1)&lt;/script&gt;')
    expect(result.html).toContain('&amp;')
    expect(result.html).toContain('&quot;x&quot;')
    expect(result.html).not.toContain('<script>')
  })

  it('renders markdown headings into a wrapped document', async () => {
    const result = await prepareAttachmentDocument('markdown', bytes('# 标题\n\n正文 **加粗**'))
    expect(result.native).toBe(false)
    expect(result.html).toContain('<h1')
    expect(result.html).toContain('标题')
    expect(result.html).toContain('<strong>加粗</strong>')
  })

  it('renders Mermaid fences as inert SVG data images', async () => {
    const result = await prepareAttachmentDocument('markdown', bytes('# 图\n\n```mermaid\ngraph TD\n  A-->B\n```'))
    expect(result.native).toBe(false)
    expect(result.html).toContain('data:image/svg+xml;charset=utf-8,')
    const encoded = /data:image\/svg\+xml;charset=utf-8,([^"]+)/.exec(result.html ?? '')?.[1] ?? ''
    expect(decodeURIComponent(encoded)).toContain('graph TD')
    expect(result.html).toContain('class="mailx-mermaid"')
  })

  it('renders safe workbook hyperlinks and drops active schemes', async () => {
    const XLSX = await import('xlsx')
    const sheet = XLSX.utils.aoa_to_sheet([['名称', '链接'], ['文档', '打开']])
    sheet.B2.l = { Target: 'https://example.invalid/report?id=1' }
    sheet.B3 = { t: 's', v: '危险', w: '危险' }
    sheet.B3.l = { Target: 'javascript:alert(1)' }
    const workbook = XLSX.utils.book_new()
    XLSX.utils.book_append_sheet(workbook, sheet, 'Sheet1')
    const raw = XLSX.write(workbook, { type: 'array', bookType: 'xlsx' })

    const result = await prepareAttachmentDocument('spreadsheet', raw)
    const html = result.html ?? ''
    expect(html).toContain('<a role="button" tabindex="0" data-mailx-link="https://example.invalid/report?id=1" style="color:#2563eb;cursor:pointer">打开</a>')
    expect(html).not.toContain('href="#"')
    expect(html).not.toContain('javascript:alert(1)')
    expect(result.linkBridge).toBe(true)
    // The only script is our fixed host bridge; no attachment value becomes script.
    expect(html.match(/<script>/g)).toHaveLength(1)
    expect(html).toContain("type:'mailx:workbook-link'")
    expect(html).not.toContain('<script>alert(1)')
  })

  it('wraps HTML attachments but keeps the sandbox boundary to the caller', async () => {
    const result = await prepareAttachmentDocument('html', bytes('<h1>你好</h1>'))
    expect(result.native).toBe(false)
    expect(result.html).toContain('<h1>你好</h1>')
  })

  it('renders spreadsheets as a worksheet grid with column letters, row numbers and bottom sheet tabs', async () => {
    const XLSX = await import('xlsx')
    const first = XLSX.utils.aoa_to_sheet([['版本', '计划发布日期'], ['V1.4', '12月9日']])
    const second = XLSX.utils.aoa_to_sheet([['名称'], ['利益宝']])
    const workbook = XLSX.utils.book_new()
    XLSX.utils.book_append_sheet(workbook, first, '云策')
    XLSX.utils.book_append_sheet(workbook, second, '利益宝')
    const raw = XLSX.write(workbook, { type: 'array', bookType: 'xlsx' })

    const result = await prepareAttachmentDocument('spreadsheet', raw)
    const html = result.html ?? ''
    // Column letters, row numbers and cell values are laid out like a real sheet.
    expect(html).toContain('<th>A</th>')
    expect(html).toContain('<th>B</th>')
    expect(html).toContain('<th>1</th>')
    expect(html).toContain('V1.4')
    // Sheet tabs live in a bottom strip and switch by CSS only (no inline script).
    expect(html).toContain('class="sheet-tabs"')
    expect(html).toContain('>云策</label>')
    expect(html).toContain('>利益宝</label>')
    expect(html).toContain('#mailx-sheet-0:checked')
    expect(html).toContain('#mailx-sheet-1:checked')
    expect(html.match(/<script>/g)).toHaveLength(1)
  })

})

describe('safeWorkbookLink', () => {
  it('allows web and mail links but rejects active schemes and credentials', () => {
    expect(safeWorkbookLink('https://example.invalid/report?id=1')).toBe('https://example.invalid/report?id=1')
    expect(safeWorkbookLink('mailto:someone@example.invalid')).toContain('mailto:')
    expect(safeWorkbookLink('javascript:alert(1)')).toBeNull()
    expect(safeWorkbookLink('data:text/html,x')).toBeNull()
    expect(safeWorkbookLink('https://user:pass@example.invalid')).toBeNull()
    expect(safeWorkbookLink(' http://example.invalid ')).toBeNull()
    expect(safeWorkbookLink('')).toBeNull()
  })
})

describe('spreadsheetCellStyle', () => {
  it('maps BIFF and OOXML style shapes to safe inline colors', () => {
    expect(spreadsheetCellStyle({ s: { patternType: 'solid', fgColor: { rgb: 'FFFFC7CE' } } })
      .toLowerCase()).toContain('background:#ffc7ce')
    expect(spreadsheetCellStyle({ s: { fill: { fgColor: { rgb: 'FFD9EAD3' } }, font: { bold: true } } })
      .toLowerCase()).toContain('background:#d9ead3')
    expect(spreadsheetCellStyle({ s: { fill: { fgColor: { rgb: 'FFD9EAD3' } }, font: { bold: true } } }))
      .toContain('font-weight:700')
  })

  it('ignores values that are not plain hex colors', () => {
    expect(spreadsheetCellStyle({ s: { fgColor: { rgb: 'url(javascript:alert(1))' } } })).toBe('')
  })
})
