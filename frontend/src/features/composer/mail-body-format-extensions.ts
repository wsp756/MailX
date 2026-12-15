import { Extension, Mark, Node, textblockTypeInputRule, type Command, type Editor } from '@tiptap/core'
import type { Mark as PMMark, MarkType as PMMarkType, Node as ProseMirrorNode } from '@tiptap/pm/model'
import { Plugin, PluginKey, Selection, type EditorState, type Transaction } from '@tiptap/pm/state'
import {
  isMailColor, isMailFirstIndent, isMailFont, isMailFontSize, isMailHighlight, isMailIndent, isMailTextAlign,
  MAIL_FIRST_INDENT, MAIL_MAX_INDENT, parseMailIndent,
  type MailColor, type MailFont, type MailFontSize, type MailHighlight, type MailTextAlign,
} from './mail-body-format'

declare module '@tiptap/core' {
  interface Commands<ReturnType> {
    mailTextAlign: {
      setMailTextAlign: (alignment: MailTextAlign) => ReturnType
      unsetMailTextAlign: () => ReturnType
    }
    mailBlockIndent: {
      indentMailBlock: () => ReturnType
      outdentMailBlock: () => ReturnType
      unsetMailIndent: () => ReturnType
    }
    mailFirstIndent: {
      toggleMailFirstIndent: () => ReturnType
      unsetMailFirstIndent: () => ReturnType
    }
    mailColor: {
      setMailColor: (color: MailColor) => ReturnType
      unsetMailColor: () => ReturnType
    }
    mailHighlight: {
      setMailHighlight: (highlight: MailHighlight) => ReturnType
      unsetMailHighlight: () => ReturnType
    }
    mailFont: {
      setMailFont: (font: MailFont) => ReturnType
      unsetMailFont: () => ReturnType
    }
    mailSize: {
      setMailSize: (size: MailFontSize) => ReturnType
      unsetMailSize: () => ReturnType
    }
    mailFormatPainter: {
      copyMailFormatPainter: () => ReturnType
      applyMailFormatPainter: () => ReturnType
      cancelMailFormatPainter: () => ReturnType
    }
  }
}

export type MarkSelectionState = {
  /** Exact attribute value shared by the entire selection, or `''` when absent / mixed. */
  value: string
  /** `true` when a non-empty selection spans text with different attribute values. */
  mixed: boolean
}

/**
 * Reads a mark attribute across the whole selection so toolbar dropdowns can
 * distinguish a uniform value from a mixed selection (e.g. 12px + 18px).
 */
export function selectionMarkState(editor: Editor, markName: string, attrName: string): MarkSelectionState {
  const { state } = editor
  const { selection } = state
  const markType = state.schema.marks[markName]
  if (!markType) return { value: '', mixed: false }
  if (selection.empty) {
    const marks = state.storedMarks ?? selection.$from.marks()
    const value = String(markType.isInSet(marks)?.attrs?.[attrName] ?? '')
    return { value, mixed: false }
  }
  let seen = false
  let first = ''
  let mixed = false
  for (const range of selection.ranges) {
    state.doc.nodesBetween(range.$from.pos, range.$to.pos, (node) => {
      if (mixed || !node.isText) return
      const value = String(markType.isInSet(node.marks)?.attrs?.[attrName] ?? '')
      if (!seen) {
        seen = true
        first = value
      } else if (value !== first) {
        mixed = true
      }
    })
    if (mixed) break
  }
  if (mixed) return { value: '', mixed: true }
  if (!seen) {
    const value = String(markType.isInSet(selection.$from.marks())?.attrs?.[attrName] ?? '')
    return { value, mixed: false }
  }
  return { value: first, mixed: false }
}

/** Format painter: only editor-owned formatting is copied, never variables or editor metadata. */
const PAINTER_MARK_NAMES: ReadonlySet<string> = new Set([
  'bold', 'italic', 'underline', 'strike', 'code', 'link',
  'mailColor', 'mailHighlight', 'mailFont', 'mailSize',
])

type MailFormatPainterBlock = {
  type: 'paragraph' | 'heading'
  level?: number
  textAlign: MailTextAlign | null
}
type MailFormatPainterValue = { marks: PMMark[]; block: MailFormatPainterBlock | null } | null
type MailFormatPainterMeta =
  | { action: 'copy'; value: MailFormatPainterValue }
  | { action: 'clear' }

