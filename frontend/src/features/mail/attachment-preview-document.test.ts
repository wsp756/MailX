import { describe, expect, it } from 'vitest'
import { classifyAttachmentPreview } from './attachment-format'
import { prepareAttachmentDocument } from './attachment-preview-document'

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

  it('wraps HTML attachments but keeps the sandbox boundary to the caller', async () => {
    const result = await prepareAttachmentDocument('html', bytes('<h1>你好</h1>'))
    expect(result.native).toBe(false)
    expect(result.html).toContain('<h1>你好</h1>')
  })
})
