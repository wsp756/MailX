import { t } from '@/i18n'
import { generateHTML, mergeAttributes, Node, type EditorOptions } from '@tiptap/core'
import HardBreak from '@tiptap/extension-hard-break'
import Link from '@tiptap/extension-link'
import { Markdown } from '@tiptap/markdown'
import { marked } from 'marked'
import { DOMParser, Fragment, Slice } from '@tiptap/pm/model'
import { Plugin } from '@tiptap/pm/state'
import StarterKit from '@tiptap/starter-kit'
import { TableKit } from '@tiptap/extension-table'
import { InlineImageNode, type InlineImageController } from './inline-image'
import {
  isMailColor,
  isMailFirstIndent,
  isMailFont,
  isMailFontSize,
  isMailHighlight,
  isMailTextAlign,
  MAIL_FIRST_INDENT,
  mailColorFromCss,
  mailFontFromCss,
  mailFontSizeFromCss,
  parseMailIndent,
  type MailFontSize,
} from './mail-body-format'
import { MailBlockIndent, MailCodeBlock, MailFormatPainter, MailListIndent, MailTextAlignment, MailTextColor, MailTextFont, MailTextHighlight, MailTextSize } from './mail-body-format-extensions'
import { FilledVariableMark, LinkedVariableMark, TemplateVariableNode, type VariableHost } from './template-variable-node'
import { cleanFallback, isTemplateVariable } from './template-variables'

/** Keep the editing schema in step with the core's outgoing HTML whitelist. */
export function allowedMailLink(value: string): boolean {
  if (!/^(https?:\/\/|mailto:)/i.test(value) || Array.from(value).some((character) => character.charCodeAt(0) <= 32 || character.charCodeAt(0) === 127)) return false
  try {
    const url = new URL(value)
    return url.protocol === 'mailto:' ? url.pathname.length > 0 : url.hostname.length > 0
  } catch {
    return false
  }
}

// HardBreak's default Mod-Enter would consume the composer's send shortcut.
const MailHardBreak = HardBreak.extend({
  addKeyboardShortcuts() {
    return { 'Shift-Enter': () => this.editor.commands.setHardBreak() }
  },
})

/** Controlled editable container for an email signature block (`<div data-mailx-signature="...">`). */
export const SignatureBlock = Node.create({
  name: 'signatureBlock',
  group: 'block',
  content: 'block+',
  defining: true,
  isolating: false,
  addAttributes() {
    return {
      signatureId: {
        default: '',
        parseHTML: (element) => element.getAttribute('data-mailx-signature') ?? '',
        renderHTML: (attributes) => ({ 'data-mailx-signature': String(attributes.signatureId ?? '') }),
      },
      // The backend writes how the signature is authored. Keep it across a parse/render round trip so
      // saving a draft from the rich editor does not downgrade a source signature; absent means visual.
      signatureMode: {
        default: 'visual',
        parseHTML: (element) => (element.getAttribute('data-mailx-signature-mode') === 'source' ? 'source' : 'visual'),
        renderHTML: (attributes) => (attributes.signatureMode === 'source' ? { 'data-mailx-signature-mode': 'source' } : {}),
      },
    }
  },
  parseHTML() {
    return [{
      tag: 'div[data-mailx-signature]',
      // A source signature is the read-only atom below. It never enters the editable schema, where
      // Tiptap would rewrite its tables and inline styles into ordinary paragraphs and marks.
      getAttrs: (element) => (element.getAttribute('data-mailx-signature-mode') === 'source' ? false : null),
    }]
  },
  renderHTML({ HTMLAttributes }) {
    return ['div', mergeAttributes(HTMLAttributes), 0]
  },
})

export type SourceSignatureOptions = { controller: InlineImageController | null }

/**
 * Re-apply every inline style through the CSSOM. The packaged app's CSP allows only `style-src
 * 'self'` (desktop/tauri.conf.json), which blocks a `style` attribute parsed from markup but not
 * properties assigned through `element.style` — React's `style` prop depends on the same rule.
 * Without this pass a source signature would lose its colors and spacing in the app while the
 * sent copy kept them.
 */