export const mailFormatPainterKey = new PluginKey<MailFormatPainterValue>('mailxFormatPainter')

export function isMailFormatPainterActive(editor: Editor): boolean {
  return !editor.isDestroyed && Boolean(mailFormatPainterKey.getState(editor.state))
}

function painterMarks(state: EditorState): PMMark[] {
  const { selection, storedMarks } = state
  let marks: readonly PMMark[] = []
  if (selection.empty) {
    marks = storedMarks ?? selection.$from.marks()
  } else {
    state.doc.nodesBetween(selection.$from.pos, selection.$to.pos, (node) => {
      if (node.isText || node.isInline) {
        marks = node.marks
        return false
      }
      return true
    })
  }
  return marks.filter((mark) => PAINTER_MARK_NAMES.has(mark.type.name))
}

function painterBlock(state: EditorState): MailFormatPainterBlock | null {
  const parent = state.selection.$from.parent
  if (parent.type.name !== 'paragraph' && parent.type.name !== 'heading') return null
  return {
    type: parent.type.name,
    ...(parent.type.name === 'heading' ? { level: Number(parent.attrs.level) || 1 } : {}),
    textAlign: (parent.attrs.textAlign ?? null) as MailTextAlign | null,
  }
}

function applyPainterBlock(tr: Transaction, block: MailFormatPainterBlock | null) {
  if (!block) return
  const targetType = tr.doc.type.schema.nodes[block.type]
  if (!targetType) return
  for (const range of tr.selection.ranges) {
    tr.doc.nodesBetween(range.$from.pos, range.$to.pos, (node, position) => {
      if (node.type.name !== 'paragraph' && node.type.name !== 'heading') return
      const sameType = node.type === targetType
      const sameAlign = (node.attrs.textAlign ?? null) === block.textAlign
      const sameLevel = block.type !== 'heading' || (node.attrs.level ?? null) === block.level
      if (sameType && sameAlign && sameLevel) return
      const attrs: Record<string, unknown> = { ...node.attrs, textAlign: block.textAlign }
      if (block.type === 'heading') attrs.level = block.level ?? 1
      else delete attrs.level
      tr.setNodeMarkup(position, targetType, attrs)
    })
  }
}

function applyPainterMarks(tr: Transaction, marks: PMMark[]) {
  const { from, to, empty } = tr.selection
  if (empty) {
    tr.setStoredMarks(marks)
    return
  }
  const markTypes = Array.from(PAINTER_MARK_NAMES)
    .map((name) => tr.doc.type.schema.marks[name])
    .filter((type): type is PMMarkType => Boolean(type))
  for (const markType of markTypes) tr.removeMark(from, to, markType)
  for (const mark of marks) tr.addMark(from, to, mark)
}

/**
 * Word-style format painter. Click it with a source selection, then select or
 * click in the target text; the painted marks land in one undoable step.
 */
export const MailFormatPainter = Extension.create({
  name: 'mailFormatPainter',
  addCommands() {
    return {
      copyMailFormatPainter: () => ({ state, tr, dispatch }) => {
        const value: MailFormatPainterValue = { marks: painterMarks(state), block: painterBlock(state) }
        if (dispatch) {
          tr.setMeta(mailFormatPainterKey, { action: 'copy', value } satisfies MailFormatPainterMeta)
          tr.setMeta('addToHistory', false)
        }
        return true
      },
      applyMailFormatPainter: () => ({ state, tr, dispatch }) => {
        const value = mailFormatPainterKey.getState(state)
        if (!value) return false
        if (dispatch) {
          applyPainterBlock(tr, value.block)
          applyPainterMarks(tr, value.marks)
          tr.setMeta(mailFormatPainterKey, { action: 'clear' } satisfies MailFormatPainterMeta)
        }
        return true
      },
      cancelMailFormatPainter: () => ({ tr, dispatch }) => {
        if (dispatch) tr.setMeta(mailFormatPainterKey, { action: 'clear' } satisfies MailFormatPainterMeta)
        return true
      },
    }
  },
  addKeyboardShortcuts() {
    return {
      Escape: () => isMailFormatPainterActive(this.editor) ? this.editor.commands.cancelMailFormatPainter() : false,
    }
  },
  addProseMirrorPlugins() {
    const editor = this.editor
    return [new Plugin<MailFormatPainterValue>({
      key: mailFormatPainterKey,
      state: {
        init: () => null,
        apply(tr, value) {
          const meta = tr.getMeta(mailFormatPainterKey) as MailFormatPainterMeta | undefined
          if (meta?.action === 'copy') return meta.value
          if (meta?.action === 'clear' || tr.docChanged) return null
          return value
        },
      },
      props: {
        handleDOMEvents: {
          mouseup: () => {
            if (!editor.isEditable || !isMailFormatPainterActive(editor)) return false
            return editor.commands.applyMailFormatPainter()
          },
          keyup: (_view, event) => {
            if (!editor.isEditable || !isMailFormatPainterActive(editor)) return false
            if (event.key === 'Escape') return editor.commands.cancelMailFormatPainter()
            if (event.key.startsWith('Arrow') || event.key === 'Home' || event.key === 'End'
              || event.key === 'PageUp' || event.key === 'PageDown') {
              return editor.commands.applyMailFormatPainter()
            }
            return false
          },
        },
      },
    })]
  },
})

