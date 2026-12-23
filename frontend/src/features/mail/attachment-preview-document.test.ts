import { describe, expect, it, vi } from 'vitest'
import { classifyAttachmentPreview } from './attachment-format'
import { prepareAttachmentDocument, spreadsheetCellStyle } from './attachment-preview-document'
import { safeWorkbookLink } from './use-attachment-preview'

type LegacyPara = {
  text: string
  charFormat?: Record<string, unknown>
  paraFormat?: Record<string, unknown>
  _cpStart?: number
}
type LegacyPicture = { dataUrl: string; widthPx?: number; heightPx?: number }
type LegacyLink = { cpStart: number; cpEnd: number; url: string; result: string }
const legacyDoc = vi.hoisted(() => ({
  text: '' as string,
  success: true,
  paragraphs: [] as LegacyPara[],
  pictures: [] as LegacyPicture[],
  images: [] as string[],
  links: [] as LegacyLink[],
  stories: undefined as Record<string, unknown> | undefined,
}))

vi.mock('@zhenghy/doc-preview', () => ({
  parseDocFileFromBuffer: () => ({
    success: legacyDoc.success,
    text: legacyDoc.text,
    document: legacyDoc.paragraphs.length ? {
      paragraphs: legacyDoc.paragraphs,
      pictures: legacyDoc.pictures,
      images: legacyDoc.images,
      hyperlinks: legacyDoc.links,
      stories: legacyDoc.stories,
    } : undefined,
  }),
}))

/** Resets all .doc mock state so each test's data cannot leak into the next. */
function resetLegacyDoc(): void {
  legacyDoc.success = true
  legacyDoc.text = ''
  legacyDoc.paragraphs = []
  legacyDoc.pictures = []
  legacyDoc.images = []
  legacyDoc.links = []
  legacyDoc.stories = undefined
}

function bytes(text: string): ArrayBuffer {
  return new TextEncoder().encode(text).buffer
}