function reapplyInlineStyles(root: HTMLElement) {
  for (const element of Array.from(root.querySelectorAll<HTMLElement>('[style]'))) {
    const cssText = element.getAttribute('style') ?? ''
    element.removeAttribute('style')
    element.style.cssText = cssText
  }
}

/**
 * The `<div data-mailx-signature-mode="source">` element for a node, contents included.
 * This element is what `getHTML()` and clipboard copy serialize, so its markup stays verbatim.
 * The node view below paints the copy that is actually displayed and applies the CSP-proof
 * styles there (see `reapplyInlineStyles`).
 */
function sourceSignatureElement(signatureId: unknown, html: unknown): HTMLElement {
  const dom = document.createElement('div')
  dom.setAttribute('data-mailx-signature', String(signatureId ?? ''))
  dom.setAttribute('data-mailx-signature-mode', 'source')
  // The core already cleaned this fragment with the signature profile. Assigning it through
  // innerHTML does not execute script elements, and the atom is never editable. (Inline event
  // handler attributes could still fire, which is what filterClipboardHtml strips for pasted copy.)
  dom.innerHTML = String(html ?? '')
  return dom
}

/**
 * A signature written as HTML source, shown as one read-only atom. Its markup is kept verbatim:
 * tables, `font`/`center` and controlled inline styles never pass through the rich-text schema.
 * The block can be selected, deleted or replaced as a whole, not edited inside.
 */
export const SourceSignatureBlock = Node.create<SourceSignatureOptions>({
  name: 'sourceSignatureBlock',
  group: 'block',
  atom: true,
  selectable: true,
  draggable: false,
  addOptions() {
    return { controller: null }
  },
  addAttributes() {
    return {
      signatureId: {
        default: '',
        parseHTML: (element) => element.getAttribute('data-mailx-signature') ?? '',
        renderHTML: () => ({}),
      },
      mode: {
        default: 'source',
        parseHTML: () => 'source',
        renderHTML: () => ({}),
      },
      html: {
        default: '',
        parseHTML: (element) => element.innerHTML,
        renderHTML: () => ({}),
      },
    }
  },
  parseHTML() {
    // Higher priority than SignatureBlock, and only the exact source spelling.
    return [{ tag: 'div[data-mailx-signature][data-mailx-signature-mode="source"]', priority: 60 }]
  },
  renderHTML({ node }) {
    return sourceSignatureElement(node.attrs.signatureId, node.attrs.html)
  },
  addNodeView() {
    const controller = this.options.controller
    return ({ node }) => {
      let current = node
      // Bumped on every repaint so a slow preview never lands in a newer block.
      let token = 0
      const dom = document.createElement('div')
      dom.className = 'mail-source-signature'

      // `cid:` references resolve to the draft's inline attachments, exactly like the body's own images.
      const hydrateImages = () => {
        const mine = ++token
        if (!controller) return
        for (const image of Array.from(dom.querySelectorAll<HTMLImageElement>('img[src^="cid:"]'))) {
          const cid = (image.getAttribute('src') ?? '').slice('cid:'.length)
          if (!controller.has(cid)) continue
          void controller.load(cid).then((url) => {
            if (mine !== token || !url) return
            image.setAttribute('src', url)
          })
        }
      }
      const paint = () => {
        dom.setAttribute('data-mailx-signature', String(current.attrs.signatureId ?? ''))
        dom.setAttribute('data-mailx-signature-mode', 'source')
        dom.innerHTML = String(current.attrs.html ?? '')
        // Repaint rebuilds the markup, so the CSP-proof styles have to be re-applied too.
        reapplyInlineStyles(dom)
        hydrateImages()
      }
      paint()
      const unsubscribe = controller?.subscribe(paint)

      return {
        dom,
        update(next) {
          if (next.type !== current.type) return false
          const changed = next.attrs.signatureId !== current.attrs.signatureId || next.attrs.html !== current.attrs.html
          current = next
          if (changed) paint()
          return true
        },
        selectNode() { dom.classList.add('ProseMirror-selectednode') },
        deselectNode() { dom.classList.remove('ProseMirror-selectednode') },
        ignoreMutation: () => true,
        destroy() {
          token += 1
          unsubscribe?.()
        },
      }
    }
  },
})