function alignText(alignment: MailTextAlign): Command {
  return ({ tr, dispatch }) => {
    if (alignment !== 'left' && !isMailTextAlign(alignment)) return false
    const textAlign = alignment === 'left' ? null : alignment
    const storedMarks = tr.storedMarks
    let applicable = false
    let changed = false
    // Walk the selected text blocks, including paragraphs inside lists and
    // quotes. Container nodes themselves never receive alignment attributes.
    for (const range of tr.selection.ranges) {
      tr.doc.nodesBetween(range.$from.pos, range.$to.pos, (node, position) => {
        if (node.type.name !== 'paragraph' && node.type.name !== 'heading') return
        applicable = true
        if (dispatch && node.attrs.textAlign !== textAlign) {
          tr.setNodeMarkup(position, undefined, { ...node.attrs, textAlign })
          changed = true
        }
      })
    }
    // setNodeMarkup clears pending typing marks. Preserve the chain's current
    // marks, including an explicit empty set from a preceding clear command.
    if (changed && tr.selection.empty) tr.setStoredMarks(storedMarks)
    return applicable
  }
}

/** The CSP-safe equivalent of TextAlign; deliberately has no keyboard shortcuts. */
export const MailTextAlignment = Extension.create({
  name: 'mailTextAlign',
  addGlobalAttributes() {
    return [{
      types: ['paragraph', 'heading'],
      attributes: {
        textAlign: {
          default: null,
          parseHTML: (element) => {
            const alignment = element.getAttribute('data-align')
            return isMailTextAlign(alignment) ? alignment : null
          },
          renderHTML: (attributes) => isMailTextAlign(attributes.textAlign) ? { 'data-align': attributes.textAlign } : {},
        },
      },
    }]
  },
  addCommands() {
    return {
      setMailTextAlign: (alignment) => alignText(alignment),
      unsetMailTextAlign: () => alignText('left'),
    }
  },
})

/** A fixed palette mark. It neither imports CSS colors nor generates styles. */
export const MailTextColor = Mark.create({
  name: 'mailColor',
  addAttributes() {
    return {
      color: {
        default: null,
        parseHTML: (element) => {
          const color = element.getAttribute('data-color')
          return isMailColor(color) ? color : null
        },
        renderHTML: (attributes) => isMailColor(attributes.color) ? { 'data-color': attributes.color } : {},
      },
    }
  },
  parseHTML() {
    return [{ tag: 'span[data-color]', consuming: false, getAttrs: (element) => isMailColor(element.getAttribute('data-color')) ? null : false }]
  },
  renderHTML({ HTMLAttributes }) {
    return ['span', HTMLAttributes, 0]
  },
  addCommands() {
    return {
      setMailColor: (color) => ({ commands }) => isMailColor(color) && commands.setMark(this.name, { color }),
      unsetMailColor: () => ({ commands }) => commands.unsetMark(this.name),
    }
  },
})

export const MailTextHighlight = Mark.create({
  name: 'mailHighlight',
  addAttributes() {
    return {
      highlight: {
        default: null,
        parseHTML: (element) => {
          const highlight = element.getAttribute('data-highlight')
          return isMailHighlight(highlight) ? highlight : null
        },
        renderHTML: (attributes) => isMailHighlight(attributes.highlight) ? { 'data-highlight': attributes.highlight } : {},
      },
    }
  },
  parseHTML() {
    return [{ tag: 'mark[data-highlight]', getAttrs: (element) => isMailHighlight(element.getAttribute('data-highlight')) ? null : false }]
  },
  renderHTML({ HTMLAttributes }) {
    return ['mark', HTMLAttributes, 0]
  },
  addCommands() {
    return {
      setMailHighlight: (highlight) => ({ commands }) => isMailHighlight(highlight) && commands.setMark(this.name, { highlight }),
      unsetMailHighlight: () => ({ commands }) => commands.unsetMark(this.name),
    }
  },
})