describe('classifyAttachmentPreview', () => {
  it('classifies supported document formats by extension and mime', () => {
    expect(classifyAttachmentPreview({ filename: 'a.pdf', mimeType: 'application/pdf' })).toBe('pdf')
    expect(classifyAttachmentPreview({ filename: 'a.docx', mimeType: '' })).toBe('docx')
    expect(classifyAttachmentPreview({ filename: 'a.doc', mimeType: 'application/msword' })).toBe('doc')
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
    expect(classifyAttachmentPreview({ filename: 'a.pptx', mimeType: '' })).toBeNull()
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

  it('keeps mermaid fences as plain code blocks', async () => {
    const result = await prepareAttachmentDocument('markdown', bytes('# 图\n\n```mermaid\ngraph TD\n  A-->B\n```'))
    expect(result.native).toBe(false)
    expect(result.html).toContain('<pre')
    expect(result.html).toContain('graph TD')
    expect(result.html).not.toContain('data:image/svg+xml')
    expect(result.html).not.toContain('mailx-mermaid')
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

  it('renders legacy .doc table cells as a real grid with header row', async () => {
    legacyDoc.success = true
    legacyDoc.text = ''
    // Word stores a cell separator as BEL (0x07) and a row end as two BELs.
    legacyDoc.paragraphs = [
      { text: '姓名\x07年龄\x07\x07', charFormat: { bold: true }, paraFormat: { table: { inTable: true, cells: [{ widthTwips: 1200 }, {}, {}] } } },
      { text: '张三\x0728\x07\x07', paraFormat: { table: { inTable: true, cells: [{}, {}, {}] } } },
      { text: '李四\x0735\x07\x07', paraFormat: { table: { inTable: true, cells: [{}, {}, {}] } } },
    ]
    const result = await prepareAttachmentDocument('doc', bytes('fake ole2'))
    expect(result.native).toBe(false)
    const html = result.html ?? ''
    expect(html).toContain('<table>')
    expect(html).toContain('<thead>')
    expect(html).toContain('<th')
    expect(html).toContain('<td')
    expect(html).toContain('张三')
    expect(html).toContain('width:80px') // 1200 twips / 15
    expect(html.match(/<tr>/g)).toHaveLength(3)
  })

  it('keeps one table across blank spacer paragraphs and strips the extra leading BEL cell', async () => {
    legacyDoc.success = true
    legacyDoc.paragraphs = [
      { text: '岗位代码：\x071/会计岗\x07\x07', charFormat: { bold: true }, paraFormat: { table: { inTable: true } } },
      { text: '' },
      { text: '\x07' },
      { text: '\x07姓  名\x07乐新桂\x07\x07', charFormat: { bold: true } },
    ]
    const html = (await prepareAttachmentDocument('doc', bytes('fake ole2'))).html ?? ''
    // All rows stay inside a single table instead of becoming one table each.
    expect(html.match(/<table>/g)).toHaveLength(1)
    expect(html.match(/<tr>/g)).toHaveLength(2)
    // The leading BEL of the second row is a row terminator, not an empty column.
    expect(html).toContain('姓  名')
    expect(html).toContain('乐新桂')
    expect(html).toContain('1/会计岗')
  })

  it('bolds field labels but not the values typed into a legacy .doc table cell', async () => {
    legacyDoc.success = true
    legacyDoc.paragraphs = [
      { text: '姓  名\x07乐新桂\x07备注：长期\x07\x07', charFormat: { bold: true }, paraFormat: { table: { inTable: true } } },
      { text: '身  高\x07159cm\x07备注：健康\x07\x07', charFormat: { bold: true }, paraFormat: { table: { inTable: true } } },
    ]
    const html = (await prepareAttachmentDocument('doc', bytes('fake ole2'))).html ?? ''
    expect(html).toContain('<span style="font-weight:700')
    expect(html).toContain('姓  名')
    // Field labels are bold; the values typed into cells are regular weight.
    expect(html).not.toMatch(/font-weight:700[^>]*>乐新桂/)
    expect(html).not.toMatch(/font-weight:700[^>]*>159cm/)
  })

  it('preserves merged legacy .doc cells via rowspan and colspan', async () => {
    legacyDoc.success = true
    legacyDoc.paragraphs = [
      {
        text: '合计\x07\x07',
        paraFormat: {
          table: {
            inTable: true,
            cells: [
              { verticalMerge: 'restart', horizontalMerge: 'restart' },
              { horizontalMerge: 'continue' },
            ],
          },
        },
      },
      {
        text: '\x07继续\x07\x07',
        paraFormat: {
          table: {
            inTable: true,
            cells: [{ verticalMerge: 'continue' }, {}],
          },
        },
      },
    ]
    const html = (await prepareAttachmentDocument('doc', bytes('fake ole2'))).html ?? ''
    expect(html).toContain('rowspan="2"')
    expect(html).toContain('colspan="2"')
    expect(html).toContain('继续')
  })

  it('escapes legacy .doc cell and paragraph text and drops unsafe colors', async () => {
    legacyDoc.success = true
    legacyDoc.paragraphs = [
      { text: '<script>alert(1)</script> & "x"', charFormat: { color: 'url(javascript:alert(1))', fontSize: 999 } },
      { text: '安全色\x07值\x07\x07', charFormat: { color: '#ff0000', fontSize: 14 }, paraFormat: { table: { inTable: true } } },
    ]
    const html = (await prepareAttachmentDocument('doc', bytes('fake ole2'))).html ?? ''
    expect(html).not.toContain('<script>')
    expect(html).toContain('&lt;script&gt;alert(1)&lt;/script&gt;')
    expect(html).toContain('&amp;')
    expect(html).toContain('&quot;x&quot;')
    expect(html).not.toContain('url(javascript')
    expect(html).not.toContain('font-size:999px')
    expect(html).toContain('color:#ff0000')
  })

  it('renders character-level formatting including strike, super/subscript and highlight', async () => {
    resetLegacyDoc()
    legacyDoc.paragraphs = [{
      text: '基础',
      charFormat: {
        bold: true, italic: true, underline: true, strikethrough: true,
        color: '#123456', fontSize: 16, fontName: 'Times New Roman',
        highlight: '#ffff00', letterSpacing: 2, smallCaps: true,
      },
    }]
    const html = (await prepareAttachmentDocument('doc', bytes('fake ole2'))).html ?? ''
    expect(html).toContain('font-weight:700')
    expect(html).toContain('font-style:italic')
    expect(html).toContain('text-decoration:underline line-through')
    expect(html).toContain('color:#123456')
    expect(html).toContain('background-color:#ffff00')
    expect(html).toContain('font-size:16px')
    expect(html).toContain('letter-spacing:2px')
    expect(html).toContain('font-variant:small-caps')
  })

  it('applies fine-grained style ranges only to their character spans', async () => {
    resetLegacyDoc()
    legacyDoc.paragraphs = [{
      text: '甲乙丙丁',
      charFormat: {
        bold: true,
        styles: [{ start: 1, end: 3, style: { color: '#ff0000', italic: true } }],
      },
    }]
    const html = (await prepareAttachmentDocument('doc', bytes('fake ole2'))).html ?? ''
    expect(html).toContain('>甲<')
    expect(html).toContain('>乙丙<')
    expect(html).toContain('color:#ff0000')
    expect(html).toContain('font-style:italic')
    // The red span must not swallow the first character which has no override.
    expect(html).not.toMatch(/color:#ff0000[^>]*>甲</)
  })

  it('renders paragraph alignment, indentation, spacing and shading', async () => {
    resetLegacyDoc()
    legacyDoc.paragraphs = [{
      text: '排版',
      paraFormat: {
        alignment: 'center', indent: 300, firstLineIndent: 150,
        spaceBefore: 200, spaceAfter: 200, lineSpacing: 360,
        backgroundColor: '#f2f2f2',
      },
    }]
    const html = (await prepareAttachmentDocument('doc', bytes('fake ole2'))).html ?? ''
    expect(html).toContain('text-align:center')
    expect(html).toContain('margin-left:20px') // 300 / 15
    expect(html).toContain('text-indent:10px') // 150 / 15
    expect(html).toContain('background-color:#f2f2f2')
    expect(html).toContain('line-height:1.50')
  })

  it('groups consecutive list paragraphs into ordered and unordered lists with nesting', async () => {
    resetLegacyDoc()
    legacyDoc.paragraphs = [
      { text: '第一项', paraFormat: { listType: 'unordered', listStyle: 'disc', listLevel: 0 } },
      { text: '子项', paraFormat: { listType: 'unordered', listStyle: 'circle', listLevel: 1 } },
      { text: '第二步', paraFormat: { listType: 'ordered', listStyle: 'decimal', listLevel: 0 } },
    ]
    const html = (await prepareAttachmentDocument('doc', bytes('fake ole2'))).html ?? ''
    expect(html).toContain('<ul')
    expect(html).toContain('list-style-type:disc')
    expect(html).toContain('margin-left:22px')
    expect(html).toContain('<ol')
    expect(html).toContain('list-style-type:decimal')
    expect((html.match(/<li[\s>]/g) ?? []).length).toBe(3)
  })

  it('renders embedded raster pictures and rejects active SVG data URLs', async () => {
    resetLegacyDoc()
    const png = 'data:image/png;base64,iVBORw0KGgo='
    legacyDoc.paragraphs = [
      { text: '前\u0001后' },
      { text: '危险\u0001', _cpStart: 4 },
    ]
    legacyDoc.pictures = [
      { dataUrl: png, widthPx: 320, heightPx: 200 },
      { dataUrl: 'data:image/svg+xml;base64,PHN2Zz48c2NyaXB0Pg==' },
    ]
    const html = (await prepareAttachmentDocument('doc', bytes('fake ole2'))).html ?? ''
    expect(html).toContain(`src="${png}"`)
    expect(html).toContain('max-width:320px')
    expect(html).not.toContain('image/svg+xml')
    expect(html).toContain('前')
    expect(html).toContain('后')
  })

  it('renders validated .doc hyperlinks as host-only link buttons', async () => {
    resetLegacyDoc()
    legacyDoc.paragraphs = [{ text: '详情见官网', _cpStart: 0 }]
    legacyDoc.links = [
      { cpStart: 3, cpEnd: 5, url: 'https://example.invalid/docs', result: '官网' },
      { cpStart: 0, cpEnd: 2, url: 'javascript:alert(1)', result: '详情' },
    ]
    const result = await prepareAttachmentDocument('doc', bytes('fake ole2'))
    const html = result.html ?? ''
    expect(html).toContain('data-mailx-link="https://example.invalid/docs"')
    expect(html).not.toContain('javascript:alert(1)')
    expect(html).toContain('role="button"')
    expect(result.linkBridge).toBe(true)
    // Only our fixed bridge script is present; no attachment value becomes script.
    expect(html.match(/<script>/g)).toHaveLength(1)
    expect(html).toContain("type:'mailx:workbook-link'")
  })

  it('renders header and footer stories as quiet chrome', async () => {
    resetLegacyDoc()
    legacyDoc.paragraphs = [{ text: '正文' }]
    legacyDoc.stories = {
      headerParts: {
        oddHeader: '公司抬头\r\n第二行',
        oddFooter: '第 1 页',
      },
    }
    const html = (await prepareAttachmentDocument('doc', bytes('fake ole2'))).html ?? ''
    expect(html).toContain('class="doc-hf"')
    expect(html).toContain('公司抬头<br>第二行')
    expect(html).toContain('doc-hf-bottom')
    expect(html).toContain('第 1 页')
  })

  it('keeps the plain-text paragraphs fallback when no structured document is returned', async () => {
    resetLegacyDoc()
    legacyDoc.text = '第一行\r\n第二行'
    const html = (await prepareAttachmentDocument('doc', bytes('fake ole2'))).html ?? ''
    expect(html).toContain('<p>第一行</p>')
    expect(html).toContain('<p>第二行</p>')
  })

  it('reports an unreadable legacy .doc so the caller can show the system-open fallback', async () => {
    resetLegacyDoc()
    legacyDoc.success = false
    await expect(prepareAttachmentDocument('doc', bytes('bad'))).rejects.toThrow('legacy .doc parse failed')
    resetLegacyDoc()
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