const MailLink = Link.extend({
  addAttributes() {
    return { href: { default: null } }
  },
  parseMarkdown(token, helpers) {
    const content = helpers.parseInline(token.tokens || [])
    return allowedMailLink(token.href ?? '') ? helpers.applyMark('link', content, { href: token.href }) : content
  },
}).configure({
  openOnClick: false,
  autolink: true,
  linkOnPaste: true,
  markdownLinks: true,
  defaultProtocol: 'https',
  HTMLAttributes: { target: null, rel: null, class: null },
  isAllowedUri: allowedMailLink,
  shouldAutoLink: allowedMailLink,
})

function cssDeclarations(style: string): Record<string, string> {
  const result: Record<string, string> = {}
  for (const declaration of style.split(';')) {
    const [name, ...rest] = declaration.split(':')
    if (!name || rest.length === 0) continue
    result[name.trim().toLowerCase()] = rest.join(':').trim()
  }
  return result
}

const LEGACY_FONT_SIZES: Record<string, MailFontSize> = {
  '1': '12', '2': '14', '3': '16', '4': '18', '5': '20', '6': '24', '7': '28',
}

function wrapChildren(element: Element, tag: 'span' | 'mark', attributes: Record<string, string>) {
  if (!element.firstChild) return
  const wrapper = document.createElement(tag)
  for (const [key, value] of Object.entries(attributes)) wrapper.setAttribute(key, value)
  while (element.firstChild) wrapper.appendChild(element.firstChild)
  element.appendChild(wrapper)
}

/**
 * Converts common old-webmail formatting (font/center tags and inline CSS)
 * into the editor's fixed data attributes before the generic sanitizer runs.
 */
function prepareLegacySourceFormatting(root: DocumentFragment) {
  for (const font of Array.from(root.querySelectorAll('font'))) {
    const span = document.createElement('span')
    const color = mailColorFromCss(font.getAttribute('color'))
    const face = mailFontFromCss(font.getAttribute('face'))
    const size = LEGACY_FONT_SIZES[font.getAttribute('size') ?? ''] ?? mailFontSizeFromCss(`${font.getAttribute('size') ?? ''}px`)
    if (color) span.setAttribute('data-color', color)
    if (face) span.setAttribute('data-font', face)
    if (size) span.setAttribute('data-size', size)
    while (font.firstChild) span.appendChild(font.firstChild)
    font.replaceWith(span)
  }
  for (const center of Array.from(root.querySelectorAll('center'))) {
    const div = document.createElement('div')
    div.setAttribute('data-align', 'center')
    while (center.firstChild) div.appendChild(center.firstChild)
    center.replaceWith(div)
  }
  for (const element of Array.from(root.querySelectorAll('*'))) {
    if (element.tagName === 'SCRIPT' || element.tagName === 'STYLE') continue
    const css = cssDeclarations(element.getAttribute('style') ?? '')
    const alignment = css['text-align']?.trim().toLowerCase()
    if (alignment === 'center' || alignment === 'right') element.setAttribute('data-align', alignment)
    const color = mailColorFromCss(css.color ?? element.getAttribute('color'))
    const font = mailFontFromCss(css['font-family'] ?? element.getAttribute('face'))
    const size = mailFontSizeFromCss(css['font-size'])
    if (color || font || size) {
      wrapChildren(element, 'span', {
        ...(color ? { 'data-color': color } : {}),
        ...(font ? { 'data-font': font } : {}),
        ...(size ? { 'data-size': size } : {}),
      })
    }
    const background = css['background-color']
    if (background && !/transparent|rgba\(0,\s*0,\s*0,\s*0\)/i.test(background)) {
      const highlight = mailColorFromCss(background)
      if (highlight && isMailHighlight(highlight)) {
        wrapChildren(element, 'mark', { 'data-highlight': highlight })
      }
    }
  }
}