/** CSP-safe font family mark backed by fixed cross-platform stacks in CSS / core. */
export const MailTextFont = Mark.create({
  name: 'mailFont',
  addAttributes() {
    return {
      font: {
        default: null,
        parseHTML: (element) => {
          const font = element.getAttribute('data-font')
          return isMailFont(font) ? font : null
        },
        renderHTML: (attributes) => isMailFont(attributes.font) ? { 'data-font': attributes.font } : {},
      },
    }
  },
  parseHTML() {
    return [{ tag: 'span[data-font]', consuming: false, getAttrs: (element) => isMailFont(element.getAttribute('data-font')) ? null : false }]
  },
  renderHTML({ HTMLAttributes }) {
    return ['span', HTMLAttributes, 0]
  },
  addCommands() {
    return {
      setMailFont: (font) => ({ commands }) => isMailFont(font) && commands.setMark(this.name, { font }),
      unsetMailFont: () => ({ commands }) => commands.unsetMark(this.name),
    }
  },
})

/** CSP-safe inline font size mark backed by discrete pixel steps in CSS / core. */
export const MailTextSize = Mark.create({
  name: 'mailSize',
  addAttributes() {
    return {
      size: {
        default: null,
        parseHTML: (element) => {
          const size = element.getAttribute('data-size')
          return isMailFontSize(size) ? size : null
        },
        renderHTML: (attributes) => isMailFontSize(attributes.size) ? { 'data-size': attributes.size } : {},
      },
    }
  },
  parseHTML() {
    return [{ tag: 'span[data-size]', consuming: false, getAttrs: (element) => isMailFontSize(element.getAttribute('data-size')) ? null : false }]
  },
  renderHTML({ HTMLAttributes }) {
    return ['span', HTMLAttributes, 0]
  },
  addCommands() {
    return {
      setMailSize: (size) => ({ commands }) => isMailFontSize(size) && commands.setMark(this.name, { size }),
      unsetMailSize: () => ({ commands }) => commands.unsetMark(this.name),
    }
  },
})

/**
 * Attribute-free `<pre><code>` block for email: never emits `class="language-..."`
 * and deliberately omits `Mod-Alt-c` so the composer's Cc shortcut stays intact.
 */