/**
 * Clipboard HTML is never mounted. Remove active content and all incidental
 * attributes before ProseMirror parses it into the small editing schema. In
 * particular, pasted CSS must not become formatting via a mark's style rule.
 * The core independently sanitizes every save; this is the editing boundary.
 */
export function filterClipboardHtml(html: string, preserveSourceFormatting = false): string {
  // A template's inert document never loads image/iframe resources while we
  // inspect them; DOMParser.parseFromString can fetch those before filtering.
  const template = document.createElement('template')
  template.innerHTML = html
  if (preserveSourceFormatting) prepareLegacySourceFormatting(template.content)
  template.content.querySelectorAll('script,style,iframe,object,embed,svg,math,template,noscript,img,video,audio,source,link,meta').forEach((element) => element.remove())
  for (const element of template.content.querySelectorAll('*')) {
    const href = element.tagName === 'A' ? element.getAttribute('href') : null
    const start = element.tagName === 'OL' ? element.getAttribute('start') : null
    const alignment = /^(P|H[1-3])$/.test(element.tagName) ? element.getAttribute('data-align') : null
    const indent = /^(P|H[1-3])$/.test(element.tagName) && !element.closest('li') ? parseMailIndent(element.getAttribute('data-indent')) : null
    const firstIndent = element.tagName === 'P' && !element.closest('li') ? element.getAttribute('data-first-indent') : null
    // A copied variable chip stays a chip (only the fixed keys); anything else in a span is just text. A filled
    // value stays tied to its variable only while the text is still the recorded one.
    const variable = element.tagName === 'SPAN' ? element.getAttribute('data-mailx-var') : null
    const recorded = variable ? element.getAttribute('data-mailx-value') : null
    const value = recorded !== null && recorded === (element.textContent ?? '') ? recorded : null
    const fallback = variable ? element.getAttribute('data-fallback') : null
    const sourceColor = preserveSourceFormatting ? element.getAttribute('data-color') : null
    const sourceFont = preserveSourceFormatting ? element.getAttribute('data-font') : null
    const sourceSize = preserveSourceFormatting ? element.getAttribute('data-size') : null
    const sourceHighlight = preserveSourceFormatting ? element.getAttribute('data-highlight') : null
    for (const attribute of Array.from(element.attributes)) element.removeAttribute(attribute.name)
    if (href && allowedMailLink(href.trim())) element.setAttribute('href', href.trim())
    if (start && /^-?\d+$/.test(start) && Number.isSafeInteger(Number(start))) element.setAttribute('start', String(Number(start)))
    if (isMailTextAlign(alignment)) element.setAttribute('data-align', alignment)
    if (indent !== null) element.setAttribute('data-indent', String(indent))
    if (isMailFirstIndent(firstIndent)) element.setAttribute('data-first-indent', MAIL_FIRST_INDENT)
    if (isTemplateVariable(variable)) {
      element.setAttribute('data-mailx-var', variable)
      if (value !== null) element.setAttribute('data-mailx-value', value)
      const cleaned = cleanFallback(fallback ?? '')
      if (cleaned) element.setAttribute('data-fallback', cleaned)
    }
    if (sourceColor && isMailColor(sourceColor)) element.setAttribute('data-color', sourceColor)
    if (sourceFont && isMailFont(sourceFont)) element.setAttribute('data-font', sourceFont)
    if (sourceSize && isMailFontSize(sourceSize)) element.setAttribute('data-size', sourceSize)
    if (sourceHighlight && isMailHighlight(sourceHighlight)) element.setAttribute('data-highlight', sourceHighlight)
    // Other palette/font/size names in pasted HTML are discarded. Formatting
    // marks only return through core-owned saved content, source mode, or our commands.
  }
  return template.innerHTML
}