export const MailCodeBlock = Node.create({
  name: 'codeBlock',
  content: 'text*',
  marks: '',
  group: 'block',
  code: true,
  defining: true,
  markdownTokenName: 'code',
  parseHTML() {
    return [{ tag: 'pre', preserveWhitespace: 'full' }]
  },
  renderHTML() {
    return ['pre', ['code', 0]]
  },
  parseMarkdown(token, helpers) {
    const raw = token.raw ?? ''
    if (raw.startsWith('```') || raw.startsWith('~~~')) {
      return helpers.createNode('codeBlock', {}, token.text ? [helpers.createTextNode(token.text)] : [])
    }
    if (token.codeBlockStyle === 'indented') {
      // Ordinary 4-space / tab-indented plain text (e.g. CJK paragraph indentation)
      // stays regular paragraphs rather than turning into a code block on paste.
      const source = raw.replace(/\r\n?/g, '\n').replace(/\n+$/, '')
      return source.split('\n').map((line) => helpers.createNode('paragraph', {}, line ? [helpers.createTextNode(line)] : []))
    }
    return []
  },
  renderMarkdown(node, helpers) {
    if (!node.content) return '```\n\n```'
    return ['```', helpers.renderChildren(node.content), '```'].join('\n')
  },
  addCommands() {
    return {
      setCodeBlock: () => ({ commands }) => commands.setNode(this.name),
      toggleCodeBlock: () => ({ commands }) => commands.toggleNode(this.name, 'paragraph'),
    }
  },
  addInputRules() {
    return [
      textblockTypeInputRule({ find: /^```[a-z]*[\s\n]$/, type: this.type }),
      textblockTypeInputRule({ find: /^~~~[a-z]*[\s\n]$/, type: this.type }),
    ]
  },
  addKeyboardShortcuts() {
    return {
      Backspace: () => {
        const { empty, $anchor } = this.editor.state.selection
        if (!empty || $anchor.parent.type.name !== this.name) return false
        if ($anchor.pos === 1 || !$anchor.parent.textContent.length) {
          return this.editor.commands.clearNodes()
        }
        return false
      },
      Enter: () => {
        const { state } = this.editor
        const { selection } = state
        const { $from, empty } = selection
        if (!empty || $from.parent.type !== this.type) return false
        const atEnd = $from.parentOffset === $from.parent.nodeSize - 2
        if (!atEnd || !$from.parent.textContent.endsWith('\n\n')) return false
        return this.editor.chain().command(({ tr }) => {
          tr.delete($from.pos - 2, $from.pos)
          return true
        }).exitCode().run()
      },
      ArrowUp: () => {
        const { state } = this.editor
        const { selection } = state
        const { $from, empty } = selection
        if (!empty || $from.parent.type !== this.type || $from.parentOffset !== 0) return false
        const before = $from.before()
        if (before > 0) return false
        return this.editor.commands.insertContentAt(0, { type: 'paragraph' })
      },
      ArrowDown: () => {
        const { state } = this.editor
        const { selection, doc } = state
        const { $from, empty } = selection
        if (!empty || $from.parent.type !== this.type) return false
        if ($from.parentOffset !== $from.parent.nodeSize - 2) return false
        const after = $from.after()
        if (after === undefined) return false
        if (doc.nodeAt(after)) {
          return this.editor.commands.command(({ tr }) => {
            tr.setSelection(Selection.near(doc.resolve(after)))
            return true
          })
        }
        return this.editor.commands.exitCode()
      },
    }
  },
})

function insideListItem(doc: ProseMirrorNode, pos: number): boolean {
  const $pos = doc.resolve(pos)
  for (let depth = $pos.depth; depth > 0; depth--) {
    if ($pos.node(depth).type.name === 'listItem') return true
  }
  return false
}

/** The table extension owns Tab inside cells (next / previous cell), so leave those events to it. */
function insideTableCell(editor: Editor): boolean {
  const { $from } = editor.state.selection
  for (let depth = $from.depth; depth > 0; depth--) {
    const name = $from.node(depth).type.name
    if (name === 'tableCell' || name === 'tableHeader') return true
  }
  return false
}

function stepBlockIndent(delta: 1 | -1 | 0): Command {
  return ({ tr, dispatch }) => {
    const storedMarks = tr.storedMarks
    let applicable = false
    let changed = false
    for (const range of tr.selection.ranges) {
      tr.doc.nodesBetween(range.$from.pos, range.$to.pos, (node, position) => {
        if (node.type.name !== 'paragraph' && node.type.name !== 'heading') return
        if (insideListItem(tr.doc, position)) return
        const current = isMailIndent(node.attrs.indent) ? node.attrs.indent : 0
        if (delta === 1) {
          if (current >= MAIL_MAX_INDENT) return
          applicable = true
          if (dispatch) {
            tr.setNodeMarkup(position, undefined, { ...node.attrs, indent: current + 1 })
            changed = true
          }
        } else if (delta === -1) {
          if (current <= 0) return
          applicable = true
          if (dispatch) {
            const next = current - 1
            tr.setNodeMarkup(position, undefined, { ...node.attrs, indent: next > 0 ? next : null })
            changed = true
          }
        } else {
          applicable = true
          if (dispatch && current > 0) {
            tr.setNodeMarkup(position, undefined, { ...node.attrs, indent: null })
            changed = true
          }
        }
      })
    }
    if (changed && tr.selection.empty) tr.setStoredMarks(storedMarks)
    return applicable
  }
}

/**
 * The two first-line commands. Only a top-level paragraph takes a first-line indent: a heading
 * does not, and inside a list item the marker already starts the line.
 */
function stepFirstIndent(mode: 'toggle' | 'clear'): Command {
  return ({ tr, dispatch }) => {
    const storedMarks = tr.storedMarks
    let applicable = false
    let changed = false
    for (const range of tr.selection.ranges) {
      tr.doc.nodesBetween(range.$from.pos, range.$to.pos, (node, position) => {
        if (node.type.name !== 'paragraph') return
        if (insideListItem(tr.doc, position)) return
        const current = isMailFirstIndent(node.attrs.firstIndent)
        if (mode === 'clear' && !current) return
        applicable = true
        if (dispatch) {
          tr.setNodeMarkup(position, undefined, {
            ...node.attrs,
            firstIndent: mode === 'toggle' && !current ? MAIL_FIRST_INDENT : null,
          })
          changed = true
        }
      })
    }
    if (changed && tr.selection.empty) tr.setStoredMarks(storedMarks)
    return applicable
  }
}

/** CSP-safe discrete block indentation (`data-indent="1..6"`) and first-line indent (`data-first-indent="1"`). */
export const MailBlockIndent = Extension.create({
  name: 'mailBlockIndent',
  addGlobalAttributes() {
    return [
      {
        types: ['paragraph', 'heading'],
        attributes: {
          indent: {
            default: null,
            parseHTML: (element) => element.closest('li') ? null : parseMailIndent(element.getAttribute('data-indent')),
            renderHTML: (attributes) => isMailIndent(attributes.indent) ? { 'data-indent': String(attributes.indent) } : {},
          },
        },
      },
      {
        types: ['paragraph'],
        attributes: {
          firstIndent: {
            default: null,
            parseHTML: (element) => element.closest('li') ? null : element.getAttribute('data-first-indent'),
            renderHTML: (attributes) => isMailFirstIndent(attributes.firstIndent) ? { 'data-first-indent': MAIL_FIRST_INDENT } : {},
          },
        },
      },
    ]
  },
  addCommands() {
    return {
      indentMailBlock: () => stepBlockIndent(1),
      outdentMailBlock: () => stepBlockIndent(-1),
      unsetMailIndent: () => stepBlockIndent(0),
      toggleMailFirstIndent: () => stepFirstIndent('toggle'),
      unsetMailFirstIndent: () => stepFirstIndent('clear'),
    }
  },
  addProseMirrorPlugins() {
    return [new Plugin({
      appendTransaction(transactions, _oldState, newState) {
        if (!transactions.some((transaction) => transaction.docChanged)) return null
        let tr: typeof newState.tr | null = null
        newState.doc.descendants((node, pos) => {
          if (node.type.name !== 'paragraph' && node.type.name !== 'heading') return
          if (!insideListItem(newState.doc, pos)) return
          const indent = isMailIndent(node.attrs.indent) ? node.attrs.indent : null
          const firstIndent = isMailFirstIndent(node.attrs.firstIndent) ? node.attrs.firstIndent : null
          if (indent === null && firstIndent === null) return
          tr ??= newState.tr
          tr.setNodeMarkup(pos, undefined, { ...node.attrs, indent: null, firstIndent: null })
        })
        return tr
      },
    })]
  },
})

/** Tab / Shift+Tab nest lists, otherwise indent the block (never move focus out of the body); Mod+]/[ mirrors it. */
export const MailListIndent = Extension.create({
  name: 'mailListIndent',
  addKeyboardShortcuts() {
    return {
      Tab: () => {
        if (insideTableCell(this.editor)) return false
        if (this.editor.isActive('listItem')) this.editor.commands.sinkListItem('listItem')
        else this.editor.commands.indentMailBlock()
        // Always consume Tab: at the maximum indent there is nothing to change,
        // but the caret must stay in the body instead of jumping to the next control.
        return true
      },
      'Shift-Tab': () => {
        if (insideTableCell(this.editor)) return false
        if (this.editor.isActive('listItem')) this.editor.commands.liftListItem('listItem')
        else this.editor.commands.outdentMailBlock()
        return true
      },
      'Mod-]': () => this.editor.isActive('listItem')
        ? this.editor.commands.sinkListItem('listItem')
        : this.editor.commands.indentMailBlock(),
      'Mod-[': () => this.editor.isActive('listItem')
        ? this.editor.commands.liftListItem('listItem')
        : this.editor.commands.outdentMailBlock(),
      Backspace: () => {
        const { empty, $from } = this.editor.state.selection
        if (!empty || $from.parentOffset !== 0 || this.editor.isActive('listItem')) return false
        // At the start of a paragraph the first-line indent goes before the block indent,
        // so one Backspace undoes the last thing the author applied.
        if (isMailFirstIndent($from.parent.attrs.firstIndent)) return this.editor.commands.unsetMailFirstIndent()
        if (!isMailIndent($from.parent.attrs.indent)) return false
        return this.editor.commands.outdentMailBlock()
      },
    }
  },
})