/** Converts Markdown source into the same mail-safe subset the rest of the editor uses. */
export function markdownToMailHtml(markdown: string): string {
  const rendered = String(marked.parse(markdown, { async: false, gfm: true, breaks: true }))
    .replace(/<h[456]\b/gi, '<h3')
    .replace(/<\/h[456]>/gi, '</h3>')
    .replace(/<input\b[^>]*\bchecked\b[^>]*>/gi, '☑ ')
    .replace(/<input\b[^>]*>/gi, '☐ ')
  return filterClipboardHtml(rendered)
}

/** HTML source follows the same boundary as pasted HTML: active content is removed. */
export function htmlToMailHtml(html: string): string {
  return filterClipboardHtml(html)
}

/**
 * Returning from HTML source converts common legacy formatting to the editor's
 * fixed marks, while keeping the same active-content boundary as pasted HTML.
 */
export function htmlSourceToMailHtml(html: string): string {
  return filterClipboardHtml(html, true)
}

// The official extension supplies parsing/serialization, but no clipboard
// plugin. This bridge uses its parser and the same mail paste boundary as HTML.
const MailMarkdown = Markdown.extend({
  addProseMirrorPlugins() {
    const editor = this.editor
    return [new Plugin({
      props: {
        clipboardTextParser(text, _context, plain, view) {
          if (!plain) {
            const content = editor.markdown!.parse(text)
            if (content.content?.length) {
              const template = document.createElement('template')
              template.innerHTML = filterClipboardHtml(generateHTML(content, editor.extensionManager.baseExtensions))
              const slice = DOMParser.fromSchema(view.state.schema).parseSlice(template.content, { preserveWhitespace: 'full' })
              if (slice.size > 0) return slice
            }
          }
          // Keep the original plain-paste behavior and don't replace a selection
          // with nothing when Markdown only contains unsupported nodes.
          const paragraphs = text.split(/\r\n?|\n/).map((line) => view.state.schema.nodes.paragraph.create(null, line ? view.state.schema.text(line) : null))
          return Slice.maxOpen(Fragment.fromArray(paragraphs))
        },
      },
    })]
  },
})

/** `variables` sets how template variable chips behave here; without it they show but do nothing. */
export function mailEditorOptions(images: InlineImageController | null = null, variables: VariableHost | null = null): Partial<EditorOptions> {
  return {
    injectCSS: false,
    // Saved mail uses pre-wrap, so indentation, repeated spaces and tabs are
    // meaningful text. Do not collapse them when reopening a core-owned draft.
    parseOptions: { preserveWhitespace: 'full' },
    extensions: [
      StarterKit.configure({
        heading: { levels: [1, 2, 3] },
        code: {},
        codeBlock: false,
        horizontalRule: {},
        hardBreak: false,
        link: false,
        // These add no useful behavior to our text-only schema and the drop
        // cursor would draw an element with inline styles under the strict CSP.
        dropcursor: false,
        gapcursor: false,
        trailingNode: false,
      }),
      MailHardBreak,
      MailCodeBlock,
      MailListIndent,
      MailLink,
      TableKit.configure({
        table: { resizable: false, HTMLAttributes: { border: '1', cellpadding: '6', cellspacing: '0' } },
      }),
      // Before SignatureBlock: the source rule must win for its own blocks.
      SourceSignatureBlock.configure({ controller: images }),
      SignatureBlock,
      InlineImageNode.configure({ controller: images }),
      // Non-consuming span marks precede variable nodes/marks so a single span
      // carrying both formatting and variable attributes keeps every mark.
      MailTextAlignment,
      MailBlockIndent,
      MailTextColor,
      MailTextHighlight,
      MailTextFont,
      MailTextSize,
      MailFormatPainter,
      TemplateVariableNode.configure({ host: variables }),
      FilledVariableMark,
      LinkedVariableMark,
      MailMarkdown,
    ],
    // Markdown has already been parsed. Don't reapply mark paste rules to its
    // output (for example, interpreting escaped emphasis a second time).
    enablePasteRules: false,
    editorProps: {
      attributes: { role: 'textbox', 'aria-label': t('composer:field.body'), 'aria-multiline': 'true', class: 'mail-body-content' },
      transformPastedHTML: (html) => filterClipboardHtml(html),
    },
  }
}
